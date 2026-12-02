//! Stateful per-model routing engine:
//! - Active `provider.order` pool + Candidate queue + Standby (`备选库`) pool
//! - 429 / overload sliding-window escalation prompts (`3rd-lowest`, `4th-lowest`, ...)
//! - Session-level & single-request cache-hit-rate anomaly detection (excluding first turn)
//! - In-flight request drain barrier (`in_flight == 0`) before mutating `order` or halting
//! - Per-model / per-period budget cap enforcement & wait/reject decisions

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::config::{OverBudgetBehavior, RouterConfig};
use crate::model::{
    EffectiveWorkload, EvaluatedOffer, ModelEntry, ModelWorkloadStats, WorkloadSource,
};
use crate::pricing::{
    active_budget_cap_usd, eligible_endpoints, evaluate_model_offers,
    find_next_within_budget_window, periods_for, EPSILON,
};

/// Reason a provider was placed into the Standby Pool (`备选库`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum StandbyReason {
    /// Evicted automatically after in-flight requests drained due to abnormal cache hit rate.
    CacheHitAnomaly {
        trigger: String,
        observed_cache_rate: f64,
        expected_cache_rate: f64,
        session_id: String,
    },
    /// Manually moved to standby by the user.
    ManualExclusion,
}

/// Metadata for a provider held in the Standby Pool (`备选库`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StandbyEntry {
    pub tag: String,
    pub provider_name: String,
    pub reason: StandbyReason,
    pub evicted_at: DateTime<Utc>,
    pub last_offer: Option<EvaluatedOffer>,
}

/// Circuit-breaker halt state when `halt_forwarding_on_anomaly` stops OpenRouter forwarding.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HaltState {
    pub halted_at: DateTime<Utc>,
    pub offending_provider_tag: String,
    pub reason: String,
    pub status_code: u16,
}

/// Interactive alert surfaced to the user via Web UI, OS popup notification, and DSH plugin.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RouterAlert {
    pub id: String,
    pub created_at: DateTime<Utc>,
    pub model_id: String,
    pub model_name: String,
    pub kind: AlertKind,
    pub resolved: bool,
    pub resolution: Option<String>,
}

/// Specific payload of a [`RouterAlert`].
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AlertKind {
    /// Active providers hit the 429/overload error threshold (`1/5` default); asks user whether
    /// to add the next lowest-cost candidate (`3rd-lowest`, `4th-lowest`, ...) to `provider.order`.
    RateLimitEscalation {
        active_order: Vec<String>,
        observed_errors: u32,
        window_size: u32,
        last_status_code: u16,
        candidate_rank: usize,
        candidate: EvaluatedOffer,
        active_budget_cap_usd: Option<f64>,
    },
    /// Selected provider suffered a cache hit rate anomaly and was moved to the Standby Pool
    /// (`备选库`) once all in-flight requests completed.
    CacheHitAnomaly {
        evicted_tag: String,
        evicted_provider_name: String,
        trigger_detail: String,
        observed_cache_rate: f64,
        expected_cache_rate: f64,
        tolerance_pp: f64,
        new_active_order: Vec<String>,
        auto_promoted_tag: Option<String>,
        forwarding_halted: bool,
        next_candidate: Option<EvaluatedOffer>,
    },
}

/// User actions taken on an open [`RouterAlert`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlertAction {
    /// RateLimitEscalation: add the proposed candidate provider to `provider.order`
    /// (or CacheHitAnomaly: promote the next candidate provider).
    AcceptCandidate,
    /// Dismiss the alert and keep the current pool state (for CacheHitAnomaly, keeps the
    /// evicted provider excluded in the Standby Pool).
    DismissKeepState,
    /// CacheHitAnomaly: manually restore the evicted provider back into `provider.order`.
    RestoreEvictedProvider,
    /// Resume forwarding if `halt_forwarding_on_anomaly` tripped the circuit breaker.
    ResumeForwarding,
}

#[derive(Debug, Clone)]
struct PendingCacheEviction {
    tag: String,
    provider_name: String,
    trigger_detail: String,
    observed_cache_rate: f64,
    expected_cache_rate: f64,
    session_id: String,
}

#[derive(Debug, Clone, Default)]
struct SessionCacheTracker {
    turn_count: u64,
    /// Maximum context length (`input + output`) already sent to upstream in completed turns of this session.
    /// Bounds the cache-eligible input prefix on subsequent turns when large new files/tool outputs are appended.
    max_seen_context_tokens: u64,
    post_first_input_tokens: u64,
    post_first_cached_tokens: u64,
    last_updated: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Default)]
struct ProviderCacheTracker {
    recent_post_first_misses: VecDeque<bool>,
    consecutive_misses: u32,
}

/// Live routing state for one model.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelPoolState {
    pub model_id: String,
    pub model_name: String,
    /// Signature of active period prices so period rollovers smoothly re-rank providers.
    pub period_signature: String,
    /// Active period ID (`"period-0"`, ..., or `"all-week"`).
    pub active_period_id: String,
    /// Active budget cap (USD per 1M tokens) in the current pricing period, if configured.
    pub active_budget_cap_usd: Option<f64>,
    /// Effective `(r, c)` ratios used for ranking.
    pub workload: EffectiveWorkload,
    /// Current `provider.order` list sent to OpenRouter (`allow_fallbacks: false`).
    pub active_order: Vec<String>,
    /// Ranked eligible candidates not yet in `active_order` and not in `standby_pool`.
    pub candidate_offers: Vec<EvaluatedOffer>,
    /// Providers excluded due to cache-hit anomalies or user exclusion (`备选库`).
    pub standby_pool: BTreeMap<String, StandbyEntry>,
    /// Complete ranked offers for the current period (for dashboard display).
    pub all_offers: Vec<EvaluatedOffer>,
    /// Number of user-approved extra provider slots above `initial_pool_size`.
    pub approved_extra_slots: usize,
    /// Count of requests currently in flight to OpenRouter for this model.
    pub in_flight_count: u64,
    /// Whether forwarding is halted due to `halt_forwarding_on_anomaly`.
    pub halted: Option<HaltState>,
    /// Sliding window of recent outcomes (`true` = 429/overload error).
    #[serde(skip)]
    recent_error_window: VecDeque<bool>,
    #[serde(skip)]
    pending_evictions: Vec<PendingCacheEviction>,
    #[serde(skip)]
    provider_cache_trackers: HashMap<String, ProviderCacheTracker>,
    #[serde(skip)]
    target_pool_size: usize,
    #[serde(skip)]
    manually_approved_tags: BTreeSet<String>,
    #[serde(skip)]
    needs_pool_refresh: bool,
}

/// Outcome of asking the router how to dispatch an incoming model request.
#[derive(Debug, Clone)]
pub enum DispatchPlan {
    /// Route to OpenRouter with an injected `"provider": { "order": ..., "allow_fallbacks": false }`.
    ForwardWithOrder {
        canonical_model: String,
        order: Vec<String>,
        ticket: RequestTicket,
    },
    /// Model is not in the catalog (e.g. unlisted model) — forward passthrough or default price sort.
    PassthroughUnlisted {
        canonical_model: String,
        ticket: RequestTicket,
    },
    /// Circuit breaker halted forwarding after a cache-hit anomaly.
    Halted { status_code: u16, message: String },
    /// All eligible non-standby providers exceed the current period's budget cap, and we should
    /// hold/wait `wait_seconds` for the upcoming within-budget window before re-evaluating.
    WaitAndRetry {
        wait_seconds: u64,
        next_window_cheapest_tag: String,
        next_window_cost_usd: f64,
    },
    /// All eligible non-standby providers exceed the current period's budget cap — reject cleanly.
    BudgetExceeded {
        status_code: u16,
        retry_after_secs: Option<u64>,
        message: String,
    },
}

/// Correlation token created at request start and consumed when the in-flight request finishes.
#[derive(Debug, Clone)]
pub struct RequestTicket {
    pub request_id: String,
    pub canonical_model: String,
    pub session_id: String,
    pub has_prior_turn: bool,
    pub dispatched_order: Vec<String>,
    pub started_at: DateTime<Utc>,
}

/// External harness token telemetry sample reported outside proxied HTTP traffic.
#[derive(Debug, Clone)]
pub struct ExternalUsageSample<'a> {
    pub harness: &'a str,
    pub canonical_model: &'a str,
    pub total_input_tokens: u64,
    pub cached_input_tokens: u64,
    pub cache_write_tokens: u64,
    pub output_tokens: u64,
}

