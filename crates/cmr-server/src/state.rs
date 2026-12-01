//! Shared server state, tiered OpenRouter synchronization, persistence helpers,
//! and RAII in-flight request drain guard.

use std::collections::{BTreeSet, HashMap};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use cmr_core::config::RouterConfig;
use cmr_core::model::CatalogSnapshot;
use cmr_core::router_state::{CompletedRequestReport, RequestTicket, RouterAlert, RouterEngine};
use cmr_harnesses::{scan_all_harnesses, HarnessScanReport};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::sync::broadcast;
use tracing::{debug, info, warn};

use crate::catalog_sync::{
    fetch_openrouter_model_index, fetch_openrouter_model_on_demand, fetch_openrouter_models_batch,
    fetch_popular_seed_slugs, ModelIndexEntry, ModelIndexSnapshot,
};
use crate::notifier::dispatch_alerts;

/// Real-time events pushed over `GET /api/admin/events` (SSE) to the Web UI & DSH plugin.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum AdminEvent {
    AlertCreated {
        alert: RouterAlert,
    },
    AlertUpdated {
        alert: RouterAlert,
    },
    PoolsChanged,
    ConfigUpdated,
    WorkloadsUpdated {
        total_records: u64,
    },
    RequestCompleted {
        model: String,
        provider: Option<String>,
        status: u16,
        input_tokens: u64,
        cached_tokens: u64,
        output_tokens: u64,
    },
}

/// Shared application state across Axum handlers and background tasks.
pub struct AppState {
    pub engine: RwLock<RouterEngine>,
    pub model_index: RwLock<ModelIndexSnapshot>,
    pub endpoint_refreshed_at: RwLock<HashMap<String, DateTime<Utc>>>,
    pub last_scan_report: RwLock<HarnessScanReport>,
    pub catalog_meta: RwLock<(String, String, String)>, // (source_tag, pricing_date, refreshed_at)
    pub http_client: Client,
    pub events_tx: broadcast::Sender<AdminEvent>,
    pub data_dir: PathBuf,
    pub config_path: Option<PathBuf>,
    pub ledger_lock: Mutex<()>,
    pub listen_url_hint: String,
}

impl AppState {
    pub fn new(config: RouterConfig, config_path: Option<PathBuf>) -> Result<Arc<Self>> {
        let data_dir = resolve_data_dir(&config);
        fs::create_dir_all(&data_dir).with_context(|| {
            format!(
                "Failed to create router data directory {}",
                data_dir.display()
            )
        })?;

        let http_client = Client::builder()
            .pool_idle_timeout(std::time::Duration::from_secs(90))
            .connect_timeout(std::time::Duration::from_secs(15))
            .build()
            .context("Failed to construct upstream HTTP client")?;

        let (events_tx, _) = broadcast::channel(256);
        let listen_url_hint = format!("http://{}", config.server.listen_addr);

        let mut engine = RouterEngine::new(config);

        // Restore cached OpenRouter model index from disk if available.
        let cached_index = fs::read_to_string(data_dir.join("model_index.json"))
            .ok()
            .and_then(|raw| serde_json::from_str::<ModelIndexSnapshot>(&raw).ok())
            .unwrap_or_default();

        // Restore cached hydrated model endpoints snapshot from disk for instant cold start.
        let mut meta_tuple = (String::new(), String::new(), String::new());
        let mut restored_timestamps = HashMap::new();
        let cached_snap_path = data_dir.join("catalog_snapshot.json");
        if let Ok(raw) = fs::read_to_string(&cached_snap_path) {
            if let Ok(snap) = serde_json::from_str::<CatalogSnapshot>(&raw) {
                meta_tuple = (
                    snap.week_through.clone(),
                    snap.pricing_date.clone(),
                    snap.refreshed_at.clone(),
                );
                if let Ok(parsed_ts) = DateTime::parse_from_rfc3339(&snap.refreshed_at) {
                    let ts_utc = parsed_ts.with_timezone(&Utc);
                    for m in &snap.models {
                        restored_timestamps.insert(m.id.clone(), ts_utc);
                    }
                }
                engine.update_catalog(snap.models, Utc::now());
            }
        }

        Ok(Arc::new(Self {
            engine: RwLock::new(engine),
            model_index: RwLock::new(cached_index),
            endpoint_refreshed_at: RwLock::new(restored_timestamps),
            last_scan_report: RwLock::new(HarnessScanReport::default()),
            catalog_meta: RwLock::new(meta_tuple),
            http_client,
            events_tx,
            data_dir,
            config_path,
            ledger_lock: Mutex::new(()),
            listen_url_hint,
        }))
    }

