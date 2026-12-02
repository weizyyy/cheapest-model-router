# 架构设计

[English](../architecture.md) · **简体中文**

## 1. 高内聚低耦合分层架构

`cheapest-model-router` 由三个单向依赖的 Rust Crate 与一个独立的 DeepSeek Harness（`@deepseek-ai/dsh`）标准 Cordis 插件组成：

```mermaid
flowchart LR
    subgraph Harnesses["本机自备模型类 (BYOM) Harnesses"]
        CC["Claude Code · Anthropic Messages"]
        CX["Codex CLI · OpenAI Responses"]
        DSH["DeepSeek Harness + Cordis 插件"]
        OTH["Cline · Roo · Kilo · Pi · Goose · Continue · Aider"]
    end

    subgraph CMR["cheapest-model-router（独立单文件程序）"]
        PROXY["cmr-server::proxy<br/>原生透传 + 流式遥测提取 + InFlightGuard"]
        CORE["cmr-core<br/>MPI 比价引擎 · UTC 时段 · 供应商池状态机"]
        SCAN["cmr-harnesses<br/>只读会话日志与 Zstd 扫描器"]
        UI["内嵌双语控制台 + 管理端 SSE + 原生系统弹窗"]
    end

    MPI["OpenRouter 公开接口<br/>/models · /endpoints · stats"]
    OR["OpenRouter 原生端点<br/>/chat/completions · /responses · /messages"]

    CC & CX & DSH & OTH -- "HTTP / SSE" --> PROXY
    SCAN -- "(r, c) 真实负载比例" --> CORE
    MPI -- "实时报价、隐私策略与分时段费率" --> CORE
    CORE <-- "provider.order / 响应遥测" --> PROXY
    CORE <--> UI
    PROXY -- "provider: {order, allow_fallbacks: false}" --> OR
```

