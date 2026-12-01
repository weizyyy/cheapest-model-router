//! User-facing configuration schema for `cheapest-model-router`.
//!
//! Supports loading and saving human-friendly TOML as well as JSON updates via the
//! administrative API and Web UI.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::model::{BudgetCostBasis, PrivacyPolicy, QuantizationFilter, ThroughputFilter};

/// Top-level configuration for `cheapest-model-router`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct RouterConfig {
    pub server: ServerConfig,
    pub filters: MpiFilterConfig,
    pub workload: WorkloadConfig,
    pub escalation: EscalationConfig,
    pub cache_anomaly: CacheAnomalyConfig,
    pub budgets: BudgetConfig,
}

/// HTTP server, upstream OpenRouter endpoint, and desktop alert settings.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ServerConfig {
    /// Local address for both AI API endpoints and the embedded Web Control Plane.
    pub listen_addr: String,
    /// OpenRouter API base URL (`https://openrouter.ai/api/v1`).
    pub openrouter_base_url: String,
    /// Optional fallback OpenRouter API key when incoming client requests omit an API key
    /// or send a placeholder key (e.g. `"cmr-local"`). Also reads `OPENROUTER_API_KEY`.
    pub openrouter_api_key: Option<String>,
    /// Refresh interval in seconds for active models' provider quotes and stats from OpenRouter.
    pub catalog_refresh_secs: u64,
    /// Refresh interval in seconds for the global OpenRouter `/models` list.
    pub model_index_refresh_secs: u64,
    /// Background local harness session scan interval in seconds.
    pub harness_scan_secs: u64,
    /// Directory for cached catalog snapshots, model index, and live usage ledger.
    pub data_dir: Option<PathBuf>,
    /// Pop up native OS notifications/dialogs when 429 escalation or cache-hit anomalies fire.
    pub enable_os_notifications: bool,
    /// Request OpenRouter routing metadata (`X-OpenRouter-Metadata: enabled`) to identify
    /// exact serving providers and per-attempt 429s, stripping internal metadata before
    /// returning to strict clients when `strip_openrouter_metadata` is true.
    pub request_openrouter_metadata: bool,
    /// Strip `openrouter_metadata` from non-streaming JSON responses for strict client schemas.
    pub strip_openrouter_metadata: bool,
    /// HTTP-Referer attribution header sent to OpenRouter.
    pub app_referer: String,
    /// X-OpenRouter-Title attribution header sent to OpenRouter.
    pub app_title: String,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            listen_addr: "127.0.0.1:18420".to_string(),
            openrouter_base_url: "https://openrouter.ai/api/v1".to_string(),
            openrouter_api_key: None,
            catalog_refresh_secs: 900,
            model_index_refresh_secs: 21_600,
            harness_scan_secs: 120,
            data_dir: None,
            enable_os_notifications: true,
            request_openrouter_metadata: true,
            strip_openrouter_metadata: true,
            app_referer: "https://github.com/weizyyy/cheapest-model-router".to_string(),
            app_title: "Cheapest Model Router".to_string(),
        }
    }
}

/// Filter controls mirroring every non-period filter on `weizyyy/model-price-index`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct MpiFilterConfig {
    /// Include non-standard service tier endpoints (`flex`, `priority`). Default `true`.
    pub include_non_standard_tiers: bool,
    /// Require endpoints that support immediate stream cancellation (`can_abort`). Default `false`.
    pub require_stream_cancellation: bool,
    /// Weight precision filter (`any`, `8`, `4`, `not4`, `other`). Default `any`.
    pub quantization: QuantizationFilter,
    /// Allowed data policies (`private`, `logs`, `train`, `safety`). Empty means allow all.
    pub data_policies: Vec<PrivacyPolicy>,
    /// Optional minimum throughput requirement (`percentile` + `minimum_tps`).
    pub throughput: Option<ThroughputFilter>,
    /// `Providers Data` mode from `model-price-index`: use each endpoint's OpenRouter-reported
    /// daily `cacheHitRate` instead of a shared cache ratio `c`.
    pub use_providers_data: bool,
    /// Cache hit rate warning threshold / tolerance in percentage points (`0..=100`, default `5.0` pp).
    /// Used both for pre-filtering (when `exclude_below_cache_threshold` is enabled) and for
    /// runtime session cache-hit-rate anomaly detection.
    pub cache_warning_tolerance_pp: f64,
    /// Pre-exclude endpoints whose OpenRouter-observed `cacheHitRate` is more than
    /// `cache_warning_tolerance_pp` below the model's expected cache ratio `c`.
    pub exclude_below_cache_threshold: bool,
}