    pub fn ledger_path(&self) -> PathBuf {
        self.data_dir.join("usage_ledger.jsonl")
    }

    fn read_openrouter_cfg(&self) -> Result<(String, u64, u64)> {
        let eng = self
            .engine
            .read()
            .map_err(|_| anyhow::anyhow!("lock poisoned"))?;
        let s = &eng.config().server;
        Ok((
            s.openrouter_base_url.clone(),
            s.catalog_refresh_secs.max(60),
            s.model_index_refresh_secs.max(300),
        ))
    }

    /// Ensure the global OpenRouter `/models` directory is cached and within TTL.
    pub async fn ensure_model_index(&self, force: bool) -> Result<usize> {
        let (base_url, _, index_ttl_secs) = self.read_openrouter_cfg()?;
        let now = Utc::now();

        if !force {
            if let Ok(idx) = self.model_index.read() {
                if !idx.models.is_empty() {
                    if let Ok(ts) = DateTime::parse_from_rfc3339(&idx.refreshed_at) {
                        let age = now
                            .signed_duration_since(ts.with_timezone(&Utc))
                            .num_seconds();
                        if age >= 0 && (age as u64) < index_ttl_secs {
                            return Ok(idx.models.len());
                        }
                    }
                }
            }
        }

        let models = fetch_openrouter_model_index(&self.http_client, &base_url).await?;
        let count = models.len();
        let snap = ModelIndexSnapshot {
            refreshed_at: now.to_rfc3339(),
            models,
        };
        if let Ok(serialized) = serde_json::to_string(&snap) {
            let _ = fs::write(self.data_dir.join("model_index.json"), serialized);
        }
        if let Ok(mut guard) = self.model_index.write() {
            *guard = snap;
        }
        debug!(models = count, "Synchronized OpenRouter /models index");
        Ok(count)
    }

    /// Snapshot of currently cached OpenRouter `/models` directory entries.
    pub fn model_index_entries(&self) -> Vec<ModelIndexEntry> {
        self.model_index
            .read()
            .map(|idx| idx.models.clone())
            .unwrap_or_default()
    }

    /// Refresh OpenRouter provider quotes and endpoint metadata for the active model set:
    /// models observed in local harnesses, models configured in budgets/aliases/overrides,
    /// and models already hydrated in memory (seeding top weekly OpenRouter models on cold start).
    pub async fn refresh_catalog(&self) -> Result<usize> {
        let (base_url, _, _) = self.read_openrouter_cfg()?;

        if let Err(err) = self.ensure_model_index(false).await {
            debug!("OpenRouter /models index refresh skipped or failed: {err}");
        }

        let index_entries = self.model_index_entries();
        let mut active_ids = self.collect_active_model_ids(&index_entries)?;

        if active_ids.is_empty() && !index_entries.is_empty() {
            let seeds =
                fetch_popular_seed_slugs(&self.http_client, &base_url, &index_entries, 12).await;
            if seeds.is_empty() {
                for m in index_entries.iter().take(8) {
                    active_ids.insert(m.id.clone());
                }
            } else {
                active_ids.extend(seeds);
            }
        }

        let target_vec: Vec<String> = active_ids.into_iter().collect();
        if !target_vec.is_empty() {
            let fetched =
                fetch_openrouter_models_batch(&self.http_client, &base_url, &target_vec).await;
            if fetched.is_empty() && self.hydrated_model_count() == 0 {
                anyhow::bail!("OpenRouter returned no endpoint data for active models");
            }
            self.apply_hydrated_models(fetched);
        }

        Ok(self.hydrated_model_count())
    }

