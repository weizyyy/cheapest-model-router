# `dsh-cheapest-model-router` — DeepSeek Harness Standard Plugin

English | [简体中文](README.zh-CN.md)

A standard [Cordis](https://github.com/cordiverse/cordis)-powered bundle & host plugin for [**DeepSeek Harness (`@deepseek-ai/dsh`)**](https://github.com/deepseek-ai/deepseek-harness), adhering to `@deepseek-ai/dsh-package-manifest` (`dsh.manifestVersion: 1`).

## Features

1. **Non-Destructive Gateway Route Injection (`cordis.patch.yml`)**:
   - Configures `@deepseek-ai/dsh-llm-pi-ai` `providers` dictionary routes (`cheapest-router` for OpenAI Completions + `cheapest-router-messages` for Anthropic Messages) pointing to the local `cheapest-model-router` Rust daemon (settings merge per provider key).
2. **KV-Cache-Safe Sticky Session Headers (`llm-pi-ai/request-headers`)**:
   - Contributes `x-session-id` (derived from DSH `request.sessionId`) and `x-harness-name: deepseek-harness` on the HTTP transport layer without mutating frozen model-visible message prefixes.
3. **Real-Time Disjoint Token & Cache Telemetry (`session/event`)**:
   - Listens to committed `assistant/message` events on non-proxied DSH routes and forwards disjoint `TokenUsage` (`inputTokens + cacheReadTokens + cacheWriteTokens`, `cacheReadTokens`, `outputTokens`) to `/api/admin/telemetry/ingest` without double-counting proxied `routePrefixes` turns.
4. **SSE Alert Bridge & Reversible Lifecycle**:
   - Streams `429` escalation and cache-hit-rate anomaly alerts onto the Cordis event bus (`cheapest-router/alert`), optionally auto-starts `cheapest-model-router serve`, and unwinds every listener, tool, and child process cleanly when unmounted.
5. **Agent Tools**:
   - Registers `cmr_router_status` and `cmr_router_manage` when `ctx.tools` is available.

## Usage in DeepSeek Harness

### Apply as a Patch Overlay

```bash
npx @deepseek-ai/dsh web --patch ./plugins/dsh-cheapest-model-router/cordis.patch.yml
```

### Install as a Profile Bundle

Install via DeepSeek Harness Plugin Manager (`installBundle`) pointing to `./plugins/dsh-cheapest-model-router` (or your Git repository with `&path:/plugins/dsh-cheapest-model-router`).

## Run Plugin Tests

```bash
cd plugins/dsh-cheapest-model-router
npm test
```
