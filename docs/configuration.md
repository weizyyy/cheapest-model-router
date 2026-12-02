# Configuration

**English** · [简体中文](zh-CN/configuration.md)

`cheapest-model-router` reads `<data_dir>/config.toml` automatically if present, or any TOML path
passed via `--config <PATH>` / `CMR_CONFIG`. Changes saved in the Web Control Plane (`PUT /api/admin/config`)
are written back to the same file. Annotated defaults live in [`config.example.toml`](../config.example.toml).

## 1. Environment variables

| Variable             | Default                              | Purpose                                                                          |
| -------------------- | ------------------------------------ | -------------------------------------------------------------------------------- |
| `OPENROUTER_API_KEY` | unset                                | Fallback OpenRouter bearer key when incoming client requests omit a real key     |
| `CMR_CONFIG`         | `<data_dir>/config.toml`             | Path to the TOML configuration file                                              |
| `CMR_DATA_DIR`       | `~/.cheapest-model-router`           | Override `<data_dir>` when `server.data_dir` is unset                            |
| `CMR_LISTEN`         | `server.listen_addr`                 | Override `host:port` for `cheapest-model-router serve`                           |
| `RUST_LOG`           | `info,cmr_server=info,cmr_core=info` | Tracing filter directive (e.g. `debug` when diagnosing proxy headers)            |

## 2. `[server]` — Network, catalog sync, and notifications

| Key                             | Type            | Default                                                                      | Description                                                                                     |
| ------------------------------- | --------------- | ---------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------- |
| `listen_addr`                   | `string`        | `"127.0.0.1:18420"`                                                          | TCP bind address for AI proxy routes and the Web Control Plane                                  |
| `openrouter_base_url`           | `string`        | `"https://openrouter.ai/api/v1"`                                             | Upstream OpenRouter API root                                                                    |
| `openrouter_api_key`            | `string?`       | unset                                                         | Optional fallback key; prefer `OPENROUTER_API_KEY` in the environment                           |
| `catalog_refresh_secs`          | `u64`           | `900`                                                         | Active-model endpoint quote & stats refresh interval in seconds (clamped to `>= 60`)            |
| `model_index_refresh_secs`      | `u64`           | `21600`                                                       | Global OpenRouter `/models` directory refresh interval in seconds (clamped to `>= 300`)         |
| `harness_scan_secs`             | `u64`           | `120`                                                         | Background local harness log scan interval in seconds (clamped to `>= 15`)                      |
| `data_dir`                      | `path?`         | `~/.cheapest-model-router`                                    | Directory for `config.toml`, `model_index.json`, `catalog_snapshot.json`, and `usage_ledger.jsonl` |
| `enable_os_notifications`       | `bool`          | `true`                                                        | Spawn native interactive OS dialogs on `429` escalation and cache-hit anomalies                 |
| `request_openrouter_metadata`   | `bool`          | `true`                                                        | Send `X-OpenRouter-Metadata: enabled` to inspect per-attempt provider outcomes                  |
| `strip_openrouter_metadata`     | `bool`          | `true`                                                        | Remove `openrouter_metadata` from non-streaming JSON responses before returning to strict SDKs  |
| `app_referer`                   | `string`        | `"https://github.com/weizyyy/cheapest-model-router"`          | `HTTP-Referer` attribution header sent upstream                                                 |
| `app_title`                     | `string`        | `"Cheapest Model Router"`                                                    | `X-OpenRouter-Title` attribution header sent upstream                                           |

## 3. `[filters]` — `model-price-index` endpoint eligibility

Every non-period filter from `weizyyy/model-price-index` is supported here; pricing periods are
resolved automatically from the live UTC clock on each request.

| Key                             | Type            | Default   | Description                                                                                     |
| ------------------------------- | --------------- | --------- | ----------------------------------------------------------------------------------------------- |
| `include_non_standard_tiers`    | `bool`          | `true`    | Include `flex` and `priority` service-tier endpoints alongside standard endpoints               |
| `require_stream_cancellation`   | `bool`          | `false`   | Keep only endpoints advertising `can_abort = true`                                              |
| `quantization`                  | `string`        | `"any"`   | Weight precision filter: `"any"`, `"8"`, `"4"`, `"not4"`, or `"other"`                          |
| `data_policies`                 | `string[]`      | `[]`      | Allowed privacy classifications (`"private"`, `"logs"`, `"train"`, `"safety"`); `[]` allows all |
| `throughput`                    | `table?`        | unset     | `{ percentile = "p50" \| "p75" \| "p90" \| "p95" \| "p99", minimum_tps = 50.0 }`                |
| `use_providers_data`            | `bool`          | `false`   | Rank each endpoint using its OpenRouter-reported `cacheHitRate` instead of shared workload $c$  |
| `cache_warning_tolerance_pp`    | `f64`           | `5.0`     | Cache-hit shortfall tolerance in percentage points (`0..=100`), shared with anomaly detection   |
| `exclude_below_cache_threshold` | `bool`          | `false`   | Pre-exclude endpoints whose catalog `cacheHitRate` trails target $c$ by more than `pp`          |

## 4. `[workload]` — Local BYOM harness observation