- **`crates/cmr-core`（纯领域内核——零网络、零磁盘、零异步运行时耦合）**：
  - `model.rs` / `pricing.rs`：1:1 复刻 [`weizyyy/model-price-index`](https://github.com/weizyyy/model-price-index) 的筛选规则（`eligible_endpoints`、权重量化位数提取、数据隐私与分位数吞吐量过滤）、周度 UTC 计价时段切分（`periods_for`）、实时费率匹配（`current_rates`）、成本计算与未来 7 天最近预算达标窗口搜索（`find_next_within_budget_window`）。
  - `router_state.rs`：确定性单模型供应商池状态机（活跃队列 `active_order`、候选队列 `candidate_offers`、异常隔离**备选库** `standby_pool`、在途计数 `in_flight_count`、待排空队列 `pending_evictions`、`429` 滑动窗口、排除首条的会话/供应商缓存追踪器与停发熔断器 `HaltState`）。
  - `protocol.rs`：三协议顶层 JSON `provider` 精准注入器与零缓冲流式 SSE / JSON 用量及尝试记录旁路提取器。
- **`crates/cmr-harnesses`**：
  - 面向自备模型类工具的只读本地日志扫描器（`claude_code`、`codex`、支持纯 Rust `ruzstd` 多帧 `.jsonl.zstd` 解压的 `deepseek_harness`、`cline`、`roo_code`、`kilo_code`、`pi_agent`、`goose`、`continue_dev`、`aider` 与 `router_ledger`）。
- **`crates/cmr-server`**：
  - 基于 `axum` + `reqwest` 的流式代理、分层直连 OpenRouter 同步（低频全量 `/api/v1/models` 索引 + 活跃模型 `/endpoints`、`effective-pricing` 与隐私/中断策略并发拉取 + 未知模型按需懒加载）、RAII `InFlightGuard`、跨平台原生系统弹窗（`notifier.rs`）及内嵌中英双语 Web 控制台。
- **`plugins/dsh-cheapest-model-router`**：
  - 遵循 `@deepseek-ai/dsh-package-manifest` v1 规范的 Cordis 插件包（`cordis.patch.yml`、`llm-pi-ai/request-headers` 与 `session/event`）。

## 2. 三协议原生透传设计

OpenRouter 官方已原生支持 `/api/v1/chat/completions`、`/api/v1/responses` 与 `/api/v1/messages` 三套协议，且三者均原生接受 `"provider": {"order": [...], "allow_fallbacks": false}`。若通过中间格式将 Anthropic Messages 或 OpenAI Responses 转译为 Chat Completions，容易丢失或改动协议专有字段（如 Extended Thinking 签名、`cache_control` 缓存断点、`previous_response_id` 状态链及原生工具定义）。因此，`cmr-core::protocol` 保持消息体、思考块与工具定义不变，仅在 JSON 顶层写入 `"provider"`（及必要的模型别名映射 `"model"`）。

## 3. 比价公式、UTC 分时段费率与预算窗口搜索

给定某模型近期实测输出/总输入比 $r = \text{output} / \text{total input}$ 与缓存命中率 $c = \text{cached} / \text{total input}$（开启 `filters.use_providers_data` 时改用各端点自身实测的 `cacheHitRate`），`model-price-index` 每百万输入 Token 等效成本为：

$$\text{cost}_{\text{MPI}}(q, r, c) = p_{\text{in}}(1 - c) + p_{\text{cache}} c + p_{\text{out}} r$$

折算为**每百万总 Token**（输入 + 输出）的标准化成本（用于 `per_million_total_tokens` 预算上限比较）为：

$$\text{cost}_{\text{total}}(q, r, c) = \frac{p_{\text{in}}(1 - c) + p_{\text{cache}} c + p_{\text{out}} r}{1 + r}$$

`periods_for` 将一周（自周一 `00:00` UTC 起的 `0..10080` 分钟）按所有候选端点的 `ScheduleRule` 边界切分为费率恒定的时间片。每条请求到达时，`current_rates` 提取当前 UTC 分钟生效的报价，剔除超出当前时段预算上限的供应商后按成本升序排列。当峰值时段所有供应商均超出预算上限时，`find_next_within_budget_window` 向后扫描未来 7 天的时段边界，用于生成精准 `Retry-After` 秒数或挂起等待低价时段开启（`WaitForCheaperPeriod`）。

## 4. 供应商池、`429` 阶梯扩容与在途排空屏障

```mermaid
stateDiagram-v2
    [*] --> ActivePool: 预算内最低价 + 次低价供应商
    ActivePool --> EscalationPrompt: 429/过载频率 >= N/M（默认 1/5）
    EscalationPrompt --> ActivePool: 用户确认加入第 3（第 4...）低价 -> 扩容并重置滑窗
    ActivePool --> PendingDrain: 检测到排除首条后的缓存命中率异常
    PendingDrain --> PendingDrain: in_flight_count > 0（等待在途流式响应完成）
    PendingDrain --> StandbyQuarantine: in_flight_count == 0（InFlightGuard 析构归零）
    StandbyQuarantine --> ActivePool: 保持排除 / 预算内自动顺延 / 手动恢复
    StandbyQuarantine --> Halted: halt_forwarding_on_anomaly = true（向 Harness 返回 503）
    Halted --> ActivePool: 用户点击恢复转发
```

1. **排除会话首条请求**：按优先级从 `x-session-id`、`session_id`、`prompt_cache_key`、OpenAI Responses 的 `previous_response_id` 响应链（自动关联回初始会话标识）、Claude Code `metadata.user_id` 或首轮对话 SHA-256 指纹识别会话；每个会话的第 1 条请求仅作预热记录，不计入缓存未命中统计。
2. **双重缓存异常判据**（第 2 条起且可命中前缀 `min(total_input, prev_max_context) >= min_prompt_tokens_for_check` 时评估，避免当轮新追加的大文件/工具输出造成误判）：
   - 会话累计（不含首条）在可命中前缀上的平均缓存命中率低于 `target_c - cache_warning_tolerance_pp / 100`；**或**
   - 单条请求未命中频率达到 `single_miss_numerator / single_miss_denominator`（默认 `1/5`）或达到 `consecutive_miss_limit` 连续未命中上限。
3. **RAII 在途排空屏障（`InFlightGuard`）**：每条代理请求进入时递增 `in_flight_count`，并在响应或 SSE 流结束（含客户端中途取消或上游报错）触发 `Drop` 时递减。一旦归零，立即原子执行 `pending_evictions`：将异常供应商移入**备选库（`standby_pool`）**，按配置执行预算内自动顺延或停发熔断，使下一条新请求立刻采用更新后的 `provider.order`。

## 5. 跨协议与跨 Harness 的 Token 口径归一化

为避免在不同生态间漏算或重复计算缓存 Token：

- **包含式输入计数**（`total_input = input_tokens`，`cached = cached_tokens`）：
  OpenAI Chat Completions（`prompt_tokens`）、OpenAI Responses（`input_tokens`）、OpenAI Codex CLI，以及在 OpenAI 协议下记录的 Cline/Roo/Kilo 日志。
- **分离式输入计数**（`total_input = uncached_input + cache_read + cache_write`，`cached = cache_read`）：
  Anthropic Messages API、Claude Code 日志、DeepSeek Harness `TokenUsage`、Pi Coding Agent，以及在 Anthropic 协议下记录的 Cline/Roo/Kilo 日志。
