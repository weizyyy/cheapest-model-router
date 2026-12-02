//! Native wire-protocol handling without cross-protocol translation for:
//! - OpenAI Chat Completions (`/v1/chat/completions`)
//! - OpenAI Responses API (`/v1/responses`)
//! - Anthropic Messages API (`/v1/messages`)
//!
//! Because OpenRouter natively speaks all three protocols and accepts
//! `"provider": { "order": [...], "allow_fallbacks": false }` in all three,
//! we mutate only the minimal top-level routing keys and inspect JSON / SSE frames
//! passively without translating messages, tool blocks, thinking signatures, or cache breakpoints.

use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

use crate::router_state::CompletedRequestReport;

/// Supported AI wire protocols natively forwarded to OpenRouter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApiDialect {
    OpenAiChatCompletions,
    OpenAiResponses,
    AnthropicMessages,
}

impl ApiDialect {
    /// Upstream OpenRouter relative path under `/api/v1`.
    pub fn openrouter_subpath(&self) -> &'static str {
        match self {
            Self::OpenAiChatCompletions => "/chat/completions",
            Self::OpenAiResponses => "/responses",
            Self::AnthropicMessages => "/messages",
        }
    }

    /// Short identifier for logs and metrics.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::OpenAiChatCompletions => "openai-chat",
            Self::OpenAiResponses => "openai-responses",
            Self::AnthropicMessages => "anthropic-messages",
        }
    }
}

/// Extracted metadata from an incoming client request prior to dispatch.
#[derive(Debug, Clone)]
pub struct ParsedClientRequest {
    pub dialect: ApiDialect,
    pub raw_model: String,
    pub is_stream: bool,
    pub session_id: String,
    pub previous_response_id: Option<String>,
    pub body_map: Map<String, Value>,
}

