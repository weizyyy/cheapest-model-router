//! Domain types for OpenRouter model catalogs, endpoint pricing schedules,
//! filter criteria, and observed harness workload metrics.
//!
//! All data structures mirror the schema and semantics of
//! [`weizyyy/model-price-index`](https://github.com/weizyyy/model-price-index).

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// Snapshot of ranked models and their OpenRouter provider endpoints.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogSnapshot {
    /// End date (`YYYY-MM-DD`) of the weekly OpenRouter token ranking window.
    #[serde(default)]
    pub week_through: String,
    /// Snapshot pricing date (`YYYY-MM-DD`).
    #[serde(default)]
    pub pricing_date: String,
    /// ISO-8601 timestamp when the snapshot was collected.
    #[serde(default)]
    pub refreshed_at: String,
    /// Models included in the catalog.
    pub models: Vec<ModelEntry>,
}

/// A single model in the price index catalog.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelEntry {
    /// Canonical OpenRouter model slug (`author/model` or `author/model:variant`).
    pub id: String,
    /// Human-readable display name.
    pub name: String,
    /// Optional weekly leaderboard rank (1-based for top-50 open-weight models).
    #[serde(default)]
    pub rank: Option<u32>,
    /// Compact weekly token volume string (e.g. `"107T"`).
    #[serde(default)]
    pub volume: Option<String>,
    /// Listed OpenRouter provider endpoints serving this model.
    #[serde(default)]
    pub endpoints: Vec<EndpointEntry>,
}

/// `[input_usd_per_1m, cache_read_usd_per_1m, output_usd_per_1m]`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TokenRates(pub f64, pub Option<f64>, pub f64);

impl TokenRates {
    /// Ordinary uncached input rate in USD per 1M tokens.
    #[inline]
    pub fn input(&self) -> f64 {
        self.0
    }

    /// Explicit cache-read rate in USD per 1M tokens, if offered by the endpoint.
    #[inline]
    pub fn cache_read(&self) -> Option<f64> {
        self.1
    }

    /// Effective cached input rate (falls back to ordinary input rate when unpriced).
    #[inline]
    pub fn effective_cached(&self) -> f64 {
        self.1.unwrap_or(self.0)
    }

    /// Output completion rate in USD per 1M tokens.
    #[inline]
    pub fn output(&self) -> f64 {
        self.2
    }

    /// Whether all rates in this tuple are zero.
    #[inline]
    pub fn is_zero(&self) -> bool {
        self.0 == 0.0 && self.1.unwrap_or(0.0) == 0.0 && self.2 == 0.0
    }
}

/// Data retention / training policy classification from `model-price-index`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PrivacyPolicy {
    /// Zero prompt retention and no model training.
    Private,
    /// May retain prompts in logs; does not train on prompts.
    Logs,
    /// May train on prompts.
    Train,
    /// Retains prompts only for safety/abuse prevention; does not train.
    Safety,
    /// Unreported or incomplete policy metadata.
    #[serde(other)]
    Unreported,
}

impl PrivacyPolicy {
    /// Canonical lowercase badge identifier matching `model-price-index`.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Private => "private",
            Self::Logs => "logs",
            Self::Train => "train",
            Self::Safety => "safety",
            Self::Unreported => "unreported",
        }
    }
}

/// Output token throughput percentiles in tokens/second (`tps`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ThroughputStats {
    #[serde(default)]
    pub p50: Option<f64>,
    #[serde(default)]
    pub p75: Option<f64>,
    #[serde(default)]
    pub p90: Option<f64>,
    #[serde(default)]
    pub p95: Option<f64>,
    #[serde(default)]
    pub p99: Option<f64>,
}

impl ThroughputStats {
    /// Look up the speed for a given percentile selector.
    pub fn get(&self, percentile: ThroughputPercentile) -> Option<f64> {
        match percentile {
            ThroughputPercentile::P50 => self.p50,
            ThroughputPercentile::P75 => self.p75,
            ThroughputPercentile::P90 => self.p90,
            ThroughputPercentile::P95 => self.p95,
            ThroughputPercentile::P99 => self.p99,
        }
    }
}

/// Supported throughput percentiles for filtering.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThroughputPercentile {
    #[default]
    P50,
    P75,
    P90,
    P95,
    P99,
}

/// Scheduled time-of-day / day-of-week pricing override rule in UTC.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScheduleRule {
    /// Rates active while this rule matches.
    pub rates: TokenRates,
    /// Optional lowercase English weekday names (`"monday"`..`"sunday"`).
    #[serde(default)]
    pub utc_days: Option<Vec<String>>,
    /// Start time in `HHMM` integer representation (e.g. `100` = `01:00` UTC, `1430` = `14:30` UTC).
    #[serde(default)]
    pub utc_start: Option<u16>,
    /// End time in `HHMM` integer representation (wraps past midnight when `utc_end <= utc_start`).
    #[serde(default)]
    pub utc_end: Option<u16>,
}

