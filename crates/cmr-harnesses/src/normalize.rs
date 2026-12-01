//! Model slug canonicalization and file-mtime lookback helpers shared across harness scanners.

use std::collections::BTreeMap;
use std::fs::Metadata;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Duration, Utc};

/// Canonicalize a raw model identifier recorded by a local harness into an OpenRouter-friendly
/// `author/slug` identifier where possible.
pub fn normalize_recorded_model(
    raw: &str,
    aliases: &BTreeMap<String, String>,
    known_catalog_ids: &[String],
) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("unknown") || trimmed == "<synthetic>" {
        return None;
    }
    if let Some(mapped) = aliases.get(trimmed) {
        return Some(mapped.clone());
    }
    let stripped = trimmed
        .strip_prefix("openrouter/")
        .or_else(|| trimmed.strip_prefix("models/"))
        .unwrap_or(trimmed);

    if let Some(exact) = known_catalog_ids
        .iter()
        .find(|id| id.eq_ignore_ascii_case(stripped))
    {
        return Some(exact.clone());
    }

    if !stripped.contains('/') {
        let suffix = format!("/{stripped}");
        let mut suffix_matches: Vec<&String> = known_catalog_ids
            .iter()
            .filter(|id| {
                id.to_ascii_lowercase()
                    .ends_with(&suffix.to_ascii_lowercase())
            })
            .collect();
        suffix_matches.sort();
        if suffix_matches.len() == 1 {
            return Some(suffix_matches[0].clone());
        }

        // Common well-known vendor prefixes when catalog hasn't loaded a proprietary/unlisted model.
        let lower = stripped.to_ascii_lowercase();
        if lower.starts_with("claude-") {
            return Some(format!("anthropic/{stripped}"));
        }
        if lower.starts_with("gpt-")
            || lower.starts_with("o1-")
            || lower.starts_with("o3-")
            || lower.starts_with("o4-")
            || lower.starts_with("codex-")
        {
            return Some(format!("openai/{stripped}"));
        }
        if lower.starts_with("deepseek-") {
            return Some(format!("deepseek/{stripped}"));
        }
        if lower.starts_with("qwen") {
            return Some(format!("qwen/{stripped}"));
        }
        if lower.starts_with("glm-") {
            return Some(format!("z-ai/{stripped}"));
        }
        if lower.starts_with("kimi-") || lower.starts_with("moonshot-") {
            return Some(format!("moonshotai/{stripped}"));
        }
        if lower.starts_with("minimax-") {
            return Some(format!("minimax/{stripped}"));
        }
        if lower.starts_with("gemini-") {
            return Some(format!("google/{stripped}"));
        }
    }

    Some(stripped.to_string())
}

/// Check whether a file's modification timestamp is within the lookback cutoff.
pub fn file_within_cutoff(meta: &Metadata, cutoff: DateTime<Utc>) -> bool {
    let Ok(modified) = meta.modified() else {
        return true;
    };
    let dt: DateTime<Utc> = modified.into();
    dt >= cutoff
}

/// Expand a leading `~/` or `~\` against the user's home directory.
pub fn expand_tilde(path: &Path) -> PathBuf {
    let Some(s) = path.to_str() else {
        return path.to_path_buf();
    };
    if s == "~" {
        return dirs::home_dir().unwrap_or_else(|| path.to_path_buf());
    }
    if let Some(rest) = s.strip_prefix("~/").or_else(|| s.strip_prefix("~\\")) {
        if let Some(home) = dirs::home_dir() {
            return home.join(rest);
        }
    }
    path.to_path_buf()
}

/// Compute UTC cutoff timestamp for `lookback_days`.
pub fn cutoff_for_days(now: DateTime<Utc>, lookback_days: u32) -> DateTime<Utc> {
    now - Duration::days(i64::from(lookback_days.max(1)))
}
