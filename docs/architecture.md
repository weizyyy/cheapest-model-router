# Architecture

**English** · [简体中文](zh-CN/architecture.md)

## 1. Layered workspace design

`cheapest-model-router` is organized into three Rust crates with strict dependency direction plus a
standalone DeepSeek Harness (`@deepseek-ai/dsh`) Cordis plugin:

```mermaid
flowchart LR
    subgraph Harnesses["Local BYOM Harnesses"]
        CC["Claude Code · Anthropic Messages"]
        CX["Codex CLI · OpenAI Responses"]
        DSH["DeepSeek Harness + Cordis Plugin"]
        OTH["Cline · Roo · Kilo · Pi · Goose · Continue · Aider"]
    end

    subgraph CMR["cheapest-model-router (Single Binary)"]
        PROXY["cmr-server::proxy<br/>Native Passthrough + SSE Tap + InFlightGuard"]
        CORE["cmr-core<br/>MPI Pricing · UTC Schedules · Pool State Machine"]
        SCAN["cmr-harnesses<br/>Read-Only Log & Zstd Scanners"]
        UI["Embedded Web UI + Admin SSE + OS Popups"]
    end

    MPI["OpenRouter Public APIs<br/>/models · /endpoints · stats"]
    OR["OpenRouter Native Endpoints<br/>/chat/completions · /responses · /messages"]

    CC & CX & DSH & OTH -- "HTTP / SSE" --> PROXY
    SCAN -- "(r, c) workload ratios" --> CORE
    MPI -- "Live quotes, policies & schedules" --> CORE
    CORE <-- "provider.order / telemetry" --> PROXY
    CORE <--> UI
    PROXY -- "provider: {order, allow_fallbacks: false}" --> OR
```