    /// Ensure a single requested model has live OpenRouter endpoints loaded:
    /// - If unknown, fetches synchronously before routing so the first request still gets optimal `provider.order`.
    /// - If already loaded and fresh, returns immediately with zero network overhead.
    /// - If loaded but older than `catalog_refresh_secs`, triggers a non-blocking background refresh.
    pub async fn ensure_model_hydrated(self: &Arc<Self>, raw_model: &str) -> Result<bool> {
        let (base_url, ttl_secs, _) = self.read_openrouter_cfg()?;
        let (canonical, already_known) = {
            let eng = self
                .engine
                .read()
                .map_err(|_| anyhow::anyhow!("lock poisoned"))?;
            let c = eng.resolve_model_id(raw_model);
            let known = eng.has_model(&c);
            (c, known)
        };

        if !canonical.contains('/') {
            return Ok(already_known);
        }

        let now = Utc::now();
        let is_fresh = self
            .endpoint_refreshed_at
            .read()
            .ok()
            .and_then(|m| m.get(&canonical).copied())
            .is_some_and(|ts| {
                let age = now.signed_duration_since(ts).num_seconds();
                age >= 0 && (age as u64) < ttl_secs
            });

        if already_known {
            if !is_fresh {
                self.spawn_background_model_refresh(canonical);
            }
            return Ok(true);
        }

        match fetch_openrouter_model_on_demand(&self.http_client, &base_url, &canonical).await? {
            Some(entry) => {
                debug!(
                    model = %entry.id,
                    endpoints = entry.endpoints.len(),
                    "Hydrated model endpoints directly from OpenRouter"
                );
                self.apply_hydrated_models(vec![entry]);
                Ok(true)
            }
            None => Ok(false),
        }
    }

    /// Spawn an asynchronous single-model refresh (used on TTL expiry or upstream 404/400).
    pub fn spawn_background_model_refresh(self: &Arc<Self>, canonical_model: String) {
        let state = Arc::clone(self);
        tokio::spawn(async move {
            let Ok((base_url, _, _)) = state.read_openrouter_cfg() else {
                return;
            };
            if let Ok(Some(entry)) =
                fetch_openrouter_model_on_demand(&state.http_client, &base_url, &canonical_model)
                    .await
            {
                state.apply_hydrated_models(vec![entry]);
            }
        });
    }

