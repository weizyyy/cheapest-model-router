# CLAUDE.md

Read and follow [AGENTS.md](AGENTS.md) before inspecting or modifying code in this repository.

## Quick verification checklist

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
node --test plugins/dsh-cheapest-model-router/test/plugin.test.mjs
```

## Key invariants (see `AGENTS.md` for full details)

- **Native multi-protocol passthrough**: Do not transcode Anthropic Messages (`/v1/messages`) or
  OpenAI Responses (`/v1/responses`) into Chat Completions; OpenRouter supports all three protocols
  and `"provider": {"order": [...], "allow_fallbacks": false}` natively.
- **Pure `cmr-core`**: Keep `crates/cmr-core` free of network, filesystem, and async runtime I/O.
- **Custom-endpoint harnesses**: Scanners in `cmr-harnesses` target tools that allow configuring
  custom OpenAI-, Anthropic-, or OpenRouter-compatible API base URLs.
- **In-flight drain barrier**: Turn #1 is excluded from cache-anomaly checks; evictions to the
  Standby Pool happen only when `in_flight_count == 0` via `InFlightGuard`.
- **Bilingual documentation lockstep**: Keep `docs/<file>.md` and `docs/zh-CN/<file>.md` synchronized
  with identical file names and section numbers.
- **Public repo hygiene**: Never include session URLs, conversation IDs, `Co-Authored-By` /
  `Claude-Session` agent trailers, or local machine paths in commits or pull requests.
