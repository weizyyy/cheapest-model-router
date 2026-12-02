//! Library entry point for `cmr-server`, exposing router construction for
//! integration testing and embeddable launches.

pub mod admin_api;
pub mod catalog_sync;
pub mod notifier;
pub mod proxy;
pub mod state;

use std::sync::Arc;

use axum::{
    routing::{get, post, put},
    Router,
};
use tower_http::cors::{Any, CorsLayer};

use crate::{
    admin_api::{
        get_status, healthz, post_alert_action, post_ingest_telemetry, post_load_model,
        post_pool_mutation, post_refresh_catalog, post_rescan_harnesses, put_config, serve_app_js,
        serve_index_html, serve_styles_css, sse_events,
    },
    proxy::{
        handle_chat_completions, handle_list_models, handle_messages, handle_messages_count_tokens,
        handle_responses,
    },
    state::AppState,
};

/// Build the complete Axum [`Router`] serving:
/// - OpenAI Chat Completions (`/v1/chat/completions`, `/api/v1/chat/completions`, `/chat/completions`)
/// - OpenAI Responses API (`/v1/responses`, `/api/v1/responses`, `/responses`)
/// - Anthropic Messages API (`/v1/messages`, `/api/v1/messages`, `/messages`, `count_tokens`)
/// - Model Discovery (`/v1/models`, `/api/v1/models`, `/models`)
/// - Embedded Web Control Plane (`/`, `/assets/*`) & Admin REST + SSE (`/api/admin/*`)
pub fn build_router(state: Arc<AppState>) -> Router {
    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    Router::new()
        // Web Control Plane
        .route("/", get(serve_index_html))
        .route("/assets/styles.css", get(serve_styles_css))
        .route("/assets/app.js", get(serve_app_js))
        .route("/healthz", get(healthz))
        // OpenAI Chat Completions
        .route("/v1/chat/completions", post(handle_chat_completions))
        .route("/api/v1/chat/completions", post(handle_chat_completions))
        .route("/chat/completions", post(handle_chat_completions))
        // OpenAI Responses API
        .route("/v1/responses", post(handle_responses))
        .route("/api/v1/responses", post(handle_responses))
        .route("/responses", post(handle_responses))
        // Anthropic Messages API
        .route("/v1/messages", post(handle_messages))
        .route("/api/v1/messages", post(handle_messages))
        .route("/messages", post(handle_messages))
        .route(
            "/v1/messages/count_tokens",
            post(handle_messages_count_tokens),
        )
        .route(
            "/api/v1/messages/count_tokens",
            post(handle_messages_count_tokens),
        )
        // Model Discovery
        .route("/v1/models", get(handle_list_models))
        .route("/api/v1/models", get(handle_list_models))
        .route("/models", get(handle_list_models))
        // Administrative & Plugin Control Plane
        .route("/api/admin/status", get(get_status))
        .route("/api/admin/events", get(sse_events))
        .route("/api/admin/alerts/{id}/action", post(post_alert_action))
        .route("/api/admin/pools/mutate", post(post_pool_mutation))
        .route("/api/admin/config", put(put_config))
        .route("/api/admin/harnesses/rescan", post(post_rescan_harnesses))
        .route("/api/admin/catalog/refresh", post(post_refresh_catalog))
        .route("/api/admin/models/load", post(post_load_model))
        .route("/api/admin/telemetry/ingest", post(post_ingest_telemetry))
        .layer(cors)
        .with_state(state)
}
