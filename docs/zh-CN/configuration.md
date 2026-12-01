# 配置说明

[English](../configuration.md) · **简体中文**

若 `<data_dir>/config.toml` 存在，`cheapest-model-router` 启动时会自动加载；也可通过 `--config <PATH>` 或环境变量 `CMR_CONFIG` 指定任意路径。在 Web 控制台中保存的配置（`PUT /api/admin/config`）会同步写回该文件。带详细注释的模板见仓库根目录的 [`config.example.toml`](../../config.example.toml)。

## 1. 环境变量

| 变量名               | 默认值                               | 用途                                                                   |
| -------------------- | ------------------------------------ | ---------------------------------------------------------------------- |
| `OPENROUTER_API_KEY` | 未设置                               | 当客户端请求未携带真实密钥时使用的回退 OpenRouter 密钥                 |
| `CMR_CONFIG`         | `<data_dir>/config.toml`             | TOML 配置文件路径                                                      |
| `CMR_DATA_DIR`       | `~/.cheapest-model-router`           | 当未配置 `server.data_dir` 时覆盖数据目录路径                          |
| `CMR_LISTEN`         | `server.listen_addr`                 | 覆盖 `cheapest-model-router serve` 的监听地址（`host:port`）           |
| `RUST_LOG`           | `info,cmr_server=info,cmr_core=info` | 日志级别过滤指令（排查请求头或流式事件时可设为 `debug`）               |

## 2. `[server]` — 网络监听、目录同步与系统通知

| 字段                            | 类型      | 默认值                                                                               | 说明                                                                                       |
| ------------------------------- | --------- | ------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------ |
| `listen_addr`                   | `string`  | `"127.0.0.1:18420"`                                                                  | AI 代理接口与内嵌 Web 控制台共用的监听地址                                                 |
| `openrouter_base_url`           | `string`  | `"https://openrouter.ai/api/v1"`                                                     | 上游 OpenRouter API 根地址                                                                 |
| `openrouter_api_key`            | `string?` | 未设置                                                  | 可选回退密钥；推荐优先使用环境变量 `OPENROUTER_API_KEY`                                       |
| `catalog_refresh_secs`          | `u64`     | `900`                                                   | 活跃模型提供商实时报价与统计数据的刷新间隔秒数（下限 `60` 秒）                                |
| `model_index_refresh_secs`      | `u64`     | `21600`                                                 | OpenRouter 全量 `/models` 模型名录的低频刷新间隔秒数（下限 `300` 秒）                         |
| `harness_scan_secs`             | `u64`     | `120`                                                   | 后台自动扫描本机客户端日志的间隔秒数（下限 `15` 秒）                                          |
| `data_dir`                      | `path?`   | `~/.cheapest-model-router`                              | 存放 `config.toml`、`model_index.json`、`catalog_snapshot.json` 与 `usage_ledger.jsonl` 的目录 |
| `enable_os_notifications`       | `bool`    | `true`                                                  | 触发 `429` 扩容询问或缓存命中率异常时是否弹出操作系统原生交互窗口                             |
| `request_openrouter_metadata`   | `bool`    | `true`                                                  | 向上游附加 `X-OpenRouter-Metadata: enabled` 以精确识别实际服务供应商与单次尝试报错            |
| `strip_openrouter_metadata`     | `bool`    | `true`                                                  | 返回非流式 JSON 前剥离 `openrouter_metadata`，避免严格校验 Schema 的客户端报错                |
| `app_referer`                   | `string`  | `"https://github.com/weizyyy/cheapest-model-router"`    | 发送给 OpenRouter 的 `HTTP-Referer` 头                                                        |
| `app_title`                     | `string`  | `"Cheapest Model Router"`                                                            | 发送给 OpenRouter 的 `X-OpenRouter-Title` 头                                               |

## 3. `[filters]` — `model-price-index` 供应商筛选项

