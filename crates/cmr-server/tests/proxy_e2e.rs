//! End-to-end HTTP + SSE integration tests for `cheapest-model-router` against a mock
//! OpenRouter upstream server.

use std::sync::{Arc, Mutex};

use axum::{
    body::Bytes,
    extract::State,
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use chrono::Utc;
use cmr_core::{
    config::RouterConfig,
    model::{EndpointEntry, ModelEntry, PrivacyPolicy, TokenRates},
    router_state::AlertAction,
};
use cmr_server::{build_router, state::AppState};
use serde_json::{json, Value};

#[derive(Default)]
struct MockUpstreamState {
    received_bodies: Mutex<Vec<(String, Value)>>,
    next_status: Mutex<Option<u16>>,
    next_cached_tokens: Mutex<Option<u64>>,
}

async fn mock_chat(State(st): State<Arc<MockUpstreamState>>, body: Bytes) -> Response {
    let val: Value = serde_json::from_slice(&body).unwrap();
    st.received_bodies
        .lock()
        .unwrap()
        .push(("/chat/completions".to_string(), val));

    if let Some(code) = st.next_status.lock().unwrap().take() {
        return (
            StatusCode::from_u16(code).unwrap(),
            Json(json!({"error": {"message": "Rate limited", "code": code}})),
        )
            .into_response();
    }

    let cached = st.next_cached_tokens.lock().unwrap().take().unwrap_or(4500);
    Json(json!({
        "id": "gen-chat-1",
        "object": "chat.completion",
        "provider": "LowestProv",
        "choices": [{"index": 0, "message": {"role": "assistant", "content": "ok"}, "finish_reason": "stop"}],
        "usage": {
            "prompt_tokens": 5000,
            "completion_tokens": 150,
            "prompt_tokens_details": { "cached_tokens": cached }
        }
    }))
    .into_response()
}

async fn mock_responses(State(st): State<Arc<MockUpstreamState>>, body: Bytes) -> Response {
    let val: Value = serde_json::from_slice(&body).unwrap();
    st.received_bodies
        .lock()
        .unwrap()
        .push(("/responses".to_string(), val));

    Json(json!({
        "id": "resp_1",
        "object": "response",
        "provider": "LowestProv",
        "output": [{"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": "hello"}]}],
        "usage": {
            "input_tokens": 4000,
            "output_tokens": 120,
            "input_tokens_details": { "cached_tokens": 3800 }
        }
    }))
    .into_response()
}

async fn mock_messages(State(st): State<Arc<MockUpstreamState>>, body: Bytes) -> Response {
    let val: Value = serde_json::from_slice(&body).unwrap();
    let stream = val.get("stream").and_then(Value::as_bool).unwrap_or(false);
    st.received_bodies
        .lock()
        .unwrap()
        .push(("/messages".to_string(), val));

    let cached = st.next_cached_tokens.lock().unwrap().take().unwrap_or(4800);
    let uncached = 5000u64.saturating_sub(cached);

    if stream {
        let sse = format!(
            "event: message_start\ndata: {{\"type\":\"message_start\",\"message\":{{\"id\":\"msg_1\",\"provider\":\"LowestProv\",\"usage\":{{\"input_tokens\":{uncached},\"cache_read_input_tokens\":{cached},\"cache_creation_input_tokens\":0,\"output_tokens\":1}}}}}}\n\n\
             event: content_block_delta\ndata: {{\"type\":\"content_block_delta\",\"index\":0,\"delta\":{{\"type\":\"text_delta\",\"text\":\"Hi\"}}}}\n\n\
             event: message_delta\ndata: {{\"type\":\"message_delta\",\"usage\":{{\"output_tokens\":85}}}}\n\n\
             event: message_stop\ndata: {{\"type\":\"message_stop\"}}\n\n"
        );
        ([(header::CONTENT_TYPE, "text/event-stream")], sse).into_response()
    } else {
        Json(json!({
            "id": "msg_1",
            "type": "message",
            "role": "assistant",
            "provider": "LowestProv",
            "content": [{"type": "text", "text": "Hi"}],
            "usage": {
                "input_tokens": uncached,
                "cache_read_input_tokens": cached,
                "cache_creation_input_tokens": 0,
                "output_tokens": 85
            }
        }))
        .into_response()
    }
}

