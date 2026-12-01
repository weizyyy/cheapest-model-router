# Development

**English** · [简体中文](zh-CN/development.md)

Conventions and workflows for working on the code base. For the contribution process itself, see
[CONTRIBUTING.md](../CONTRIBUTING.md). AI coding agents will find a condensed version of these rules
in [AGENTS.md](../AGENTS.md).

## 1. Where to start reading

1. [architecture.md](architecture.md) — crate boundaries, pricing math, provider pool state machine,
   and in-flight stream drain guarantees.
2. [interfaces.md](interfaces.md) — CLI flags, proxy endpoints, Admin REST/SSE contracts, state
   files, and DeepSeek Harness plugin hooks.
3. [configuration.md](configuration.md) — every `config.toml` key and environment variable.

The English (`docs/`) and Chinese (`docs/zh-CN/`) editions share file names and section numbers so
cross-references such as `interfaces.md §3` resolve identically in both languages.

## 2. Commands and CI matrix

```bash
# Rust workspace
cargo fmt --all                        # format all Rust crates
cargo fmt --all -- --check             # check formatting without modifying files
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace                 # unit, scanner, and full E2E proxy tests (offline)

# DeepSeek Harness plugin
node --test plugins/dsh-cheapest-model-router/test/plugin.test.mjs
```

CI (`.github/workflows/ci.yml`) classifies changed paths first so documentation-only pull requests
finish in seconds without compiling the full multi-OS Rust matrix:

| Changed files                                                             | Rust (`ubuntu`, `windows`, `macos`) | DSH Plugin (`node 24`) |
| ------------------------------------------------------------------------- | ----------------------------------- | ---------------------- |
| `crates/**`, `Cargo.toml`, `Cargo.lock`, `config.example.toml`            | yes                                 |                        |
| `plugins/dsh-cheapest-model-router/**`                                    |                                     | yes                    |
| `docs/**`, `*.md`, `llms.txt`, `LICENSE`, `.env.example`, issue templates |                                     |                        |
| `.github/dependabot.yml`, `.gitattributes`, `.gitignore`                  |                                     |                        |
| Anything else (including `.github/workflows/**`)                          | yes                                 | yes                    |

The branch protection gate job (`All checks`) accepts a skipped job only when `Classify changes`
marked it unnecessary.

## 3. Project rules

1. **Native multi-protocol passthrough.** Do not transcode Anthropic Messages or OpenAI Responses
   payloads into Chat Completions; mutate only top-level routing keys in `cmr-core::protocol`.
2. **Pure `cmr-core`.** `crates/cmr-core` has zero network I/O, zero filesystem I/O, and zero async
   runtime coupling; pass `DateTime<Utc>` into pricing and state transitions explicitly.
3. **1:1 `weizyyy/model-price-index` parity.** Keep filter options, weekly UTC schedule boundaries,
   and cost formulas aligned with upstream `dist/pricing.js`.
4. **Custom-endpoint harnesses.** Scanners in `cmr-harnesses` target tools that allow configuring
   custom OpenAI-, Anthropic-, or OpenRouter-compatible API base URLs.
5. **Post-turn-1 cache anomaly & RAII drain barrier.** Turn #1 of every session is exempt from
   cache-shortfall checks; evictions to `standby_pool` happen atomically only when
   `in_flight_count == 0` via `InFlightGuard`.
6. **Secrets stay in the environment.** Never write real API keys into code, fixtures, logs, or
   administrative JSON responses.
7. **Interfaces and bilingual docs stay synchronized.** Update `docs/<file>.md` and
   `docs/zh-CN/<file>.md` in the same pull request whenever behavior or configuration changes.

## 4. Code style and testing

- **Rust**: Edition 2021, formatted with default `rustfmt`, zero warnings under
  `cargo clippy --workspace --all-targets -- -D warnings`. Prefer explicit error context (`anyhow::Context`)
  in `cmr-server` and typed domain structs/enums in `cmr-core`.
- **Comments and UI catalogs**: Source comments and rustdoc are in English. Web Control Plane text
  lives in the bilingual `I18N` dictionary inside `crates/cmr-server/assets/app.js` (`en` and `zh`),
  and DeepSeek Harness plugin strings live in `plugins/dsh-cheapest-model-router/locale/{en-US,zh-CN}.json`.
- **Testing layers**:
  - `crates/cmr-core`: Deterministic pricing, UTC boundary, 429 escalation, in-flight drain, and
    budget window tests using fixed UTC timestamps.
  - `crates/cmr-harnesses`: Multi-harness temporary directory fixtures (including Zstandard-framed
    `.jsonl.zstd` streams).
  - `crates/cmr-server/tests/proxy_e2e.rs`: Spawns a mock OpenRouter HTTP/SSE upstream and drives
    the full Axum router over TCP across Chat, Responses, and Anthropic Messages endpoints.