除手动选择时段外，`weizyyy/model-price-index` 网站上的所有筛选项均在此配置；计价时段由网关按每条请求到达时的实时 UTC 时钟自动计算。

| 字段                            | 类型       | 默认值    | 说明                                                                             |
| ------------------------------- | ---------- | --------- | -------------------------------------------------------------------------------- |
| `include_non_standard_tiers`    | `bool`     | `true`    | 是否纳入 `flex` 与 `priority` 非标准服务档位端点                                 |
| `require_stream_cancellation`   | `bool`     | `false`   | 是否仅保留支持流式立即取消（`can_abort = true`）的端点                           |
| `quantization`                  | `string`   | `"any"`   | 权重量化精度筛选：`"any"`、`"8"`、`"4"`、`"not4"` 或 `"other"`                   |
| `data_policies`                 | `string[]` | `[]`      | 允许的数据隐私政策子集（`"private"`、`"logs"`、`"train"`、`"safety"`）；空数组代表全允许 |
| `throughput`                    | `table?`   | 未设置    | 吞吐量门槛：`{ percentile = "p50" \| "p75" \| "p90" \| "p95" \| "p99", minimum_tps = 50.0 }` |
| `use_providers_data`            | `bool`     | `false`   | `Providers Data` 模式：使用各端点在 OpenRouter 实测的 `cacheHitRate` 替代统一 $c$ |
| `cache_warning_tolerance_pp`    | `f64`      | `5.0`     | 缓存命中率预警容差（百分点 `0..=100`），同时用于预筛选与运行时缓存异常检测       |
| `exclude_below_cache_threshold` | `bool`     | `false`   | 预先排除目录实测 `cacheHitRate` 低于目标 $c$ 超过容差 `pp` 的端点                |

## 4. `[workload]` — 本机 BYOM Harness 负载读取

| 字段                      | 类型                                      | 默认值             | 说明                                                                         |
| ------------------------- | ----------------------------------------- | ------------------ | ---------------------------------------------------------------------------- |
| `lookback_days`           | `u32`                                     | `14`               | 聚合本机各 Harness 历史日志的滚动天数窗口                                    |
| `min_sample_input_tokens` | `u64`                                     | `10000`            | 信任某模型实测 `(r, c)` 所需的最小累计输入 Token 数                          |
| `min_sample_requests`     | `u64`                                     | `5`                | 信任某模型实测 `(r, c)` 所需的最小请求条数（防止首条冷缓存将 $c$ 拉低至 0%） |
| `fallback_output_ratio`   | `f64`                                     | `0.03`             | 样本不足时的回退输出/输入比 $r$（`3%`，与 `model-price-index` 默认一致）     |
| `fallback_cache_ratio`    | `f64`                                     | `0.95`             | 样本不足时的回退缓存命中率 $c$（`95%`，与 `model-price-index` 默认一致）     |
| `enabled_harnesses`       | `string[]`                                | 全部 11 个扫描器   | 启用的扫描器列表：`claude_code`、`codex`、`deepseek_harness`、`cline`、`roo_code`、`kilo_code`、`pi_agent`、`goose`、`continue_dev`、`aider`、`router_ledger` |
| `custom_harness_roots`    | `map<string, path>`                       | `{}`               | 为指定 Harness 自定义日志根目录路径                                          |
| `model_aliases`           | `map<string, string>`                     | `{}`               | 将客户端简写模型名（如 `"sonnet"`）映射至标准 OpenRouter `author/slug`       |
| `manual_model_workloads`  | `map<string, {output_ratio, cache_ratio}>`| `{}`               | 按模型手动覆盖固定 `(r, c)` 比例                                             |

## 5. `[escalation]` — `429` 滑动窗口阶梯扩容

