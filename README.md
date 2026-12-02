<div align="center">

# Cheapest Model Router

**Workload-aware OpenRouter provider router for OpenAI Chat, OpenAI Responses, and Anthropic Messages APIs.**

[![CI](https://github.com/weizyyy/cheapest-model-router/actions/workflows/ci.yml/badge.svg)](https://github.com/weizyyy/cheapest-model-router/actions/workflows/ci.yml) [![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE) [![Rust](https://img.shields.io/badge/rust-1.89%2B-dea584.svg?logo=rust)](Cargo.toml) [![Pricing Engine](https://img.shields.io/badge/pricing-model--price--index-0f766e.svg)](https://github.com/weizyyy/model-price-index)

**English** · [简体中文](README.zh-CN.md) · [Documentation](docs/README.md) · [DeepSeek Harness Plugin](plugins/dsh-cheapest-model-router/README.md)

</div>

`cheapest-model-router` learns your real output/input ratios ($r$) and prompt-cache hit rates ($c$) from local harnesses, queries live OpenRouter provider quotes and UTC scheduled rates directly, ranks them using the pricing formula and filters of [`weizyyy/model-price-index`](https://github.com/weizyyy/model-price-index), and guards against `429` bottlenecks and silent prompt-cache misses.

## Why This Exists

Open-weight models on OpenRouter are served by dozens of providers whose real cost depends heavily on **prompt-cache hit rates**, **scheduled UTC off-peak discounts**, and **output/input token ratios** — yet static config files force you either to let OpenRouter fall back across arbitrary providers (breaking KV cache locality) or to hard-code a single provider that may rate-limit or silently stop hitting cache.

`cheapest-model-router` addresses this as a single self-contained Rust binary (plus a standalone [`@deepseek-ai/dsh`](plugins/dsh-cheapest-model-router/README.md) Cordis plugin) built around **native multi-protocol passthrough**:

- **No cross-protocol schema translation**: OpenRouter natively serves `/api/v1/chat/completions`, `/api/v1/responses`, and `/api/v1/messages`, and accepts `"provider": {"order": [...], "allow_fallbacks": false}` on all three. Forwarding each wire protocol directly rather than translating into Chat Completions preserves protocol-specific fields (`thinking` signatures, `cache_control` breakpoints, `previous_response_id` chains, and native tool blocks).

- **Exact `model-price-index` math on your real local workload**: Automatically scans local BYOM harnesses over a rolling lookback window to compute per-model $r = \text{output} / \text{total input}$ and $c = \text{cached} / \text{total input}$, applies your configured quantization, privacy, throughput, stream-cancellation, and tier filters, and injects the two lowest-cost providers for the current UTC minute:

  ```json
  {
    "provider": {
      "order": ["lowest-tag", "2nd-lowest-tag"],
      "allow_fallbacks": false
    }
  }
  ```

> [!IMPORTANT]
> The embedded Web Control Plane and `/api/admin/*` APIs are unauthenticated by default and intended for local loopback use (`127.0.0.1:18420`). Do not expose the port directly to untrusted networks; see [SECURITY.md](SECURITY.md).

## Key Features

- **Native Multi-Protocol Proxy**: `POST /v1/chat/completions`, `POST /v1/responses`, `POST /v1/messages` (+ `/v1/messages/count_tokens`), and `GET /v1/models`.
- **Local BYOM Harness Discovery** *(read-only token counters only)*:
  - **Claude Code** (`~/.claude/projects/**/*.jsonl`)
  - **OpenAI Codex CLI** (`~/.codex/sessions/**/*.jsonl`)
  - **DeepSeek Harness (`dsh`)** (`~/.dsh/sessions/**/*.{jsonl,jsonl.zstd}` via pure-Rust `ruzstd`, plus live Cordis plugin telemetry)
  - **Cline**, **Roo Code**, **Kilo Code**, **Pi Coding Agent**, **Block Goose**, **Continue**, and **Aider**
- **Sliding-Window `429` Escalation (`1/5` default)**: When `429` / overload responses across the active pool reach the configured threshold, an interactive alert (native OS dialog + Web UI + DSH plugin event) presents the **3rd-lowest** provider's details and price for one-click expansion, then the **4th-lowest** if the expanded pool saturates again, and so on.
- **Cache-Hit Anomaly Guard with In-Flight Drain Barrier**:
  - Evaluates post-initial turns (**excluding turn #1** of every session) and triggers when either the session's average cache hit rate trails target $c$ by more than `cache_warning_tolerance_pp` **or** single-request cache misses hit `1/5` (or $K$ consecutive misses).
  - Waits until all currently streaming requests for that model finish (`in_flight_count == 0` via RAII `InFlightGuard`), then atomically moves the offending provider to the **Standby Pool** (`备选库`) and alerts you: dismiss to keep it excluded, restore manually, auto-promote the next cheapest candidate within your active period's budget (`auto_promote_within_budget`), or halt forwarding and return an HTTP error code to the harness (`halt_forwarding_on_anomaly`).
- **Per-Model & Per-Pricing-Period Budget Caps**: Set maximum USD per 1M total tokens per model and per scheduled UTC period (`period-0`, `period-1`, or custom UTC windows). When peak-hour rates exceed your cap, either fail fast with `Retry-After` pointing to the next cheaper window or hold background requests asynchronously (`WaitForCheaperPeriod`).

## Architecture Overview

```mermaid
flowchart TB
    H["BYOM Harnesses<br/>Claude Code · Codex · DSH · Cline/Roo/Kilo · Pi"]
    S["cmr-harnesses<br/>Read-Only Log Scanners"]
    M["OpenRouter Public APIs<br/>Live Quotes & UTC Schedules"]
    E["cmr-core<br/>MPI Pricing & Pool State Machine"]
    P["cmr-server<br/>Passthrough + SSE Tap + InFlightGuard"]
    O["OpenRouter Native APIs<br/>/chat/completions · /responses · /messages"]

    S -- "(r, c) ratios" --> E
    M -- "Live quotes & schedules" --> E
    H -- "OpenAI Chat / Responses · Anthropic Messages" --> P
    E <--> P
    P -- "provider: {order, allow_fallbacks: false}" --> O
```

| Component                              | Role                                                                                           |
| -------------------------------------- | ---------------------------------------------------------------------------------------------- |
| `crates/cmr-core`                      | Pure pricing math, UTC schedule splitter, pool/standby state machine, surgical JSON/SSE tap    |
| `crates/cmr-harnesses`                 | Read-only local session token scanners across 10 BYOM harnesses + router ledger                |
| `crates/cmr-server`                    | Single-binary `axum` proxy, OS dialogs, and embedded bilingual (`EN` / `中文`) Control Plane   |
| `plugins/dsh-cheapest-model-router`    | Standalone `@deepseek-ai/dsh` v1 Cordis plugin (`cordis.patch.yml`, sticky headers, telemetry) |

## Quick Start

```bash
export OPENROUTER_API_KEY="sk-or-v1-..."
cargo build --release

# Inspect local BYOM harness ratios and live UTC provider rankings
./target/release/cheapest-model-router scan-harnesses
./target/release/cheapest-model-router rank deepseek

# Start proxy + bilingual Web Control Plane on http://127.0.0.1:18420
./target/release/cheapest-model-router serve
```

Connect your harnesses:

- **Claude Code**:

  ```bash
  export ANTHROPIC_BASE_URL="http://127.0.0.1:18420"
  export ANTHROPIC_AUTH_TOKEN="$OPENROUTER_API_KEY"
  ```

- **OpenAI Codex CLI** (`~/.codex/config.toml`):

  ```toml
  model_provider = "cmr"
  [model_providers.cmr]
  name = "Cheapest Model Router"
  base_url = "http://127.0.0.1:18420/v1"
  env_key = "OPENROUTER_API_KEY"
  wire_api = "responses"
  ```

- **DeepSeek Harness (`@deepseek-ai/dsh`)**:

  ```bash
  npx @deepseek-ai/dsh web --patch ./plugins/dsh-cheapest-model-router/cordis.patch.yml
  ```

- **Cline / Roo Code / Kilo Code / Pi / Goose / Continue / Aider**: Point OpenAI Base URL to `http://127.0.0.1:18420/v1` (or Anthropic Base URL to `http://127.0.0.1:18420`).

## Documentation

| Guide                                         | Contents                                                                    |
| --------------------------------------------- | --------------------------------------------------------------------------- |
| [Getting started](docs/getting-started.md)    | Installation, API keys, CLI commands, connecting harnesses                  |
| [Configuration](docs/configuration.md)        | Full reference for `config.toml` and environment variables                  |
| [Architecture](docs/architecture.md)          | Pricing formulas, UTC period splitting, pool state machine, drain barrier   |
| [Interface reference](docs/interfaces.md)     | CLI, proxy endpoints, Admin REST/SSE APIs, state files, DSH plugin hooks    |
| [Data governance](docs/data-governance.md)    | Local read-only scanning boundaries, stored files, outbound privacy filters |
| [Troubleshooting](docs/troubleshooting.md)    | `429` bursts, `503` halts, model aliases, budget waits, headless Linux      |
| [Development](docs/development.md)            | Build/test commands, CI path classification, repository rules               |

Chinese editions of all guides are under [docs/zh-CN](docs/zh-CN/README.md). AI coding agents and LLM integrations can start directly at [AGENTS.md](AGENTS.md) and [llms.txt](llms.txt).

## Contributing & Security

Bug reports and pull requests are welcome — see [CONTRIBUTING.md](CONTRIBUTING.md) and [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md). Please report security vulnerabilities privately via [SECURITY.md](SECURITY.md).

## License & Acknowledgements

Released under the [MIT License](LICENSE). Pricing formulas, weekly UTC schedule-splitting logic, and filter semantics follow [Open-Weight Model Price Index (`weizyyy/model-price-index`)](https://github.com/weizyyy/model-price-index), while provider quotes and endpoint metadata are queried directly from OpenRouter's public APIs.
