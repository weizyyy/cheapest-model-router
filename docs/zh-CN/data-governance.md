# 数据治理

[English](../data-governance.md) · **简体中文**

## 1. 本机 Harness 日志扫描范围（仅只读提取整数计数）

`cmr-harnesses` 以只读方式读取本机客户端工具的会话日志文件，用于统计各模型的近期输出/输入比（$r$）与缓存命中率（$c$）。**扫描器不读取、不存储也不外发提示词正文、源代码片段、文件改动、工具调用参数或模型回复文本**——仅在内存中聚合模型标识、时间戳与整数 Token 计数（`total_input_tokens`、`cached_input_tokens`、`cache_write_tokens`、`output_tokens`）。

| 扫描器键名         | 默认扫描的本机路径                                                      |
| ------------------ | ----------------------------------------------------------------------- |
| `claude_code`      | `~/.claude/projects/**/*.jsonl`                                         |
| `codex`            | `~/.codex/sessions/**/*.jsonl`                                          |
| `deepseek_harness` | `~/.dsh/sessions/**/*.{jsonl,jsonl.zstd}`（或 `DSH_HOME`）              |
| `cline`            | VS Code / Cursor / VSCodium / Windsurf `globalStorage/saoudrizwan.claude-dev/tasks/*` |
| `roo_code`         | VS Code / Cursor / VSCodium / Windsurf `globalStorage/rooveterinaryinc.roo-cline/tasks/*` |
| `kilo_code`        | VS Code / Cursor / VSCodium / Windsurf `globalStorage/kilocode.kilo-code/tasks/*` |
| `pi_agent`         | `~/.pi/agent/sessions/**/*.jsonl`                                       |
| `goose`            | `~/.local/share/goose/sessions`（或对应系统应用数据目录）               |
| `continue_dev`     | `~/.continue/dev_data/**/*.jsonl`                                       |
| `aider`            | `~/.aider.analytics.jsonl`                                              |
| `router_ledger`    | `<data_dir>/usage_ledger.jsonl`                                         |

如需关闭任意扫描器，将其从 `config.toml` 的 `workload.enabled_harnesses` 数组中移除即可（设为 `[]` 则不扫描任何外部客户端日志）。

## 2. 本机磁盘存储内容

`<data_dir>`（默认 `~/.cheapest-model-router`，或由 `CMR_DATA_DIR` 指定）仅保存以下四个轻量文件：

| 文件名                  | 存储内容                                                               | 是否含提示词或对话内容 |
| ----------------------- | ---------------------------------------------------------------------- | ---------------------- |
| `config.toml`           | 筛选条件、负载窗口、扩容阈值、缓存异常检测与预算上限配置               | 否                     |
| `model_index.json`      | OpenRouter `GET /api/v1/models` 公开模型名录缓存                       | 否                     |
| `catalog_snapshot.json` | 活跃模型的 OpenRouter 公开端点实时报价与元数据离线缓存                 | 否                     |
| `usage_ledger.jsonl`    | 时间戳、来源标签、模型 ID、实际响应供应商标签、会话哈希标识、Token 整数 | 否                     |

在停止网关进程后删除 `<data_dir>/usage_ledger.jsonl`，即可清空网关自身记录的历史用量台账。

## 3. 外部网络请求去向

| 触发时机                       | 目标地址                                                                                  | 发送的数据内容                                             |
| ------------------------------ | ----------------------------------------------------------------------------------------- | ---------------------------------------------------------- |
| 模型名录同步（默认每 6 小时）  | `GET {openrouter_base_url}/models`                                                        | 公开 `GET` 请求（不含任何用户或对话数据）                  |
| 活跃模型刷新与新模型按需加载   | `GET {openrouter_base_url}/models/{id}/endpoints`、OpenRouter `effective-pricing` 与模型页 | 仅包含模型名称（`GET`，不含任何用户或对话数据）            |
| 代理转发的 AI 推理请求         | `server.openrouter_base_url`（默认 `https://openrouter.ai/api/v1/*`）                     | 客户端发出的原始请求体 + 顶层注入的 `provider.order`       |

## 4. 控制上游供应商的数据留存策略

OpenRouter 会严格仅向 `"provider": {"order": [...], "allow_fallbacks": false}` 中列出的供应商端点转发请求。可通过 `config.toml` 或 Web 控制台中的 `filters.data_policies` 严格限制允许入池的供应商隐私等级：

- `["private"]` —— 仅允许零数据留存（既不留存日志、也不用于训练）的供应商入池。
- `["private", "logs"]` —— 允许常规运维日志留存，但排除一切会将数据用于模型训练（`"train"`）的供应商。
- `[]` *（默认）* —— 允许全部合规端点参与纯价格与性能比价。
