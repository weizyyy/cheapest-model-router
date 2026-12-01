//! Scanners for additional popular BYOM coding & work harnesses:
//! - Cline (`saoudrizwan.claude-dev`)
//! - Roo Code (`rooveterinaryinc.roo-cline`)
//! - Kilo Code (`kilocode.kilo-code`)
//! - Pi Coding Agent (`~/.pi/agent/sessions/**/*.jsonl`)
//! - Goose (`~/.local/share/goose/sessions` / `%APPDATA%/Block/goose/data/sessions`)
//! - Continue (`~/.continue/dev_data/**/*.jsonl`)
//! - Aider (`~/.aider.analytics.jsonl`)
//! - Router's own live usage ledger (`usage_ledger.jsonl`)

use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

use chrono::{DateTime, TimeZone, Utc};
use serde_json::Value;
use walkdir::WalkDir;

use crate::normalize::file_within_cutoff;
use crate::RawUsageRecord;

/// Discover VS Code / Cursor / VSCodium `globalStorage/<extension_id>/tasks` directories.
pub fn vscode_extension_task_roots(extension_id: &str) -> Vec<PathBuf> {
    let mut bases = Vec::new();
    if let Some(cfg) = dirs::config_dir() {
        for ide in ["Code", "Code - Insiders", "VSCodium", "Cursor", "Windsurf"] {
            bases.push(
                cfg.join(ide)
                    .join("User")
                    .join("globalStorage")
                    .join(extension_id)
                    .join("tasks"),
            );
        }
    }
    bases
}

/// Scan Cline / Roo Code / Kilo Code `tasks/*/ui_messages.json` files.
pub fn scan_cline_family_dir(
    harness_label: &'static str,
    root: &Path,
    cutoff: DateTime<Utc>,
    out: &mut Vec<RawUsageRecord>,
) {
    if !root.is_dir() {
        return;
    }
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for task_dir in entries.flatten() {
        if !task_dir.file_type().is_ok_and(|ft| ft.is_dir()) {
            continue;
        }
        let ui_file = task_dir.path().join("ui_messages.json");
        let Ok(meta) = fs::metadata(&ui_file) else {
            continue;
        };
        if !file_within_cutoff(&meta, cutoff) {
            continue;
        }
        let Ok(bytes) = fs::read(&ui_file) else {
            continue;
        };
        let Ok(Value::Array(messages)) = serde_json::from_slice::<Value>(&bytes) else {
            continue;
        };

        // Check `task_metadata.json` for explicit model id if available.
        let mut fallback_model = read_cline_task_model(&task_dir.path())
            .unwrap_or_else(|| "openrouter/unknown".to_string());

        for item in messages {
            if item.get("say").and_then(Value::as_str) != Some("api_req_started") {
                continue;
            }
            let ts = item
                .get("ts")
                .and_then(Value::as_i64)
                .and_then(|ms| Utc.timestamp_millis_opt(ms).single());
            if let Some(t) = ts {
                if t < cutoff {
                    continue;
                }
            }
            let Some(text) = item.get("text").and_then(Value::as_str) else {
                continue;
            };
            let Ok(metrics) = serde_json::from_str::<Value>(text) else {
                continue;
            };
            if let Some(m) = metrics
                .get("model")
                .or_else(|| metrics.get("modelId"))
                .and_then(Value::as_str)
            {
                if !m.trim().is_empty() {
                    fallback_model = m.trim().to_string();
                }
            }
            if fallback_model == "openrouter/unknown" {
                continue;
            }
            let tokens_in = metrics.get("tokensIn").and_then(Value::as_u64).unwrap_or(0);
            let tokens_out = metrics
                .get("tokensOut")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let cache_reads = metrics
                .get("cacheReads")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let cache_writes = metrics
                .get("cacheWrites")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let protocol = metrics
                .get("apiProtocol")
                .and_then(Value::as_str)
                .unwrap_or("anthropic");

            let total_in = if protocol.eq_ignore_ascii_case("openai") && tokens_in >= cache_reads {
                tokens_in
            } else {
                tokens_in
                    .saturating_add(cache_reads)
                    .saturating_add(cache_writes)
            };
            if total_in == 0 && tokens_out == 0 {
                continue;
            }
            out.push(RawUsageRecord {
                harness: harness_label,
                raw_model: fallback_model.clone(),
                total_input_tokens: total_in,
                cached_input_tokens: cache_reads.min(total_in),
                cache_write_tokens: cache_writes,
                output_tokens: tokens_out,
                timestamp: ts,
            });
        }
    }
}

