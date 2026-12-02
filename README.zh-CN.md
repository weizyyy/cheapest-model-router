<div align="center">

# Cheapest Model Router

**支持 OpenAI Chat、Responses 与 Anthropic Messages 三协议的本机负载感知 OpenRouter 低价路由网关**

[![CI](https://github.com/weizyyy/cheapest-model-router/actions/workflows/ci.yml/badge.svg)](https://github.com/weizyyy/cheapest-model-router/actions/workflows/ci.yml) [![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE) [![Rust](https://img.shields.io/badge/rust-1.89%2B-dea584.svg?logo=rust)](Cargo.toml) [![Pricing Engine](https://img.shields.io/badge/pricing-model--price--index-0f766e.svg)](https://github.com/weizyyy/model-price-index)

[English](README.md) · **简体中文** · [完整文档](docs/zh-CN/README.md) · [DeepSeek Harness 标准插件](plugins/dsh-cheapest-model-router/README.zh-CN.md)

</div>

`cheapest-model-router` 自动读取本机客户端工具的真实输出/输入比 $r$ 与缓存命中率 $c$，直连 OpenRouter 公开接口获取实时报价与分时段费率，按 [`weizyyy/model-price-index`](https://github.com/weizyyy/model-price-index) 的比价公式与筛选项计算当前 UTC 时段最低价供应商，内置 `429` 阶梯扩容提醒、排除首条的缓存异常在途排空隔离与分时段预算上限。

## 为什么做这个工具

OpenRouter 上的开源权重模型通常由多家供应商同时提供服务，实际推理成本受**提示词缓存命中率**、**UTC 分时段折扣**以及**输出/输入 Token 比例**影响显著。若开启无序回退会打断前缀 KV 缓存亲和性；若固定单一低价供应商，则在高峰期容易遭遇 `429` 限流，或因缓存未命中导致实际单价显著高于标称价格。

`cheapest-model-router` 以**单个轻量 Rust 可执行程序 + 独立 [`@deepseek-ai/dsh`](plugins/dsh-cheapest-model-router/README.zh-CN.md) 标准插件**的形式提供解决方案：

- **三协议原生透传**：OpenRouter 官方已原生支持 `/api/v1/chat/completions`、`/api/v1/responses` 与 `/api/v1/messages`，且三套端点均支持 `"provider": {"order": [...], "allow_fallbacks": false}`。网关直接按原协议转发而不做跨协议格式互转，完整保留 Claude Extended Thinking 签名、`cache_control` 缓存断点、`previous_response_id` 状态链及原生工具调用结构。

- **按本机真实负载 1:1 执行 `model-price-index` 比价**：只读扫描近期本地各款 BYOM Harness 的 Token 计数，计算每个模型的 $r = \text{output} / \text{total input}$ 与 $c = \text{cached} / \text{total input}$，结合你配置的量化精度、隐私政策、吞吐量分位数、流式取消与服务档位筛选项，在每条请求到达时按实时 UTC 时间注入最低价与次低价供应商：

  ```json
  {
    "provider": {
      "order": ["lowest-tag", "2nd-lowest-tag"],
      "allow_fallbacks": false
    }
  }
  ```

> [!IMPORTANT]
> 内嵌 Web 控制台与 `/api/admin/*` 接口默认无登录鉴权，仅面向本机回环地址（`127.0.0.1:18420`）使用。请勿将端口直接暴露在不可信网络上；详见 [SECURITY.md](SECURITY.md)。

## 核心特性

- **三协议原生流式网关**：`POST /v1/chat/completions`、`POST /v1/responses`、`POST /v1/messages`（含 `/v1/messages/count_tokens`）及 `GET /v1/models`。
- **自动统计本机客户端负载**（仅只读提取整数 Token 计数，不读取或保存对话正文）：
  - **Claude Code**（`~/.claude/projects/**/*.jsonl`）
  - **OpenAI Codex CLI**（`~/.codex/sessions/**/*.jsonl`）
  - **DeepSeek Harness (`dsh`)**（`~/.dsh/sessions/**/*.{jsonl,jsonl.zstd}` 纯 Rust `ruzstd` 多帧解压 + 插件实时上报）
  - **Cline**、**Roo Code**、**Kilo Code**、**Pi Coding Agent**、**Block Goose**、**Continue** 与 **Aider**
- **`429` 滑动窗口阶梯扩容**（默认 `1/5`）：当当前活跃供应商池的 `429` 等过载报错频率达到阈值时，立即弹出提醒（原生系统对话框 + Web 控制台实时弹窗 + DSH 插件事件），展示**第三低价**供应商详情与估算单价供用户选择是否加入；若扩容后整体报错率再次达到阈值，则继续询问添加**第四低价**供应商，以此类推。
- **缓存命中率异常检测与备选库隔离**（排除首条 + 在途请求排空屏障）：
  - 严格排除每个会话的第 1 条请求；当后续请求的**会话平均缓存命中率**低于目标 $c$ 超过预警容差（`cache_warning_tolerance_pp`），或**单条请求连续/频繁未命中缓存**（默认 `1/5` 或连续 $K$ 次未命中）时触发保护。
  - 通过 RAII `InFlightGuard` 等待当前模型**所有在途流式请求全部完成**（`in_flight_count == 0`）后，原子地将该供应商移入**备选库**（Standby Pool）并弹出提醒：关闭提醒即保持排除状态，也可一键手动恢复、开启未超预算上限时自动顺延补充低价供应商（`auto_promote_within_budget`），或设置在途排空后停止向 OpenRouter 转发并向 Harness 返回错误码（`halt_forwarding_on_anomaly`）。
- **分模型、分计价时段每百万总 Token 预算上限**：支持按不同计价时段（`period-0`、`period-1` 或自定义 UTC 时间窗）设置每百万总 Token 美元上限；峰值超预算时可返回携带下一低价窗口倒计时的 `Retry-After`，或自动挂起等待低价时段开启（`WaitForCheaperPeriod`），以时间成本换取价格优势。

## 架构概览

```mermaid
flowchart TB
    H["本机 BYOM Harnesses<br/>Claude Code · Codex · DSH · Cline/Roo/Kilo · Pi"]
    S["cmr-harnesses<br/>只读日志扫描器"]
    M["OpenRouter 公开接口<br/>实时报价与分时段费率"]
    E["cmr-core<br/>MPI 比价与供应商池状态机"]
    P["cmr-server<br/>原生透传 + 流式遥测提取 + InFlightGuard"]
    O["OpenRouter 原生端点<br/>/chat/completions · /responses · /messages"]

    S -- "(r, c) 比例" --> E
    M -- "实时报价与分时段费率" --> E
    H -- "OpenAI Chat / Responses · Anthropic Messages" --> P
    E <--> P
    P -- "provider: {order, allow_fallbacks: false}" --> O
```

| 模块                                   | 职责                                                                              |
| -------------------------------------- | --------------------------------------------------------------------------------- |
| `crates/cmr-core`                      | 纯领域比价公式、周度 UTC 时段切分、供应商池/备选库状态机、顶层 JSON/流式 SSE 提取 |
| `crates/cmr-harnesses`                 | 跨 10 款 BYOM Harness + 网关自身台账的只读 Token 计数器扫描层                     |
| `crates/cmr-server`                    | 单文件 `axum` 异步流式网关、跨平台原生系统弹窗与内嵌中英双语 Web 控制台           |
| `plugins/dsh-cheapest-model-router`    | 独立 `@deepseek-ai/dsh` v1 标准插件（`cordis.patch.yml`、粘性会话头、实时遥测）   |

## 快速开始

```bash
export OPENROUTER_API_KEY="sk-or-v1-..."
cargo build --release

# 查看本机各 BYOM Harness 实测 (r, c) 比例与当前 UTC 时段比价排名
./target/release/cheapest-model-router scan-harnesses
./target/release/cheapest-model-router rank deepseek

# 启动代理网关与双语 Web 控制台（默认 http://127.0.0.1:18420）
./target/release/cheapest-model-router serve
```

接入各款 Harness：

- **Claude Code**：

  ```bash
  export ANTHROPIC_BASE_URL="http://127.0.0.1:18420"
  export ANTHROPIC_AUTH_TOKEN="$OPENROUTER_API_KEY"
  ```

- **OpenAI Codex CLI**（`~/.codex/config.toml`）：

  ```toml
  model_provider = "cmr"
  [model_providers.cmr]
  name = "Cheapest Model Router"
  base_url = "http://127.0.0.1:18420/v1"
  env_key = "OPENROUTER_API_KEY"
  wire_api = "responses"
  ```

- **DeepSeek Harness (`@deepseek-ai/dsh`)**：

  ```bash
  npx @deepseek-ai/dsh web --patch ./plugins/dsh-cheapest-model-router/cordis.patch.yml
  ```

- **Cline / Roo Code / Kilo Code / Pi / Goose / Continue / Aider**：将 OpenAI Base URL 填为 `http://127.0.0.1:18420/v1`（Anthropic 协议填 `http://127.0.0.1:18420`）。

## 文档导航

| 指南                                          | 内容说明                                                             |
| --------------------------------------------- | -------------------------------------------------------------------- |
| [入门指南](docs/zh-CN/getting-started.md)     | 安装构建、API 密钥配置、常用命令与各款 Harness 接入步骤              |
| [配置说明](docs/zh-CN/configuration.md)       | `config.toml` 全部配置段与环境变量详解                               |
| [架构设计](docs/zh-CN/architecture.md)        | 比价公式、周度 UTC 时段切分、供应商池状态机与在途排空屏障            |
| [接口参考](docs/zh-CN/interfaces.md)          | CLI 参数、三协议代理路由、管理端 REST/SSE 接口、状态文件与插件钩子   |
| [数据治理](docs/zh-CN/data-governance.md)     | 本地只读扫描边界、磁盘持久化文件说明与上游隐私策略筛选               |
| [故障排查](docs/zh-CN/troubleshooting.md)     | `429` 突发限流、`503` 异常停发、模型别名映射、超预算等待与无头服务器 |
| [开发指南](docs/zh-CN/development.md)         | 构建与测试命令、CI 变更分流规则与仓库协作规范                        |

英文版文档位于 [docs/](docs/README.md)。AI 编程代理与 LLM 工具可直接阅读 [AGENTS.md](AGENTS.md) 与 [llms.txt](llms.txt)。

## 参与贡献与安全报告

欢迎提交问题报告与合并请求，请参阅 [CONTRIBUTING.zh-CN.md](CONTRIBUTING.zh-CN.md) 与 [CODE_OF_CONDUCT.zh-CN.md](CODE_OF_CONDUCT.zh-CN.md)。安全漏洞请按 [SECURITY.md](SECURITY.md) 私密报告。

## 开源许可与致谢

基于 [MIT 许可证](LICENSE) 开源。比价公式、周度 UTC 时段切分算法与筛选项语义参考 [Open-Weight Model Price Index (`weizyyy/model-price-index`)](https://github.com/weizyyy/model-price-index)，实时报价与供应商元数据均由本软件直连 OpenRouter 官方公开接口拉取与更新。