    /// Hydrate up to `limit` models matching `query` from the OpenRouter `/models` directory
    /// (or exact `author/slug`), used by `cheapest-model-router rank <query>` and the Web UI.
    pub async fn hydrate_matching_models(&self, query: &str, limit: usize) -> Result<usize> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return self.refresh_catalog().await;
        }
        let (base_url, _, _) = self.read_openrouter_cfg()?;
        let _ = self.ensure_model_index(false).await;
        let q_lower = trimmed.to_ascii_lowercase();

        let include_batch = q_lower.contains(":batch");
        let mut candidates: Vec<String> = self
            .model_index_entries()
            .into_iter()
            .filter(|m| include_batch || !m.id.ends_with(":batch"))
            .filter(|m| {
                m.id.to_ascii_lowercase().contains(&q_lower)
                    || m.name.to_ascii_lowercase().contains(&q_lower)
            })
            .take(limit)
            .map(|m| m.id)
            .collect();

        if candidates.is_empty() && trimmed.contains('/') {
            candidates.push(trimmed.to_string());
        }

        let force_single = candidates.len() == 1;
        let to_fetch: Vec<String> = {
            let Ok(eng) = self.engine.read() else {
                return Ok(0);
            };
            candidates
                .into_iter()
                .filter(|id| force_single || !eng.has_model(id))
                .collect()
        };

        if !to_fetch.is_empty() {
            let fetched =
                fetch_openrouter_models_batch(&self.http_client, &base_url, &to_fetch).await;
            let count = fetched.len();
            self.apply_hydrated_models(fetched);
            return Ok(count);
        }
        Ok(0)
    }

    fn hydrated_model_count(&self) -> usize {
        self.engine
            .read()
            .map(|e| e.catalog_models().len())
            .unwrap_or(0)
    }

    fn collect_active_model_ids(
        &self,
        index_entries: &[ModelIndexEntry],
    ) -> Result<BTreeSet<String>> {
        let known_index_set: BTreeSet<&str> = index_entries.iter().map(|m| m.id.as_str()).collect();
        let eng = self
            .engine
            .read()
            .map_err(|_| anyhow::anyhow!("lock poisoned"))?;

        let mut ids = BTreeSet::new();
        for m in eng.catalog_models() {
            ids.insert(m.id.clone());
        }
        for w_id in eng.workloads().keys() {
            let resolved = eng.resolve_model_id(w_id);
            if resolved.contains('/')
                && (known_index_set.is_empty() || known_index_set.contains(resolved.as_str()))
            {
                ids.insert(resolved);
            }
        }
        let cfg = eng.config();
        for k in cfg.budgets.models.keys() {
            if k.contains('/') {
                ids.insert(k.clone());
            }
        }
        for k in cfg.workload.manual_model_workloads.keys() {
            if k.contains('/') {
                ids.insert(k.clone());
            }
        }
        for v in cfg.workload.model_aliases.values() {
            if v.contains('/') {
                ids.insert(v.clone());
            }
        }
        Ok(ids)
    }

    fn apply_hydrated_models(&self, entries: Vec<cmr_core::model::ModelEntry>) {
        if entries.is_empty() {
            return;
        }
        let now = Utc::now();
        if let Ok(mut ts_map) = self.endpoint_refreshed_at.write() {
            for e in &entries {
                ts_map.insert(e.id.clone(), now);
            }
        }
        let snapshot_opt = if let Ok(mut eng) = self.engine.write() {
            eng.update_catalog(entries, now);
            let all_models: Vec<_> = eng.catalog_models().into_iter().cloned().collect();
            Some(CatalogSnapshot {
                week_through: "openrouter-live".to_string(),
                pricing_date: now.format("%Y-%m-%d").to_string(),
                refreshed_at: now.to_rfc3339(),
                models: all_models,
            })
        } else {
            None
        };

        if let Some(snap) = snapshot_opt {
            if let Ok(mut meta) = self.catalog_meta.write() {
                *meta = (
                    snap.week_through.clone(),
                    snap.pricing_date.clone(),
                    snap.refreshed_at.clone(),
                );
            }
            if let Ok(serialized) = serde_json::to_string(&snap) {
                let _ = fs::write(self.data_dir.join("catalog_snapshot.json"), serialized);
            }
            info!(
                models = snap.models.len(),
                "Updated active OpenRouter endpoint quotes"
            );
        }
        let _ = self.events_tx.send(AdminEvent::PoolsChanged);
    }

    /// Scan local harnesses (`claude_code`, `codex`, `deepseek_harness`, `cline`, `roo_code`,
    /// `kilo_code`, `pi_agent`, `goose`, `continue_dev`, `aider`, `router_ledger`) and update `(r, c)`.
    pub fn refresh_harness_workloads(&self) -> HarnessScanReport {
        let mut known_set: BTreeSet<String> = self
            .model_index_entries()
            .into_iter()
            .map(|m| m.id)
            .collect();
        let w_cfg = match self.engine.read() {
            Ok(eng) => {
                for m in eng.catalog_models() {
                    known_set.insert(m.id.clone());
                }
                eng.config().workload.clone()
            }
            Err(_) => return HarnessScanReport::default(),
        };
        let known_ids: Vec<String> = known_set.into_iter().collect();
        let now = Utc::now();
        let ledger = self.ledger_path();
        let report = scan_all_harnesses(&w_cfg, &known_ids, Some(&ledger), now);
        let total_records = report.total_records;
        if let Ok(mut eng) = self.engine.write() {
            eng.update_workloads(report.by_model.clone(), now);
        }
        if let Ok(mut last) = self.last_scan_report.write() {
            *last = report.clone();
        }
        let _ = self
            .events_tx
            .send(AdminEvent::WorkloadsUpdated { total_records });
        let _ = self.events_tx.send(AdminEvent::PoolsChanged);
        report
    }

    /// Append a completed request's token usage to `usage_ledger.jsonl`.
    pub fn append_ledger_entry(&self, entry: &LedgerEntry<'_>) {
        if entry.total_input_tokens == 0 && entry.output_tokens == 0 {
            return;
        }
        let line = json!({
            "timestamp": Utc::now().to_rfc3339(),
            "source": entry.source,
            "model": entry.model,
            "provider": entry.provider,
            "session_id": entry.session_id,
            "total_input_tokens": entry.total_input_tokens,
            "cached_input_tokens": entry.cached_input_tokens,
            "cache_write_tokens": entry.cache_write_tokens,
            "output_tokens": entry.output_tokens,
        });
        let Ok(_guard) = self.ledger_lock.lock() else {
            return;
        };
        if let Ok(mut f) = OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.ledger_path())
        {
            let _ = writeln!(f, "{line}");
        }
    }

    /// Persist `RouterConfig` to TOML disk file if `config_path` is set (or `<data_dir>/config.toml`).
    pub fn save_config_to_disk(&self, config: &RouterConfig) {
        let target = self
            .config_path
            .clone()
            .unwrap_or_else(|| self.data_dir.join("config.toml"));
        match toml::to_string_pretty(config) {
            Ok(toml_text) => {
                if let Err(e) = fs::write(&target, toml_text) {
                    warn!("Failed to persist config to {}: {e}", target.display());
                }
            }
            Err(e) => warn!("Failed to serialize config to TOML: {e}"),
        }
    }
}

