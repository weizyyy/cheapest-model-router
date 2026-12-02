//! Scanners for Claude Code (`~/.claude/projects/**/*.jsonl`),
//! OpenAI Codex CLI (`~/.codex/sessions/**/*.jsonl`),
//! and DeepSeek Harness (`~/.dsh/sessions/**/*.jsonl[.zstd]`).

use std::fs::File;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};

use chrono::{DateTime, TimeZone, Utc};
use serde_json::Value;
use walkdir::WalkDir;

use crate::normalize::file_within_cutoff;
use crate::RawUsageRecord;

/// Discover default Claude Code session projects directory (`$CLAUDE_CONFIG_DIR/projects` or `~/.claude/projects`).
pub fn default_claude_code_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(env_dir) = std::env::var("CLAUDE_CONFIG_DIR") {
        if !env_dir.trim().is_empty() {
            roots.push(PathBuf::from(env_dir.trim()).join("projects"));
        }
    }
    if let Some(home) = dirs::home_dir() {
        roots.push(home.join(".claude").join("projects"));
        roots.push(home.join(".config").join("claude").join("projects"));
    }
    roots
}

/// Scan Claude Code `.jsonl` transcripts (`message.usage`: disjoint `input_tokens`,
/// `cache_read_input_tokens`, `cache_creation_input_tokens`, `output_tokens`).
pub fn scan_claude_code_dir(root: &Path, cutoff: DateTime<Utc>, out: &mut Vec<RawUsageRecord>) {
    if !root.is_dir() {
        return;
    }
    for entry in WalkDir::new(root).follow_links(false).into_iter().flatten() {
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
            continue;
        }
        if let Ok(meta) = entry.metadata() {
            if !file_within_cutoff(&meta, cutoff) {
                continue;
            }
        }
        let Ok(file) = File::open(path) else {
            continue;
        };
        let reader = BufReader::new(file);
        let mut msg_idx_by_id: std::collections::HashMap<String, usize> =
            std::collections::HashMap::new();
        for line in reader.lines().map_while(Result::ok) {
            if !line.contains("\"usage\"") {
                continue;
            }
            let Ok(val) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if let Some(ts) = parse_iso_ts(val.get("timestamp")) {
                if ts < cutoff {
                    continue;
                }
            }
            let msg = val.get("message").unwrap_or(&val);
            let Some(model) = msg.get("model").and_then(Value::as_str) else {
                continue;
            };
            let Some(usage) = msg.get("usage").and_then(Value::as_object) else {
                continue;
            };
            let uncached = usage
                .get("input_tokens")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let cache_read = usage
                .get("cache_read_input_tokens")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let cache_write = usage
                .get("cache_creation_input_tokens")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let output = usage
                .get("output_tokens")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let total_in = uncached
                .saturating_add(cache_read)
                .saturating_add(cache_write);
            if total_in == 0 && output == 0 {
                continue;
            }
            if let Some(msg_id) = msg
                .get("id")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            {
                if let Some(&idx) = msg_idx_by_id.get(msg_id) {
                    let prev = &mut out[idx];
                    prev.total_input_tokens = prev.total_input_tokens.max(total_in);
                    prev.cached_input_tokens = prev.cached_input_tokens.max(cache_read);
                    prev.cache_write_tokens = prev.cache_write_tokens.max(cache_write);
                    prev.output_tokens = prev.output_tokens.max(output);
                    continue;
                }
                msg_idx_by_id.insert(msg_id.to_string(), out.len());
            }
            out.push(RawUsageRecord {
                harness: "claude_code",
                raw_model: model.to_string(),
                total_input_tokens: total_in,
                cached_input_tokens: cache_read,
                cache_write_tokens: cache_write,
                output_tokens: output,
                timestamp: parse_iso_ts(val.get("timestamp")),
            });
        }
    }
}

/// Discover default OpenAI Codex CLI session root (`$CODEX_HOME/sessions` or `~/.codex/sessions`).
pub fn default_codex_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(env_dir) = std::env::var("CODEX_HOME") {
        if !env_dir.trim().is_empty() {
            roots.push(PathBuf::from(env_dir.trim()).join("sessions"));
        }
    }
    if let Some(home) = dirs::home_dir() {
        roots.push(home.join(".codex").join("sessions"));
    }
    roots
}