impl Default for MpiFilterConfig {
    fn default() -> Self {
        Self {
            include_non_standard_tiers: true,
            require_stream_cancellation: false,
            quantization: QuantizationFilter::Any,
            data_policies: Vec::new(),
            throughput: None,
            use_providers_data: false,
            cache_warning_tolerance_pp: 5.0,
            exclude_below_cache_threshold: false,
        }
    }
}

/// Workload discovery settings across local BYOM harnesses.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkloadConfig {
    /// Recent lookback window in days when aggregating harness logs (default: `14` days).
    pub lookback_days: u32,
    /// Minimum total input tokens for a model in harness logs before trusting its observed `(r, c)`.
    pub min_sample_input_tokens: u64,
    /// Minimum number of observed requests for a model before trusting its observed `(r, c)`
    /// (prevents a single cold-cache turn #1 from skewing steady-state cache ratio to 0%).
    pub min_sample_requests: u64,
    /// Default fallback `output / total_input` ratio (`0.03` = `3%`, matching `model-price-index`).
    pub fallback_output_ratio: f64,
    /// Default fallback `cached / total_input` ratio (`0.95` = `95%`, matching `model-price-index`).
    pub fallback_cache_ratio: f64,
    /// Enabled BYOM harness log scanners:
    /// `claude_code`, `codex`, `deepseek_harness`, `cline`, `roo_code`, `kilo_code`,
    /// `pi_agent`, `goose`, `continue_dev`, `aider`, `router_ledger`.
    pub enabled_harnesses: Vec<String>,
    /// Optional custom root path overrides per harness key (e.g. `deepseek_harness = "D:/dsh"`).
    pub custom_harness_roots: BTreeMap<String, PathBuf>,
    /// Optional model alias map (`"sonnet"` -> `"anthropic/claude-sonnet-4.5"`).
    pub model_aliases: BTreeMap<String, String>,
    /// Optional per-model manual `(r, c)` overrides.
    pub manual_model_workloads: BTreeMap<String, ManualWorkloadOverride>,
}

impl Default for WorkloadConfig {
    fn default() -> Self {
        Self {
            lookback_days: 14,
            min_sample_input_tokens: 10_000,
            min_sample_requests: 5,
            fallback_output_ratio: 0.03,
            fallback_cache_ratio: 0.95,
            enabled_harnesses: vec![
                "claude_code".to_string(),
                "codex".to_string(),
                "deepseek_harness".to_string(),
                "cline".to_string(),
                "roo_code".to_string(),
                "kilo_code".to_string(),
                "pi_agent".to_string(),
                "goose".to_string(),
                "continue_dev".to_string(),
                "aider".to_string(),
                "router_ledger".to_string(),
            ],
            custom_harness_roots: BTreeMap::new(),
            model_aliases: BTreeMap::new(),
            manual_model_workloads: BTreeMap::new(),
        }
    }
}

/// Optional explicit `(r, c)` override for a specific model.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ManualWorkloadOverride {
    /// `output / total_input` decimal ratio (e.g. `0.03`).
    pub output_ratio: f64,
    /// `cached / total_input` decimal ratio (e.g. `0.95`).
    pub cache_ratio: f64,
}

/// Configuration for initial provider pool sizing and 429/overload escalation prompts.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct EscalationConfig {
    /// Number of lowest-cost providers automatically placed in `provider.order` initially (`2` = lowest + 2nd-lowest).
    pub initial_pool_size: usize,
    /// Numerator of the error frequency threshold (default `1` in `1/5`).
    pub error_threshold_numerator: u32,
    /// Sliding window size / denominator of the error frequency threshold (default `5` in `1/5`).
    pub error_threshold_denominator: u32,
    /// HTTP status codes counted as rate-limit / capacity errors (default `[429, 502, 503, 529]`).
    pub counted_status_codes: Vec<u16>,
    /// Allow auto-adding the next cheapest provider on 429 without waiting for user click
    /// (default `false`: pops up an interactive confirmation prompt per specification).
    pub auto_accept_within_budget: bool,
}

impl Default for EscalationConfig {
    fn default() -> Self {
        Self {
            initial_pool_size: 2,
            error_threshold_numerator: 1,
            error_threshold_denominator: 5,
            counted_status_codes: vec![429, 502, 503, 529],
            auto_accept_within_budget: false,
        }
    }
}

impl EscalationConfig {
    /// Threshold ratio in `(0.0, 1.0]`.
    pub fn threshold_ratio(&self) -> f64 {
        let denom = self.error_threshold_denominator.max(1) as f64;
        (self.error_threshold_numerator.max(1) as f64 / denom).clamp(0.0, 1.0)
    }
}

