# 接口参考

[English](../interfaces.md) · **简体中文**

## 1. 命令行接口（`cheapest-model-router`）

全局选项：

- `-c, --config <PATH>`（环境变量：`CMR_CONFIG`）：指定 `config.toml` 路径（默认读取 `<data_dir>/config.toml`）。

| 子命令             | 参数                              | 说明                                                                 |
| ------------------ | --------------------------------- | -------------------------------------------------------------------- |
| `serve` *（默认）* | `-l, --listen <ADDR>`（`CMR_LISTEN`） | 启动 HTTP 代理网关、后台定时同步与内嵌双语 Web 控制台            |
| `scan-harnesses`   | 无                                | 扫描本机各 BYOM Harness 日志并打印各模型实测 `(r, c)` 比例统计       |
| `rank`             | `[MODEL]`（可选模型名子串过滤）   | 同步价格目录与本地负载后，打印当前 UTC 时段的供应商排名与 `order`    |
| `init-config`      | `[OUTPUT]`（默认 `config.toml`）  | 生成带默认值的 TOML 配置文件                                         |

## 2. AI 推理代理端点

所有推理端点均完整保留上游流式 SSE（`text/event-stream`）与非流式 JSON 协议结构，仅在顶层写入 `"provider": {"order": [...], "allow_fallbacks": false}`。

| 方法与路由                                                                | 协议标准                | 上游 OpenRouter 转发目标      |
| ------------------------------------------------------------------------- | ----------------------- | ----------------------------- |
| `POST /v1/chat/completions`、`/api/v1/chat/completions`、`/chat/completions` | OpenAI Chat Completions | `POST /chat/completions`      |
| `POST /v1/responses`、`/api/v1/responses`、`/responses`                   | OpenAI Responses API    | `POST /responses`             |
| `POST /v1/messages`、`/api/v1/messages`、`/messages`                      | Anthropic Messages API  | `POST /messages`              |
| `POST /v1/messages/count_tokens`、`/api/v1/messages/count_tokens`         | Anthropic Token 计数    | `POST /messages/count_tokens` |
| `GET /v1/models`、`/api/v1/models`、`/models`                             | 模型列表发现            | `GET /models`（或本地缓存目录） |

### 2.1 鉴权与会话粘性请求头

- 客户端传入的 `Authorization: Bearer <key>` 或 `x-api-key: <key>` 默认原样透传；当未携带或为本地占位符（`"cmr"`、`"cmr-local"`、`"local"`、`"dummy"`、`"none"`、`"router"`）时，自动替换为服务端 `server.openrouter_api_key` 或环境变量 `OPENROUTER_API_KEY`。
- 客户端传入的 `x-session-id` 原样保留（缺省自动按会话元数据生成确定性哈希）并转发至 OpenRouter，以维持供应商提示词缓存亲和性。
- 响应头 `x-cmr-provider-order` 返回本次请求实际注入的 `provider.order` 列表。

## 3. 控制台与管理端 HTTP / SSE 接口

| 方法与路由                          | 请求体                                                                                                | 响应与行为                                                                                     |
| ----------------------------------- | ----------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------- |
| `GET /healthz`                      | —                                                                                                     | `{ status: "ok", service, version, catalogModels, unresolvedAlerts }`                          |
| `GET /api/admin/status`             | —                                                                                                     | 控制台全量快照（API 密钥已脱敏，含 `hasApiKey`、`catalogMeta`、`availableModels`、`config`、`pools`、`periodsByModel`、`alerts`、`workloads`、`harnessScan`）|
| `GET /api/admin/events`             | —                                                                                                     | `text/event-stream` 实时推送 `alert_created`、`alert_updated`、`pools_changed`、`config_updated`、`workloads_updated`、`request_completed` |
| `POST /api/admin/alerts/{id}/action` | `{ "action": "accept_candidate" \| "dismiss_keep_state" \| "restore_evicted_provider" \| "resume_forwarding" }` | 处理用户对弹窗告警的决策并更新供应商池                                                         |
| `POST /api/admin/pools/mutate`      | `{ "modelId": "...", "providerTag": "...", "op": "restore" \| "exclude" \| "promote" \| "resume" }`   | 手动从备选库恢复、排除供应商、提升候选供应商或解除异常停发熔断                                 |
| `PUT /api/admin/config`             | 完整 `RouterConfig` JSON                                                                              | 热更新配置并持久化至 `<data_dir>/config.toml`                                                  |
| `POST /api/admin/harnesses/rescan`  | —                                                                                                     | 立即重新扫描本机各 BYOM Harness 日志并返回记录统计                                             |
| `POST /api/admin/catalog/refresh`   | —                                                                                                     | 立即直连 OpenRouter 刷新活跃模型的供应商实时报价并返回模型数量                                 |
| `POST /api/admin/models/load`       | `{ "query": "deepseek/deepseek-v3.2" }`                                                               | 按模型 ID 或关键词从 OpenRouter 按需拉取端点报价并加入路由池                                   |
| `POST /api/admin/telemetry/ingest`  | `{ harness, model, sessionId?, totalInputTokens, cachedInputTokens, cacheWriteTokens, outputTokens }` | 接收外部插件（如 DeepSeek Harness 插件）实时上报的会话 Token 统计                              |

## 4. 本机持久化状态文件（`<data_dir>`）

| 文件名                  | 格式  | 内容说明                                                                            |
| ----------------------- | ----- | ----------------------------------------------------------------------------------- |
| `config.toml`           | TOML  | 当前生效的 `RouterConfig`                                                           |
| `model_index.json`      | JSON  | 缓存的 OpenRouter `GET /api/v1/models` 全量模型名录                                 |
| `catalog_snapshot.json` | JSON  | 缓存的活跃模型 OpenRouter 实时端点报价与元数据，支持冷启动即刻加载与离线容错        |
| `usage_ledger.jsonl`    | JSONL | 追加写入的 Token 台账（仅记录时间戳、来源、模型、供应商标签、会话标识与整数计数）   |

## 5. DeepSeek Harness 标准插件契约（`dsh-cheapest-model-router`）

- **插件清单**：`package.json` 声明 `dsh: { manifestVersion: 1, bundle: { patch: "./cordis.patch.yml", listedByDefault: true } }`。
- **路由注册**：通过 `@deepseek-ai/dsh-llm-pi-ai` 的 `providers` 字典（与用户设置按路由键合并）声明 `cheapest-router`（OpenAI 协议）与 `cheapest-router-messages`（Anthropic Messages 协议）条目，并在宿主支持时自动注册符合 `ToolDefinition.output` 规范的 `cmr_router_status` / `cmr_router_manage` 工具。
- **生命周期钩子**：
  - `llm-pi-ai/request-headers`（同步瀑布流钩子）：按 DSH 会话自动注入 `x-session-id`。
  - `session/event`（监听 `assistant/message`）：对未走本地网关路由的 DSH 会话按分离式口径计算 `totalInput = input + cacheRead + cacheWrite` 并上报至 `POST /api/admin/telemetry/ingest`（已走 `routePrefixes` 代理路由的请求由网关直接采集，不重复上报）。
  - 后台监听 `GET /api/admin/events` SSE 事件流，将 `429` 扩容提醒与缓存异常告警实时转发至宿主日志与回调。