| 字段                          | 类型    | 默认值                 | 说明                                                               |
| ----------------------------- | ------- | ---------------------- | ------------------------------------------------------------------ |
| `initial_pool_size`           | `usize` | `2`                    | 初始放入 `provider.order` 的低价供应商数量（默认最低价 + 次低价）  |
| `error_threshold_numerator`   | `u32`   | `1`                    | 报错频率分子 $N$（默认 `1/5` 中的 `1`）                            |
| `error_threshold_denominator` | `u32`   | `5`                    | 滑动窗口大小 $M$（默认 `1/5` 中的 `5`）                            |
| `counted_status_codes`        | `u16[]` | `[429, 502, 503, 529]` | 计入容量过载滑窗的上游 HTTP 状态码                                 |
| `auto_accept_within_budget`   | `bool`  | `false`                | 是否在未超预算上限时免确认自动追加下一低价供应商（默认弹窗询问）   |

## 6. `[cache_anomaly]` — 排除首条的缓存命中率异常检测与隔离

| 字段                          | 类型    | 默认值  | 说明                                                                           |
| ----------------------------- | ------- | ------- | ------------------------------------------------------------------------------ |
| `enabled`                     | `bool`  | `true`  | 是否开启排除首条后的会话均值与单条请求缓存命中率异常监控                       |
| `single_miss_numerator`       | `u32`   | `1`     | 单条未命中滑窗分子 $N$（默认 `1/5`）                                           |
| `single_miss_denominator`     | `u32`   | `5`     | 单条未命中滑窗分母 $M$（默认 `1/5`）                                           |
| `consecutive_miss_limit`      | `u32?`  | 未设置  | 可选连续 $K$ 条（不含首条）未命中即触发隔离                                    |
| `single_miss_max_hit_ratio`   | `f64`   | `0.0`   | 判定单条请求“未能命中缓存”的最大命中比例阈值                                   |
| `min_prompt_tokens_for_check` | `u64`   | `1024`  | 参与缓存异常检测的最小输入 Token 数（跳过低于供应商起缓门槛的极短请求）        |
| `auto_promote_within_budget`  | `bool`  | `false` | 隔离异常供应商后，若下一低价候选未超当前时段预算上限，是否自动顺延补入路由池   |
| `halt_forwarding_on_anomaly`  | `bool`  | `false` | 发生缓存异常且在途请求排空后，是否停止向 OpenRouter 转发并向 Harness 返回错误码 |
| `halt_error_status_code`      | `u16`   | `503`   | 触发异常停发熔断时返回给 Harness 的 HTTP 状态码                                |

## 7. `[budgets]` — 分模型与分计价时段每百万总 Token 预算上限

| 字段                                             | 类型               | 默认值                       | 说明                                                             |
| ------------------------------------------------ | ------------------ | ---------------------------- | ---------------------------------------------------------------- |
| `cost_basis`                                     | `string`           | `"per_million_total_tokens"` | 预算口径：`"per_million_total_tokens"` 或 `"mpi_calculator_cost"` |
| `global_max_usd_per_1m`                          | `f64?`             | 未设置                       | 全局回退每百万 Token 美元上限                                    |
| `over_budget_behavior.mode`                      | `string`           | `"reject_with_retry_after"`  | 超预算策略：`"reject_with_retry_after"` 或 `"wait_for_cheaper_period"` |
| `over_budget_behavior.max_wait_secs`             | `u64`              | —                            | `wait_for_cheaper_period` 模式下最多挂起等待下一低价时段的秒数   |
| `models."<author/slug>".default_max_usd_per_1m`  | `f64?`             | 未设置                       | 该模型的默认预算上限                                             |
| `models."<author/slug>".period_caps_usd_per_1m`  | `map<string, f64>` | `{}`                         | 按 `periods_for` 自动切分出的时段 ID（`"period-0"` 等）分别设上限 |
| `models."<author/slug>".custom_utc_rules`        | `rule[]`           | `[]`                         | 自定义 UTC 时间窗规则 `{ label, utc_days?, utc_start, utc_end, max_usd_per_1m }` |
