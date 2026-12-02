//! Local workload aggregator for coding and work harnesses that support custom
//! OpenAI-, Anthropic-, or OpenRouter-compatible API endpoints:
//! - `claude_code` — Anthropic Claude Code (`~/.claude/projects/**/*.jsonl`)
//! - `codex` — OpenAI Codex CLI (`~/.codex/sessions/**/*.jsonl`)
//! - `deepseek_harness` — DeepSeek Harness (`~/.dsh/sessions/**/*.jsonl[.zstd]`)
//! - `cline` — Cline VS Code extension (`saoudrizwan.claude-dev`)
//! - `roo_code` — Roo Code VS Code extension (`rooveterinaryinc.roo-cline`)
//! - `kilo_code` — Kilo Code VS Code extension (`kilocode.kilo-code`)
//! - `pi_agent` — Pi Coding Agent (`~/.pi/agent/sessions/**/*.jsonl`)
//! - `goose` — Block Goose (`~/.local/share/goose/sessions`)
//! - `continue_dev` — Continue (`~/.continue/dev_data`)
//! - `aider` — Aider (`~/.aider.analytics.jsonl`)
//! - `router_ledger` — Live usage ledger written by `cheapest-model-router`

pub mod core_harnesses;
pub mod extra_harnesses;
pub mod normalize;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use cmr_core::config::WorkloadConfig;
use cmr_core::model::ModelWorkloadStats;
use serde::{Deserialize, Serialize};

use crate::core_harnesses::{
    default_claude_code_roots, default_codex_roots, default_deepseek_harness_roots,
    scan_claude_code_dir, scan_codex_dir, scan_deepseek_harness_dir,
};
use crate::extra_harnesses::{
    default_continue_roots, default_goose_roots, default_pi_agent_roots, scan_aider_file,
    scan_cline_family_dir, scan_generic_jsonl_harness, scan_pi_agent_dir, scan_router_ledger,
    vscode_extension_task_roots,
};
use crate::normalize::{cutoff_for_days, expand_tilde, normalize_recorded_model};

/// Single normalized usage sample emitted by a harness scanner.
#[derive(Debug, Clone)]
pub struct RawUsageRecord {
    pub harness: &'static str,
    pub raw_model: String,
    pub total_input_tokens: u64,
    pub cached_input_tokens: u64,
    pub cache_write_tokens: u64,
    pub output_tokens: u64,
    pub timestamp: Option<DateTime<Utc>>,
}

/// Summary report returned after scanning all enabled local BYOM harnesses.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HarnessScanReport {
    pub scanned_at: Option<DateTime<Utc>>,
    pub total_records: u64,
    pub records_by_harness: BTreeMap<String, u64>,
    pub by_model: HashMap<String, ModelWorkloadStats>,
}

