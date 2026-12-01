# Data governance

**English** · [简体中文](zh-CN/data-governance.md)

## 1. Local harness scanning (read-only counters only)

`cmr-harnesses` reads local BYOM coding/work harness session files in read-only mode to estimate
per-model output/input ratios ($r$) and prompt-cache hit rates ($c$). **No prompt text, source code,
file diffs, tool arguments, or model completions are stored or forwarded by the scanner** — only
canonical model slugs, timestamps, and integer token counts (`total_input_tokens`,
`cached_input_tokens`, `cache_write_tokens`, `output_tokens`) are aggregated in memory.

| Harness key        | Default local root scanned                                                |
| ------------------ | ------------------------------------------------------------------------- |
| `claude_code`      | `~/.claude/projects/**/*.jsonl`                                           |
| `codex`            | `~/.codex/sessions/**/*.jsonl`                                            |
| `deepseek_harness` | `~/.dsh/sessions/**/*.{jsonl,jsonl.zstd}` (or `DSH_HOME`)                 |
| `cline`            | VS Code / Cursor / VSCodium / Windsurf `globalStorage/saoudrizwan.claude-dev/tasks/*` |
| `roo_code`         | VS Code / Cursor / VSCodium / Windsurf `globalStorage/rooveterinaryinc.roo-cline/tasks/*` |
| `kilo_code`        | VS Code / Cursor / VSCodium / Windsurf `globalStorage/kilocode.kilo-code/tasks/*` |
| `pi_agent`         | `~/.pi/agent/sessions/**/*.jsonl`                                         |
| `goose`            | `~/.local/share/goose/sessions` (or platform app-data equivalent)         |
| `continue_dev`     | `~/.continue/dev_data/**/*.jsonl`                                         |
| `aider`            | `~/.aider.analytics.jsonl`                                                |
| `router_ledger`    | `<data_dir>/usage_ledger.jsonl`                                           |

Disable any scanner by removing its key from `workload.enabled_harnesses` in `config.toml` (set
`enabled_harnesses = []` to disable all external local scanning).

## 2. What is stored on disk

`<data_dir>` (default `~/.cheapest-model-router`, or `CMR_DATA_DIR`) stores four lightweight files:

| File                    | Stored contents                                                                       | Contains prompt text? |
| ----------------------- | ------------------------------------------------------------------------------------- | --------------------- |
| `config.toml`           | Filter, workload, escalation, cache-anomaly, and budget preferences                   | No                    |
| `model_index.json`      | Cached OpenRouter `GET /api/v1/models` model directory                                | No                    |
| `catalog_snapshot.json` | Cached OpenRouter endpoint quotes & metadata for active models                        | No                    |
| `usage_ledger.jsonl`    | Timestamp, harness tag, model ID, provider tag, hashed/opaque session ID, token ints  | No                    |

Deleting `<data_dir>/usage_ledger.jsonl` while the router is stopped resets all historical router
ledger entries cleanly.

## 3. Outbound network destinations

| Trigger                              | Destination                                                                              | Data sent                                                                 |
| ------------------------------------ | ---------------------------------------------------------------------------------------- | ------------------------------------------------------------------------- |
| Model directory sync (every 6h)      | `GET {openrouter_base_url}/models`                                                       | Public `GET` request (no user or prompt data)                             |
| Active & on-demand endpoint sync     | `GET {openrouter_base_url}/models/{id}/endpoints`, OpenRouter `effective-pricing` & page | Model slug only (`GET`, no user or prompt data)                           |
| Proxied inference requests           | `server.openrouter_base_url` (`https://openrouter.ai/api/v1/*`)                          | Your client harness's exact request payload + injected `provider.order`   |

## 4. Controlling upstream provider data retention

OpenRouter routes each request solely to the endpoints listed in `"provider": {"order": [...], "allow_fallbacks": false}`.
Use `filters.data_policies` in `config.toml` (or the Web Control Plane) to restrict which upstream
providers are eligible:

- `["private"]` — only zero-data-retention providers that neither retain logs nor train on prompts.
- `["private", "logs"]` — allow operational logging providers while excluding training (`"train"`).
- `[]` *(default)* — allow all eligible providers ranked purely by cost and performance filters.
