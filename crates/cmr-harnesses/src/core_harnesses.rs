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

        if is_zstd {
            let mut compressed = Vec::new();
            if File::open(&file_path)
                .and_then(|mut f| f.read_to_end(&mut compressed))
                .is_ok()
            {
                let decoded = decode_concatenated_zstd_frames(&compressed);
                if !decoded.is_empty() {
                    parse_dsh_jsonl_reader(BufReader::new(decoded.as_slice()), cutoff, out);
                }
            }
        } else if let Ok(file) = File::open(&file_path) {
            parse_dsh_jsonl_reader(BufReader::new(file), cutoff, out);
        }
    }
}

/// Decode a concatenated Zstandard container (`@deepseek-ai/dsh-session-persistence-jsonl` appends
/// an independent checksummed Zstd frame per header/event batch). Also skips RFC 8878 skippable
/// frames (`0x184D2A50..=0x184D2A5F`) and tolerates a torn trailing frame at EOF.
fn decode_concatenated_zstd_frames(buf: &[u8]) -> Vec<u8> {
    const ZSTD_MAGIC: u32 = 0xFD2F_B528;
    const SKIPPABLE_MIN: u32 = 0x184D_2A50;
    const SKIPPABLE_MAX: u32 = 0x184D_2A5F;

    let mut out = Vec::new();
    let mut offset = 0usize;

    while offset + 4 <= buf.len() {
        let magic = u32::from_le_bytes([
            buf[offset],
            buf[offset + 1],
            buf[offset + 2],
            buf[offset + 3],
        ]);
        if (SKIPPABLE_MIN..=SKIPPABLE_MAX).contains(&magic) {
            if offset + 8 > buf.len() {
                break;
            }
            let skip_len = u32::from_le_bytes([
                buf[offset + 4],
                buf[offset + 5],
                buf[offset + 6],
                buf[offset + 7],
            ]) as usize;
            let Some(next_off) = offset.checked_add(8).and_then(|v| v.checked_add(skip_len)) else {
                break;
            };
            if next_off > buf.len() {
                break;
            }
            offset = next_off;
            continue;
        }
        if magic != ZSTD_MAGIC {
            break;
        }
        let Some(frame_end) = scan_single_zstd_frame_end(buf, offset) else {
            break;
        };
        if let Ok(mut decoder) = ruzstd::decoding::StreamingDecoder::new(&buf[offset..frame_end]) {
            let _ = decoder.read_to_end(&mut out);
        }
        offset = frame_end;
    }

    out
}

/// Walk RFC 8878 frame & block headers to find the exact end offset of one complete Zstandard frame.
/// Returns `None` if the frame is truncated at EOF or structurally malformed.
fn scan_single_zstd_frame_end(buf: &[u8], start: usize) -> Option<usize> {
    let mut pos = start.checked_add(4)?;
    let descriptor = *buf.get(pos)?;
    pos += 1;
    // Reserved bits 3..=4 must be zero in a valid Zstd frame header descriptor.
    if (descriptor & 0x18) != 0 {
        return None;
    }
    let fcs_flag = descriptor >> 6;
    let single_segment = (descriptor & 0x20) != 0;
    let has_checksum = (descriptor & 0x04) != 0;
    let dict_flag = descriptor & 0x03;
    let dict_bytes: usize = match dict_flag {
        0 => 0,
        1 => 1,
        2 => 2,
        _ => 4,
    };
    let fcs_bytes: usize = if fcs_flag == 0 {
        usize::from(single_segment)
    } else {
        1usize << fcs_flag
    };
    let extra_hdr = usize::from(!single_segment) + dict_bytes + fcs_bytes;
    pos = pos.checked_add(extra_hdr)?;
    if pos > buf.len() {
        return None;
    }

    loop {
        if pos.checked_add(3)? > buf.len() {
            return None;
        }
        let block_hdr =
            (buf[pos] as u32) | ((buf[pos + 1] as u32) << 8) | ((buf[pos + 2] as u32) << 16);
        pos += 3;
        let last_block = (block_hdr & 1) != 0;
        let block_type = (block_hdr >> 1) & 0x03;
        if block_type == 0x03 {
            return None;
        }
        let block_size = (block_hdr >> 3) as usize;
        let payload_bytes = if block_type == 0x01 { 1 } else { block_size };
        pos = pos.checked_add(payload_bytes)?;
        if pos > buf.len() {
            return None;
        }
        if last_block {
            break;
        }
    }

    if has_checksum {
        pos = pos.checked_add(4)?;
        if pos > buf.len() {
            return None;
        }
    }
    Some(pos)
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
                .get("config")
                .or_else(|| data.get("header"))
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