/// Scan all configured BYOM harnesses for recent token usage within `workload_cfg.lookback_days`.
pub fn scan_all_harnesses(
    workload_cfg: &WorkloadConfig,
    known_catalog_ids: &[String],
    router_ledger_path: Option<&Path>,
    now: DateTime<Utc>,
) -> HarnessScanReport {
    let cutoff = cutoff_for_days(now, workload_cfg.lookback_days);
    let enabled: HashSet<&str> = workload_cfg
        .enabled_harnesses
        .iter()
        .map(String::as_str)
        .collect();

    let roots_for = |key: &str, defaults: Vec<PathBuf>| -> Vec<PathBuf> {
        if let Some(custom) = workload_cfg.custom_harness_roots.get(key) {
            vec![expand_tilde(custom)]
        } else {
            defaults.into_iter().map(|p| expand_tilde(&p)).collect()
        }
    };

    let mut raw_records = Vec::new();

    if enabled.contains("claude_code") {
        for r in roots_for("claude_code", default_claude_code_roots()) {
            scan_claude_code_dir(&r, cutoff, &mut raw_records);
        }
    }
    if enabled.contains("codex") {
        for r in roots_for("codex", default_codex_roots()) {
            scan_codex_dir(&r, cutoff, &mut raw_records);
        }
    }
    if enabled.contains("deepseek_harness") {
        for r in roots_for("deepseek_harness", default_deepseek_harness_roots()) {
            scan_deepseek_harness_dir(&r, cutoff, &mut raw_records);
        }
    }
    if enabled.contains("cline") {
        for r in roots_for(
            "cline",
            vscode_extension_task_roots("saoudrizwan.claude-dev"),
        ) {
            scan_cline_family_dir("cline", &r, cutoff, &mut raw_records);
        }
    }
    if enabled.contains("roo_code") {
        for r in roots_for(
            "roo_code",
            vscode_extension_task_roots("rooveterinaryinc.roo-cline"),
        ) {
            scan_cline_family_dir("roo_code", &r, cutoff, &mut raw_records);
        }
    }
    if enabled.contains("kilo_code") {
        for r in roots_for(
            "kilo_code",
            vscode_extension_task_roots("kilocode.kilo-code"),
        ) {
            scan_cline_family_dir("kilo_code", &r, cutoff, &mut raw_records);
        }
    }
    if enabled.contains("pi_agent") {
        for r in roots_for("pi_agent", default_pi_agent_roots()) {
            scan_pi_agent_dir(&r, cutoff, &mut raw_records);
        }
    }
    if enabled.contains("goose") {
        for r in roots_for("goose", default_goose_roots()) {
            scan_generic_jsonl_harness("goose", &r, cutoff, &mut raw_records);
        }
    }
    if enabled.contains("continue_dev") {
        for r in roots_for("continue_dev", default_continue_roots()) {
            scan_generic_jsonl_harness("continue_dev", &r, cutoff, &mut raw_records);
        }
    }
    if enabled.contains("aider") {
        let defaults = dirs::home_dir()
            .into_iter()
            .map(|h| h.join(".aider.analytics.jsonl"))
            .collect();
        for r in roots_for("aider", defaults) {
            scan_aider_file(&r, cutoff, &mut raw_records);
        }
    }
    if enabled.contains("router_ledger") {
        if let Some(ledger) = router_ledger_path {
            scan_router_ledger(ledger, cutoff, &mut raw_records);
        }
    }

    let mut report = HarnessScanReport {
        scanned_at: Some(now),
        ..Default::default()
    };

    for rec in raw_records {
        let Some(canonical_model) = normalize_recorded_model(
            &rec.raw_model,
            &workload_cfg.model_aliases,
            known_catalog_ids,
        ) else {
            continue;
        };
        report.total_records += 1;
        *report
            .records_by_harness
            .entry(rec.harness.to_string())
            .or_insert(0) += 1;

        let stats = report
            .by_model
            .entry(canonical_model.clone())
            .or_insert_with(|| ModelWorkloadStats {
                model_id: canonical_model,
                ..Default::default()
            });
        let delta = ModelWorkloadStats {
            model_id: String::new(),
            total_input_tokens: rec.total_input_tokens,
            cached_input_tokens: rec.cached_input_tokens.min(rec.total_input_tokens),
            cache_write_tokens: rec.cache_write_tokens,
            output_tokens: rec.output_tokens,
            request_count: 1,
            by_harness: BTreeMap::from([(rec.harness.to_string(), 1)]),
            last_seen: rec.timestamp,
        };
        stats.merge(&delta);
    }

    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn scans_claude_codex_dsh_and_cline_logs_accurately() {
        let tmp = std::env::temp_dir().join(format!("cmr_harness_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);

        // 1. Claude Code sample
        let cc_dir = tmp.join("claude").join("proj1");
        fs::create_dir_all(&cc_dir).unwrap();
        fs::write(
            cc_dir.join("sess1.jsonl"),
            r#"{"type":"assistant","timestamp":"2026-12-01T10:00:00Z","message":{"model":"deepseek/deepseek-v4.1-flash-1017","usage":{"input_tokens":500,"cache_read_input_tokens":9000,"cache_creation_input_tokens":500,"output_tokens":300}}}"#,
        )
        .unwrap();

        // 2. Codex CLI sample
        let codex_dir = tmp.join("codex").join("2026");
        fs::create_dir_all(&codex_dir).unwrap();
        fs::write(
            codex_dir.join("rollout.jsonl"),
            concat!(
                "{\"type\":\"turn_context\",\"payload\":{\"model\":\"qwen/qwen3-coder\"}}\n",
                "{\"type\":\"event_msg\",\"timestamp\":\"2026-12-01T11:00:00Z\",\"payload\":{\"type\":\"token_count\",\"info\":{\"total_token_usage\":{\"input_tokens\":8000},\"last_token_usage\":{\"input_tokens\":8000,\"cached_input_tokens\":7200,\"output_tokens\":400}}}}\n"
            ),
        )
        .unwrap();

        // 3. DeepSeek Harness sample (`session.v4.jsonl.zstd` multi-frame concatenated Zstd container)
        let dsh_dir = tmp.join("dsh").join("--proj--").join("sessA");
        fs::create_dir_all(&dsh_dir).unwrap();
        let dsh_frame1 = ruzstd::encoding::compress_to_vec(
            "{\"type\":\"session\",\"version\":4,\"id\":\"sessA\",\"createdAt\":1796119200000,\"isSeeded\":false,\"delegationDepth\":0}\n".as_bytes(),
            ruzstd::encoding::CompressionLevel::Fastest,
        );
        let dsh_frame2 = ruzstd::encoding::compress_to_vec(
            "{\"type\":\"assistant/message\",\"seq\":1,\"time\":1796119205000,\"data\":{\"turn\":0,\"step\":0,\"message\":{\"source\":{\"kind\":\"model\",\"provider\":\"cheapest-router\",\"model\":\"deepseek-v4.1-flash-1017\"}},\"usage\":{\"inputTokens\":1000,\"cacheReadTokens\":9000,\"cacheWriteTokens\":0,\"outputTokens\":200}}}\n".as_bytes(),
            ruzstd::encoding::CompressionLevel::Fastest,
        );
        let mut dsh_compressed = dsh_frame1;
        dsh_compressed.extend_from_slice(&dsh_frame2);
        fs::write(dsh_dir.join("session.v4.jsonl.zstd"), dsh_compressed).unwrap();

        // 4. Cline sample (`tasks/1001/ui_messages.json`)
        let cline_task = tmp.join("cline_tasks").join("1001");
        fs::create_dir_all(&cline_task).unwrap();
        fs::write(
            cline_task.join("ui_messages.json"),
            r#"[{"say":"api_req_started","text":"{\"model\":\"qwen/qwen3-coder\",\"tokensIn\":1000,\"cacheReads\":9000,\"cacheWrites\":0,\"tokensOut\":500,\"apiProtocol\":\"anthropic\"}"}]"#,
        )
        .unwrap();

        let mut cfg = WorkloadConfig::default();
        cfg.custom_harness_roots
            .insert("claude_code".to_string(), tmp.join("claude"));
        cfg.custom_harness_roots
            .insert("codex".to_string(), tmp.join("codex"));
        cfg.custom_harness_roots
            .insert("deepseek_harness".to_string(), tmp.join("dsh"));
        cfg.custom_harness_roots
            .insert("cline".to_string(), tmp.join("cline_tasks"));

        let catalog_ids = vec![
            "deepseek/deepseek-v4.1-flash-1017".to_string(),
            "qwen/qwen3-coder".to_string(),
        ];
        let now = DateTime::parse_from_rfc3339("2026-12-01T15:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let report = scan_all_harnesses(&cfg, &catalog_ids, None, now);

        let ds = &report.by_model["deepseek/deepseek-v4.1-flash-1017"];
        assert_eq!(ds.request_count, 2);
        assert_eq!(ds.total_input_tokens, 20_000);
        assert_eq!(ds.cached_input_tokens, 18_000);
        assert_eq!(ds.output_tokens, 500);
        assert!((ds.cache_hit_ratio().unwrap() - 0.90).abs() < 1e-9);
        assert!((ds.output_ratio().unwrap() - 0.025).abs() < 1e-9);

        let qw = &report.by_model["qwen/qwen3-coder"];
        assert_eq!(qw.request_count, 2);
        assert_eq!(qw.total_input_tokens, 18_000);
        assert_eq!(qw.cached_input_tokens, 16_200);
        assert_eq!(qw.output_tokens, 900);

        let _ = fs::remove_dir_all(&tmp);
    }
}