/// A single provider endpoint serving a model on OpenRouter.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EndpointEntry {
    /// Human-readable provider display name (e.g. `"Sail Research"`, `"Parasail"`).
    pub provider: String,
    /// Exact OpenRouter routing slug / tag (e.g. `"sail-research/fp4/us"`, `"parasail/fast"`).
    /// Passed directly inside `"provider": { "order": [tag, ...] }`.
    pub tag: String,
    /// Optional non-standard service tier (`"flex"`, `"priority"`, etc.).
    #[serde(default)]
    pub tier: Option<String>,
    /// Base `[input, cache_read, output]` rates in USD per 1M tokens.
    pub rates: TokenRates,
    /// Optional cache-write rate in USD per 1M tokens.
    #[serde(default)]
    pub write: Option<f64>,
    /// OpenRouter endpoint status code (`-5` indicates delisted/disabled).
    #[serde(default)]
    pub status: Option<i32>,
    /// Weight quantization label (e.g. `"fp8"`, `"fp4"`, `"mxfp4"`, `"bf16"`, `"int8"`).
    #[serde(default)]
    pub quantization: Option<String>,
    /// Data retention & training policy classification.
    #[serde(default = "default_privacy")]
    pub privacy: PrivacyPolicy,
    /// OpenRouter UUID for the endpoint, when available.
    #[serde(default)]
    pub endpoint_id: Option<String>,
    /// OpenRouter-observed UTC daily cache hit ratio in `[0.0, 1.0]`.
    #[serde(default)]
    pub cache_hit_rate: Option<f64>,
    /// Whether upstream stream cancellation stops billing immediately.
    #[serde(default)]
    pub stream_cancellation: Option<bool>,
    /// Measured output token throughput percentiles.
    #[serde(default)]
    pub throughput: Option<ThroughputStats>,
    /// Optional time-dependent pricing rules in UTC.
    #[serde(default)]
    pub schedule: Option<Vec<ScheduleRule>>,
}

fn default_privacy() -> PrivacyPolicy {
    PrivacyPolicy::Unreported
}

/// Quantization filter options matching `model-price-index`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum QuantizationFilter {
    /// Allow any quantization.
    #[default]
    Any,
    /// Only 8-bit endpoints (`fp8`, `int8`, `8-bit`, etc.).
    #[serde(rename = "8")]
    Bits8,
    /// Only 4-bit endpoints (`fp4`, `mxfp4`, `int4`, `4-bit`, etc.).
    #[serde(rename = "4")]
    Bits4,
    /// Exclude 4-bit endpoints (`not4`).
    Not4,
    /// Exclude both 8-bit and 4-bit endpoints (`other`, e.g. `bf16`/`fp16`/unlisted).
    Other,
}

/// Optional minimum throughput threshold at a chosen percentile.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ThroughputFilter {
    pub percentile: ThroughputPercentile,
    /// Endpoint speed must strictly exceed `minimum_tps` (`>` semantics matching `pricing.js`).
    pub minimum_tps: f64,
}

/// Endpoint quote resolved at a specific UTC instant.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EndpointQuote {
    pub endpoint: EndpointEntry,
    /// Active uncached input rate (USD / 1M tokens).
    pub input: f64,
    /// Active effective cache-read rate (USD / 1M tokens).
    pub cached: f64,
    /// Whether the endpoint defines a distinct cache-read price.
    pub has_cache_price: bool,
    /// Active output completion rate (USD / 1M tokens).
    pub output: f64,
    /// `cached - input`.
    pub delta: f64,
}

impl EndpointQuote {
    /// Formatted display label matching `PriceIndex.name(quote, byEndpoint)`.
    pub fn display_name(&self, by_endpoint: bool) -> String {
        if by_endpoint {
            return self.endpoint.tag.clone();
        }
        match &self.endpoint.tier {
            Some(tier) if !tier.is_empty() => {
                let mut chars = tier.chars();
                let cap = match chars.next() {
                    Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                    None => String::new(),
                };
                format!("{} {}", self.endpoint.provider, cap)
            }
            _ => self.endpoint.provider.clone(),
        }
    }
}

/// Cost basis used when comparing estimated prices against user-configured
/// per-million-token budget caps.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BudgetCostBasis {
    /// True USD per 1M **total** (`input + output`) tokens:
    /// `(input * (1 - c) + cached * c + output * r) / (1 + r)`.
    #[default]
    PerMillionTotalTokens,
    /// Raw `model-price-index` calculator figure (USD per 1M input-equivalent basis):
    /// `input * (1 - c) + cached * c + output * r`.
    MpiCalculatorCost,
}