pub fn resolve_data_dir(config: &RouterConfig) -> PathBuf {
    if let Some(custom) = &config.server.data_dir {
        return custom.clone();
    }
    if let Ok(env_dir) = std::env::var("CMR_DATA_DIR") {
        if !env_dir.trim().is_empty() {
            return PathBuf::from(env_dir.trim());
        }
    }
    dirs::home_dir()
        .unwrap_or_else(|| Path::new(".").to_path_buf())
        .join(".cheapest-model-router")
}

/// Structured record appended to `usage_ledger.jsonl`.
pub struct LedgerEntry<'a> {
    pub source: &'a str,
    pub model: &'a str,
    pub provider: Option<&'a str>,
    pub session_id: &'a str,
    pub total_input_tokens: u64,
    pub cached_input_tokens: u64,
    pub cache_write_tokens: u64,
    pub output_tokens: u64,
}

/// RAII guard ensuring `in_flight_count` is always decremented, even if a streaming client
/// disconnects abruptly or a Tokio future is cancelled mid-stream.
pub struct InFlightGuard {
    state: Arc<AppState>,
    ticket: Option<RequestTicket>,
}

impl InFlightGuard {
    pub fn new(state: Arc<AppState>, ticket: RequestTicket) -> Self {
        Self {
            state,
            ticket: Some(ticket),
        }
    }

    /// Borrow the active [`RequestTicket`].
    pub fn ticket(&self) -> &RequestTicket {
        self.ticket.as_ref().expect("ticket active before settle")
    }

    /// Explicitly settle the request with a [`CompletedRequestReport`], persist usage ledger,
    /// and dispatch any resulting 429 or cache-anomaly alerts.
    pub fn settle(mut self, report: CompletedRequestReport) {
        let Some(ticket) = self.ticket.take() else {
            return;
        };
        if report.http_status < 400 && !report.client_cancelled && report.total_input_tokens > 0 {
            self.state.append_ledger_entry(&LedgerEntry {
                source: "proxy",
                model: &ticket.canonical_model,
                provider: report.served_provider.as_deref(),
                session_id: &ticket.session_id,
                total_input_tokens: report.total_input_tokens,
                cached_input_tokens: report.cached_input_tokens,
                cache_write_tokens: report.cache_write_tokens,
                output_tokens: report.output_tokens,
            });
        }
        let alerts = match self.state.engine.write() {
            Ok(mut eng) => eng.complete_request(&ticket, &report, Utc::now()),
            Err(_) => Vec::new(),
        };
        let _ = self.state.events_tx.send(AdminEvent::RequestCompleted {
            model: ticket.canonical_model.clone(),
            provider: report.served_provider.clone(),
            status: report.http_status,
            input_tokens: report.total_input_tokens,
            cached_tokens: report.cached_input_tokens,
            output_tokens: report.output_tokens,
        });
        if !alerts.is_empty() {
            let _ = self.state.events_tx.send(AdminEvent::PoolsChanged);
            dispatch_alerts(&self.state, alerts);
        }
    }
}

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        if let Some(ticket) = self.ticket.take() {
            // Dropped without explicit `settle()` -> client cancelled or upstream connection aborted.
            let alerts = match self.state.engine.write() {
                Ok(mut eng) => eng.release_ticket_without_outcome(&ticket, Utc::now()),
                Err(_) => Vec::new(),
            };
            if !alerts.is_empty() {
                let _ = self.state.events_tx.send(AdminEvent::PoolsChanged);
                dispatch_alerts(&self.state, alerts);
            }
        }
    }
}