fn read_cline_task_model(task_dir: &Path) -> Option<String> {
    let meta_path = task_dir.join("task_metadata.json");
    if let Ok(bytes) = fs::read(meta_path) {
        if let Ok(val) = serde_json::from_slice::<Value>(&bytes) {
            if let Some(arr) = val.get("model_usage").and_then(Value::as_array) {
                if let Some(m) = arr
                    .last()
                    .and_then(|x| x.get("model_id"))
                    .and_then(Value::as_str)
                {
                    if !m.trim().is_empty() {
                        return Some(m.trim().to_string());
                    }
                }
            }
        }
    }
    None
}

/// Default Pi Coding Agent session root (`~/.pi/agent/sessions`).
pub fn default_pi_agent_roots() -> Vec<PathBuf> {
    dirs::home_dir()
        .into_iter()
        .map(|h| h.join(".pi").join("agent").join("sessions"))
        .collect()
}

/// Scan Pi Coding Agent (`.pi/agent/sessions/**/*.jsonl`) — disjoint `input`, `cacheRead`, `cacheWrite`, `output`.
pub fn scan_pi_agent_dir(root: &Path, cutoff: DateTime<Utc>, out: &mut Vec<RawUsageRecord>) {
    if !root.is_dir() {
        return;
    }
    for entry in WalkDir::new(root).follow_links(false).into_iter().flatten() {
        if !entry.file_type().is_file()
            || entry.path().extension().and_then(|e| e.to_str()) != Some("jsonl")
        {
            continue;
        }
        if let Ok(meta) = entry.metadata() {
            if !file_within_cutoff(&meta, cutoff) {
                continue;
            }
        }
        let Ok(file) = File::open(entry.path()) else {
            continue;
        };
        for line in BufReader::new(file).lines().map_while(Result::ok) {
            if !line.contains("\"usage\"") {
                continue;
            }
            let Ok(val) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            let msg = val.get("message").unwrap_or(&val);
            let Some(model) = msg
                .get("model")
                .or_else(|| val.get("model"))
                .and_then(Value::as_str)
            else {
                continue;
            };
            let Some(u) = msg.get("usage").and_then(Value::as_object) else {
                continue;
            };
            let inp = u.get("input").and_then(Value::as_u64).unwrap_or(0);
            let cr = u.get("cacheRead").and_then(Value::as_u64).unwrap_or(0);
            let cw = u.get("cacheWrite").and_then(Value::as_u64).unwrap_or(0);
            let out_tok = u.get("output").and_then(Value::as_u64).unwrap_or(0);
            let total_in = inp.saturating_add(cr).saturating_add(cw);
            if total_in == 0 && out_tok == 0 {
                continue;
            }
            out.push(RawUsageRecord {
                harness: "pi_agent",
                raw_model: model.to_string(),
                total_input_tokens: total_in,
                cached_input_tokens: cr,
                cache_write_tokens: cw,
                output_tokens: out_tok,
                timestamp: None,
            });
        }
    }
}

/// Default Block Goose session roots (`~/.local/share/goose/sessions` & `%APPDATA%/Block/goose/data/sessions`).
pub fn default_goose_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(data) = dirs::data_local_dir() {
        roots.push(data.join("goose").join("sessions"));
        roots.push(
            data.join("Block")
                .join("goose")
                .join("data")
                .join("sessions"),
        );
    }
    if let Some(roaming) = dirs::config_dir() {
        roots.push(
            roaming
                .join("Block")
                .join("goose")
                .join("data")
                .join("sessions"),
        );
    }
    if let Some(home) = dirs::home_dir() {
        roots.push(
            home.join(".local")
                .join("share")
                .join("goose")
                .join("sessions"),
        );
    }
    roots
}

/// Default Continue.dev telemetry/session roots (`~/.continue/dev_data`).
pub fn default_continue_roots() -> Vec<PathBuf> {
    dirs::home_dir()
        .into_iter()
        .map(|h| h.join(".continue").join("dev_data"))
        .collect()
}