/// Evaluated endpoint offer with estimated costs and cache shortfall flag.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EvaluatedOffer {
    pub quote: EndpointQuote,
    /// `input * (1 - c) + cached * c + output * r` (exact `model-price-index` formula).
    pub mpi_cost_per_1m_input: f64,
    /// Normalized cost per 1M total (`input + output`) tokens: `mpi_cost / (1 + r)`.
    pub cost_per_1m_total_tokens: f64,
    /// Whether the endpoint's OpenRouter-reported `cacheHitRate` falls below
    /// `target_c - tolerance`.
    pub cache_shortfall: bool,
    /// Whether this offer satisfies the active period's budget cap (if configured).
    pub within_budget: bool,
    /// 1-based price rank among eligible offers (`1` = lowest cost).
    pub price_rank: usize,
}

impl EvaluatedOffer {
    /// Returns the cost figure corresponding to the selected [`BudgetCostBasis`].
    pub fn cost_for_basis(&self, basis: BudgetCostBasis) -> f64 {
        match basis {
            BudgetCostBasis::PerMillionTotalTokens => self.cost_per_1m_total_tokens,
            BudgetCostBasis::MpiCalculatorCost => self.mpi_cost_per_1m_input,
        }
    }
}

/// Contiguous `[start_minute, end_minute)` slot on a UTC weekday (`0 = Sunday` .. `6 = Saturday`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimeWindow {
    pub weekday: u8,
    pub start_minute: u16,
    pub end_minute: u16,
}

/// Distinct scheduled pricing period produced by `periods_for`, matching `PriceIndex.periodsFor`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PricingPeriod {
    /// Deterministic period identifier (`"period-0"`, `"period-1"`, ... or `"all-week"`).
    pub id: String,
    /// Signature of scheduled endpoint rates during this period.
    pub rate_signature: String,
    /// Representative UTC instant inside this period.
    pub sample_time: DateTime<Utc>,
    /// Weekly UTC windows belonging to this period.
    pub windows: Vec<TimeWindow>,
}

/// Aggregated token usage and derived ratios (`r`, `c`) for a model across harnesses.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelWorkloadStats {
    /// Canonical model ID (`author/slug`) or raw model name.
    pub model_id: String,
    /// Sum of total input tokens (`uncached + cache_read + cache_write`).
    pub total_input_tokens: u64,
    /// Sum of cached input tokens read (`cache_read`).
    pub cached_input_tokens: u64,
    /// Sum of cache creation / write tokens (`cache_write`).
    pub cache_write_tokens: u64,
    /// Sum of output completion tokens (`output`).
    pub output_tokens: u64,
    /// Number of API requests/turns aggregated.
    pub request_count: u64,
    /// Breakdown of request counts by source harness name.
    #[serde(default)]
    pub by_harness: BTreeMap<String, u64>,
    /// Most recent event timestamp included.
    pub last_seen: Option<DateTime<Utc>>,
}

impl ModelWorkloadStats {
    /// Derived output-to-total-input ratio `r = output / total_input`.
    pub fn output_ratio(&self) -> Option<f64> {
        if self.total_input_tokens == 0 {
            None
        } else {
            Some(self.output_tokens as f64 / self.total_input_tokens as f64)
        }
    }

    /// Derived cache-read-to-total-input ratio `c = cached_input / total_input` in `[0.0, 1.0]`.
    pub fn cache_hit_ratio(&self) -> Option<f64> {
        if self.total_input_tokens == 0 {
            None
        } else {
            Some((self.cached_input_tokens as f64 / self.total_input_tokens as f64).clamp(0.0, 1.0))
        }
    }

    /// Merge another stats record into `self`.
    pub fn merge(&mut self, other: &Self) {
        self.total_input_tokens = self
            .total_input_tokens
            .saturating_add(other.total_input_tokens);
        self.cached_input_tokens = self
            .cached_input_tokens
            .saturating_add(other.cached_input_tokens);
        self.cache_write_tokens = self
            .cache_write_tokens
            .saturating_add(other.cache_write_tokens);
        self.output_tokens = self.output_tokens.saturating_add(other.output_tokens);
        self.request_count = self.request_count.saturating_add(other.request_count);
        for (harness, count) in &other.by_harness {
            *self.by_harness.entry(harness.clone()).or_insert(0) += count;
        }
        if let Some(ts) = other.last_seen {
            self.last_seen = Some(match self.last_seen {
                Some(prev) => prev.max(ts),
                None => ts,
            });
        }
    }
}

/// Effective `(r, c)` workload parameters used to rank providers for one model.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EffectiveWorkload {
    /// `output / total_input` decimal ratio (e.g. `0.03` = `3%`).
    pub r: f64,
    /// `cached / total_input` decimal ratio (`None` when `use_providers_data` is enabled).
    pub c: Option<f64>,
    /// Target cache ratio `c_target` used for runtime cache-hit anomaly comparison.
    pub target_cache_ratio: f64,
    /// Source of these ratios (`"harness_observed"`, `"global_harness_avg"`, `"manual_override"`, `"default_fallback"`).
    pub source: WorkloadSource,
}

/// Origin of a model's [`EffectiveWorkload`] ratios.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkloadSource {
    ManualOverride,
    HarnessObserved,
    GlobalHarnessAverage,
    DefaultFallback,
}