| Key                       | Type                       | Default                | Description                                                                            |
| ------------------------- | -------------------------- | ---------------------- | -------------------------------------------------------------------------------------- |
| `lookback_days`           | `u32`                      | `14`                   | Rolling window in days when aggregating local harness session logs                     |
| `min_sample_input_tokens` | `u64`                      | `10000`                | Minimum observed input tokens for a model before using its observed `(r, c)`           |
| `min_sample_requests`     | `u64`                      | `5`                    | Minimum observed requests before trusting `(r, c)` (prevents cold-start Turn #1 skew)  |
| `fallback_output_ratio`   | `f64`                      | `0.03`                 | Fallback $r = \text{output} / \text{total input}$ (`3%`, matching `model-price-index`)  |
| `fallback_cache_ratio`    | `f64`                      | `0.95`                 | Fallback $c = \text{cached} / \text{total input}$ (`95%`, matching `model-price-index`) |
| `enabled_harnesses`       | `string[]`                 | all 11 BYOM scanners   | Subset of `claude_code`, `codex`, `deepseek_harness`, `cline`, `roo_code`, `kilo_code`, `pi_agent`, `goose`, `continue_dev`, `aider`, `router_ledger` |
| `custom_harness_roots`    | `map<string, path>`        | `{}`                   | Override root log directory for specific harness keys                                  |
| `model_aliases`           | `map<string, string>`      | `{}`                   | Map client short names (e.g. `"sonnet"`) to canonical OpenRouter `author/slug` IDs     |
| `manual_model_workloads`  | `map<string, {output_ratio, cache_ratio}>` | `{}`   | Explicit `(r, c)` override per canonical model ID                                      |

## 5. `[escalation]` — Sliding-window `429` / overload prompts

| Key                           | Type      | Default                  | Description                                                                        |
| ----------------------------- | --------- | ------------------------ | ---------------------------------------------------------------------------------- |
| `initial_pool_size`           | `usize`   | `2`                      | Initial number of cheapest providers placed in `provider.order` (`lowest`, `2nd`)  |
| `error_threshold_numerator`   | `u32`     | `1`                      | Numerator $N$ in the $N/M$ error window (`1` in `1/5`)                             |
| `error_threshold_denominator` | `u32`     | `5`                      | Sliding window size $M$ (`5` in `1/5`)                                             |
| `counted_status_codes`        | `u16[]`   | `[429, 502, 503, 529]`   | Upstream HTTP status codes counted toward overload escalation                      |
| `auto_accept_within_budget`   | `bool`    | `false`                  | Auto-append the next cheapest within-budget provider without waiting for user click|

## 6. `[cache_anomaly]` — Post-turn-1 cache-hit anomaly guard

| Key                           | Type      | Default | Description                                                                                 |
| ----------------------------- | --------- | ------- | ------------------------------------------------------------------------------------------- |
| `enabled`                     | `bool`    | `true`  | Enable post-turn-1 session average and single-request cache-hit monitoring                  |
| `single_miss_numerator`       | `u32`     | `1`     | Numerator $N$ for single-request post-initial cache misses (`1` in `1/5`)                   |
| `single_miss_denominator`     | `u32`     | `5`     | Sliding window size $M$ for single-request post-initial cache misses                        |
| `consecutive_miss_limit`      | `u32?`    | unset   | Optional trigger on $K$ back-to-back post-initial cache misses                              |
| `single_miss_max_hit_ratio`   | `f64`     | `0.0`   | Maximum `cached / total_input` ratio on a single turn still counted as a miss               |
| `min_prompt_tokens_for_check` | `u64`     | `1024`  | Minimum input tokens before evaluating cache hits (skips tiny uncacheable prompts)          |
| `auto_promote_within_budget`  | `bool`    | `false` | Auto-promote next cheapest candidate on eviction if within the active period's budget cap   |
| `halt_forwarding_on_anomaly`  | `bool`    | `false` | Halt OpenRouter forwarding after in-flight drain and return `halt_error_status_code`        |
| `halt_error_status_code`      | `u16`     | `503`   | HTTP error code returned to the harness while a model is halted                             |

## 7. `[budgets]` — Per-model & per-pricing-period caps

| Key                                     | Type                    | Default                      | Description                                                                        |
| --------------------------------------- | ----------------------- | ---------------------------- | ---------------------------------------------------------------------------------- |
| `cost_basis`                            | `string`                | `"per_million_total_tokens"` | `"per_million_total_tokens"` or `"mpi_calculator_cost"`                            |
| `global_max_usd_per_1m`                 | `f64?`                  | unset                        | Global fallback ceiling across all models                                          |
| `over_budget_behavior.mode`             | `string`                | `"reject_with_retry_after"`  | `"reject_with_retry_after"` or `"wait_for_cheaper_period"`                         |
| `over_budget_behavior.max_wait_secs`    | `u64`                   | —                            | Maximum seconds to hold a request when `mode = "wait_for_cheaper_period"`          |
| `models."<author/slug>".default_max_usd_per_1m` | `f64?`          | unset                        | Per-model ceiling when no period rule overrides it                                 |
| `models."<author/slug>".period_caps_usd_per_1m` | `map<string, f64>` | `{}`                    | Distinct caps per scheduled period ID (`"period-0"`, `"period-1"`, ...)            |
| `models."<author/slug>".custom_utc_rules`       | `rule[]`        | `[]`                         | Custom UTC rules `{ label, utc_days?, utc_start, utc_end, max_usd_per_1m }`        |