/// Generic JSONL usage scanner for Goose (`goose`) and Continue (`continue_dev`).
pub fn scan_generic_jsonl_harness(
    harness_label: &'static str,
    root: &Path,
    cutoff: DateTime<Utc>,
    out: &mut Vec<RawUsageRecord>,
) {
    if !root.is_dir() {
        return;
    }
    for entry in WalkDir::new(root).follow_links(false).into_iter().flatten() {
        if !entry.file_type().is_file()
            || entry.path().extension().and_then(|e| e.to_str()) != Some("jsonl")
        {
            continue;
        }
        if let Ok(meta) = entry.metadata() {
            if !file_within_cutoff(&meta, cutoff) {
                continue;
            }
        }
        let Ok(file) = File::open(entry.path()) else {
            continue;
        };
        let mut active_model = String::new();
        for line in BufReader::new(file).lines().map_while(Result::ok) {
            let Ok(val) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if let Some(m) = val
                .get("model")
                .or_else(|| val.get("provider_model"))
                .and_then(Value::as_str)
            {
                if !m.is_empty() {
                    active_model = m.to_string();
                }
            }
            let Some(u) = val
                .get("usage")
                .or_else(|| val.get("tokens"))
                .and_then(Value::as_object)
            else {
                continue;
            };
            if active_model.is_empty() {
                continue;
            }
            let prompt = u
                .get("input_tokens")
                .or_else(|| u.get("promptTokens"))
                .or_else(|| u.get("prompt_tokens"))
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let anth_cache_read = u.get("cache_read_input_tokens").and_then(Value::as_u64);
            let anth_cache_write = u
                .get("cache_creation_input_tokens")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let cached = anth_cache_read
                .or_else(|| u.get("cached_tokens").and_then(Value::as_u64))
                .unwrap_or(0);
            let output = u
                .get("output_tokens")
                .or_else(|| u.get("generatedTokens"))
                .or_else(|| u.get("completion_tokens"))
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let total_in = if let Some(cr) = anth_cache_read {
                prompt.saturating_add(cr).saturating_add(anth_cache_write)
            } else {
                prompt.max(cached)
            };
            if total_in == 0 && output == 0 {
                continue;
            }
            out.push(RawUsageRecord {
                harness: harness_label,
                raw_model: active_model.clone(),
                total_input_tokens: total_in,
                cached_input_tokens: cached.min(total_in),
                cache_write_tokens: anth_cache_write,
                output_tokens: output,
                timestamp: None,
            });
        }
    }
}

/// Scan Aider analytics JSONL file (`~/.aider.analytics.jsonl` or custom file path).
pub fn scan_aider_file(path: &Path, cutoff: DateTime<Utc>, out: &mut Vec<RawUsageRecord>) {
    let target = if path.is_dir() {
        path.join(".aider.analytics.jsonl")
    } else {
        path.to_path_buf()
    };
    let Ok(meta) = fs::metadata(&target) else {
        return;
    };
    if !meta.is_file() || !file_within_cutoff(&meta, cutoff) {
        return;
    }
    let Ok(file) = File::open(&target) else {
        return;
    };
    for line in BufReader::new(file).lines().map_while(Result::ok) {
        let Ok(val) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if val.get("event").and_then(Value::as_str) != Some("message_send") {
            continue;
        }
        let props = val.get("properties").unwrap_or(&val);
        let Some(model) = props.get("main_model").and_then(Value::as_str) else {
            continue;
        };
        let prompt = props
            .get("prompt_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let cached = props
            .get("cache_hit_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let output = props
            .get("completion_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let total_in = prompt.max(cached);
        if total_in == 0 && output == 0 {
            continue;
        }
        out.push(RawUsageRecord {
            harness: "aider",
            raw_model: model.to_string(),
            total_input_tokens: total_in,
            cached_input_tokens: cached.min(total_in),
            cache_write_tokens: 0,
            output_tokens: output,
            timestamp: None,
        });
    }
}

/// Scan `cheapest-model-router`'s own append-only `usage_ledger.jsonl` (populated by both
/// proxied traffic and the DeepSeek Harness plugin).
pub fn scan_router_ledger(
    ledger_path: &Path,
    cutoff: DateTime<Utc>,
    out: &mut Vec<RawUsageRecord>,
) {
    let Ok(file) = File::open(ledger_path) else {
        return;
    };
    for line in BufReader::new(file).lines().map_while(Result::ok) {
        let Ok(val) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let ts = val
            .get("timestamp")
            .and_then(Value::as_str)
            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
            .map(|dt| dt.with_timezone(&Utc));
        if let Some(t) = ts {
            if t < cutoff {
                continue;
            }
        }
        let Some(model) = val.get("model").and_then(Value::as_str) else {
            continue;
        };
        let total_in = val
            .get("total_input_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let cached = val
            .get("cached_input_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let cw = val
            .get("cache_write_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let output = val
            .get("output_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        if total_in == 0 && output == 0 {
            continue;
        }
        out.push(RawUsageRecord {
            harness: "router_ledger",
            raw_model: model.to_string(),
            total_input_tokens: total_in,
            cached_input_tokens: cached.min(total_in),
            cache_write_tokens: cw,
            output_tokens: output,
            timestamp: ts,
        });
    }
}