/// Telemetry facts extracted when an upstream OpenRouter response completes (or errors).
#[derive(Debug, Clone, Default)]
pub struct CompletedRequestReport {
    pub http_status: u16,
    /// Upstream response or message identifier (`resp_...`, `msg_...`, `gen-...`), if present.
    pub response_id: Option<String>,
    /// Upstream provider name or slug reported by OpenRouter (`response.provider` or `openrouter_metadata`).
    pub served_provider: Option<String>,
    /// Per-attempt statuses from `openrouter_metadata.attempts`, if present.
    pub upstream_attempt_statuses: Vec<(String, u16)>,
    /// Normalized total input tokens (`uncached + cache_read + cache_write`).
    pub total_input_tokens: u64,
    /// Normalized cached input tokens read (`cache_read`).
    pub cached_input_tokens: u64,
    /// Normalized cache write tokens (`cache_write`).
    pub cache_write_tokens: u64,
    /// Output completion tokens (`output`).
    pub output_tokens: u64,
    /// Whether the client cancelled/disconnected mid-stream (excluded from provider cache penalties).
    pub client_cancelled: bool,
}

/// Central synchronous routing state machine (wrapped in `RwLock`/`Mutex` by the server).
#[derive(Debug)]
pub struct RouterEngine {
    config: RouterConfig,
    catalog: HashMap<String, ModelEntry>,
    harness_workloads: HashMap<String, ModelWorkloadStats>,
    global_workload: ModelWorkloadStats,
    pools: HashMap<String, ModelPoolState>,
    sessions: HashMap<(String, String), SessionCacheTracker>,
    response_sessions: HashMap<String, (String, DateTime<Utc>)>,
    alerts: VecDeque<RouterAlert>,
}

impl RouterEngine {
    /// Construct a new [`RouterEngine`] with the given configuration.
    pub fn new(config: RouterConfig) -> Self {
        Self {
            config,
            catalog: HashMap::new(),
            harness_workloads: HashMap::new(),
            global_workload: ModelWorkloadStats::default(),
            pools: HashMap::new(),
            sessions: HashMap::new(),
            response_sessions: HashMap::new(),
            alerts: VecDeque::new(),
        }
    }

    /// Current router configuration.
    pub fn config(&self) -> &RouterConfig {
        &self.config
    }

    /// Replace configuration and immediately re-synchronize all active model pools.
    pub fn update_config(&mut self, config: RouterConfig, now: DateTime<Utc>) {
        let old_initial = self.config.escalation.initial_pool_size.max(1);
        let new_initial = config.escalation.initial_pool_size.max(1);
        let auto_promote = config.cache_anomaly.auto_promote_within_budget;
        self.config = config;
        for pool in self.pools.values_mut() {
            let max_slots = new_initial + pool.approved_extra_slots;
            if auto_promote {
                pool.target_pool_size = max_slots;
            } else if new_initial > old_initial {
                pool.target_pool_size += new_initial - old_initial;
            } else if new_initial < old_initial {
                pool.target_pool_size = pool.target_pool_size.min(max_slots);
            }
        }
        let ids: Vec<String> = self.pools.keys().cloned().collect();
        for id in ids {
            self.refresh_model_pool(&id, now);
        }
    }

    /// Load or refresh models from a catalog snapshot (preserving existing Standby exclusions
    /// and user-approved extra pool slots).
    pub fn update_catalog(&mut self, models: Vec<ModelEntry>, now: DateTime<Utc>) {
        for model in models {
            self.catalog.insert(model.id.clone(), model);
        }
        let ids: Vec<String> = self.catalog.keys().cloned().collect();
        for id in ids {
            if self.pools.contains_key(&id) {
                self.refresh_model_pool(&id, now);
            }
        }
    }

    /// Upsert a single model entry (e.g. fetched on-demand from OpenRouter `/endpoints`).
    pub fn upsert_model(&mut self, model: ModelEntry, now: DateTime<Utc>) {
        let id = model.id.clone();
        self.catalog.insert(id.clone(), model);
        self.refresh_model_pool(&id, now);
    }

    /// Check whether `model_id` (after alias resolution) is already known in the catalog.
    pub fn has_model(&self, raw_model: &str) -> bool {
        let canonical = self.resolve_model_id(raw_model);
        self.catalog.contains_key(&canonical)
    }

    /// Return all catalog models currently loaded.
    pub fn catalog_models(&self) -> Vec<&ModelEntry> {
        let mut list: Vec<&ModelEntry> = self.catalog.values().collect();
        list.sort_by(|a, b| {
            a.rank
                .unwrap_or(u32::MAX)
                .cmp(&b.rank.unwrap_or(u32::MAX))
                .then_with(|| a.id.cmp(&b.id))
        });
        list
    }

    /// Update aggregated workload stats discovered from local harnesses + router ledger.
    pub fn update_workloads(
        &mut self,
        by_model: HashMap<String, ModelWorkloadStats>,
        now: DateTime<Utc>,
    ) {
        let mut global = ModelWorkloadStats {
            model_id: "*".to_string(),
            ..Default::default()
        };
        for stats in by_model.values() {
            global.merge(stats);
        }
        self.harness_workloads = by_model;
        self.global_workload = global;

        let ids: Vec<String> = self.pools.keys().cloned().collect();
        for id in ids {
            self.refresh_model_pool(&id, now);
        }
    }

    /// Snapshot of per-model observed harness workload statistics.
    pub fn workloads(&self) -> &HashMap<String, ModelWorkloadStats> {
        &self.harness_workloads
    }

    /// Resolve a raw model string (from Claude Code, Codex, DSH, etc.) to a canonical OpenRouter ID.
    pub fn resolve_model_id(&self, raw: &str) -> String {
        let trimmed = raw.trim();
        if let Some(mapped) = self.config.workload.model_aliases.get(trimmed) {
            return mapped.clone();
        }
        let stripped = trimmed.strip_prefix("openrouter/").unwrap_or(trimmed);
        if self.catalog.contains_key(stripped) {
            return stripped.to_string();
        }
        // Suffix match if a harness omits the vendor prefix (e.g. `deepseek-v4.1-flash-1017`).
        if !stripped.contains('/') {
            let suffix = format!("/{stripped}");
            let mut matches: Vec<&String> = self
                .catalog
                .keys()
                .filter(|k| k.ends_with(&suffix))
                .collect();
            matches.sort();
            if matches.len() == 1 {
                return matches[0].clone();
            }
        }
        stripped.to_string()
    }

    /// Compute the effective `(r, c)` ratios for `model_id`.
    pub fn effective_workload_for(&self, model_id: &str) -> EffectiveWorkload {
        let use_providers_data = self.config.filters.use_providers_data;

        if let Some(manual) = self.config.workload.manual_model_workloads.get(model_id) {
            let c_clamped = manual.cache_ratio.clamp(0.0, 1.0);
            return EffectiveWorkload {
                r: manual.output_ratio.max(0.0),
                c: if use_providers_data {
                    None
                } else {
                    Some(c_clamped)
                },
                target_cache_ratio: c_clamped,
                source: WorkloadSource::ManualOverride,
            };
        }

        let min_tokens = self.config.workload.min_sample_input_tokens;
        let min_reqs = self.config.workload.min_sample_requests;
        if let Some(stats) = self.harness_workloads.get(model_id) {
            if stats.total_input_tokens >= min_tokens && stats.request_count >= min_reqs {
                if let (Some(r), Some(c)) = (stats.output_ratio(), stats.cache_hit_ratio()) {
                    return EffectiveWorkload {
                        r,
                        c: if use_providers_data { None } else { Some(c) },
                        target_cache_ratio: c,
                        source: WorkloadSource::HarnessObserved,
                    };
                }
            }
        }

        if self.global_workload.total_input_tokens >= min_tokens
            && self.global_workload.request_count >= min_reqs
        {
            if let (Some(r), Some(c)) = (
                self.global_workload.output_ratio(),
                self.global_workload.cache_hit_ratio(),
            ) {
                return EffectiveWorkload {
                    r,
                    c: if use_providers_data { None } else { Some(c) },
                    target_cache_ratio: c,
                    source: WorkloadSource::GlobalHarnessAverage,
                };
            }
        }

        let fallback_c = self.config.workload.fallback_cache_ratio.clamp(0.0, 1.0);
        EffectiveWorkload {
            r: self.config.workload.fallback_output_ratio.max(0.0),
            c: if use_providers_data {
                None
            } else {
                Some(fallback_c)
            },
            target_cache_ratio: fallback_c,
            source: WorkloadSource::DefaultFallback,
        }
    }

    /// Ensure `ModelPoolState` is initialized and synchronized with the current UTC pricing period.
    pub fn ensure_and_get_pool(
        &mut self,
        model_id: &str,
        now: DateTime<Utc>,
    ) -> Option<&ModelPoolState> {
        let canonical = self.resolve_model_id(model_id);
        if !self.catalog.contains_key(&canonical) {
            return None;
        }
        self.refresh_model_pool(&canonical, now);
        self.pools.get(&canonical)
    }

