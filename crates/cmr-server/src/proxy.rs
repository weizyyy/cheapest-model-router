//! Multi-protocol AI API proxy handlers:
//! - OpenAI Chat Completions (`/v1/chat/completions`, `/api/v1/chat/completions`)
//! - OpenAI Responses API (`/v1/responses`, `/api/v1/responses`)
//! - Anthropic Messages API (`/v1/messages`, `/api/v1/messages`, `/v1/messages/count_tokens`)
//! - Model Discovery (`GET /v1/models`, `GET /api/v1/models`)

use std::sync::Arc;
use std::time::Duration;

use axum::{
    body::{Body, Bytes},
    extract::State,
    http::{header, HeaderMap, HeaderName, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use chrono::Utc;
use cmr_core::{
    protocol::{
        build_dialect_error_body, build_upstream_body, parse_client_request,
        strip_openrouter_metadata_from_json, ApiDialect, ResponseTelemetryTap,
    },
    router_state::DispatchPlan,
};
use futures_util::StreamExt;
use serde_json::json;
use tracing::{info, warn};

use crate::state::{AppState, InFlightGuard};

pub async fn handle_chat_completions(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    forward_inference(state, ApiDialect::OpenAiChatCompletions, headers, body).await
}

pub async fn handle_responses(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    forward_inference(state, ApiDialect::OpenAiResponses, headers, body).await
}

pub async fn handle_messages(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    forward_inference(state, ApiDialect::AnthropicMessages, headers, body).await
}

pub async fn handle_messages_count_tokens(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (upstream_base, fallback_key, referer, title) = match read_upstream_server_cfg(&state) {
        Ok(v) => v,
        Err(resp) => return *resp,
    };
    let Some(api_key) = extract_api_key(&headers, fallback_key.as_deref()) else {
        return dialect_error_response(
            ApiDialect::AnthropicMessages,
            StatusCode::UNAUTHORIZED,
            "authentication_error",
            "Missing OpenRouter API key. Pass Authorization / x-api-key or set OPENROUTER_API_KEY.",
            None,
        );
    };

    let url = format!(
        "{}/messages/count_tokens",
        upstream_base.trim_end_matches('/')
    );
    let mut req = state
        .http_client
        .post(&url)
        .header(header::AUTHORIZATION, format!("Bearer {api_key}"))
        .header(header::CONTENT_TYPE, "application/json")
        .header("HTTP-Referer", referer)
        .header("X-OpenRouter-Title", title);

    for passthrough_hdr in ["anthropic-version", "anthropic-beta"] {
        if let Some(val) = headers.get(passthrough_hdr) {
            req = req.header(passthrough_hdr, val);
        }
    }

    match req.body(body).send().await {
        Ok(up_resp) => {
            let status =
                StatusCode::from_u16(up_resp.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
            let ct = up_resp
                .headers()
                .get(header::CONTENT_TYPE)
                .cloned()
                .unwrap_or_else(|| HeaderValue::from_static("application/json"));
            let bytes = up_resp.bytes().await.unwrap_or_default();
            ([(header::CONTENT_TYPE, ct)], (status, bytes)).into_response()
        }
        Err(err) => dialect_error_response(
            ApiDialect::AnthropicMessages,
            StatusCode::BAD_GATEWAY,
            "api_error",
            &format!("Failed to reach OpenRouter count_tokens endpoint: {err}"),
            None,
        ),
    }
}

pub async fn handle_list_models(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let indexed = state.model_index_entries();
    let data = if !indexed.is_empty() {
        indexed
            .into_iter()
            .map(|m| {
                json!({
                    "id": m.id,
                    "object": "model",
                    "created": m.created.unwrap_or(1767225600),
                    "owned_by": m.id.split('/').next().unwrap_or("openrouter"),
                    "display_name": m.name,
                    "max_input_tokens": m.context_length.unwrap_or(262144),
                    "max_tokens": m.max_completion_tokens.unwrap_or(65536),
                })
            })
            .collect::<Vec<_>>()
    } else {
        match state.engine.read() {
            Ok(eng) => eng
                .catalog_models()
                .into_iter()
                .map(|m| {
                    json!({
                        "id": m.id,
                        "object": "model",
                        "created": 1767225600,
                        "owned_by": m.id.split('/').next().unwrap_or("openrouter"),
                        "display_name": m.name,
                        "max_input_tokens": 262144,
                        "max_tokens": 65536,
                    })
                })
                .collect::<Vec<_>>(),
            Err(_) => Vec::new(),
        }
    };
    Json(json!({
        "object": "list",
        "data": data,
    }))
}

async fn forward_inference(
    state: Arc<AppState>,
    dialect: ApiDialect,
    headers: HeaderMap,
    raw_body: Bytes,
) -> Response {
    let header_session = headers.get("x-session-id").and_then(|v| v.to_str().ok());

    let parsed = match parse_client_request(dialect, &raw_body, header_session) {
        Ok(p) => p,
        Err(msg) => {
            return dialect_error_response(
                dialect,
                StatusCode::BAD_REQUEST,
                "invalid_request_error",
                &msg,
                None,
            );
        }
    };

    let (upstream_base, fallback_key, referer, title, req_or_meta, strip_or_meta) =
        match state.engine.read() {
            Ok(eng) => {
                let s = &eng.config().server;
                (
                    s.openrouter_base_url.clone(),
                    s.openrouter_api_key.clone(),
                    s.app_referer.clone(),
                    s.app_title.clone(),
                    s.request_openrouter_metadata,
                    s.strip_openrouter_metadata,
                )
            }
            Err(_) => {
                return dialect_error_response(
                    dialect,
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "internal_error",
                    "Router state lock poisoned",
                    None,
                );
            }
        };

    let Some(api_key) = extract_api_key(&headers, fallback_key.as_deref()) else {
        return dialect_error_response(
            dialect,
            StatusCode::UNAUTHORIZED,
            "authentication_error",
            "Missing OpenRouter API key. Set Authorization: Bearer <key>, x-api-key, config.server.openrouter_api_key, or OPENROUTER_API_KEY.",
            None,
        );
    };

    // Ensure model endpoints are hydrated from OpenRouter (fetches on-demand if unseen;
    // refreshes asynchronously in the background if TTL expired).
    if let Err(err) = state.ensure_model_hydrated(&parsed.raw_model).await {
        warn!(model = %parsed.raw_model, "OpenRouter endpoint lookup failed: {err}");
    }

    // Evaluate dispatch plan (supporting `WaitForCheaperPeriod` time-for-price scheduling).
    let plan = {
        let initial = state.engine.write().ok().map(|mut eng| {
            eng.prepare_dispatch_with_chain(
                &parsed.raw_model,
                &parsed.session_id,
                parsed.previous_response_id.as_deref(),
                Utc::now(),
            )
        });
        match initial {
            Some(DispatchPlan::WaitAndRetry {
                wait_seconds,
                next_window_cheapest_tag,
                next_window_cost_usd,
            }) => {
                info!(
                    model = %parsed.raw_model,
                    wait_seconds,
                    provider = %next_window_cheapest_tag,
                    cost = next_window_cost_usd,
                    "Holding request until within-budget pricing period starts"
                );
                tokio::time::sleep(Duration::from_secs(wait_seconds)).await;
                state.engine.write().ok().map(|mut eng| {
                    eng.prepare_dispatch_with_chain(
                        &parsed.raw_model,
                        &parsed.session_id,
                        parsed.previous_response_id.as_deref(),
                        Utc::now(),
                    )
                })
            }
            other => other,
        }
    };

    let Some(plan) = plan else {
        return dialect_error_response(
            dialect,
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal_error",
            "Failed to acquire routing state",
            None,
        );
    };

    let (canonical_model, active_order, guard) = match plan {
        DispatchPlan::ForwardWithOrder {
            canonical_model,
            order,
            ticket,
        } => (
            canonical_model,
            Some(order),
            Some(InFlightGuard::new(Arc::clone(&state), ticket)),
        ),
        DispatchPlan::PassthroughUnlisted {
            canonical_model, ..
        } => (canonical_model, None, None),
        DispatchPlan::Halted {
            status_code,
            message,
        } => {
            let sc = StatusCode::from_u16(status_code).unwrap_or(StatusCode::SERVICE_UNAVAILABLE);
            return dialect_error_response(dialect, sc, "cache_hit_anomaly_halted", &message, None);
        }
        DispatchPlan::BudgetExceeded {
            status_code,
            retry_after_secs,
            message,
        } => {
            let sc = StatusCode::from_u16(status_code).unwrap_or(StatusCode::TOO_MANY_REQUESTS);
            return dialect_error_response(
                dialect,
                sc,
                "budget_cap_exceeded",
                &message,
                retry_after_secs,
            );
        }
        DispatchPlan::WaitAndRetry { wait_seconds, .. } => {
            return dialect_error_response(
                dialect,
                StatusCode::TOO_MANY_REQUESTS,
                "budget_cap_exceeded",
                "Still waiting for scheduled budget period transition.",
                Some(wait_seconds),
            );
        }
    };

    let session_id = guard
        .as_ref()
        .map(|g| g.ticket().session_id.clone())
        .unwrap_or_else(|| parsed.session_id.clone());
    let is_stream = parsed.is_stream;

    let upstream_bytes =
        match build_upstream_body(parsed, &canonical_model, active_order.as_deref()) {
            Ok(b) => b,
            Err(msg) => {
                return dialect_error_response(
                    dialect,
                    StatusCode::BAD_REQUEST,
                    "invalid_request_error",
                    &msg,
                    None,
                );
            }
        };

    let upstream_url = format!(
        "{}{}",
        upstream_base.trim_end_matches('/'),
        dialect.openrouter_subpath()
    );

    let mut req = state
        .http_client
        .post(&upstream_url)
        .header(header::AUTHORIZATION, format!("Bearer {api_key}"))
        .header(header::CONTENT_TYPE, "application/json")
        .header("HTTP-Referer", referer)
        .header("X-OpenRouter-Title", title)
        .header("x-session-id", &session_id);

    if req_or_meta {
        req = req.header("X-OpenRouter-Metadata", "enabled");
    }

    // Forward safe dialect-specific headers (`anthropic-version`, `anthropic-beta`, `openai-beta`).
    for hdr_name in ["anthropic-version", "anthropic-beta", "openai-beta"] {
        if let Some(v) = headers.get(hdr_name) {
            req = req.header(hdr_name, v);
        }
    }
    if is_stream {
        req = req.header(header::ACCEPT, "text/event-stream");
    }

    let up_resp = match req.body(upstream_bytes).send().await {
        Ok(r) => r,
        Err(err) => {
            // `guard` drops here automatically, releasing `in_flight_count` cleanly.
            return dialect_error_response(
                dialect,
                StatusCode::BAD_GATEWAY,
                "upstream_connection_error",
                &format!("Failed to connect to OpenRouter ({upstream_url}): {err}"),
                None,
            );
        }
    };

    let status_u16 = up_resp.status().as_u16();
    if (status_u16 == 404 || status_u16 == 400) && active_order.is_some() {
        // Endpoint tags may have changed upstream; refresh this model's endpoints asynchronously.
        state.spawn_background_model_refresh(canonical_model.clone());
    }
    let axum_status = StatusCode::from_u16(status_u16).unwrap_or(StatusCode::BAD_GATEWAY);
    let up_headers = up_resp.headers().clone();

    let mut tap = ResponseTelemetryTap::new(dialect, status_u16);
    if let Some(prov_hdr) = up_headers
        .get("x-openrouter-provider")
        .and_then(|v| v.to_str().ok())
    {
        tap.set_header_provider(prov_hdr);
    }

    let mut resp_headers = HeaderMap::new();
    for pass in [
        header::CONTENT_TYPE,
        header::RETRY_AFTER,
        HeaderName::from_static("x-request-id"),
        HeaderName::from_static("request-id"),
    ] {
        if let Some(v) = up_headers.get(&pass) {
            resp_headers.insert(pass, v.clone());
        }
    }
    if let Some(ref ord) = active_order {
        if let Ok(hv) = HeaderValue::from_str(&ord.join(",")) {
            resp_headers.insert(HeaderName::from_static("x-cmr-provider-order"), hv);
        }
    }

    let is_sse_response = up_headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|ct| ct.contains("text/event-stream"));

    if is_sse_response && status_u16 < 400 {
        resp_headers.insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("no-cache, no-transform"),
        );
        let byte_stream = up_resp.bytes_stream();
        let settlement = SseStreamSettlement {
            tap: Some(tap),
            guard,
        };
        let tapped_stream = futures_util::stream::unfold(
            (byte_stream, settlement),
            |(mut inner, mut settlement)| async move {
                match inner.next().await {
                    Some(Ok(chunk)) => {
                        settlement.feed(&chunk);
                        Some((Ok::<Bytes, std::io::Error>(chunk), (inner, settlement)))
                    }
                    Some(Err(err)) => {
                        settlement.settle(true);
                        Some((Err(std::io::Error::other(err)), (inner, settlement)))
                    }
                    None => {
                        settlement.settle(false);
                        None
                    }
                }
            },
        );
        let mut resp = Response::new(Body::from_stream(tapped_stream));
        *resp.status_mut() = axum_status;
        *resp.headers_mut() = resp_headers;
        resp
    } else {
        let full_bytes = match up_resp.bytes().await {
            Ok(b) => b,
            Err(err) => {
                if let Some(g) = guard {
                    g.settle(tap.finish(true));
                }
                return dialect_error_response(
                    dialect,
                    StatusCode::BAD_GATEWAY,
                    "upstream_read_error",
                    &format!("Failed reading OpenRouter response body: {err}"),
                    None,
                );
            }
        };

        tap.inspect_json_body(&full_bytes);
        let report = tap.finish(false);
        if let Some(g) = guard {
            g.settle(report);
        }

        let out_bytes = if strip_or_meta && status_u16 < 400 {
            strip_openrouter_metadata_from_json(&full_bytes)
                .map(Bytes::from)
                .unwrap_or(full_bytes)
        } else {
            full_bytes
        };

        let mut resp = Response::new(Body::from(out_bytes));
        *resp.status_mut() = axum_status;
        *resp.headers_mut() = resp_headers;
        resp
    }
}

fn read_upstream_server_cfg(
    state: &AppState,
) -> Result<(String, Option<String>, String, String), Box<Response>> {
    let eng = state.engine.read().map_err(|_| {
        Box::new(
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                "Router state lock poisoned",
            )
                .into_response(),
        )
    })?;
    let s = &eng.config().server;
    Ok((
        s.openrouter_base_url.clone(),
        s.openrouter_api_key.clone(),
        s.app_referer.clone(),
        s.app_title.clone(),
    ))
}