/// Scan OpenAI Codex CLI `.jsonl` sessions (`turn_context.model` + `token_count.info.last_token_usage`:
/// inclusive `input_tokens`, `cached_input_tokens`, `output_tokens`).
pub fn scan_codex_dir(root: &Path, cutoff: DateTime<Utc>, out: &mut Vec<RawUsageRecord>) {
    if !root.is_dir() {
        return;
    }
    for entry in WalkDir::new(root).follow_links(false).into_iter().flatten() {
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
            continue;
        }
        if let Ok(meta) = entry.metadata() {
            if !file_within_cutoff(&meta, cutoff) {
                continue;
            }
        }
        let Ok(file) = File::open(path) else {
            continue;
        };
        let reader = BufReader::new(file);
        let mut active_model = String::from("openai/codex");
        let mut prev_cumulative_input = 0u64;

        for line in reader.lines().map_while(Result::ok) {
            let Ok(val) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            let row_type = val.get("type").and_then(Value::as_str).unwrap_or("");
            let payload = val.get("payload").unwrap_or(&val);

            if row_type == "turn_context" || row_type == "session_meta" {
                if let Some(m) = payload.get("model").and_then(Value::as_str) {
                    if !m.trim().is_empty() {
                        active_model = m.trim().to_string();
                    }
                }
                continue;
            }

            if row_type == "event_msg"
                && payload.get("type").and_then(Value::as_str) == Some("token_count")
            {
                if let Some(ts) = parse_iso_ts(val.get("timestamp")) {
                    if ts < cutoff {
                        continue;
                    }
                }
                let Some(info) = payload.get("info").and_then(Value::as_object) else {
                    continue;
                };
                // Deduplicate repeated cumulative snapshots emitted by Codex on the same step.
                if let Some(cum_in) = info
                    .get("total_token_usage")
                    .and_then(|t| t.get("input_tokens"))
                    .and_then(Value::as_u64)
                {
                    if cum_in == prev_cumulative_input {
                        continue;
                    }
                    prev_cumulative_input = cum_in;
                }
                let Some(last) = info.get("last_token_usage").and_then(Value::as_object) else {
                    continue;
                };
                let input = last
                    .get("input_tokens")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                let cached = last
                    .get("cached_input_tokens")
                    .or_else(|| {
                        last.get("input_tokens_details")
                            .and_then(|d| d.get("cached_tokens"))
                    })
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                let output = last
                    .get("output_tokens")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                let total_in = input.max(cached);
                if total_in == 0 && output == 0 {
                    continue;
                }
                out.push(RawUsageRecord {
                    harness: "codex",
                    raw_model: active_model.clone(),
                    total_input_tokens: total_in,
                    cached_input_tokens: cached.min(total_in),
                    cache_write_tokens: 0,
                    output_tokens: output,
                    timestamp: parse_iso_ts(val.get("timestamp")),
                });
            }
        }
    }
}

/// Discover default DeepSeek Harness session persistence root (`$DSH_HOME/sessions` or `~/.dsh/sessions`).
pub fn default_deepseek_harness_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(dsh_home) = std::env::var("DSH_HOME") {
        let trimmed = dsh_home.trim();
        if !trimmed.is_empty() {
            roots.push(PathBuf::from(trimmed).join("sessions"));
        }
    }
    if let Some(home) = dirs::home_dir() {
        roots.push(home.join(".dsh").join("sessions"));
    }
    roots
}

