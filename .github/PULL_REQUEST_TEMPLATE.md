## Summary

<!-- What changed, and why? Link any related issue. -->

## Verification

<!-- Commands executed and any manual checks against harnesses or mock endpoints. -->

## Checklist

- [ ] `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D warnings` pass
- [ ] `cargo test --workspace` passes
- [ ] `node --test plugins/dsh-cheapest-model-router/test/plugin.test.mjs` passes (if plugin changed)
- [ ] Documentation updated in both `docs/` and `docs/zh-CN/` (if behavior, CLI, API, or config changed)
- [ ] `CHANGELOG.md` updated under `[Unreleased]` (for user-visible changes)