/// Parse top-level JSON object of an incoming client request, extracting `model`, `stream`,
/// `previous_response_id`, and a deterministic `session_id` (without touching nested content arrays).
pub fn parse_client_request(
    dialect: ApiDialect,
    raw_bytes: &[u8],
    header_session_id: Option<&str>,
) -> Result<ParsedClientRequest, String> {
    let value: Value = serde_json::from_slice(raw_bytes)
        .map_err(|e| format!("Request body must be valid JSON: {e}"))?;
    let Value::Object(body_map) = value else {
        return Err("Request JSON root must be an object".to_string());
    };

    let raw_model = body_map
        .get("model")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Missing non-empty 'model' string field in request body".to_string())?
        .to_string();

    let is_stream = body_map
        .get("stream")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let previous_response_id = body_map
        .get("previous_response_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(truncate_session_id);

    let session_id = derive_session_id(&body_map, &raw_model, header_session_id);

    Ok(ParsedClientRequest {
        dialect,
        raw_model,
        is_stream,
        session_id,
        previous_response_id,
        body_map,
    })
}

/// Derive a sticky session identifier (`<= 256` chars) from explicit fields or a deterministic
/// conversation-opening SHA-256 fingerprint.
///
/// Note: `previous_response_id` rotates on every turn in OpenAI Responses API, so it is resolved
/// through `RouterEngine`'s response-chain table rather than returned directly as a static key.
pub fn derive_session_id(
    body: &Map<String, Value>,
    model: &str,
    header_session_id: Option<&str>,
) -> String {
    if let Some(h) = header_session_id.map(str::trim).filter(|s| !s.is_empty()) {
        return truncate_session_id(h);
    }
    for key in ["session_id", "prompt_cache_key"] {
        if let Some(val) = body.get(key).and_then(Value::as_str).map(str::trim) {
            if !val.is_empty() {
                return truncate_session_id(val);
            }
        }
    }
    // Claude Code encodes `user_<hash>_account_<uuid>_session_<uuid>` inside `metadata.user_id`.
    if let Some(uid) = body
        .get("metadata")
        .and_then(|m| m.get("user_id"))
        .and_then(Value::as_str)
    {
        if !uid.trim().is_empty() {
            return truncate_session_id(uid.trim());
        }
    }

    // Fallback: hash `(model, system/instructions, first user/input item)` — identical in spirit
    // to OpenRouter's built-in conversation sticky hash.
    let mut hasher = Sha256::new();
    hasher.update(model.as_bytes());
    hasher.update(b"\0");
    if let Some(sys) = body.get("system").or_else(|| body.get("instructions")) {
        if let Ok(bytes) = serde_json::to_vec(sys) {
            hasher.update(&bytes[..bytes.len().min(4096)]);
        }
    }
    hasher.update(b"\0");
    if let Some(msgs) = body.get("messages").and_then(Value::as_array) {
        for msg in msgs.iter().take(2) {
            if let Ok(bytes) = serde_json::to_vec(msg) {
                hasher.update(&bytes[..bytes.len().min(4096)]);
            }
        }
    } else if let Some(inp) = body.get("input") {
        if let Ok(bytes) = serde_json::to_vec(inp) {
            hasher.update(&bytes[..bytes.len().min(4096)]);
        }
    }
    let digest = hex::encode(hasher.finalize());
    format!("cmr-sess-{}", &digest[..32])
}

fn truncate_session_id(raw: &str) -> String {
    if raw.len() <= 256 {
        raw.to_string()
    } else {
        let digest = hex::encode(Sha256::digest(raw.as_bytes()));
        format!("cmr-sess-{}", &digest[..32])
    }
}

/// Inject `canonical_model`, `"provider": { "order": [...], "allow_fallbacks": false }`,
/// and (for streaming Chat Completions) `stream_options.include_usage = true`.
pub fn build_upstream_body(
    mut parsed: ParsedClientRequest,
    canonical_model: &str,
    order: Option<&[String]>,
) -> Result<Vec<u8>, String> {
    parsed.body_map.insert(
        "model".to_string(),
        Value::String(canonical_model.to_string()),
    );

    if let Some(order_list) = order {
        if !order_list.is_empty() {
            let mut provider_obj = match parsed.body_map.remove("provider") {
                Some(Value::Object(existing)) => existing,
                _ => Map::new(),
            };
            provider_obj.insert(
                "order".to_string(),
                Value::Array(order_list.iter().cloned().map(Value::String).collect()),
            );
            provider_obj.insert("allow_fallbacks".to_string(), Value::Bool(false));
            // Remove conflicting manual routing keys if any existed.
            provider_obj.remove("only");
            provider_obj.remove("sort");
            parsed
                .body_map
                .insert("provider".to_string(), Value::Object(provider_obj));
        }
    }

    // Ensure streaming Chat Completions emits the final `usage` chunk so cached_tokens is observed.
    if parsed.dialect == ApiDialect::OpenAiChatCompletions && parsed.is_stream {
        let mut stream_opts = match parsed.body_map.remove("stream_options") {
            Some(Value::Object(existing)) => existing,
            _ => Map::new(),
        };
        stream_opts
            .entry("include_usage".to_string())
            .or_insert(Value::Bool(true));
        parsed
            .body_map
            .insert("stream_options".to_string(), Value::Object(stream_opts));
    }

    serde_json::to_vec(&Value::Object(parsed.body_map))
        .map_err(|e| format!("Failed to serialize upstream request body: {e}"))
}

/// Optionally strip `openrouter_metadata` from non-streaming JSON responses before forwarding
/// to strict SDK validators, after extracting routing telemetry.
pub fn strip_openrouter_metadata_from_json(raw_bytes: &[u8]) -> Option<Vec<u8>> {
    let mut val: Value = serde_json::from_slice(raw_bytes).ok()?;
    let obj = val.as_object_mut()?;
    obj.remove("openrouter_metadata")?;
    serde_json::to_vec(&val).ok()
}

/// Format an error JSON payload matching the wire dialect expected by the calling harness.
pub fn build_dialect_error_body(dialect: ApiDialect, error_type: &str, message: &str) -> Vec<u8> {
    let payload = match dialect {
        ApiDialect::AnthropicMessages => json!({
            "type": "error",
            "error": {
                "type": error_type,
                "message": message
            }
        }),
        ApiDialect::OpenAiChatCompletions | ApiDialect::OpenAiResponses => json!({
            "error": {
                "message": message,
                "type": error_type,
                "code": error_type
            }
        }),
    };
    serde_json::to_vec(&payload).unwrap_or_else(|_| message.as_bytes().to_vec())
}

/// Passive telemetry tap for both non-streaming JSON bodies and streaming SSE byte chunks.
#[derive(Debug)]
pub struct ResponseTelemetryTap {
    dialect: ApiDialect,
    http_status: u16,
    line_buf: Vec<u8>,
    saw_stream_done: bool,
    response_id: Option<String>,
    served_provider: Option<String>,
    upstream_attempts: Vec<(String, u16)>,
    // Anthropic split usage (`message_start` + `message_delta`)
    anth_uncached_input: u64,
    anth_cache_read: u64,
    anth_cache_write: u64,
    anth_output: u64,
    // OpenAI Chat / Responses usage (`total_input` already includes `cached`)
    oai_total_input: u64,
    oai_cached_input: u64,
    oai_cache_write: u64,
    oai_output: u64,
}

impl ResponseTelemetryTap {
    pub fn new(dialect: ApiDialect, http_status: u16) -> Self {
        Self {
            dialect,
            http_status,
            line_buf: Vec::with_capacity(1024),
            saw_stream_done: false,
            response_id: None,
            served_provider: None,
            upstream_attempts: Vec::new(),
            anth_uncached_input: 0,
            anth_cache_read: 0,
            anth_cache_write: 0,
            anth_output: 0,
            oai_total_input: 0,
            oai_cached_input: 0,
            oai_cache_write: 0,
            oai_output: 0,
        }
    }

    /// Whether the SSE stream has already emitted a terminal completion marker or final usage chunk.
    /// Used so downstream clients that close their socket immediately upon reading `[DONE]` /
    /// `message_stop` / `response.completed` are not misclassified as mid-stream cancellations.
    pub fn saw_stream_done(&self) -> bool {
        self.saw_stream_done
    }

    /// Record a provider name from response headers (e.g. `x-openrouter-provider`) if present.
    pub fn set_header_provider(&mut self, provider: &str) {
        let trimmed = provider.trim();
        if !trimmed.is_empty() && self.served_provider.is_none() {
            self.served_provider = Some(trimmed.to_string());
        }
    }

    /// Inspect a complete non-streaming JSON body.
    pub fn inspect_json_body(&mut self, bytes: &[u8]) {
        if let Ok(val) = serde_json::from_slice::<Value>(bytes) {
            self.inspect_json_value(&val);
        }
    }

    /// Feed a raw streaming SSE byte chunk (handles arbitrary chunk splits across TCP packets).
    pub fn feed_sse_bytes(&mut self, chunk: &[u8]) {
        self.line_buf.extend_from_slice(chunk);
        while let Some(pos) = self.line_buf.iter().position(|&b| b == b'\n') {
            let line: Vec<u8> = self.line_buf.drain(..=pos).collect();
            self.process_sse_line(&line);
        }
        // Prevent unbounded line buffer on pathological non-SSE responses.
        if self.line_buf.len() > 2 * 1024 * 1024 {
            self.line_buf.clear();
        }
    }

    /// Flush any trailing buffered SSE line and build the final [`CompletedRequestReport`].
    pub fn finish(mut self, client_cancelled: bool) -> CompletedRequestReport {
        if !self.line_buf.is_empty() {
            let tail = std::mem::take(&mut self.line_buf);
            self.process_sse_line(&tail);
        }

        let (total_input_tokens, cached_input_tokens, cache_write_tokens, output_tokens) =
            match self.dialect {
                ApiDialect::AnthropicMessages => {
                    let total_in = self
                        .anth_uncached_input
                        .saturating_add(self.anth_cache_read)
                        .saturating_add(self.anth_cache_write);
                    (
                        total_in,
                        self.anth_cache_read,
                        self.anth_cache_write,
                        self.anth_output,
                    )
                }
                ApiDialect::OpenAiChatCompletions | ApiDialect::OpenAiResponses => {
                    // If an upstream provider returned Anthropic-style usage fields inside a bridge, fall back cleanly.
                    if self.oai_total_input == 0
                        && (self.anth_uncached_input > 0 || self.anth_cache_read > 0)
                    {
                        let total_in = self
                            .anth_uncached_input
                            .saturating_add(self.anth_cache_read)
                            .saturating_add(self.anth_cache_write);
                        (
                            total_in,
                            self.anth_cache_read,
                            self.anth_cache_write,
                            self.anth_output,
                        )
                    } else {
                        let total_in = self.oai_total_input.max(self.oai_cached_input);
                        (
                            total_in,
                            self.oai_cached_input.min(total_in),
                            self.oai_cache_write,
                            self.oai_output,
                        )
                    }
                }
            };

        CompletedRequestReport {
            http_status: self.http_status,
            response_id: self.response_id,
            served_provider: self.served_provider,
            upstream_attempt_statuses: self.upstream_attempts,
            total_input_tokens,
            cached_input_tokens,
            cache_write_tokens,
            output_tokens,
            client_cancelled,
        }
    }

    fn process_sse_line(&mut self, raw_line: &[u8]) {
        let Ok(text) = std::str::from_utf8(raw_line) else {
            return;
        };
        let trimmed = text.trim();
        let Some(data) = trimmed.strip_prefix("data:") else {
            return;
        };
        let payload = data.trim();
        if payload.is_empty() {
            return;
        }
        if payload == "[DONE]" {
            self.saw_stream_done = true;
            return;
        }
        if let Ok(val) = serde_json::from_str::<Value>(payload) {
            self.inspect_json_value(&val);
        }
    }

    fn inspect_json_value(&mut self, val: &Value) {
        let Some(obj) = val.as_object() else {
            return;
        };

        if let Some(id) = obj.get("id").and_then(Value::as_str) {
            let trimmed = id.trim();
            if !trimmed.is_empty() && self.response_id.is_none() {
                self.response_id = Some(trimmed.to_string());
            }
        }

        // 1. Provider attribution (`provider` or `openrouter_metadata`)
        if let Some(p) = obj.get("provider").and_then(Value::as_str) {
            if !p.trim().is_empty() {
                self.served_provider = Some(p.trim().to_string());
            }
        }
        if let Some(meta) = obj.get("openrouter_metadata").and_then(Value::as_object) {
            self.inspect_openrouter_metadata(meta);
        }
        // Error body with `error.metadata.provider_name` (OpenRouter standard upstream error metadata)
        if let Some(err_prov) = obj
            .get("error")
            .and_then(|e| e.get("metadata"))
            .and_then(|m| m.get("provider_name"))
            .and_then(Value::as_str)
        {
            if self.served_provider.is_none() && !err_prov.trim().is_empty() {
                self.served_provider = Some(err_prov.trim().to_string());
            }
        }

        // 2. Dialect usage & terminal SSE event extraction
        let ev_type = obj.get("type").and_then(Value::as_str);
        match self.dialect {
            ApiDialect::AnthropicMessages => {
                if ev_type == Some("message_stop") {
                    self.saw_stream_done = true;
                }
                // Non-streaming or `message_delta` top-level `usage`
                if let Some(u) = obj.get("usage").and_then(Value::as_object) {
                    self.ingest_anthropic_usage(u);
                }
                // Streaming `message_start` -> `message.usage`
                if let Some(msg) = obj.get("message").and_then(Value::as_object) {
                    if let Some(id) = msg.get("id").and_then(Value::as_str) {
                        if !id.trim().is_empty() {
                            self.response_id = Some(id.trim().to_string());
                        }
                    }
                    if let Some(p) = msg.get("provider").and_then(Value::as_str) {
                        if !p.trim().is_empty() {
                            self.served_provider = Some(p.trim().to_string());
                        }
                    }
                    if let Some(u) = msg.get("usage").and_then(Value::as_object) {
                        self.ingest_anthropic_usage(u);
                    }
                }
            }
            ApiDialect::OpenAiChatCompletions => {
                if let Some(u) = obj.get("usage").and_then(Value::as_object) {
                    self.ingest_openai_usage(u);
                    if self.oai_total_input > 0 || self.oai_output > 0 {
                        self.saw_stream_done = true;
                    }
                }
            }
            ApiDialect::OpenAiResponses => {
                if matches!(
                    ev_type,
                    Some(
                        "response.completed"
                            | "response.done"
                            | "response.incomplete"
                            | "response.failed"
                    )
                ) {
                    self.saw_stream_done = true;
                }
                if let Some(u) = obj.get("usage").and_then(Value::as_object) {
                    self.ingest_openai_usage(u);
                }
                // SSE `response.created` / `response.completed` nests the response under `"response"`
                if let Some(resp) = obj.get("response").and_then(Value::as_object) {
                    if let Some(id) = resp.get("id").and_then(Value::as_str) {
                        if !id.trim().is_empty() {
                            self.response_id = Some(id.trim().to_string());
                        }
                    }
                    if let Some(p) = resp.get("provider").and_then(Value::as_str) {
                        if !p.trim().is_empty() {
                            self.served_provider = Some(p.trim().to_string());
                        }
                    }
                    if let Some(meta) = resp.get("openrouter_metadata").and_then(Value::as_object) {
                        self.inspect_openrouter_metadata(meta);
                    }
                    if let Some(u) = resp.get("usage").and_then(Value::as_object) {
                        self.ingest_openai_usage(u);
                    }
                }
            }
        }
    }

    fn inspect_openrouter_metadata(&mut self, meta: &Map<String, Value>) {
        if let Some(avail) = meta
            .get("endpoints")
            .and_then(|e| e.get("available"))
            .and_then(Value::as_array)
        {
            for item in avail {
                if item.get("selected").and_then(Value::as_bool) == Some(true) {
                    if let Some(prov) = item.get("provider").and_then(Value::as_str) {
                        self.served_provider = Some(prov.to_string());
                    }
                }
            }
        }
        if let Some(attempts) = meta.get("attempts").and_then(Value::as_array) {
            for att in attempts {
                if let (Some(prov), Some(status)) = (
                    att.get("provider").and_then(Value::as_str),
                    att.get("status").and_then(Value::as_u64),
                ) {
                    let pair = (prov.to_string(), status as u16);
                    if !self.upstream_attempts.contains(&pair) {
                        self.upstream_attempts.push(pair);
                    }
                    if status < 400 {
                        self.served_provider = Some(prov.to_string());
                    }
                }
            }
        }
    }

    fn ingest_anthropic_usage(&mut self, u: &Map<String, Value>) {
        if let Some(inp) = u.get("input_tokens").and_then(Value::as_u64) {
            self.anth_uncached_input = self.anth_uncached_input.max(inp);
        }
        if let Some(cr) = u.get("cache_read_input_tokens").and_then(Value::as_u64) {
            self.anth_cache_read = self.anth_cache_read.max(cr);
        }
        if let Some(cw) = u.get("cache_creation_input_tokens").and_then(Value::as_u64) {
            self.anth_cache_write = self.anth_cache_write.max(cw);
        }
        if let Some(out) = u.get("output_tokens").and_then(Value::as_u64) {
            self.anth_output = self.anth_output.max(out);
        }
    }

    fn ingest_openai_usage(&mut self, u: &Map<String, Value>) {
        // Chat Completions (`prompt_tokens` / `completion_tokens`)
        if let Some(pt) = u.get("prompt_tokens").and_then(Value::as_u64) {
            self.oai_total_input = self.oai_total_input.max(pt);
        }
        if let Some(ct) = u.get("completion_tokens").and_then(Value::as_u64) {
            self.oai_output = self.oai_output.max(ct);
        }
        if let Some(details) = u.get("prompt_tokens_details").and_then(Value::as_object) {
            if let Some(cached) = details.get("cached_tokens").and_then(Value::as_u64) {
                self.oai_cached_input = self.oai_cached_input.max(cached);
            }
            if let Some(cw) = details.get("cache_write_tokens").and_then(Value::as_u64) {
                self.oai_cache_write = self.oai_cache_write.max(cw);
            }
        }

        // Responses API (`input_tokens` / `output_tokens` / `input_tokens_details.cached_tokens`)
        if let Some(it) = u.get("input_tokens").and_then(Value::as_u64) {
            self.oai_total_input = self.oai_total_input.max(it);
        }
        if let Some(ot) = u.get("output_tokens").and_then(Value::as_u64) {
            self.oai_output = self.oai_output.max(ot);
        }
        if let Some(cached_direct) = u.get("cached_input_tokens").and_then(Value::as_u64) {
            self.oai_cached_input = self.oai_cached_input.max(cached_direct);
        }
        if let Some(in_details) = u.get("input_tokens_details").and_then(Value::as_object) {
            if let Some(cached) = in_details.get("cached_tokens").and_then(Value::as_u64) {
                self.oai_cached_input = self.oai_cached_input.max(cached);
            }
            if let Some(cw) = in_details.get("cache_write_tokens").and_then(Value::as_u64) {
                self.oai_cache_write = self.oai_cache_write.max(cw);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn injects_provider_order_and_preserves_anthropic_payload() {
        let raw = br#"{
            "model": "deepseek/deepseek-v4",
            "max_tokens": 4096,
            "thinking": {"type": "enabled", "budget_tokens": 2048},
            "messages": [{"role": "user", "content": [{"type": "text", "text": "hi", "cache_control": {"type": "ephemeral"}}]}]
        }"#;
        let parsed =
            parse_client_request(ApiDialect::AnthropicMessages, raw, Some("sess-42")).unwrap();
        assert_eq!(parsed.session_id, "sess-42");

        let order = vec!["alpha/fp8".to_string(), "beta/fp8".to_string()];
        let mutated = build_upstream_body(parsed, "deepseek/deepseek-v4", Some(&order)).unwrap();
        let v: Value = serde_json::from_slice(&mutated).unwrap();
        assert_eq!(v["provider"]["order"], json!(["alpha/fp8", "beta/fp8"]));
        assert_eq!(v["provider"]["allow_fallbacks"], json!(false));
        assert_eq!(v["thinking"]["budget_tokens"], json!(2048));
        assert_eq!(
            v["messages"][0]["content"][0]["cache_control"]["type"],
            json!("ephemeral")
        );
    }

    #[test]
    fn sse_tap_parses_anthropic_and_responses_streams() {
        let mut anth_tap = ResponseTelemetryTap::new(ApiDialect::AnthropicMessages, 200);
        anth_tap.feed_sse_bytes(
            b"event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"provider\":\"Venice\",\"usage\":{\"input_tokens\":200,\"cache_read_input_tokens\":9800,\"cache_creation_input_tokens\":0,\"output_tokens\":1}}}\n\n",
        );
        assert!(!anth_tap.saw_stream_done());
        anth_tap.feed_sse_bytes(
            b"event: message_delta\ndata: {\"type\":\"message_delta\",\"usage\":{\"output_tokens\":145}}\n\nevent: message_stop\ndata: {\"type\":\"message_stop\"}\n\n",
        );
        assert!(anth_tap.saw_stream_done());
        let rep = anth_tap.finish(false);
        assert_eq!(rep.served_provider.as_deref(), Some("Venice"));
        assert_eq!(rep.total_input_tokens, 10_000);
        assert_eq!(rep.cached_input_tokens, 9_800);
        assert_eq!(rep.output_tokens, 145);

        let mut resp_tap = ResponseTelemetryTap::new(ApiDialect::OpenAiResponses, 200);
        resp_tap.feed_sse_bytes(
            b"data: {\"type\":\"response.completed\",\"response\":{\"provider\":\"Together\",\"usage\":{\"input_tokens\":5000,\"input_tokens_details\":{\"cached_tokens\":4500},\"output_tokens\":200}}}\n\n",
        );
        assert!(resp_tap.saw_stream_done());
        let rep2 = resp_tap.finish(false);
        assert_eq!(rep2.served_provider.as_deref(), Some("Together"));
        assert_eq!(rep2.total_input_tokens, 5_000);
        assert_eq!(rep2.cached_input_tokens, 4_500);
        assert_eq!(rep2.output_tokens, 200);
    }
}
