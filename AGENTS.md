# AGENTS.md

Guidance for AI coding agents working in this repository. Human contributors should start with
[CONTRIBUTING.md](CONTRIBUTING.md) and [docs/development.md](docs/development.md); this file
condenses the same rules into a form that is quick to act on.

## Project in one paragraph

`cheapest-model-router` is a lightweight standalone Rust gateway (`cmr-core`, `cmr-harnesses`,
`cmr-server`) paired with a standalone DeepSeek Harness (`@deepseek-ai/dsh`) Cordis plugin
(`plugins/dsh-cheapest-model-router`). It exposes native OpenAI Chat Completions
(`/v1/chat/completions`), OpenAI Responses (`/v1/responses`), and Anthropic Messages
(`/v1/messages`) endpoints without intermediate protocol translation, learns recent per-model
output/input ratios ($r$) and prompt-cache hit rates ($c$) from local BYOM coding/work harnesses,
evaluates live UTC scheduled provider quotes using the exact formula and filters of
[`weizyyy/model-price-index`](https://github.com/weizyyy/model-price-index), routes to
`"provider": {"order": ["lowest", "2nd-lowest", ...], "allow_fallbacks": false}`, escalates to
subsequent providers on sliding-window `429` frequency, enforces per-model/per-period
USD/1M-total-token budget caps, and quarantines cache-anomalous providers into a Standby Pool
after all in-flight streams drain.

## Setup and checks

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

node --test plugins/dsh-cheapest-model-router/test/plugin.test.mjs
```

Run all of the above before you report a code change as finished. None of the automated tests
require an OpenRouter API key or external network access. CI runs the same commands across Linux,
Windows, and macOS, so avoid platform-specific path assumptions and shell-specific syntax in code
and tests.

CI runs only the jobs the changed files can affect; the classification table is in
[docs/development.md](docs/development.md#2-commands-and-ci-matrix). A documentation-only change
skips the Rust compilation matrix unless workflow or root manifest files changed. When you add a
new top-level file or directory, classify it in `.github/workflows/ci.yml`. Keep a change's
documentation in the same pull request as its code.

## Where things are

| Path                                        | Contents                                                                                                     |
| ------------------------------------------- | ------------------------------------------------------------------------------------------------------------ |
| `crates/cmr-core/src/model.rs`              | Domain types: catalog models, endpoints, `TokenRates`, `ScheduleRule`, `EvaluatedOffer`, workload ratios     |
| `crates/cmr-core/src/config.rs`             | `RouterConfig` schema and defaults (`server`, `filters`, `workload`, `escalation`, `cache_anomaly`, `budgets`) |
| `crates/cmr-core/src/pricing.rs`            | 1:1 Rust port of `weizyyy/model-price-index` filtering, UTC schedule windows, cost math, budget window scan  |
| `crates/cmr-core/src/router_state.rs`       | Deterministic `RouterEngine`: active pool, candidates, standby pool, `in_flight_count`, 429 & cache trackers |
| `crates/cmr-core/src/protocol.rs`           | Surgical top-level JSON `provider` mutator + streaming SSE / JSON usage & attempt telemetry tap              |
| `crates/cmr-harnesses/src/`                 | Read-only local BYOM harness workload scanners (`claude_code`, `codex`, `deepseek_harness` zstd, etc.)       |
| `crates/cmr-server/src/proxy.rs`            | `axum` + `reqwest` streaming forwarder for OpenAI Chat, OpenAI Responses, Anthropic Messages, `/v1/models`   |
| `crates/cmr-server/src/state.rs`            | `AppState`, RAII `InFlightGuard` drain barrier, disk persistence, `usage_ledger.jsonl` writer                |
| `crates/cmr-server/src/catalog_sync.rs`     | Direct OpenRouter `/models`, `/models/{id}/endpoints`, `effective-pricing`, and policy sync                   |
| `crates/cmr-server/src/admin_api.rs`        | Control Plane REST & SSE endpoints (`/healthz`, `/api/admin/*`) and embedded static asset handlers           |
| `crates/cmr-server/src/notifier.rs`         | Cross-platform non-blocking OS interactive dialogs (Windows WinForms, macOS `osascript`, Linux `zenity`)     |
| `crates/cmr-server/assets/`                 | Embedded bilingual (`EN` / `中文`) Web Control Plane (`index.html`, `styles.css`, `app.js`)                   |
| `crates/cmr-server/tests/proxy_e2e.rs`      | End-to-end TCP + streaming SSE integration test against a mock OpenRouter server                             |
| `plugins/dsh-cheapest-model-router/`        | Standalone `@deepseek-ai/dsh` Cordis plugin (`package.json`, `cordis.patch.yml`, `src/`, `lib/`, `locale/`)  |
| `config.example.toml`, `.env.example`       | Annotated configuration and environment variable templates                                                   |
| `docs/`, `docs/zh-CN/`                      | Documentation in English and Simplified Chinese with identical file names and section numbers                |

Read these before changing behavior:

- [docs/architecture.md](docs/architecture.md) — crate boundaries, pricing math, pool state machine, and in-flight drain timing.
- [docs/interfaces.md](docs/interfaces.md) — CLI flags, HTTP proxy routes, Admin REST/SSE contracts, ledger schemas, and DSH plugin hooks.
- [docs/configuration.md](docs/configuration.md) — every configuration section and environment variable.

## Hard rules

1. **Native multi-protocol passthrough (no cross-protocol transcoding).** OpenRouter natively serves
   `/api/v1/chat/completions`, `/api/v1/responses`, and `/api/v1/messages` with
   `"provider": {"order": [...], "allow_fallbacks": false}`. Do not transcode Anthropic Messages or
   OpenAI Responses into Chat Completions; preserve all wire-native fields (`thinking` signatures,
   `cache_control`, `previous_response_id`, native tools) and mutate only top-level routing keys in
   `cmr-core::protocol`.
2. **Keep `cmr-core` pure.** `crates/cmr-core` must have zero network I/O, zero filesystem I/O, and
   zero async runtime dependency. Pass `DateTime<Utc>` explicitly into pricing and state-machine
   functions so every schedule boundary and eviction transition stays deterministically testable.
3. **Preserve 1:1 parity with `weizyyy/model-price-index`.** Filter semantics (`quantization`,
   `data_policies`, `throughput`, `require_stream_cancellation`, `include_non_standard_tiers`,
   `use_providers_data`, `cache_warning_tolerance_pp`, `exclude_below_cache_threshold`), weekly UTC
   period splitting (`periods_for`), and cost formulas in `crates/cmr-core/src/pricing.rs` must
   match upstream `dist/pricing.js`.
4. **Custom-endpoint harnesses only.** `crates/cmr-harnesses` scans coding and work harnesses that
   support user-configured OpenAI-, Anthropic-, or OpenRouter-compatible API endpoints (`claude_code`,
   `codex`, `deepseek_harness`, `cline`, `roo_code`, `kilo_code`, `pi_agent`, `goose`,
   `continue_dev`, `aider`, `router_ledger`) so observed token ratios match routable traffic.
5. **Respect post-turn-1 cache anomaly & in-flight drain invariants.** Turn #1 of any session is
   excluded from cache-shortfall checks. When an anomaly fires while `in_flight_count > 0`, queue a
   `PendingCacheEviction` and apply it **only** when `in_flight_count` reaches `0` (via RAII
   `InFlightGuard::drop`). Never strand `in_flight_count` on cancelled streams or upstream errors.
6. **Secrets stay out of files, logs, and API responses.** Prefer `OPENROUTER_API_KEY` from the
   environment. Never log bearer tokens or `x-api-key` headers, never echo `openrouter_api_key` in
   `GET /api/admin/status`, and never read or print the user's untracked `.env` or `config.local.toml`.
7. **Harness scanners read token counters only.** Local session scanners extract model slugs,
   session identifiers, timestamps, and integer token counts — never persist or forward prompt/code
   bodies from local harness logs.
8. **Do not upgrade pinned workspace dependencies as a side effect.** Change `Cargo.toml`,
   `Cargo.lock`, or `plugins/dsh-cheapest-model-router/package.json` dependency versions only when
   the task explicitly calls for a dependency change.
9. **Document interfaces first.** Any change to `RouterConfig`, CLI flags, `/api/admin/*` payloads,
   or DSH plugin options updates `docs/interfaces.md` and `docs/configuration.md` (plus their
   `docs/zh-CN/` counterparts) alongside the implementation.

## Things that need the user's go-ahead

- Making live requests to `https://openrouter.ai` with a real `OPENROUTER_API_KEY` (incurs real
  token charges).
- Editing untracked user configuration (`~/.cheapest-model-router/config.toml`, `config.local.toml`,
  `.env`) or deleting files inside `<data_dir>`.
- Adding new Cargo crates or npm dependencies.

## Conventions

- Rust edition 2021, zero `clippy` warnings (`-D warnings`), formatted with standard `rustfmt`.
- Code comments, rustdoc, CLI `--help`, and default documentation are in **English**; every document
  under `docs/` has a matching Simplified Chinese edition under `docs/zh-CN/` with the same file
  name and section numbers.
- Web Control Plane (`crates/cmr-server/assets/app.js`) and DeepSeek Harness plugin locales
  (`plugins/dsh-cheapest-model-router/locale/{en-US,zh-CN}.json`) keep `en` and `zh` translation keys
  in lockstep; never hard-code untranslated UI strings in DOM builders.
- Keep `plugins/dsh-cheapest-model-router/lib/index.js` and `lib/index.d.ts` synchronized with
  `src/*.ts` whenever plugin TypeScript sources change, and verify with `node --test`.

## Common tasks

**Add a configuration key**

1. Add the field, doc comment, and `Default` value in `crates/cmr-core/src/config.rs`.
2. Add an annotated entry in `config.example.toml`.
3. Update `docs/configuration.md` and `docs/interfaces.md`, plus `docs/zh-CN/configuration.md` and
   `docs/zh-CN/interfaces.md`.
4. Wire the control into `crates/cmr-server/assets/` (with both `en` and `zh` labels) if user-facing
   in the Web Control Plane, and cover behavior with a test in `cmr-core` or `tests/proxy_e2e.rs`.

**Add a BYOM harness scanner**

1. Verify the harness supports configuring custom OpenAI-, Anthropic-, or OpenRouter-compatible API
   base URLs (Hard rule 4).
2. Implement read-only token counter extraction in `crates/cmr-harnesses/src/`, distinguishing
   inclusive (`input_tokens` includes `cached`) vs. disjoint (`uncached + cache_read + cache_write`)
   token accounting.
3. Register the harness key in `WorkloadConfig::default` (`crates/cmr-core/src/config.rs`),
   `config.example.toml`, and `crates/cmr-harnesses/src/lib.rs`, with a fixture test.
4. Document the log path and accounting rule in `docs/architecture.md`, `docs/data-governance.md`,
   and their `docs/zh-CN/` counterparts.

**Change an Admin API or DSH plugin route**

1. Update `docs/interfaces.md` and `docs/zh-CN/interfaces.md`.
2. Update `crates/cmr-server/src/admin_api.rs`, `crates/cmr-server/assets/app.js`, and
   `plugins/dsh-cheapest-model-router/{src,lib}/` together.
3. Run both `cargo test --workspace` and `node --test plugins/dsh-cheapest-model-router/test/plugin.test.mjs`.

## Before you finish

- `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo test --workspace`, and `node --test plugins/dsh-cheapest-model-router/test/plugin.test.mjs`
  all pass.
- Behavior or configuration changes are reflected in both `docs/` and `docs/zh-CN/` with matching
  file names and section numbers, plus `README.md` / `README.zh-CN.md` if top-level usage changed.
- User-visible changes have an entry under `[Unreleased]` in `CHANGELOG.md`.
- Your summary states clearly what was verified automatically and what requires live OpenRouter
  credentials or real harnesses.

## Commits and pull requests

Write a concise summary line stating what changed, followed by a body explaining why when it is not
obvious. English or Chinese are both welcome. Keep each pull request focused on one logical change
and complete `.github/PULL_REQUEST_TEMPLATE.md`.

This is a public repository. Commit messages, pull request titles and descriptions, review replies,
and issue comments must not contain links to agent or chat sessions, `Claude-Session:` or similar
trailers, session or conversation IDs, local machine paths, usernames, or personal email addresses
beyond standard Git author metadata. This rule overrides attribution templates supplied by agent
tooling.
