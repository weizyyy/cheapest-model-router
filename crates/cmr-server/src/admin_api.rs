//! Control-plane REST API, real-time SSE event stream, and embedded bilingual Web UI
//! for `cheapest-model-router`.

use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;

use axum::{
    extract::{Path, State},
    http::{header, StatusCode},
    response::{
        sse::{Event, KeepAlive, Sse},
        IntoResponse, Response,
    },
    Json,
};
use chrono::Utc;
use cmr_core::{
    config::RouterConfig,
    pricing::{eligible_endpoints, periods_for},
    router_state::{AlertAction, ExternalUsageSample},
};
use serde::Deserialize;
use serde_json::json;
use tokio_stream::{wrappers::BroadcastStream, StreamExt};

use crate::state::{AdminEvent, AppState};

const INDEX_HTML: &str = include_str!("../assets/index.html");
const STYLES_CSS: &str = include_str!("../assets/styles.css");
const APP_JS: &str = include_str!("../assets/app.js");

pub async fn serve_index_html() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
        INDEX_HTML,
    )
}

pub async fn serve_styles_css() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/css; charset=utf-8")],
        STYLES_CSS,
    )
}

pub async fn serve_app_js() -> impl IntoResponse {
    (
        [(
            header::CONTENT_TYPE,
            "application/javascript; charset=utf-8",
        )],
        APP_JS,
    )
}

pub async fn healthz(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let (models, unresolved_alerts) = match state.engine.read() {
        Ok(eng) => (
            eng.catalog_models().len(),
            eng.alerts().iter().filter(|a| !a.resolved).count(),
        ),
        Err(_) => (0, 0),
    };
    Json(json!({
        "status": "ok",
        "service": "cheapest-model-router",
        "version": env!("CARGO_PKG_VERSION"),
        "catalogModels": models,
        "unresolvedAlerts": unresolved_alerts,
    }))
}

/// Complete dashboard state snapshot (`GET /api/admin/status`).
pub async fn get_status(State(state): State<Arc<AppState>>) -> Response {
    let now = Utc::now();
    let (week_through, pricing_date, refreshed_at) = state
        .catalog_meta
        .read()
        .map(|m| m.clone())
        .unwrap_or_default();
    let scan_report = state
        .last_scan_report
        .read()
        .map(|r| r.clone())
        .unwrap_or_default();

    let Ok(mut eng) = state.engine.write() else {
        return (StatusCode::INTERNAL_SERVER_ERROR, "lock poisoned").into_response();
    };
    let mut safe_cfg = eng.config().clone();
    // Redact raw API keys from administrative status JSON responses.
    let has_configured_key = safe_cfg
        .server
        .openrouter_api_key
        .as_deref()
        .is_some_and(|k| !k.trim().is_empty())
        || std::env::var("OPENROUTER_API_KEY")
            .ok()
            .is_some_and(|k| !k.trim().is_empty());
    safe_cfg.server.openrouter_api_key = None;

    let pools = eng.all_pools_snapshot(now);
    let alerts = eng.alerts();
    let workloads: Vec<_> = eng.workloads().values().cloned().collect();

    // Include scheduled pricing periods per model so UI can configure per-period budget caps.
    let filters = eng.config().filters.clone();
    let periods_by_model: serde_json::Map<String, serde_json::Value> = eng
        .catalog_models()
        .into_iter()
        .map(|m| {
            let elig = eligible_endpoints(m, &filters);
            let p = periods_for(&elig);
            (
                m.id.clone(),
                serde_json::to_value(p).unwrap_or_else(|_| json!([])),
            )
        })
        .collect();

    let available_models = state.model_index_entries();

    Json(json!({
        "now": now.to_rfc3339(),
        "hasApiKey": has_configured_key,
        "catalogMeta": {
            "source": week_through,
            "pricingDate": pricing_date,
            "refreshedAt": refreshed_at,
            "indexedModels": available_models.len(),
        },
        "availableModels": available_models,
        "config": safe_cfg,
        "pools": pools,
        "periodsByModel": periods_by_model,
        "alerts": alerts,
        "workloads": workloads,
        "harnessScan": {
            "scannedAt": scan_report.scanned_at,
            "totalRecords": scan_report.total_records,
            "recordsByHarness": scan_report.records_by_harness,
        }
    }))
    .into_response()
}