fn extract_api_key(headers: &HeaderMap, configured_fallback: Option<&str>) -> Option<String> {
    let candidate = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| {
            s.strip_prefix("Bearer ")
                .or_else(|| s.strip_prefix("bearer "))
        })
        .or_else(|| headers.get("x-api-key").and_then(|v| v.to_str().ok()))
        .map(str::trim)
        .filter(|k| !k.is_empty());

    let is_placeholder = |k: &str| {
        matches!(
            k.to_ascii_lowercase().as_str(),
            "cmr" | "cmr-local" | "local" | "dummy" | "none" | "router"
        )
    };

    if let Some(key) = candidate {
        if !is_placeholder(key) {
            return Some(key.to_string());
        }
    }

    if let Some(cfg_key) = configured_fallback.map(str::trim).filter(|k| !k.is_empty()) {
        return Some(cfg_key.to_string());
    }

    std::env::var("OPENROUTER_API_KEY")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

struct SseStreamSettlement {
    tap: Option<ResponseTelemetryTap>,
    guard: Option<InFlightGuard>,
}

impl SseStreamSettlement {
    fn feed(&mut self, chunk: &[u8]) {
        if let Some(ref mut tap) = self.tap {
            tap.feed_sse_bytes(chunk);
        }
    }

    fn settle(&mut self, client_cancelled: bool) {
        if let Some(tap) = self.tap.take() {
            let report = tap.finish(client_cancelled);
            if let Some(g) = self.guard.take() {
                g.settle(report);
            }
        }
    }
}

impl Drop for SseStreamSettlement {
    fn drop(&mut self) {
        if let Some(tap) = self.tap.take() {
            // If downstream closed its socket immediately after receiving the terminal SSE event
            // (`[DONE]`, `message_stop`, `response.completed`, or final `usage` chunk) before
            // Hyper polled upstream EOF one last time, commit the usage cleanly (`!saw_stream_done`).
            let cancelled = !tap.saw_stream_done();
            let report = tap.finish(cancelled);
            if let Some(g) = self.guard.take() {
                g.settle(report);
            }
        }
    }
}

fn dialect_error_response(
    dialect: ApiDialect,
    status: StatusCode,
    error_type: &str,
    message: &str,
    retry_after_secs: Option<u64>,
) -> Response {
    let bytes = build_dialect_error_body(dialect, error_type, message);
    let mut resp = Response::new(Body::from(bytes));
    *resp.status_mut() = status;
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    if let Some(secs) = retry_after_secs {
        if let Ok(hv) = HeaderValue::from_str(&secs.to_string()) {
            resp.headers_mut().insert(header::RETRY_AFTER, hv);
        }
    }
    resp
}
