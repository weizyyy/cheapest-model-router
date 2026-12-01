# 故障排查

[English](../troubleshooting.md) · **简体中文**

## 1. 请求返回 `401 Unauthorized`

- 请检查运行 `cheapest-model-router serve` 的终端是否已设置环境变量 `OPENROUTER_API_KEY`（可在 `http://127.0.0.1:18420/api/admin/status` 中确认 `hasApiKey: true`），或确认客户端 Harness 发送了真实的 `sk-or-v1-...` 密钥。
- 使用 Claude Code 自定义 `ANTHROPIC_BASE_URL` 时，请确保同时设置了 `ANTHROPIC_AUTH_TOKEN`。

## 2. 频繁遇到 `429` 限流或反复弹出扩容提醒

- 由于网关默认注入 `"allow_fallbacks": false` 以严格锁定最低价与次低价供应商，高峰期超低价端点（尤其是 `flex` 弹性档位）可能出现瞬时容量饱和。
- 可在弹窗或 Web 控制台中点击**确认加入供应商库**将第 3 低价供应商纳入路由池；也可开启 `escalation.auto_accept_within_budget = true`，允许在当前时段预算上限内自动顺延扩容。
- 若日常交互式编码对稳定性要求高于极致低价，可将 `filters.include_non_standard_tiers` 设为 `false` 排除 `flex` 档位。

## 3. 触发缓存异常后 Harness 收到 `503` 错误码

- 说明当前开启了 `cache_anomaly.halt_forwarding_on_anomaly = true` 异常停发熔断策略，网关已在在途流式请求排空后停止转发该模型的新请求。
- 打开 `http://127.0.0.1:18420/`，在对应模型卡片上点击**恢复转发**（或调整活跃供应商池）即可立即解除熔断。

## 4. 新会话第 1 条请求缓存命中率为 `0%`，为何没有触发备选库隔离？

- 这是刻意设计的防误杀逻辑：任何新任务/新会话的首条请求在上游尚无前缀 KV 缓存，因此 `RouterEngine` **严格排除每个会话的第 1 条请求**。从第 2 条请求起且输入长度达到 `min_prompt_tokens_for_check`（默认 `1024` Token）后，才会开始评估会话均值与单条未命中率。
- 若某客户端每轮对话都更换随机信息导致无法串联同一会话，请确保客户端固定透传 `x-session-id` 请求头（DeepSeek Harness 标准插件已自动完成注入）。

## 5. 客户端发送简写模型名（如 `sonnet`、`deepseek-chat`）未匹配到比价条目

- 在 `config.toml` 的 `[workload.model_aliases]` 中添加别名映射即可：
  ```toml
  [workload.model_aliases]
  "sonnet" = "anthropic/claude-sonnet-4.5"
  "deepseek-chat" = "deepseek/deepseek-v3.2"
  ```
- 对于任意合法的 OpenRouter `author/slug` 模型，网关会在首次收到请求时（或在 Web 控制台点击**查询模型报价**时）自动直连 OpenRouter `/api/v1/models/{id}/endpoints` 拉取端点数据并缓存在本地，并在后台定时刷新活跃模型集合。

## 6. 供应商本身正常，但请求仍收到带 `Retry-After` 的 `429`

- 说明在**当前 UTC 计价时段**内，所有符合筛选条件的供应商折算单价均超出了您配置的每百万总 Token 预算上限（`[budgets]`）。
- 可在 Web 控制台中调高该模型当前时段的预算上限，或对于不着急的批处理任务切换为 `budgets.over_budget_behavior.mode = "wait_for_cheaper_period"` 自动等待下一低价时段开启。

## 7. 无桌面环境的 Linux / WSL / SSH 下不显示系统原生弹窗

- 无图形显示服务（缺少 `DISPLAY` / `WAYLAND_DISPLAY`）的服务器环境无法弹出 `zenity` 或 `notify-send` 窗口。建议在 `config.toml` 中设置 `server.enable_os_notifications = false`，统一通过 Web 控制台（`http://127.0.0.1:18420/`）或 DeepSeek Harness 插件实时 SSE 流接收与处理提醒。