/// Real-time Server-Sent Events stream (`GET /api/admin/events`) for Web UI & DSH plugin.
pub async fn sse_events(
    State(state): State<Arc<AppState>>,
) -> Sse<impl futures_util::Stream<Item = Result<Event, Infallible>>> {
    let rx = state.events_tx.subscribe();
    let stream = BroadcastStream::new(rx).filter_map(|msg| match msg {
        Ok(ev) => serde_json::to_string(&ev)
            .ok()
            .map(|payload| Ok(Event::default().data(payload))),
        Err(_) => None,
    });
    Sse::new(stream).keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(15))
            .text("keep-alive"),
    )
}

#[derive(Debug, Deserialize)]
pub struct AlertActionBody {
    pub action: AlertAction,
}

/// Apply user decision on an alert (`POST /api/admin/alerts/{id}/action`).
pub async fn post_alert_action(
    State(state): State<Arc<AppState>>,
    Path(alert_id): Path<String>,
    Json(body): Json<AlertActionBody>,
) -> Response {
    let res = match state.engine.write() {
        Ok(mut eng) => eng.apply_alert_action(&alert_id, body.action, Utc::now()),
        Err(_) => return (StatusCode::INTERNAL_SERVER_ERROR, "lock poisoned").into_response(),
    };
    match res {
        Ok(updated) => {
            let _ = state.events_tx.send(AdminEvent::AlertUpdated {
                alert: updated.clone(),
            });
            let _ = state.events_tx.send(AdminEvent::PoolsChanged);
            Json(json!({ "ok": true, "alert": updated })).into_response()
        }
        Err(msg) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": msg })),
        )
            .into_response(),
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PoolMutationBody {
    pub model_id: String,
    pub provider_tag: Option<String>,
    pub op: String, // "restore" | "exclude" | "promote" | "resume"
}

/// Mutate a model's provider pool (`POST /api/admin/pools/mutate`).
pub async fn post_pool_mutation(
    State(state): State<Arc<AppState>>,
    Json(body): Json<PoolMutationBody>,
) -> Response {
    let now = Utc::now();
    let outcome = {
        let Ok(mut eng) = state.engine.write() else {
            return (StatusCode::INTERNAL_SERVER_ERROR, "lock poisoned").into_response();
        };
        match body.op.as_str() {
            "restore" => match body.provider_tag.as_deref() {
                Some(tag) => eng.restore_standby_provider(&body.model_id, tag, now),
                None => Err("providerTag required for restore".to_string()),
            },
            "exclude" => match body.provider_tag.as_deref() {
                Some(tag) => eng.manual_exclude_provider(&body.model_id, tag, now),
                None => Err("providerTag required for exclude".to_string()),
            },
            "promote" => match body.provider_tag.as_deref() {
                Some(tag) => eng.manual_promote_provider(&body.model_id, tag, now),
                None => Err("providerTag required for promote".to_string()),
            },
            "resume" => eng.resume_halted_model(&body.model_id),
            other => Err(format!("Unknown pool operation '{other}'")),
        }
    };

    match outcome {
        Ok(()) => {
            let _ = state.events_tx.send(AdminEvent::PoolsChanged);
            Json(json!({ "ok": true })).into_response()
        }
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": err })),
        )
            .into_response(),
    }
}