/// Scan DeepSeek Harness (`@deepseek-ai/dsh-session-persistence-jsonl`) logs:
/// supports both raw `session[.vN].jsonl` and multi-frame Zstandard-compressed `session[.vN].jsonl.zstd`.
///
/// Per `@deepseek-ai/dsh-llm` `TokenUsage`: `inputTokens` is disjoint uncached input,
/// `cacheReadTokens` and `cacheWriteTokens` are reported separately (`total_input = sum`).
pub fn scan_deepseek_harness_dir(
    root: &Path,
    cutoff: DateTime<Utc>,
    out: &mut Vec<RawUsageRecord>,
) {
    if !root.is_dir() {
        return;
    }
    // Group by session directory so we only read the highest canonical generation (`session.vN.jsonl[.zstd]`)
    // per session, matching `dsh-session-persistence-jsonl`.
    let mut best_file_per_dir: std::collections::HashMap<PathBuf, (u32, PathBuf)> =
        std::collections::HashMap::new();

    for entry in WalkDir::new(root).follow_links(false).into_iter().flatten() {
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        let Some(fname) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let Some(gen_ver) = parse_dsh_session_generation(fname) else {
            continue;
        };
        if let Ok(meta) = entry.metadata() {
            if !file_within_cutoff(&meta, cutoff) {
                continue;
            }
        }
        let parent = path.parent().unwrap_or(root).to_path_buf();
        match best_file_per_dir.get(&parent) {
            Some((existing_ver, _)) if *existing_ver >= gen_ver => {}
            _ => {
                best_file_per_dir.insert(parent, (gen_ver, path.to_path_buf()));
            }
        }
    }

    for (_, (_, file_path)) in best_file_per_dir {
        let is_zstd = file_path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("zstd") || e.eq_ignore_ascii_case("zst"));

        let Ok(file) = File::open(&file_path) else {
            continue;
        };

        if is_zstd {
            // `ruzstd::decoding::StreamingDecoder` transparently reads concatenated Zstandard frames.
            if let Ok(decoder) = ruzstd::decoding::StreamingDecoder::new(file) {
                parse_dsh_jsonl_reader(BufReader::new(decoder), cutoff, out);
            }
        } else {
            parse_dsh_jsonl_reader(BufReader::new(file), cutoff, out);
        }
    }
}

fn parse_dsh_session_generation(filename: &str) -> Option<u32> {
    let base = filename
        .strip_suffix(".zstd")
        .or_else(|| filename.strip_suffix(".zst"))
        .unwrap_or(filename);
    if base == "session.jsonl" {
        return Some(0);
    }
    let inner = base.strip_prefix("session.v")?.strip_suffix(".jsonl")?;
    inner.parse::<u32>().ok()
}

fn parse_dsh_jsonl_reader<R: Read>(
    reader: BufReader<R>,
    cutoff: DateTime<Utc>,
    out: &mut Vec<RawUsageRecord>,
) {
    let mut fallback_model = String::from("deepseek/deepseek-v4");
    for line in reader.lines().map_while(Result::ok) {
        if !line.contains("assistant/message") && !line.contains("request/header") {
            continue;
        }
        let Ok(val) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let ev_type = val.get("type").and_then(Value::as_str).unwrap_or("");
        let data = val.get("data").unwrap_or(&val);

        if ev_type == "request/header" {
            if let Some(m) = data
                .get("header")
                .or(Some(data))
                .and_then(|h| h.get("model"))
                .and_then(Value::as_str)
            {
                if !m.is_empty() {
                    fallback_model = m.to_string();
                }
            }
            continue;
        }

        if ev_type != "assistant/message" {
            continue;
        }

        let ts = val
            .get("time")
            .and_then(Value::as_i64)
            .and_then(|ms| Utc.timestamp_millis_opt(ms).single());
        if let Some(t) = ts {
            if t < cutoff {
                continue;
            }
        }

        let Some(usage) = data.get("usage").and_then(Value::as_object) else {
            continue;
        };
        let model = data
            .get("message")
            .and_then(|m| m.get("source"))
            .and_then(|s| s.get("model"))
            .and_then(Value::as_str)
            .unwrap_or(&fallback_model);

        let uncached = usage
            .get("inputTokens")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let cache_read = usage
            .get("cacheReadTokens")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let cache_write = usage
            .get("cacheWriteTokens")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let output = usage
            .get("outputTokens")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let total_in = uncached
            .saturating_add(cache_read)
            .saturating_add(cache_write);
        if total_in == 0 && output == 0 {
            continue;
        }
        out.push(RawUsageRecord {
            harness: "deepseek_harness",
            raw_model: model.to_string(),
            total_input_tokens: total_in,
            cached_input_tokens: cache_read,
            cache_write_tokens: cache_write,
            output_tokens: output,
            timestamp: ts,
        });
    }
}

fn parse_iso_ts(val: Option<&Value>) -> Option<DateTime<Utc>> {
    let s = val?.as_str()?;
    DateTime::parse_from_rfc3339(s)
        .ok()
        .map(|dt| dt.with_timezone(&Utc))
}