/// Configuration for runtime cache-hit-rate anomaly detection, standby pool eviction,
/// auto-promotion within budget, and circuit-breaker halting.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct CacheAnomalyConfig {
    /// Enable runtime cache-hit anomaly monitoring.
    pub enabled: bool,
    /// Numerator for frequent single-request cache misses (default `1` in `1/5`).
    pub single_miss_numerator: u32,
    /// Sliding window denominator for single-request cache misses (default `5` in `1/5`).
    pub single_miss_denominator: u32,
    /// Optional consecutive single-request cache-miss trigger (`Some(n)` triggers on `n` back-to-back misses).
    pub consecutive_miss_limit: Option<u32>,
    /// Maximum single-request `cached_tokens / total_input` ratio still considered a "miss"
    /// (default `0.0`, i.e. zero cached tokens read on a post-initial request).
    pub single_miss_max_hit_ratio: f64,
    /// Minimum total input tokens for a post-initial request to be evaluated for cache hits
    /// (avoids false alarms on tiny uncacheable prompts below provider 1024-token minimums).
    pub min_prompt_tokens_for_check: u64,
    /// Automatically promote the next cheapest eligible provider into `provider.order` when a
    /// provider is evicted to the Standby Pool, **provided** its price does not exceed the
    /// active period's per-1M-total-token budget cap.
    pub auto_promote_within_budget: bool,
    /// When a cache-hit anomaly occurs, stop forwarding new requests for that model to OpenRouter
    /// once in-flight requests drain, returning `halt_error_status_code` directly to the harness
    /// until the user resumes or adjusts the pool.
    pub halt_forwarding_on_anomaly: bool,
    /// HTTP status code returned to the harness when `halt_forwarding_on_anomaly` halts routing.
    pub halt_error_status_code: u16,
}

impl Default for CacheAnomalyConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            single_miss_numerator: 1,
            single_miss_denominator: 5,
            consecutive_miss_limit: None,
            single_miss_max_hit_ratio: 0.0,
            min_prompt_tokens_for_check: 1024,
            auto_promote_within_budget: false,
            halt_forwarding_on_anomaly: false,
            halt_error_status_code: 503,
        }
    }
}

/// Action taken when all eligible providers in the current pricing period exceed
/// the user's configured per-million-token budget cap.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum OverBudgetBehavior {
    /// Reject immediately with `429`/`503` and a `Retry-After` header pointing to the next
    /// scheduled pricing period whose cheapest provider fits within budget (if any).
    #[default]
    RejectWithRetryAfter,
    /// Hold/queue the request asynchronously up to `max_wait_secs` if a cheaper scheduled
    /// pricing period starts within that window, trading wall-clock wait time for lower price.
    WaitForCheaperPeriod { max_wait_secs: u64 },
}

/// Global and per-model / per-pricing-period budget cap settings.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct BudgetConfig {
    /// Formula basis for per-1M-token budget caps (`per_million_total_tokens` or `mpi_calculator_cost`).
    pub cost_basis: BudgetCostBasis,
    /// Behavior when no active/eligible provider in the current period meets the budget cap.
    pub over_budget_behavior: OverBudgetBehavior,
    /// Optional global fallback max USD per 1M tokens across all models.
    pub global_max_usd_per_1m: Option<f64>,
    /// Per-model budget configurations keyed by canonical model ID (`author/slug`).
    pub models: BTreeMap<String, ModelBudgetConfig>,
}

/// Budget caps for a single model, supporting both a model-wide cap and distinct
/// caps for each scheduled pricing period (`period-0`, `period-1`, ... or custom UTC windows).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ModelBudgetConfig {
    /// Default max USD per 1M tokens for this model when no period-specific override matches.
    pub default_max_usd_per_1m: Option<f64>,
    /// Period-keyed budget caps (`"period-0" -> 0.25`, `"period-1" -> 0.15`), matching the
    /// scheduled pricing periods discovered by `periods_for(eligible_endpoints)`.
    pub period_caps_usd_per_1m: BTreeMap<String, f64>,
    /// Optional custom time-window budget rules in UTC (evaluated in order before `period_caps_usd_per_1m`).
    pub custom_utc_rules: Vec<ScheduledBudgetRule>,
}

/// Custom UTC time-window budget cap rule for users who want explicit time-of-day caps
/// even on models without upstream scheduled pricing.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScheduledBudgetRule {
    /// Human-readable label (e.g. `"Night Off-Peak"`).
    pub label: String,
    /// Optional lowercase UTC weekday filter (`"monday"`..`"sunday"`).
    #[serde(default)]
    pub utc_days: Option<Vec<String>>,
    /// UTC start in `HHMM` (e.g. `1600` = `16:00` UTC).
    pub utc_start: u16,
    /// UTC end in `HHMM` (e.g. `2400` or `0` = `00:00` UTC).
    pub utc_end: u16,
    /// Max USD per 1M tokens during this window.
    pub max_usd_per_1m: f64,
}