/// Replace/update `RouterConfig` (`PUT /api/admin/config`), preserving any existing stored API key
/// when the client sends `openrouter_api_key: null`.
pub async fn put_config(
    State(state): State<Arc<AppState>>,
    Json(mut incoming): Json<RouterConfig>,
) -> Response {
    {
        let Ok(mut eng) = state.engine.write() else {
            return (StatusCode::INTERNAL_SERVER_ERROR, "lock poisoned").into_response();
        };
        if incoming
            .server
            .openrouter_api_key
            .as_deref()
            .is_none_or(|s| s.trim().is_empty())
        {
            incoming.server.openrouter_api_key = eng.config().server.openrouter_api_key.clone();
        }
        eng.update_config(incoming.clone(), Utc::now());
    }
    state.save_config_to_disk(&incoming);
    let _ = state.events_tx.send(AdminEvent::ConfigUpdated);
    let _ = state.events_tx.send(AdminEvent::PoolsChanged);
    Json(json!({ "ok": true })).into_response()
}

/// Trigger an immediate re-scan of local BYOM harnesses (`POST /api/admin/harnesses/rescan`).
pub async fn post_rescan_harnesses(State(state): State<Arc<AppState>>) -> Response {
    let state_clone = Arc::clone(&state);
    let report = tokio::task::spawn_blocking(move || state_clone.refresh_harness_workloads())
        .await
        .unwrap_or_default();
    Json(json!({
        "ok": true,
        "totalRecords": report.total_records,
        "recordsByHarness": report.records_by_harness,
    }))
    .into_response()
}

/// Trigger an immediate OpenRouter active-model endpoint refresh (`POST /api/admin/catalog/refresh`).
pub async fn post_refresh_catalog(State(state): State<Arc<AppState>>) -> Response {
    match state.refresh_catalog().await {
        Ok(count) => Json(json!({ "ok": true, "models": count })).into_response(),
        Err(err) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({ "ok": false, "error": err.to_string() })),
        )
            .into_response(),
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoadModelBody {
    pub query: String,
}

/// Hydrate one or more matching models directly from OpenRouter (`POST /api/admin/models/load`).
pub async fn post_load_model(
    State(state): State<Arc<AppState>>,
    Json(body): Json<LoadModelBody>,
) -> Response {
    match state.hydrate_matching_models(&body.query, 10).await {
        Ok(hydrated) => Json(json!({ "ok": true, "hydrated": hydrated })).into_response(),
        Err(err) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({ "ok": false, "error": err.to_string() })),
        )
            .into_response(),
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalTelemetryPayload {
    pub harness: String,
    pub model: String,
    #[serde(default)]
    pub session_id: Option<String>,
    pub total_input_tokens: u64,
    #[serde(default)]
    pub cached_input_tokens: u64,
    #[serde(default)]
    pub cache_write_tokens: u64,
    pub output_tokens: u64,
}

/// Real-time workload telemetry ingestion (`POST /api/admin/telemetry/ingest`),
/// used by the DeepSeek Harness plugin to report non-proxied DSH session usage.
pub async fn post_ingest_telemetry(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<ExternalTelemetryPayload>,
) -> Response {
    let now = Utc::now();
    let canonical = match state.engine.write() {
        Ok(mut eng) => {
            let resolved = eng.resolve_model_id(&payload.model);
            eng.record_external_usage(
                ExternalUsageSample {
                    harness: &payload.harness,
                    canonical_model: &resolved,
                    total_input_tokens: payload.total_input_tokens,
                    cached_input_tokens: payload.cached_input_tokens,
                    cache_write_tokens: payload.cache_write_tokens,
                    output_tokens: payload.output_tokens,
                },
                now,
            );
            resolved
        }
        Err(_) => payload.model.clone(),
    };
    state.append_ledger_entry(&crate::state::LedgerEntry {
        source: &payload.harness,
        model: &canonical,
        provider: None,
        session_id: payload.session_id.as_deref().unwrap_or("dsh-plugin"),
        total_input_tokens: payload.total_input_tokens,
        cached_input_tokens: payload.cached_input_tokens.min(payload.total_input_tokens),
        cache_write_tokens: payload.cache_write_tokens,
        output_tokens: payload.output_tokens,
    });
    let _ = state.events_tx.send(AdminEvent::PoolsChanged);
    Json(json!({ "ok": true, "canonicalModel": canonical })).into_response()
}