async fn mock_qwen_endpoints() -> Response {
    Json(json!({
        "data": {
            "id": "qwen/qwen3-coder",
            "name": "Qwen3 Coder",
            "endpoints": [
                {
                    "name": "SecondQwen | qwen/qwen3-coder",
                    "provider_name": "SecondQwen",
                    "tag": "qwen-second/fp8",
                    "quantization": "fp8",
                    "status": 0,
                    "pricing": {
                        "prompt": "0.00000012",
                        "completion": "0.00000040",
                        "input_cache_read": "0.00000002"
                    }
                },
                {
                    "name": "CheapestQwen | qwen/qwen3-coder",
                    "provider_name": "CheapestQwen",
                    "tag": "qwen-cheapest/fp8",
                    "quantization": "fp8",
                    "status": 0,
                    "pricing": {
                        "prompt": "0.00000006",
                        "completion": "0.00000020",
                        "input_cache_read": "0.00000001"
                    }
                }
            ]
        }
    }))
    .into_response()
}

#[tokio::test]
async fn e2e_three_apis_429_escalation_and_cache_anomaly_eviction() {
    let upstream_state = Arc::new(MockUpstreamState::default());
    let upstream_app = Router::new()
        .route("/api/v1/chat/completions", post(mock_chat))
        .route("/api/v1/responses", post(mock_responses))
        .route("/api/v1/messages", post(mock_messages))
        .route(
            "/api/v1/models/qwen/qwen3-coder/endpoints",
            get(mock_qwen_endpoints),
        )
        .with_state(Arc::clone(&upstream_state));

    let up_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let up_addr = up_listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(up_listener, upstream_app).await.unwrap();
    });

    let tmp_dir = std::env::temp_dir().join(format!("cmr_e2e_{}", uuid::Uuid::new_v4()));
    let mut cfg = RouterConfig::default();
    cfg.server.openrouter_base_url = format!("http://{up_addr}/api/v1");
    cfg.server.openrouter_api_key = Some("sk-or-test-key".to_string());
    cfg.server.enable_os_notifications = false; // disable OS dialogs during automated tests
    cfg.server.data_dir = Some(tmp_dir.clone());

    let app_state = AppState::new(cfg, None).unwrap();
    {
        let mut eng = app_state.engine.write().unwrap();
        eng.update_catalog(
            vec![ModelEntry {
                id: "deepseek/deepseek-v4".to_string(),
                name: "DeepSeek V4".to_string(),
                rank: Some(1),
                volume: Some("100T".to_string()),
                endpoints: vec![
                    EndpointEntry {
                        provider: "LowestProv".to_string(),
                        tag: "lowest/fp8".to_string(),
                        tier: None,
                        rates: TokenRates(0.05, Some(0.005), 0.20),
                        write: None,
                        status: Some(0),
                        quantization: Some("fp8".to_string()),
                        privacy: PrivacyPolicy::Private,
                        endpoint_id: None,
                        cache_hit_rate: Some(0.95),
                        stream_cancellation: Some(true),
                        throughput: None,
                        schedule: None,
                    },
                    EndpointEntry {
                        provider: "SecondProv".to_string(),
                        tag: "second/fp8".to_string(),
                        tier: None,
                        rates: TokenRates(0.10, Some(0.010), 0.40),
                        write: None,
                        status: Some(0),
                        quantization: Some("fp8".to_string()),
                        privacy: PrivacyPolicy::Private,
                        endpoint_id: None,
                        cache_hit_rate: Some(0.95),
                        stream_cancellation: Some(true),
                        throughput: None,
                        schedule: None,
                    },
                    EndpointEntry {
                        provider: "ThirdProv".to_string(),
                        tag: "third/fp8".to_string(),
                        tier: None,
                        rates: TokenRates(0.18, Some(0.018), 0.70),
                        write: None,
                        status: Some(0),
                        quantization: Some("fp8".to_string()),
                        privacy: PrivacyPolicy::Private,
                        endpoint_id: None,
                        cache_hit_rate: Some(0.95),
                        stream_cancellation: Some(true),
                        throughput: None,
                        schedule: None,
                    },
                ],
            }],
            Utc::now(),
        );
    }

    let proxy_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let proxy_addr = proxy_listener.local_addr().unwrap();
    let proxy_app = build_router(Arc::clone(&app_state));
    tokio::spawn(async move {
        axum::serve(proxy_listener, proxy_app).await.unwrap();
    });

    let client = reqwest::Client::new();
    let base = format!("http://{proxy_addr}");

    // 1. OpenAI Chat Completions (Turn 1 of session "sess-chat": 0 cache hit allowed on Turn 1)
    *upstream_state.next_cached_tokens.lock().unwrap() = Some(0);
    let r1 = client
        .post(format!("{base}/v1/chat/completions"))
        .header("x-session-id", "sess-chat")
        .json(&json!({
            "model": "deepseek/deepseek-v4",
            "messages": [{"role": "user", "content": "hello"}]
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(r1.status().as_u16(), 200);

    // 2. OpenAI Responses API
    let r2 = client
        .post(format!("{base}/v1/responses"))
        .header("x-session-id", "sess-resp")
        .json(&json!({
            "model": "deepseek/deepseek-v4",
            "input": "hello responses"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(r2.status().as_u16(), 200);

    // 3. Anthropic Messages API (Streaming SSE)
    let r3 = client
        .post(format!("{base}/v1/messages"))
        .header("x-api-key", "cmr-local")
        .header("anthropic-version", "2023-06-01")
        .header("x-session-id", "sess-anth")
        .json(&json!({
            "model": "deepseek/deepseek-v4",
            "max_tokens": 256,
            "stream": true,
            "messages": [{"role": "user", "content": "hello anthropic"}]
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(r3.status().as_u16(), 200);
    let sse_text = r3.text().await.unwrap();
    assert!(sse_text.contains("content_block_delta"));

    // Verify all 3 upstream requests received `"provider": {"order": ["lowest/fp8", "second/fp8"], "allow_fallbacks": false}`.
    {
        let bodies = upstream_state.received_bodies.lock().unwrap();
        assert_eq!(bodies.len(), 3);
        for (_, b) in bodies.iter() {
            assert_eq!(b["provider"]["order"], json!(["lowest/fp8", "second/fp8"]));
            assert_eq!(b["provider"]["allow_fallbacks"], json!(false));
        }
    }

    // 4. Trigger 429 -> creates escalation alert for 3rd-lowest (`third/fp8`), accept via Admin API.
    *upstream_state.next_status.lock().unwrap() = Some(429);
    let r429 = client
        .post(format!("{base}/v1/chat/completions"))
        .header("x-session-id", "sess-chat")
        .json(&json!({
            "model": "deepseek/deepseek-v4",
            "messages": [{"role": "user", "content": "trigger 429"}]
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(r429.status().as_u16(), 429);

    let status_json: Value = client
        .get(format!("{base}/api/admin/status"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let alert_id = status_json["alerts"][0]["id"].as_str().unwrap().to_string();
    assert_eq!(
        status_json["alerts"][0]["kind"]["candidate"]["quote"]["endpoint"]["tag"],
        json!("third/fp8")
    );

    client
        .post(format!("{base}/api/admin/alerts/{alert_id}/action"))
        .json(&json!({ "action": AlertAction::AcceptCandidate }))
        .send()
        .await
        .unwrap();

    // 5. Turn 2 of `sess-chat` with 0 cached tokens -> triggers cache-hit anomaly.
    // `lowest/fp8` moves to Standby Pool, leaving `["second/fp8", "third/fp8"]`.
    *upstream_state.next_cached_tokens.lock().unwrap() = Some(0);
    let r_miss = client
        .post(format!("{base}/v1/chat/completions"))
        .header("x-session-id", "sess-chat")
        .json(&json!({
            "model": "deepseek/deepseek-v4",
            "messages": [{"role": "user", "content": "turn 2 cache miss"}]
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(r_miss.status().as_u16(), 200);

    // Next request immediately uses the updated `order` `["second/fp8", "third/fp8"]`.
    let r_after = client
        .post(format!("{base}/v1/chat/completions"))
        .header("x-session-id", "sess-fresh")
        .json(&json!({
            "model": "deepseek/deepseek-v4",
            "messages": [{"role": "user", "content": "after eviction"}]
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(r_after.status().as_u16(), 200);
    assert_eq!(
        r_after
            .headers()
            .get("x-cmr-provider-order")
            .unwrap()
            .to_str()
            .unwrap(),
        "second/fp8,third/fp8"
    );

    // 6. On-demand direct OpenRouter `/models/{id}/endpoints` hydration for a previously unseen model.
    let r_unseen = client
        .post(format!("{base}/v1/chat/completions"))
        .header("x-session-id", "sess-qwen")
        .json(&json!({
            "model": "qwen/qwen3-coder",
            "messages": [{"role": "user", "content": "hydrate from openrouter"}]
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(r_unseen.status().as_u16(), 200);
    assert_eq!(
        r_unseen
            .headers()
            .get("x-cmr-provider-order")
            .unwrap()
            .to_str()
            .unwrap(),
        "qwen-cheapest/fp8,qwen-second/fp8"
    );

    let _ = std::fs::remove_dir_all(&tmp_dir);
}
