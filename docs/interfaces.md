# Interface reference

**English** · [简体中文](zh-CN/interfaces.md)

## 1. Command-line interface (`cheapest-model-router`)

Global option (must appear before or after the subcommand):

- `-c, --config <PATH>` (env: `CMR_CONFIG`): Path to `config.toml` (defaults to `<data_dir>/config.toml`).

| Subcommand                  | Arguments                               | Description                                                                   |
| --------------------------- | --------------------------------------- | ----------------------------------------------------------------------------- |
| `serve` *(default)*         | `-l, --listen <ADDR>` (`CMR_LISTEN`)    | Start the HTTP proxy server, background sync loops, and Web Control Plane     |
| `scan-harnesses`            | none                                    | Scan local BYOM harness logs and print per-model observed `(r, c)` statistics |
| `rank`                      | `[MODEL]` (optional substring filter)   | Sync catalog + workloads and print live UTC period rankings & `provider.order`|
| `init-config`               | `[OUTPUT]` (default `config.toml`)      | Write an annotated default TOML configuration file                            |

## 2. AI inference proxy routes

All inference endpoints preserve upstream streaming SSE (`text/event-stream`) and non-streaming JSON
wire schemas while injecting `"provider": {"order": [...], "allow_fallbacks": false}`.

| Method & Route                                                         | Wire Protocol              | Upstream OpenRouter Target   |
| ---------------------------------------------------------------------- | -------------------------- | ---------------------------- |
| `POST /v1/chat/completions`, `/api/v1/chat/completions`, `/chat/completions` | OpenAI Chat Completions | `POST /chat/completions`     |
| `POST /v1/responses`, `/api/v1/responses`, `/responses`                | OpenAI Responses API       | `POST /responses`            |
| `POST /v1/messages`, `/api/v1/messages`, `/messages`                   | Anthropic Messages API     | `POST /messages`             |
| `POST /v1/messages/count_tokens`, `/api/v1/messages/count_tokens`      | Anthropic Token Counting   | `POST /messages/count_tokens`|
| `GET /v1/models`, `/api/v1/models`, `/models`                          | Model Discovery            | `GET /models` (or cached catalog) |

### 2.1 Authentication & session headers

- Incoming `Authorization: Bearer <key>` or `x-api-key: <key>` is forwarded upstream unless the
  token is empty or a local placeholder (`"cmr"`, `"cmr-local"`, `"local"`, `"dummy"`, `"none"`,
  `"router"`), in which case `server.openrouter_api_key` / `OPENROUTER_API_KEY` is substituted.
- Incoming `x-session-id` is preserved (or synthesized deterministically from session metadata) and
  forwarded to OpenRouter to maintain provider sticky routing for prompt caches.
- Response header `x-cmr-provider-order` reports the comma-joined `provider.order` used for that
  dispatch.

## 3. Control Plane & Administrative HTTP/SSE API

| Method & Route                      | Request Body                                                         | Response / Behavior                                                           |
| ----------------------------------- | -------------------------------------------------------------------- | ----------------------------------------------------------------------------- |
| `GET /healthz`                      | —                                                                    | `{ status: "ok", service, version, catalogModels, unresolvedAlerts }`         |
| `GET /api/admin/status`             | —                                                                    | Full dashboard snapshot (`hasApiKey`, `catalogMeta`, `availableModels`, `config` with API key redacted, `pools`, `periodsByModel`, `alerts`, `workloads`, `harnessScan`) |
| `GET /api/admin/events`             | —                                                                    | `text/event-stream` pushing `alert_created`, `alert_updated`, `pools_changed`, `config_updated`, `workloads_updated`, `request_completed` |
| `POST /api/admin/alerts/{id}/action` | `{ "action": "accept_candidate" \| "dismiss_keep_state" \| "restore_evicted_provider" \| "resume_forwarding" }` | Resolves an interactive alert and mutates the pool |
| `POST /api/admin/pools/mutate`      | `{ "modelId": "...", "providerTag": "...", "op": "restore" \| "exclude" \| "promote" \| "resume" }` | Manual standby restore, exclusion, promotion, or circuit-breaker resume |
| `PUT /api/admin/config`             | Full `RouterConfig` JSON                                             | Updates live configuration and saves `<data_dir>/config.toml`                 |
| `POST /api/admin/harnesses/rescan`  | —                                                                    | Re-scans local BYOM harnesses immediately and returns `{ ok, totalRecords, recordsByHarness }` |
| `POST /api/admin/catalog/refresh`   | —                                                                    | Refreshes live OpenRouter quotes for active models and returns `{ ok, models }` |
| `POST /api/admin/models/load`       | `{ "query": "deepseek/deepseek-v3.2" }`                              | Hydrates matching model(s) on-demand from OpenRouter `/endpoints`             |
| `POST /api/admin/telemetry/ingest`  | `{ harness, model, sessionId?, totalInputTokens, cachedInputTokens, cacheWriteTokens, outputTokens }` | Appends live external harness telemetry (used by DSH plugin) |

## 4. Persistent state files (`<data_dir>`)

| File                    | Format | Contents                                                                                       |
| ----------------------- | ------ | ---------------------------------------------------------------------------------------------- |
| `config.toml`           | TOML   | Active `RouterConfig`                                                                          |
| `model_index.json`      | JSON   | Cached OpenRouter `GET /api/v1/models` directory                                               |
| `catalog_snapshot.json` | JSON   | Cached OpenRouter endpoint quotes & metadata for active models                                 |
| `usage_ledger.jsonl`    | JSONL  | Append-only token telemetry (`timestamp`, `source`, `model`, `provider`, `session_id`, counts) |

## 5. DeepSeek Harness plugin contract (`dsh-cheapest-model-router`)

- **Manifest**: `package.json` `dsh: { manifestVersion: 1, bundle: { patch: "./cordis.patch.yml", listedByDefault: true } }`.
- **Route registration**: `@deepseek-ai/dsh-llm-pi-ai` `providers` dictionary entries (`cheapest-router` for OpenAI + `cheapest-router-messages` for Anthropic Messages) pointing to the local router, plus optional `cmr_router_status` / `cmr_router_manage` agent tools (`ToolDefinition.output` JSON object schema).
- **Hooks**:
  - `llm-pi-ai/request-headers` (synchronous waterfall): injects `x-session-id` per DSH session.
  - `session/event` (`assistant/message`): computes `totalInput = input + cacheRead + cacheWrite`
    and posts non-proxied DSH turns to `POST /api/admin/telemetry/ingest` (turns routed via
    `routePrefixes` are already captured directly by the gateway).
  - Background SSE listener on `GET /api/admin/events` to relay `429` escalation and cache-anomaly
    alerts into the DSH host logger/callbacks.
