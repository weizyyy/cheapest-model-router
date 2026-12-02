# Changelog

All notable changes to this project are documented in this file.
The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and the project follows [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.1.1] - 2026-12-02

### Fixed

- Aligned `dsh-cheapest-model-router` (`cordis.patch.yml`, `src/`, `lib/`) with `@deepseek-ai/dsh` v0.2+ / Cordis 4 contracts: `llm-pi-ai` `providers` dictionary schema (`thinkingFormat: openrouter`, `supportsUsageInStreaming: true`), `ctx.provide('cheapestModelRouter')`, Cordis 4 object logger compatibility, and `ToolDefinition.output` schemas for `cmr_router_status` / `cmr_router_manage`.
- Fixed multi-frame Zstandard (`session.vN.jsonl.zstd`) container decoding and v4 `request/header` model fallback in `cmr-harnesses` so all appended DeepSeek Harness event batches are scanned.
- Fixed an SSE stream settlement race in `cmr-server::proxy` where downstream clients closing immediately upon reading `[DONE]` / `message_stop` / `response.completed` could drop usage ledger accounting before upstream EOF.
- Bounded post-turn-1 session cache-hit-rate denominators in `cmr-core::router_state` by the previously established session context watermark so newly appended large file/tool outputs do not trigger false-positive cache-shortfall evictions.

### Changed

- Upgraded Rust workspace dependencies (`toml` 1.2, `axum` 0.8, `tower-http` 0.7, `sha2` 0.11, `ruzstd` 0.9, `dirs` 7.0) and adapted `ruzstd` Zstandard stream decoding and `axum` 0.8 route parameter syntax.

## [0.1.0] - 2026-12-02

Initial release.

[Unreleased]: https://github.com/weizyyy/cheapest-model-router/compare/v0.1.1...HEAD
[0.1.1]: https://github.com/weizyyy/cheapest-model-router/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/weizyyy/cheapest-model-router/releases/tag/v0.1.0