- **`crates/cmr-core`** *(pure domain kernel — zero network/filesystem/async I/O)*:
  - `model.rs` / `pricing.rs`: 1:1 port of [`weizyyy/model-price-index`](https://github.com/weizyyy/model-price-index)
    (`eligible_endpoints`, quantization bit extraction, privacy & percentile throughput filters,
    weekly UTC schedule splitting `periods_for`, `current_rates`, `mpi_cost`, normalized
    per-1M-total-token cost, and forward 7-day `find_next_within_budget_window` scan).
  - `router_state.rs`: Deterministic per-model pool state machine (`active_order`,
    `candidate_offers`, `standby_pool`, `in_flight_count`, `pending_evictions`, `429` sliding
    window, post-turn-1 session/provider cache trackers, and circuit-breaker `HaltState`).
  - `protocol.rs`: Surgical top-level JSON `provider` mutator and zero-buffering streaming SSE /
    JSON usage & attempt telemetry tap across all three protocols.
- **`crates/cmr-harnesses`**:
  - Read-only local session scanners for BYOM coding/work harnesses (`claude_code`, `codex`,
    `deepseek_harness` including multi-frame `.jsonl.zstd` via `ruzstd`, `cline`, `roo_code`,
    `kilo_code`, `pi_agent`, `goose`, `continue_dev`, `aider`, and `router_ledger`).
- **`crates/cmr-server`**:
  - `axum` + `reqwest` streaming proxy, tiered direct OpenRouter synchronization (`/api/v1/models`
    directory + active-model `/endpoints`, `effective-pricing`, and policy hydration + on-demand
    lazy loading), RAII `InFlightGuard`, cross-platform native OS notifications (`notifier.rs`),
    and embedded bilingual Web Control Plane.
- **`plugins/dsh-cheapest-model-router`**:
  - Standard `@deepseek-ai/dsh` v1 Cordis bundle (`cordis.patch.yml`, `llm-pi-ai/request-headers`,
    and `session/event`).

## 2. Native multi-protocol passthrough

OpenRouter natively serves `/api/v1/chat/completions`, `/api/v1/responses`, and `/api/v1/messages`,
and honors `"provider": {"order": [...], "allow_fallbacks": false}` in all three. Translating
Anthropic Messages or OpenAI Responses into Chat Completions through an intermediate schema can
drop or alter protocol-specific fields such as extended-thinking signatures, `cache_control`
breakpoints, stateful `previous_response_id` chains, and native tool schemas. `cmr-core::protocol`
leaves every message, tool, and content block untouched, modifying only top-level `"model"` (when
aliased) and `"provider"`.

## 3. Cost formula, UTC schedules, and budget windows

Given a model's observed output/input ratio $r = \text{output} / \text{total input}$ and prompt-cache
hit ratio $c = \text{cached} / \text{total input}$ (or the endpoint's own `cacheHitRate` when
`filters.use_providers_data = true`), the `model-price-index` cost per 1M input tokens is:

$$\text{cost}_{\text{MPI}}(q, r, c) = p_{\text{in}}(1 - c) + p_{\text{cache}} c + p_{\text{out}} r$$

And the normalized cost per **1M total tokens** ($\text{input} + \text{output} = 1 + r$ units per
input unit) used for `per_million_total_tokens` budget caps is:

$$\text{cost}_{\text{total}}(q, r, c) = \frac{p_{\text{in}}(1 - c) + p_{\text{cache}} c + p_{\text{out}} r}{1 + r}$$

`periods_for` decomposes a week (`0..10080` UTC minutes from Monday `00:00` UTC) at every endpoint
`ScheduleRule` boundary so each resulting period has constant rates. At dispatch time `now`,
`current_rates` selects the active quote for every eligible endpoint, filters out offers above the
active period's budget cap, and sorts ascending by cost. When all offers exceed the cap,
`find_next_within_budget_window` scans forward up to 7 days across scheduled boundaries to compute
`Retry-After` or wait asynchronously (`WaitForCheaperPeriod`).

## 4. Provider pool, `429` escalation, and in-flight drain barrier

```mermaid
stateDiagram-v2
    [*] --> ActivePool: Top 2 cheapest within budget
    ActivePool --> EscalationPrompt: 429/Overload rate >= N/M (default 1/5)
    EscalationPrompt --> ActivePool: User accepts #3 (#4...) -> expand order & reset window
    ActivePool --> PendingDrain: Post-Turn-1 Cache Anomaly detected
    PendingDrain --> PendingDrain: in_flight_count > 0 (streams finishing)
    PendingDrain --> StandbyQuarantine: in_flight_count == 0 (InFlightGuard::drop)
    StandbyQuarantine --> ActivePool: Keep remaining / Auto-promote within budget / Manual restore
    StandbyQuarantine --> Halted: halt_forwarding_on_anomaly = true (returns 503 to harness)
    Halted --> ActivePool: User clicks Resume
```

1. **Excluding turn #1**: Session IDs are resolved from `x-session-id`, `session_id`,
   `prompt_cache_key`, OpenAI Responses `previous_response_id` chains (linked back to their
   originating session ID), Claude Code `metadata.user_id`, or a SHA-256 fingerprint of the first
   user turn. Turn #1 of every session is recorded as warm-up and never penalized for `0` cached
   tokens.
2. **Dual cache-anomaly triggers** (evaluated on turn $\ge 2$ when the cache-eligible prefix `min(total_input, prev_max_context)` meets `min_prompt_tokens_for_check`, so newly appended tool/file tokens on a turn do not cause false shortfalls):
   - Session cumulative post-turn-1 average cache hit rate over cache-eligible prefix tokens falls below
     `target_c - cache_warning_tolerance_pp / 100`, **or**
   - Single-request misses (`hit_ratio <= single_miss_max_hit_ratio`) reach `single_miss_numerator / single_miss_denominator`
     (default `1/5`) or `consecutive_miss_limit`.
3. **RAII in-flight drain barrier (`InFlightGuard`)**: Every proxied request increments
   `in_flight_count` on acquisition and decrements it inside `Drop` when the response body or SSE
   stream closes (including client disconnects or upstream errors). Eviction to `standby_pool`
   executes atomically at the exact instant `in_flight_count` reaches `0`, ensuring active streams
   are never torn down mid-generation while guaranteeing the very next request uses the updated
   `provider.order`.

## 5. Token normalization across protocols and harnesses

To avoid double-counting cached input tokens across ecosystems:

- **Inclusive input counters** (`total_input = input_tokens`, `cached = cached_tokens`):
  OpenAI Chat Completions (`prompt_tokens`), OpenAI Responses (`input_tokens`), OpenAI Codex CLI,
  and Cline/Roo/Kilo tasks recorded under OpenAI-compatible providers.
- **Disjoint input counters** (`total_input = uncached_input + cache_read + cache_write`,
  `cached = cache_read`):
  Anthropic Messages API, Claude Code JSONL logs, DeepSeek Harness `TokenUsage`, Pi Coding Agent,
  and Cline/Roo/Kilo tasks recorded under Anthropic providers.
