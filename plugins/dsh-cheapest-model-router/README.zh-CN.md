# `dsh-cheapest-model-router` — DeepSeek Harness 标准插件

[English](README.md) | 简体中文

面向 [**DeepSeek Harness (`@deepseek-ai/dsh`)**](https://github.com/deepseek-ai/deepseek-harness) 编写的标准 [Cordis](https://github.com/cordiverse/cordis) 插件包，严格遵循 `@deepseek-ai/dsh-package-manifest`（`dsh.manifestVersion: 1`）与可逆副作用（Reversible Effects）规范。

## 核心能力

1. **非侵入式网关路由挂载（`cordis.patch.yml`）**：
   - 通过 `@deepseek-ai/dsh-llm-pi-ai/provider` 独立行挂载 `cheapest-router`（OpenAI 协议）与 `cheapest-router-messages`（Anthropic Messages 协议），直接指向本地 `cheapest-model-router` 网关，不会覆盖用户在 Models 页面配置的其他供应商字典。
2. **不改动提示词前缀的会话粘性请求头（`llm-pi-ai/request-headers`）**：
   - 通过同步瀑布流钩子在传输层注入 `x-session-id` 与 `x-harness-name: deepseek-harness`，不改动任何模型可见消息前缀，保持上游 KV 缓存前缀一致。
3. **实时会话 Token 与缓存命中率上报（`session/event`）**：
   - 监听非代理直连路由上的 `assistant/message` 事件，按 DSH `TokenUsage` 互斥分项口径（`totalInput = inputTokens + cacheReadTokens + cacheWriteTokens`）向本地路由器的 `/api/admin/telemetry/ingest` 实时同步用量数据，同时自动跳过已走网关代理的轮次以避免重复计数。
4. **SSE 实时提醒桥接与可逆卸载**：
   - 订阅 `/api/admin/events` 流，当发生 `429` 阶梯扩容提醒或缓存命中率异常隔离时立即在宿主日志及 Cordis 事件总线（`cheapest-router/alert`）广播；卸载插件时自动清理所有监听器、工具与子进程。
5. **内置原生工具注册**：
   - 当宿主挂载工具注册表时，自动提供 `cmr_router_status`（查询当前供应商池、备选库与未决提醒）和 `cmr_router_manage`（一键同意扩容、恢复或移入备选库、解除熔断）。

## 使用方法

```bash
npx @deepseek-ai/dsh web --patch ./plugins/dsh-cheapest-model-router/cordis.patch.yml
```

也可以在 DeepSeek Harness 插件管理器（Plugin Manager）中直接按本地目录或 Git 路径安装本插件包。

## 运行插件自测

```bash
cd plugins/dsh-cheapest-model-router
npm test
```