    /// Return all initialized model pool states (initializing catalog models on demand for status views).
    pub fn all_pools_snapshot(&mut self, now: DateTime<Utc>) -> Vec<ModelPoolState> {
        let ids: Vec<String> = self.catalog.keys().cloned().collect();
        for id in &ids {
            self.refresh_model_pool(id, now);
        }
        let mut pools: Vec<ModelPoolState> = self.pools.values().cloned().collect();
        pools.sort_by(|a, b| {
            let ra = self
                .catalog
                .get(&a.model_id)
                .and_then(|m| m.rank)
                .unwrap_or(u32::MAX);
            let rb = self
                .catalog
                .get(&b.model_id)
                .and_then(|m| m.rank)
                .unwrap_or(u32::MAX);
            ra.cmp(&rb).then_with(|| a.model_id.cmp(&b.model_id))
        });
        pools
    }

    /// Return recent alerts (newest first).
    pub fn alerts(&self) -> Vec<RouterAlert> {
        self.alerts.iter().rev().cloned().collect()
    }

    /// Resolve an incoming request's effective session identifier, linking stateful
    /// `previous_response_id` chains back to their originating session.
    pub fn resolve_session_id(
        &self,
        fallback_session_id: &str,
        previous_response_id: Option<&str>,
    ) -> String {
        if let Some(prev) = previous_response_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            if let Some((root_session, _)) = self.response_sessions.get(prev) {
                return root_session.clone();
            }
            return prev.to_string();
        }
        fallback_session_id.to_string()
    }

    /// Incrementally record external harness token telemetry (e.g. from the DSH plugin) without
    /// requiring a full disk re-scan on every assistant turn.
    pub fn record_external_usage(&mut self, sample: ExternalUsageSample<'_>, now: DateTime<Utc>) {
        if sample.total_input_tokens == 0 && sample.output_tokens == 0 {
            return;
        }
        let entry = self
            .harness_workloads
            .entry(sample.canonical_model.to_string())
            .or_insert_with(|| ModelWorkloadStats {
                model_id: sample.canonical_model.to_string(),
                ..Default::default()
            });
        let mut delta = ModelWorkloadStats {
            model_id: sample.canonical_model.to_string(),
            total_input_tokens: sample.total_input_tokens,
            cached_input_tokens: sample.cached_input_tokens.min(sample.total_input_tokens),
            cache_write_tokens: sample.cache_write_tokens,
            output_tokens: sample.output_tokens,
            request_count: 1,
            by_harness: BTreeMap::from([(sample.harness.to_string(), 1)]),
            last_seen: Some(now),
        };
        entry.merge(&delta);
        delta.model_id = "*".to_string();
        self.global_workload.merge(&delta);
        if self.pools.contains_key(sample.canonical_model) {
            self.refresh_model_pool(sample.canonical_model, now);
        }
    }

    /// Recompute offers and rebuild `active_order` / `candidate_offers` for `model_id`
    /// when `in_flight_count == 0` (or defer via `needs_pool_refresh` while streams drain).
    pub fn refresh_model_pool(&mut self, model_id: &str, now: DateTime<Utc>) {
        let Some(model) = self.catalog.get(model_id).cloned() else {
            return;
        };
        let workload = self.effective_workload_for(model_id);
        let eligible = eligible_endpoints(&model, &self.config.filters);
        let periods = periods_for(&eligible);
        let active_period = periods
            .iter()
            .find(|p| crate::pricing::period_includes_time(p, now));
        let active_period_id = active_period
            .map(|p| p.id.clone())
            .unwrap_or_else(|| "all-week".to_string());
        let period_sig = active_period
            .map(|p| p.rate_signature.clone())
            .unwrap_or_else(|| "static".to_string());
        let cap_usd = active_budget_cap_usd(model_id, &periods, &self.config.budgets, now);
        let offers = evaluate_model_offers(
            &model,
            &self.config.filters,
            &workload,
            &self.config.budgets,
            now,
        );

        let initial_slots = self.config.escalation.initial_pool_size.max(1);
        let auto_promote = self.config.cache_anomaly.auto_promote_within_budget;

        let entry = self
            .pools
            .entry(model_id.to_string())
            .or_insert_with(|| ModelPoolState {
                model_id: model.id.clone(),
                model_name: model.name.clone(),
                period_signature: period_sig.clone(),
                active_period_id: active_period_id.clone(),
                active_budget_cap_usd: cap_usd,
                workload,
                active_order: Vec::new(),
                candidate_offers: Vec::new(),
                standby_pool: BTreeMap::new(),
                all_offers: Vec::new(),
                approved_extra_slots: 0,
                in_flight_count: 0,
                halted: None,
                recent_error_window: VecDeque::new(),
                pending_evictions: Vec::new(),
                provider_cache_trackers: HashMap::new(),
                target_pool_size: initial_slots,
                manually_approved_tags: BTreeSet::new(),
                needs_pool_refresh: false,
            });

        let period_changed = entry.period_signature != period_sig;
        entry.model_name = model.name.clone();
        entry.period_signature = period_sig;
        entry.active_period_id = active_period_id;
        entry.active_budget_cap_usd = cap_usd;
        entry.workload = workload;
        if period_changed && auto_promote {
            entry.target_pool_size = initial_slots + entry.approved_extra_slots;
        }

        // Refresh latest offer snapshots on standby entries.
        for sb in entry.standby_pool.values_mut() {
            sb.last_offer = offers
                .iter()
                .find(|o| o.quote.endpoint.tag == sb.tag)
                .cloned();
        }
        entry.all_offers = offers;

        // Do not mutate `active_order` mid-flight while requests are draining.
        if entry.in_flight_count > 0 && !entry.active_order.is_empty() {
            entry.needs_pool_refresh = true;
            return;
        }

        Self::rebuild_pool_lists(entry);
    }

    fn rebuild_pool_lists(pool: &mut ModelPoolState) {
        let pinned_present = pool
            .all_offers
            .iter()
            .filter(|o| {
                let tag = &o.quote.endpoint.tag;
                !pool.standby_pool.contains_key(tag) && pool.manually_approved_tags.contains(tag)
            })
            .count();
        let auto_needed = pool.target_pool_size.saturating_sub(pinned_present);
        let mut auto_taken = 0usize;
        let mut new_active = Vec::new();
        let mut new_candidates = Vec::new();

        for offer in &pool.all_offers {
            let tag = &offer.quote.endpoint.tag;
            if pool.standby_pool.contains_key(tag) {
                continue;
            }
            if pool.manually_approved_tags.contains(tag) {
                new_active.push(tag.clone());
            } else if offer.within_budget && auto_taken < auto_needed {
                auto_taken += 1;
                new_active.push(tag.clone());
            } else {
                new_candidates.push(offer.clone());
            }
        }

        pool.active_order = new_active;
        pool.candidate_offers = new_candidates;
        pool.needs_pool_refresh = false;
    }

    /// Plan how an incoming API request should be dispatched and increment `in_flight_count`
    /// if forwarding proceeds.
    pub fn prepare_dispatch(
        &mut self,
        raw_model: &str,
        session_id: &str,
        now: DateTime<Utc>,
    ) -> DispatchPlan {
        self.prepare_dispatch_with_chain(raw_model, session_id, None, now)
    }

    /// Plan dispatch while resolving any OpenAI Responses `previous_response_id` continuation link.
    pub fn prepare_dispatch_with_chain(
        &mut self,
        raw_model: &str,
        session_id: &str,
        previous_response_id: Option<&str>,
        now: DateTime<Utc>,
    ) -> DispatchPlan {
        let canonical = self.resolve_model_id(raw_model);
        let effective_session_id = self.resolve_session_id(session_id, previous_response_id);
        let has_prior_turn = previous_response_id
            .map(str::trim)
            .is_some_and(|s| !s.is_empty());

        let Some(model) = self.catalog.get(&canonical).cloned() else {
            let ticket = RequestTicket {
                request_id: Uuid::new_v4().to_string(),
                canonical_model: canonical.clone(),
                session_id: effective_session_id,
                has_prior_turn,
                dispatched_order: Vec::new(),
                started_at: now,
            };
            return DispatchPlan::PassthroughUnlisted {
                canonical_model: canonical,
                ticket,
            };
        };

        self.refresh_model_pool(&canonical, now);

        let workload = self.effective_workload_for(&canonical);
        let pool = self
            .pools
            .get_mut(&canonical)
            .expect("pool initialized above");

        if let Some(halt) = &pool.halted {
            return DispatchPlan::Halted {
                status_code: halt.status_code,
                message: format!(
                    "Routing for model '{}' is paused after cache-hit-rate anomaly on provider '{}': {}. Resume or update the provider pool in Cheapest Model Router.",
                    canonical, halt.offending_provider_tag, halt.reason
                ),
            };
        }

        if pool.active_order.is_empty() {
            // Check why `active_order` is empty: is it because all remaining offers exceed budget,
            // or because evictions paused the pool with `auto_promote_within_budget = false`?
            let any_within_budget_unpromoted = pool
                .all_offers
                .iter()
                .any(|o| !pool.standby_pool.contains_key(&o.quote.endpoint.tag) && o.within_budget);
            let any_over_budget = !any_within_budget_unpromoted
                && pool.all_offers.iter().any(|o| {
                    !pool.standby_pool.contains_key(&o.quote.endpoint.tag) && !o.within_budget
                });

            if any_over_budget {
                let next_win = find_next_within_budget_window(
                    &model,
                    &self.config.filters,
                    &workload,
                    &self.config.budgets,
                    now,
                );
                let cheapest_now = pool
                    .all_offers
                    .iter()
                    .find(|o| !pool.standby_pool.contains_key(&o.quote.endpoint.tag))
                    .map(|o| {
                        (
                            o.quote.endpoint.tag.clone(),
                            o.cost_for_basis(self.config.budgets.cost_basis),
                        )
                    });
                let cap_val = pool.active_budget_cap_usd.unwrap_or(0.0);

                if let (OverBudgetBehavior::WaitForCheaperPeriod { max_wait_secs }, Some(win)) =
                    (self.config.budgets.over_budget_behavior, &next_win)
                {
                    if win.wait_seconds <= max_wait_secs {
                        return DispatchPlan::WaitAndRetry {
                            wait_seconds: win.wait_seconds,
                            next_window_cheapest_tag: win.cheapest_tag.clone(),
                            next_window_cost_usd: win.cheapest_cost_usd,
                        };
                    }
                }

                let retry_after = next_win.as_ref().map(|w| w.wait_seconds);
                let (cheapest_tag, cheapest_cost) =
                    cheapest_now.unwrap_or_else(|| ("none".to_string(), 0.0));
                let next_hint = match next_win {
                    Some(w) => format!(
                        " Next within-budget period starts at {} (in {}s) via '{}' at ${:.4}/1M.",
                        w.starts_at.to_rfc3339(),
                        w.wait_seconds,
                        w.cheapest_tag,
                        w.cheapest_cost_usd
                    ),
                    None => String::new(),
                };
                return DispatchPlan::BudgetExceeded {
                    status_code: 429,
                    retry_after_secs: retry_after,
                    message: format!(
                        "All active eligible providers for '{}' exceed the current period budget cap (${:.4}/1M; cheapest available '{}' is ${:.4}/1M).{}",
                        canonical, cap_val, cheapest_tag, cheapest_cost, next_hint
                    ),
                };
            }

            return DispatchPlan::BudgetExceeded {
                status_code: 503,
                retry_after_secs: None,
                message: format!(
                    "No active OpenRouter providers remain in the pool for '{}' under current filters and standby exclusions.",
                    canonical
                ),
            };
        }

        pool.in_flight_count += 1;
        let order = pool.active_order.clone();
        let ticket = RequestTicket {
            request_id: Uuid::new_v4().to_string(),
            canonical_model: canonical.clone(),
            session_id: effective_session_id,
            has_prior_turn,
            dispatched_order: order.clone(),
            started_at: now,
        };
        DispatchPlan::ForwardWithOrder {
            canonical_model: canonical,
            order,
            ticket,
        }
    }

    /// Abort/release an in-flight ticket without recording a model outcome (e.g. local network build error),
    /// still honoring the `in_flight_count == 0` drain barrier for any queued evictions or deferred refreshes.
    pub fn release_ticket_without_outcome(
        &mut self,
        ticket: &RequestTicket,
        now: DateTime<Utc>,
    ) -> Vec<RouterAlert> {
        let mut newly_created_alerts = Vec::new();
        let (should_commit, should_refresh) =
            if let Some(pool) = self.pools.get_mut(&ticket.canonical_model) {
                pool.in_flight_count = pool.in_flight_count.saturating_sub(1);
                let drained = pool.in_flight_count == 0;
                (
                    drained && !pool.pending_evictions.is_empty(),
                    drained && pool.needs_pool_refresh,
                )
            } else {
                (false, false)
            };
        if should_commit {
            newly_created_alerts
                .extend(self.commit_pending_evictions(&ticket.canonical_model, now));
        } else if should_refresh {
            self.refresh_model_pool(&ticket.canonical_model, now);
        }
        newly_created_alerts
    }

    /// Complete an in-flight request, updating live usage statistics, checking 429 escalation
    /// frequency and session/single-request cache-hit anomalies, and committing any pending
    /// standby evictions as soon as `in_flight_count` reaches `0`.
    ///
    /// Returns any new [`RouterAlert`]s generated at this completion point so the caller can
    /// broadcast them over SSE and trigger native OS popups.
    pub fn complete_request(
        &mut self,
        ticket: &RequestTicket,
        report: &CompletedRequestReport,
        now: DateTime<Utc>,
    ) -> Vec<RouterAlert> {
        let mut emitted_alerts = Vec::new();
        let model_id = &ticket.canonical_model;

        // 0. Link `response_id` -> `session_id` so OpenAI `/v1/responses` chains preserve session state.
        if let Some(resp_id) = report
            .response_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            if self.response_sessions.len() > 8192 {
                let cutoff = now - chrono::Duration::hours(6);
                self.response_sessions.retain(|_, (_, ts)| *ts > cutoff);
            }
            self.response_sessions
                .insert(resp_id.to_string(), (ticket.session_id.clone(), now));
        }

        // 1. Update live workload stats if valid token usage arrived.
        if report.http_status < 400 && report.total_input_tokens > 0 && !report.client_cancelled {
            let entry = self
                .harness_workloads
                .entry(model_id.clone())
                .or_insert_with(|| ModelWorkloadStats {
                    model_id: model_id.clone(),
                    ..Default::default()
                });
            let mut delta = ModelWorkloadStats {
                model_id: model_id.clone(),
                total_input_tokens: report.total_input_tokens,
                cached_input_tokens: report.cached_input_tokens.min(report.total_input_tokens),
                cache_write_tokens: report.cache_write_tokens,
                output_tokens: report.output_tokens,
                request_count: 1,
                by_harness: BTreeMap::from([("router_live".to_string(), 1)]),
                last_seen: Some(now),
            };
            entry.merge(&delta);
            delta.model_id = "*".to_string();
            self.global_workload.merge(&delta);
        }

        if !self.pools.contains_key(model_id) {
            return emitted_alerts;
        }

        // 2. Decrement `in_flight_count` for this finishing request before pool evaluations.
        if let Some(pool) = self.pools.get_mut(model_id) {
            pool.in_flight_count = pool.in_flight_count.saturating_sub(1);
        }

        // 3. Determine which provider in `dispatched_order` actually served the request.
        let selected_tag = self.identify_selected_tag(model_id, &ticket.dispatched_order, report);

        // 4. Evaluate 429 / transient capacity error sliding window.
        let is_rate_or_capacity_err = !report.client_cancelled
            && (self
                .config
                .escalation
                .counted_status_codes
                .contains(&report.http_status)
                || (report.http_status >= 400
                    && report.upstream_attempt_statuses.iter().any(|(_, code)| {
                        self.config.escalation.counted_status_codes.contains(code)
                    })));

        if !report.client_cancelled {
            emitted_alerts.extend(self.record_rate_limit_window(
                model_id,
                is_rate_or_capacity_err,
                report.http_status,
                now,
            ));
        }

        // 5. Evaluate Cache-Hit-Rate Anomaly (only on completed 2xx responses, never on cancelled streams).
        if self.config.cache_anomaly.enabled
            && report.http_status < 400
            && !report.client_cancelled
            && report.total_input_tokens > 0
        {
            if let Some(tag) = selected_tag {
                self.check_cache_anomaly_and_queue_eviction(
                    model_id,
                    &ticket.session_id,
                    ticket.has_prior_turn,
                    &tag,
                    report.total_input_tokens,
                    report.cached_input_tokens.min(report.total_input_tokens),
                    report.output_tokens,
                    now,
                );
            }
        }

        // 6. Once `in_flight_count` reaches `0`, commit pending evictions and flush deferred refreshes.
        let (should_commit, should_refresh) = if let Some(pool) = self.pools.get(model_id) {
            let drained = pool.in_flight_count == 0;
            (
                drained && !pool.pending_evictions.is_empty(),
                drained && pool.needs_pool_refresh,
            )
        } else {
            (false, false)
        };

        if should_commit {
            emitted_alerts.extend(self.commit_pending_evictions(model_id, now));
        } else if should_refresh {
            self.refresh_model_pool(model_id, now);
        }

        emitted_alerts
    }

    fn identify_selected_tag(
        &self,
        model_id: &str,
        dispatched_order: &[String],
        report: &CompletedRequestReport,
    ) -> Option<String> {
        let Some(pool) = self.pools.get(model_id) else {
            return dispatched_order.first().cloned();
        };

        if let Some(served) = report.served_provider.as_deref() {
            let served_trim = served.trim();
            // Exact tag match first
            if let Some(exact) = dispatched_order
                .iter()
                .find(|t| t.eq_ignore_ascii_case(served_trim))
            {
                return Some(exact.clone());
            }
            // Match by provider display name or base slug prefix among `dispatched_order`
            for tag in dispatched_order {
                if let Some(offer) = pool
                    .all_offers
                    .iter()
                    .find(|o| o.quote.endpoint.tag == *tag)
                {
                    let base_slug = tag.split('/').next().unwrap_or(tag.as_str());
                    if offer
                        .quote
                        .endpoint
                        .provider
                        .eq_ignore_ascii_case(served_trim)
                        || base_slug.eq_ignore_ascii_case(served_trim)
                    {
                        return Some(tag.clone());
                    }
                }
            }
        }
        dispatched_order.first().cloned()
    }

    fn record_rate_limit_window(
        &mut self,
        model_id: &str,
        is_error: bool,
        status_code: u16,
        now: DateTime<Utc>,
    ) -> Vec<RouterAlert> {
        let mut created = Vec::new();
        let denom = self.config.escalation.error_threshold_denominator.max(1) as usize;
        let numer = self.config.escalation.error_threshold_numerator.max(1);
        let auto_accept = self.config.escalation.auto_accept_within_budget;

        let has_unresolved_escalation = self.alerts.iter().any(|a| {
            !a.resolved
                && a.model_id == model_id
                && matches!(a.kind, AlertKind::RateLimitEscalation { .. })
        });

        let Some(pool) = self.pools.get_mut(model_id) else {
            return created;
        };

        pool.recent_error_window.push_back(is_error);
        while pool.recent_error_window.len() > denom {
            pool.recent_error_window.pop_front();
        }

        if !is_error || has_unresolved_escalation {
            return created;
        }

        let err_count = pool.recent_error_window.iter().filter(|&&e| e).count() as u32;
        if err_count < numer {
            return created;
        }

        // Find the next cheapest candidate provider (3rd-lowest initially, then 4th-lowest, etc.)
        let Some(next_candidate) = pool.candidate_offers.first().cloned() else {
            return created;
        };

        if auto_accept && next_candidate.within_budget {
            pool.approved_extra_slots += 1;
            pool.target_pool_size += 1;
            pool.recent_error_window.clear();
            self.refresh_model_pool(model_id, now);
            return created;
        }

        let candidate_rank = pool.active_order.len() + 1;
        let alert = RouterAlert {
            id: Uuid::new_v4().to_string(),
            created_at: now,
            model_id: pool.model_id.clone(),
            model_name: pool.model_name.clone(),
            kind: AlertKind::RateLimitEscalation {
                active_order: pool.active_order.clone(),
                observed_errors: err_count,
                window_size: denom as u32,
                last_status_code: status_code,
                candidate_rank,
                candidate: next_candidate,
                active_budget_cap_usd: pool.active_budget_cap_usd,
            },
            resolved: false,
            resolution: None,
        };
        self.push_alert(alert.clone());
        created.push(alert);
        created
    }

    #[allow(clippy::too_many_arguments)]
    fn check_cache_anomaly_and_queue_eviction(
        &mut self,
        model_id: &str,
        session_id: &str,
        has_prior_turn: bool,
        provider_tag: &str,
        total_input: u64,
        cached_input: u64,
        output_tokens: u64,
        now: DateTime<Utc>,
    ) {
        // Bound session tracker table size gracefully.
        if self.sessions.len() > 4096 {
            let cutoff = now - chrono::Duration::hours(6);
            self.sessions
                .retain(|_, v| v.last_updated.is_some_and(|t| t > cutoff));
        }

        let session_key = (session_id.to_string(), model_id.to_string());
        let session = self.sessions.entry(session_key).or_default();
        if session.turn_count == 0 && has_prior_turn {
            // Request carries `previous_response_id` across a router restart; it is already >= turn 2.
            session.turn_count = 1;
        }
        session.turn_count += 1;
        session.last_updated = Some(now);
        let next_context_watermark = total_input.saturating_add(output_tokens);

        // Exclude the first turn of each session (no upstream prefix cache exists yet).
        if session.turn_count == 1 {
            session.max_seen_context_tokens =
                session.max_seen_context_tokens.max(next_context_watermark);
            return;
        }

        // Only tokens up to the previously established context watermark (`prev_input + prev_output`)
        // could physically exist in an upstream KV cache; brand-new file reads or tool outputs
        // appended on this turn cannot be cached on their first appearance.
        let cache_eligible_input = if session.max_seen_context_tokens > 0 {
            total_input
                .min(session.max_seen_context_tokens)
                .max(cached_input)
        } else {
            total_input
        };
        session.max_seen_context_tokens =
            session.max_seen_context_tokens.max(next_context_watermark);

        // Skip requests whose cache-eligible prefix is below provider minimum cacheable prompt threshold.
        if cache_eligible_input < self.config.cache_anomaly.min_prompt_tokens_for_check {
            return;
        }

        let bounded_cached = cached_input.min(cache_eligible_input);
        session.post_first_input_tokens = session
            .post_first_input_tokens
            .saturating_add(cache_eligible_input);
        session.post_first_cached_tokens = session
            .post_first_cached_tokens
            .saturating_add(bounded_cached);
        let session_avg_cache =
            session.post_first_cached_tokens as f64 / session.post_first_input_tokens.max(1) as f64;

        let Some(pool) = self.pools.get_mut(model_id) else {
            return;
        };

        // Ignore if already in standby or already queued for eviction.
        if pool.standby_pool.contains_key(provider_tag)
            || pool.pending_evictions.iter().any(|p| p.tag == provider_tag)
        {
            return;
        }

        let provider_offer = pool
            .all_offers
            .iter()
            .find(|o| o.quote.endpoint.tag == provider_tag);
        let provider_name = provider_offer
            .map(|o| o.quote.endpoint.provider.clone())
            .unwrap_or_else(|| provider_tag.to_string());

        // Expected cache rate: in `Providers Data` mode compare against the endpoint's reported
        // cacheHitRate if present; otherwise compare against the model's target cache ratio `c`.
        let expected_c = if self.config.filters.use_providers_data {
            provider_offer
                .and_then(|o| o.quote.endpoint.cache_hit_rate)
                .unwrap_or(pool.workload.target_cache_ratio)
        } else {
            pool.workload.target_cache_ratio
        };

        let tolerance = (self.config.filters.cache_warning_tolerance_pp / 100.0).clamp(0.0, 1.0);
        let single_hit_ratio = bounded_cached as f64 / cache_eligible_input.max(1) as f64;
        let is_single_miss = bounded_cached == 0
            || single_hit_ratio <= self.config.cache_anomaly.single_miss_max_hit_ratio + EPSILON;

        let miss_denom = self.config.cache_anomaly.single_miss_denominator.max(1) as usize;
        let miss_numer = self.config.cache_anomaly.single_miss_numerator.max(1);
        let consec_limit = self.config.cache_anomaly.consecutive_miss_limit;

        let ptracker = pool
            .provider_cache_trackers
            .entry(provider_tag.to_string())
            .or_default();
        ptracker.recent_post_first_misses.push_back(is_single_miss);
        while ptracker.recent_post_first_misses.len() > miss_denom {
            ptracker.recent_post_first_misses.pop_front();
        }
        if is_single_miss {
            ptracker.consecutive_misses += 1;
        } else {
            ptracker.consecutive_misses = 0;
        }

        let window_misses = ptracker
            .recent_post_first_misses
            .iter()
            .filter(|&&m| m)
            .count() as u32;

        // Condition A: Session average cache hit rate (excluding turn 1) falls below expected - tolerance
        let session_shortfall = (expected_c - session_avg_cache) > tolerance + EPSILON;
        // Condition B: Frequent single-request misses in sliding window (`1/5` default) or consecutive misses
        let frequent_miss = is_single_miss && window_misses >= miss_numer;
        let consecutive_miss =
            is_single_miss && consec_limit.is_some_and(|lim| ptracker.consecutive_misses >= lim);

        let trigger = if session_shortfall {
            Some((
                format!(
                    "Session average cache hit rate {:.1}% (excluding 1st turn) fell > {:.1} pp below target {:.1}%",
                    session_avg_cache * 100.0,
                    self.config.filters.cache_warning_tolerance_pp,
                    expected_c * 100.0
                ),
                session_avg_cache,
            ))
        } else if consecutive_miss {
            Some((
                format!(
                    "{} consecutive post-initial requests missed cache (single-request hit {:.1}%)",
                    ptracker.consecutive_misses,
                    single_hit_ratio * 100.0
                ),
                single_hit_ratio,
            ))
        } else if frequent_miss {
            Some((
                format!(
                    "Frequent single-request cache misses reached {}/{} window (latest hit {:.1}%)",
                    window_misses,
                    miss_denom,
                    single_hit_ratio * 100.0
                ),
                single_hit_ratio,
            ))
        } else {
            None
        };

        if let Some((detail, observed)) = trigger {
            ptracker.recent_post_first_misses.clear();
            ptracker.consecutive_misses = 0;
            pool.pending_evictions.push(PendingCacheEviction {
                tag: provider_tag.to_string(),
                provider_name,
                trigger_detail: detail,
                observed_cache_rate: observed,
                expected_cache_rate: expected_c,
                session_id: session_id.to_string(),
            });
        }
    }

    fn commit_pending_evictions(&mut self, model_id: &str, now: DateTime<Utc>) -> Vec<RouterAlert> {
        let mut created_alerts = Vec::new();
        let auto_promote = self.config.cache_anomaly.auto_promote_within_budget;
        let halt_on_anomaly = self.config.cache_anomaly.halt_forwarding_on_anomaly;
        let halt_code = self.config.cache_anomaly.halt_error_status_code;
        let tolerance_pp = self.config.filters.cache_warning_tolerance_pp;
        let initial_slots = self.config.escalation.initial_pool_size.max(1);

        let pre_refresh_active: std::collections::HashSet<String> = self
            .pools
            .get(model_id)
            .map(|p| p.active_order.iter().cloned().collect())
            .unwrap_or_default();

        if self
            .pools
            .get(model_id)
            .is_some_and(|p| p.needs_pool_refresh)
        {
            self.refresh_model_pool(model_id, now);
        }

        let pending = {
            let Some(pool) = self.pools.get_mut(model_id) else {
                return created_alerts;
            };
            std::mem::take(&mut pool.pending_evictions)
        };

        for ev in pending {
            let pool = self.pools.get_mut(model_id).expect("pool exists");
            let mut prev_active_set: std::collections::HashSet<String> =
                pool.active_order.iter().cloned().collect();
            prev_active_set.extend(pre_refresh_active.iter().cloned());
            let was_active = prev_active_set.contains(&ev.tag);
            let last_offer = pool
                .all_offers
                .iter()
                .find(|o| o.quote.endpoint.tag == ev.tag)
                .cloned();

            pool.manually_approved_tags.remove(&ev.tag);
            pool.standby_pool.insert(
                ev.tag.clone(),
                StandbyEntry {
                    tag: ev.tag.clone(),
                    provider_name: ev.provider_name.clone(),
                    reason: StandbyReason::CacheHitAnomaly {
                        trigger: ev.trigger_detail.clone(),
                        observed_cache_rate: ev.observed_cache_rate,
                        expected_cache_rate: ev.expected_cache_rate,
                        session_id: ev.session_id.clone(),
                    },
                    evicted_at: now,
                    last_offer,
                },
            );

            if halt_on_anomaly {
                pool.halted = Some(HaltState {
                    halted_at: now,
                    offending_provider_tag: ev.tag.clone(),
                    reason: ev.trigger_detail.clone(),
                    status_code: halt_code,
                });
            }

            if auto_promote {
                pool.target_pool_size = initial_slots + pool.approved_extra_slots;
            } else if was_active {
                pool.target_pool_size = pool.target_pool_size.saturating_sub(1);
            }

            Self::rebuild_pool_lists(pool);

            let auto_promoted_tag = if auto_promote {
                pool.active_order
                    .iter()
                    .find(|t| !prev_active_set.contains(*t))
                    .cloned()
            } else {
                None
            };

            let next_candidate = pool.candidate_offers.first().cloned();
            let alert = RouterAlert {
                id: Uuid::new_v4().to_string(),
                created_at: now,
                model_id: pool.model_id.clone(),
                model_name: pool.model_name.clone(),
                kind: AlertKind::CacheHitAnomaly {
                    evicted_tag: ev.tag.clone(),
                    evicted_provider_name: ev.provider_name.clone(),
                    trigger_detail: ev.trigger_detail.clone(),
                    observed_cache_rate: ev.observed_cache_rate,
                    expected_cache_rate: ev.expected_cache_rate,
                    tolerance_pp,
                    new_active_order: pool.active_order.clone(),
                    auto_promoted_tag,
                    forwarding_halted: pool.halted.is_some(),
                    next_candidate,
                },
                resolved: false,
                resolution: None,
            };
            created_alerts.push(alert);
        }

        for a in &created_alerts {
            self.push_alert(a.clone());
        }
        created_alerts
    }

    fn push_alert(&mut self, alert: RouterAlert) {
        self.alerts.push_back(alert);
        while self.alerts.len() > 200 {
            self.alerts.pop_front();
        }
    }

    /// Apply a user decision (`AcceptCandidate`, `DismissKeepState`, `RestoreEvictedProvider`,
    /// `ResumeForwarding`) to an alert.
    pub fn apply_alert_action(
        &mut self,
        alert_id: &str,
        action: AlertAction,
        now: DateTime<Utc>,
    ) -> Result<RouterAlert, String> {
        let idx = self
            .alerts
            .iter()
            .position(|a| a.id == alert_id)
            .ok_or_else(|| format!("Alert '{alert_id}' not found"))?;

        let alert_snapshot = self.alerts[idx].clone();
        let model_id = alert_snapshot.model_id.clone();
        let initial_slots = self.config.escalation.initial_pool_size.max(1);

        match (&alert_snapshot.kind, action) {
            (AlertKind::RateLimitEscalation { candidate, .. }, AlertAction::AcceptCandidate) => {
                if let Some(pool) = self.pools.get_mut(&model_id) {
                    let tag = candidate.quote.endpoint.tag.clone();
                    pool.standby_pool.remove(&tag);
                    if !pool.active_order.contains(&tag) {
                        pool.manually_approved_tags.insert(tag);
                        pool.approved_extra_slots += 1;
                        pool.target_pool_size += 1;
                    }
                    pool.recent_error_window.clear();
                    Self::rebuild_pool_lists(pool);
                }
                self.alerts[idx].resolved = true;
                self.alerts[idx].resolution = Some("accepted_candidate".to_string());
            }
            (AlertKind::RateLimitEscalation { .. }, AlertAction::DismissKeepState) => {
                if let Some(pool) = self.pools.get_mut(&model_id) {
                    pool.recent_error_window.clear();
                }
                self.alerts[idx].resolved = true;
                self.alerts[idx].resolution = Some("dismissed".to_string());
            }
            (
                AlertKind::CacheHitAnomaly { evicted_tag, .. },
                AlertAction::RestoreEvictedProvider,
            ) => {
                self.restore_standby_provider(&model_id, evicted_tag, now)?;
                if let Some(pool) = self.pools.get_mut(&model_id) {
                    pool.halted = None;
                }
                self.alerts[idx].resolved = true;
                self.alerts[idx].resolution = Some("restored_evicted_provider".to_string());
            }
            (
                AlertKind::CacheHitAnomaly {
                    next_candidate: Some(cand),
                    ..
                },
                AlertAction::AcceptCandidate,
            ) => {
                if let Some(pool) = self.pools.get_mut(&model_id) {
                    let tag = cand.quote.endpoint.tag.clone();
                    pool.standby_pool.remove(&tag);
                    if !pool.active_order.contains(&tag) {
                        pool.manually_approved_tags.insert(tag);
                        pool.target_pool_size += 1;
                        if pool.target_pool_size > initial_slots + pool.approved_extra_slots {
                            pool.approved_extra_slots += 1;
                        }
                    }
                    pool.halted = None;
                    Self::rebuild_pool_lists(pool);
                }
                self.alerts[idx].resolved = true;
                self.alerts[idx].resolution = Some("promoted_next_candidate".to_string());
            }
            (AlertKind::CacheHitAnomaly { .. }, AlertAction::ResumeForwarding) => {
                if let Some(pool) = self.pools.get_mut(&model_id) {
                    pool.halted = None;
                }
                self.alerts[idx].resolved = true;
                self.alerts[idx].resolution = Some("resumed_forwarding".to_string());
            }
            (_, AlertAction::DismissKeepState) => {
                self.alerts[idx].resolved = true;
                self.alerts[idx].resolution = Some("kept_excluded_in_standby".to_string());
            }
            _ => {
                return Err(format!(
                    "Action {:?} is not applicable to this alert kind",
                    action
                ));
            }
        }

        Ok(self.alerts[idx].clone())
    }

    /// Manually restore a provider from the Standby Pool (`备选库`) back into active routing.
    pub fn restore_standby_provider(
        &mut self,
        model_id: &str,
        provider_tag: &str,
        now: DateTime<Utc>,
    ) -> Result<(), String> {
        let canonical = self.resolve_model_id(model_id);
        let initial_slots = self.config.escalation.initial_pool_size.max(1);
        let in_flight = {
            let pool = self
                .pools
                .get_mut(&canonical)
                .ok_or_else(|| format!("Model '{canonical}' not found"))?;
            let was_standby = pool.standby_pool.remove(provider_tag).is_some();
            if let Some(t) = pool.provider_cache_trackers.get_mut(provider_tag) {
                t.recent_post_first_misses.clear();
                t.consecutive_misses = 0;
            }
            let max_slots = initial_slots + pool.approved_extra_slots;
            if was_standby && pool.target_pool_size < max_slots {
                pool.target_pool_size += 1;
            }
            if pool.in_flight_count > 0 {
                Self::rebuild_pool_lists(pool);
            }
            pool.in_flight_count
        };
        if in_flight == 0 {
            self.refresh_model_pool(&canonical, now);
        }
        Ok(())
    }

    /// Manually move an active/candidate provider into the Standby Pool (`备选库`).
    pub fn manual_exclude_provider(
        &mut self,
        model_id: &str,
        provider_tag: &str,
        now: DateTime<Utc>,
    ) -> Result<(), String> {
        let canonical = self.resolve_model_id(model_id);
        self.refresh_model_pool(&canonical, now);
        let auto_promote = self.config.cache_anomaly.auto_promote_within_budget;
        let pool = self
            .pools
            .get_mut(&canonical)
            .ok_or_else(|| format!("Model '{canonical}' not found"))?;
        let was_active = pool.active_order.iter().any(|t| t == provider_tag);
        let offer = pool
            .all_offers
            .iter()
            .find(|o| o.quote.endpoint.tag == provider_tag)
            .cloned();
        let name = offer
            .as_ref()
            .map(|o| o.quote.endpoint.provider.clone())
            .unwrap_or_else(|| provider_tag.to_string());
        pool.manually_approved_tags.remove(provider_tag);
        pool.standby_pool.insert(
            provider_tag.to_string(),
            StandbyEntry {
                tag: provider_tag.to_string(),
                provider_name: name,
                reason: StandbyReason::ManualExclusion,
                evicted_at: now,
                last_offer: offer,
            },
        );
        if !auto_promote && was_active {
            pool.target_pool_size = pool.target_pool_size.saturating_sub(1);
        }
        Self::rebuild_pool_lists(pool);
        Ok(())
    }

    /// Manually add/promote a specific candidate provider tag into `active_order`.
    pub fn manual_promote_provider(
        &mut self,
        model_id: &str,
        provider_tag: &str,
        now: DateTime<Utc>,
    ) -> Result<(), String> {
        let canonical = self.resolve_model_id(model_id);
        self.refresh_model_pool(&canonical, now);
        let pool = self
            .pools
            .get_mut(&canonical)
            .ok_or_else(|| format!("Model '{canonical}' not found"))?;
        pool.standby_pool.remove(provider_tag);
        if !pool.active_order.iter().any(|t| t == provider_tag) {
            pool.manually_approved_tags.insert(provider_tag.to_string());
            pool.approved_extra_slots += 1;
            pool.target_pool_size += 1;
        }
        Self::rebuild_pool_lists(pool);
        Ok(())
    }

    /// Clear a circuit-breaker halt on `model_id`.
    pub fn resume_halted_model(&mut self, model_id: &str) -> Result<(), String> {
        let canonical = self.resolve_model_id(model_id);
        let pool = self
            .pools
            .get_mut(&canonical)
            .ok_or_else(|| format!("Model '{canonical}' not found"))?;
        pool.halted = None;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ModelBudgetConfig;
    use crate::model::{EndpointEntry, PrivacyPolicy, TokenRates};

    fn make_ep(provider: &str, tag: &str, inp: f64, cached: f64, out: f64) -> EndpointEntry {
        EndpointEntry {
            provider: provider.to_string(),
            tag: tag.to_string(),
            tier: None,
            rates: TokenRates(inp, Some(cached), out),
            write: None,
            status: Some(0),
            quantization: Some("fp8".to_string()),
            privacy: PrivacyPolicy::Private,
            endpoint_id: None,
            cache_hit_rate: Some(0.95),
            stream_cancellation: Some(true),
            throughput: None,
            schedule: None,
        }
    }

    fn four_provider_model() -> ModelEntry {
        ModelEntry {
            id: "deepseek/deepseek-v4".to_string(),
            name: "DeepSeek V4".to_string(),
            rank: Some(1),
            volume: Some("90T".to_string()),
            endpoints: vec![
                make_ep("Alpha", "alpha/fp8", 0.10, 0.01, 0.40),
                make_ep("Beta", "beta/fp8", 0.20, 0.02, 0.60),
                make_ep("Gamma", "gamma/fp8", 0.30, 0.03, 0.80),
                make_ep("Delta", "delta/fp8", 0.50, 0.05, 1.20),
            ],
        }
    }

    #[test]
    fn initial_pool_and_429_escalation_chain() {
        let now = Utc::now();
        let mut engine = RouterEngine::new(RouterConfig::default());
        engine.update_catalog(vec![four_provider_model()], now);

        // Initial dispatch uses [lowest, 2nd-lowest]
        let plan = engine.prepare_dispatch("deepseek/deepseek-v4", "sess-1", now);
        let ticket = match plan {
            DispatchPlan::ForwardWithOrder { order, ticket, .. } => {
                assert_eq!(order, vec!["alpha/fp8", "beta/fp8"]);
                ticket
            }
            other => panic!("unexpected plan: {other:?}"),
        };

        // 1st 429 triggers 1/5 default threshold -> pops up 3rd-lowest (gamma/fp8)
        let alerts = engine.complete_request(
            &ticket,
            &CompletedRequestReport {
                http_status: 429,
                ..Default::default()
            },
            now,
        );
        assert_eq!(alerts.len(), 1);
        match &alerts[0].kind {
            AlertKind::RateLimitEscalation {
                candidate_rank,
                candidate,
                ..
            } => {
                assert_eq!(*candidate_rank, 3);
                assert_eq!(candidate.quote.endpoint.tag, "gamma/fp8");
            }
            other => panic!("expected RateLimitEscalation, got {other:?}"),
        }

        // User accepts adding 3rd-lowest
        engine
            .apply_alert_action(&alerts[0].id, AlertAction::AcceptCandidate, now)
            .unwrap();

        let plan2 = engine.prepare_dispatch("deepseek/deepseek-v4", "sess-1", now);
        let ticket2 = match plan2 {
            DispatchPlan::ForwardWithOrder { order, ticket, .. } => {
                assert_eq!(order, vec!["alpha/fp8", "beta/fp8", "gamma/fp8"]);
                ticket
            }
            other => panic!("unexpected plan: {other:?}"),
        };

        // Another 429 on expanded pool triggers 4th-lowest (delta/fp8).
        let alerts2 = engine.complete_request(
            &ticket2,
            &CompletedRequestReport {
                http_status: 429,
                ..Default::default()
            },
            now,
        );
        assert_eq!(alerts2.len(), 1);
        match &alerts2[0].kind {
            AlertKind::RateLimitEscalation {
                candidate_rank,
                candidate,
                ..
            } => {
                assert_eq!(*candidate_rank, 4);
                assert_eq!(candidate.quote.endpoint.tag, "delta/fp8");
            }
            other => panic!("expected 4th provider escalation, got {other:?}"),
        }
    }

    #[test]
    fn cache_anomaly_waits_for_in_flight_drain_and_supports_auto_promote_and_halt() {
        let now = Utc::now();
        let mut cfg = RouterConfig::default();
        cfg.cache_anomaly.auto_promote_within_budget = true;
        cfg.budgets.models.insert(
            "deepseek/deepseek-v4".to_string(),
            ModelBudgetConfig {
                // gamma/fp8 MPI est = 0.30*0.05 + 0.03*0.95 + 0.80*0.03 = 0.015 + 0.0285 + 0.024 = 0.0675
                // per 1M total = 0.0675 / 1.03 = 0.06553 -> within $0.08 cap.
                // delta/fp8 MPI est = 0.50*0.05 + 0.05*0.95 + 1.20*0.03 = 0.025 + 0.0475 + 0.036 = 0.1085 -> exceeds $0.08 cap.
                default_max_usd_per_1m: Some(0.08),
                ..Default::default()
            },
        );
        let mut engine = RouterEngine::new(cfg);
        engine.update_catalog(vec![four_provider_model()], now);

        // Turn 1 of session `s1`: cache miss (0 cached) is excluded from anomaly checks.
        let t1 = match engine.prepare_dispatch("deepseek/deepseek-v4", "s1", now) {
            DispatchPlan::ForwardWithOrder { ticket, .. } => ticket,
            _ => unreachable!(),
        };
        let a1 = engine.complete_request(
            &t1,
            &CompletedRequestReport {
                http_status: 200,
                served_provider: Some("Alpha".to_string()),
                total_input_tokens: 4000,
                cached_input_tokens: 0,
                output_tokens: 120,
                ..Default::default()
            },
            now,
        );
        assert!(
            a1.is_empty(),
            "first request in session must not trigger anomaly"
        );

        // Launch two concurrent requests (t2 and t3) in flight at the same time.
        let t2 = match engine.prepare_dispatch("deepseek/deepseek-v4", "s1", now) {
            DispatchPlan::ForwardWithOrder { ticket, .. } => ticket,
            _ => unreachable!(),
        };
        let t3 = match engine.prepare_dispatch("deepseek/deepseek-v4", "s1", now) {
            DispatchPlan::ForwardWithOrder { ticket, .. } => ticket,
            _ => unreachable!(),
        };

        // t2 finishes with 0% cache hit on Alpha while t3 is still in flight:
        // eviction is deferred until t3 completes.
        let a2 = engine.complete_request(
            &t2,
            &CompletedRequestReport {
                http_status: 200,
                served_provider: Some("Alpha".to_string()),
                total_input_tokens: 5000,
                cached_input_tokens: 0,
                output_tokens: 150,
                ..Default::default()
            },
            now,
        );
        assert!(
            a2.is_empty(),
            "must wait for in-flight t3 to finish before evicting"
        );
        assert_eq!(
            engine.pools["deepseek/deepseek-v4"].active_order,
            vec!["alpha/fp8", "beta/fp8"]
        );

        // Now t3 completes -> in_flight drops to 0 -> Alpha moves to Standby,
        // and Gamma (within $0.08 budget cap) auto-promotes into `active_order`.
        let a3 = engine.complete_request(
            &t3,
            &CompletedRequestReport {
                http_status: 200,
                served_provider: Some("Alpha".to_string()),
                total_input_tokens: 5000,
                cached_input_tokens: 4800,
                output_tokens: 150,
                ..Default::default()
            },
            now,
        );
        assert_eq!(a3.len(), 1);
        let pool = &engine.pools["deepseek/deepseek-v4"];
        assert!(pool.standby_pool.contains_key("alpha/fp8"));
        assert_eq!(pool.active_order, vec!["beta/fp8", "gamma/fp8"]);

        // Test manual restore from alert.
        engine
            .apply_alert_action(&a3[0].id, AlertAction::RestoreEvictedProvider, now)
            .unwrap();
        let pool_after = &engine.pools["deepseek/deepseek-v4"];
        assert!(!pool_after.standby_pool.contains_key("alpha/fp8"));
        assert_eq!(pool_after.active_order[0], "alpha/fp8");
    }

    #[test]
    fn standby_eviction_without_auto_promote_persists_and_chains_responses_sessions() {
        let now = Utc::now();
        let mut engine = RouterEngine::new(RouterConfig::default()); // auto_promote_within_budget = false
        engine.update_catalog(vec![four_provider_model()], now);

        // Turn 1 of OpenAI `/v1/responses` (no `previous_response_id`) returns `id = "resp_turn1"`.
        let t1 = match engine.prepare_dispatch_with_chain(
            "deepseek/deepseek-v4",
            "cmr-sess-initial",
            None,
            now,
        ) {
            DispatchPlan::ForwardWithOrder { ticket, .. } => ticket,
            _ => unreachable!(),
        };
        assert_eq!(t1.session_id, "cmr-sess-initial");
        engine.complete_request(
            &t1,
            &CompletedRequestReport {
                http_status: 200,
                response_id: Some("resp_turn1".to_string()),
                served_provider: Some("Alpha".to_string()),
                total_input_tokens: 4000,
                cached_input_tokens: 0,
                output_tokens: 100,
                ..Default::default()
            },
            now,
        );

        // Turn 2 passes `previous_response_id = Some("resp_turn1")` with a different fallback hash:
        // must link back to `"cmr-sess-initial"` and detect the post-turn-1 cache miss on Alpha.
        let t2 = match engine.prepare_dispatch_with_chain(
            "deepseek/deepseek-v4",
            "cmr-sess-different-turn2-hash",
            Some("resp_turn1"),
            now,
        ) {
            DispatchPlan::ForwardWithOrder { ticket, .. } => ticket,
            _ => unreachable!(),
        };
        assert_eq!(t2.session_id, "cmr-sess-initial");
        let alerts = engine.complete_request(
            &t2,
            &CompletedRequestReport {
                http_status: 200,
                response_id: Some("resp_turn2".to_string()),
                served_provider: Some("Alpha".to_string()),
                total_input_tokens: 5000,
                cached_input_tokens: 0,
                output_tokens: 120,
                ..Default::default()
            },
            now,
        );
        assert_eq!(alerts.len(), 1);
        assert_eq!(
            engine.pools["deepseek/deepseek-v4"].active_order,
            vec!["beta/fp8"]
        );

        // Subsequent dispatches must NOT silently auto-promote `gamma/fp8` while `auto_promote_within_budget` is false.
        let plan3 = engine.prepare_dispatch_with_chain(
            "deepseek/deepseek-v4",
            "cmr-sess-turn3-hash",
            Some("resp_turn2"),
            now,
        );
        match plan3 {
            DispatchPlan::ForwardWithOrder { order, ticket, .. } => {
                assert_eq!(order, vec!["beta/fp8"]);
                assert_eq!(ticket.session_id, "cmr-sess-initial");
            }
            other => panic!("expected ForwardWithOrder, got {other:?}"),
        }
    }

    #[test]
    fn large_tool_output_growth_does_not_false_evict_healthy_prefix_cache() {
        let now = Utc::now();
        let mut engine = RouterEngine::new(RouterConfig::default());
        engine.update_catalog(vec![four_provider_model()], now);

        // Step 1: 9,943 input tokens + 92 output tokens -> 10,035 cacheable context watermark.
        let t1 = match engine.prepare_dispatch("deepseek/deepseek-v4", "dsh-sess", now) {
            DispatchPlan::ForwardWithOrder { ticket, .. } => ticket,
            _ => unreachable!(),
        };
        assert!(engine
            .complete_request(
                &t1,
                &CompletedRequestReport {
                    http_status: 200,
                    served_provider: Some("Alpha".to_string()),
                    total_input_tokens: 9_943,
                    cached_input_tokens: 0,
                    output_tokens: 92,
                    ..Default::default()
                },
                now,
            )
            .is_empty());

        // Step 2: Agent reads a 20KB file (`total_input = 28,945`), hitting 9,984 / 10,035 (99.5%)
        // of the previously sent prefix. Must NOT false-evict Alpha!
        let t2 = match engine.prepare_dispatch("deepseek/deepseek-v4", "dsh-sess", now) {
            DispatchPlan::ForwardWithOrder { ticket, .. } => ticket,
            _ => unreachable!(),
        };
        let a2 = engine.complete_request(
            &t2,
            &CompletedRequestReport {
                http_status: 200,
                served_provider: Some("Alpha".to_string()),
                total_input_tokens: 28_945,
                cached_input_tokens: 9_984,
                output_tokens: 414,
                ..Default::default()
            },
            now,
        );
        assert!(
            a2.is_empty(),
            "99.5% hit on cache-eligible prefix must not trigger false eviction when new tool output is appended"
        );
        assert!(!engine.pools["deepseek/deepseek-v4"]
            .standby_pool
            .contains_key("alpha/fp8"));

        // Step 3: Now watermark is 29,359 tokens. If Alpha suddenly drops to 5,000 / 29,359 (17.0%)
        // on the next turn, it MUST be evicted as a genuine cache shortfall.
        let t3 = match engine.prepare_dispatch("deepseek/deepseek-v4", "dsh-sess", now) {
            DispatchPlan::ForwardWithOrder { ticket, .. } => ticket,
            _ => unreachable!(),
        };
        let a3 = engine.complete_request(
            &t3,
            &CompletedRequestReport {
                http_status: 200,
                served_provider: Some("Alpha".to_string()),
                total_input_tokens: 29_600,
                cached_input_tokens: 5_000,
                output_tokens: 200,
                ..Default::default()
            },
            now,
        );
        assert_eq!(a3.len(), 1);
        assert!(engine.pools["deepseek/deepseek-v4"]
            .standby_pool
            .contains_key("alpha/fp8"));
    }
}
