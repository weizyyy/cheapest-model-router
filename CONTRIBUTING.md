# Contributing to Cheapest Model Router

**English** · [简体中文](CONTRIBUTING.zh-CN.md)

Thank you for your interest in the project. Bug reports, documentation fixes, BYOM harness
adapters, and code contributions are all welcome. Issues and pull requests may be written in
English or Chinese. AI coding agents working in this repository should read [AGENTS.md](AGENTS.md).

## Reporting bugs and requesting features

- Search the [existing issues](https://github.com/weizyyy/cheapest-model-router/issues) first to see if the problem or idea is already being tracked.
- Questions about setup, harness configuration, or early ideas belong in
  [Discussions](https://github.com/weizyyy/cheapest-model-router/discussions).
- Use the issue templates. For bugs, include the version or commit, operating system, the client
  harness and wire protocol (`OpenAI Chat`, `OpenAI Responses`, or `Anthropic Messages`), the
  model slug, and sanitized log lines.
- Remove OpenRouter API keys, local user paths, and prompt contents before posting logs.
- Report security problems privately; see [SECURITY.md](SECURITY.md).

## Development setup

Prerequisites: Rust 1.85+ (stable toolchain) and Node.js 24+ (for the DeepSeek Harness plugin test
suite).

```bash
git clone https://github.com/weizyyy/cheapest-model-router.git
cd cheapest-model-router
```

All automated checks run offline without an OpenRouter API key:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
node --test plugins/dsh-cheapest-model-router/test/plugin.test.mjs
```

[docs/development.md](docs/development.md) describes the workspace layout, coding conventions, CI
job classification, and how to test changes end-to-end.

## Pull requests

1. Open an issue first for anything larger than a small fix so the design can be agreed on.
2. Create a branch from `main` and keep each pull request focused on a single logical change.
3. Add or update deterministic state-machine tests in `crates/cmr-core`, fixture scanner tests in
   `crates/cmr-harnesses`, or full HTTP/SSE scenarios in `crates/cmr-server/tests/proxy_e2e.rs`.
4. Update documentation in both `docs/` and `docs/zh-CN/` (matching file names and section numbers)
   when behavior, CLI flags, APIs, or configuration keys change, and add an entry under
   `[Unreleased]` in `CHANGELOG.md`.
5. Ensure CI passes across all platforms.

Key repository rules enforced in review:

- **Native multi-protocol passthrough.** Do not transcode Anthropic Messages or OpenAI Responses
  into Chat Completions; keep `cmr-core::protocol` limited to surgical top-level routing injection
  and streaming telemetry inspection.
- **Pure `cmr-core`.** `crates/cmr-core` performs no network or filesystem I/O.
- **1:1 `model-price-index` parity.** Pricing math, filter options, and weekly UTC schedule
  splitting stay aligned with [`weizyyy/model-price-index`](https://github.com/weizyyy/model-price-index).
- **Custom-endpoint harnesses.** Scanners in `cmr-harnesses` target tools that allow configuring
  custom OpenAI-, Anthropic-, or OpenRouter-compatible API base URLs.
- **Secrets stay in the environment.** API keys are never written into code, fixtures, logs, or
  `/api/admin/status` payloads.

## Commit messages

Write a concise summary line stating what changed, followed by a body explaining why when it is not
obvious. Either English or Chinese is fine.

This repository is public. Keep commit messages and pull request text free of links to AI tool
sessions, session or conversation IDs, agent trailers, local machine paths, and personal contact
details.

## License

By contributing, you agree that your contributions are licensed under the [MIT License](LICENSE).
