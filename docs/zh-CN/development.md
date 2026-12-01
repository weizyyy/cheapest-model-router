# 开发指南

[English](../development.md) · **简体中文**

本页说明代码库的开发约定与验证流程。贡献流程见 [CONTRIBUTING.zh-CN.md](../../CONTRIBUTING.zh-CN.md)；AI 编程代理可直接阅读浓缩版规则 [AGENTS.md](../../AGENTS.md)。

## 1. 阅读起点

1. [architecture.md](architecture.md) —— 分层职责、比价数学公式、供应商池状态机与在途排空屏障。
2. [interfaces.md](interfaces.md) —— CLI 参数、三协议代理端点、管理端 REST/SSE 契约、状态文件与插件钩子。
3. [configuration.md](configuration.md) —— `config.toml` 全部字段与环境变量。

英文版（`docs/`）与中文版（`docs/zh-CN/`）保持相同的文件名与章节编号，代码中类似 `interfaces.md §3` 的引用在两种语言下均一一对应。

## 2. 常用命令与 CI 变更分流表

```bash
# Rust 工作区
cargo fmt --all                        # 格式化全部 Rust 代码
cargo fmt --all -- --check             # 仅检查格式，不修改文件
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace                 # 运行核心引擎、扫描器与端到端代理测试（完全离线）

# DeepSeek Harness 标准插件
node --test plugins/dsh-cheapest-model-router/test/plugin.test.mjs
```

CI（`.github/workflows/ci.yml`）先按变更文件分类，仅启动受影响的任务；纯文档修订无需等待多系统编译矩阵：

| 变更文件路径                                                              | Rust（`ubuntu`、`windows`、`macos`） | DSH 插件（`node 24`） |
| ------------------------------------------------------------------------- | ------------------------------------ | --------------------- |
| `crates/**`、`Cargo.toml`、`Cargo.lock`、`config.example.toml`            | 是                                   |                       |
| `plugins/dsh-cheapest-model-router/**`                                    |                                      | 是                    |
| `docs/**`、`*.md`、`llms.txt`、`LICENSE`、`.env.example`、议题模板        |                                      |                       |
| `.github/dependabot.yml`、`.gitattributes`、`.gitignore`                  |                                      |                       |
| 其他路径（含 `.github/workflows/**`）                                     | 是                                   | 是                    |

分支保护汇总任务（`All checks`）仅在分类步骤判定某任务无需运行时才允许其处于 `skipped` 状态。

## 3. 项目硬性规则

1. **三协议原生透传**：不将 Anthropic Messages 或 OpenAI Responses 转译为 Chat Completions；`cmr-core::protocol` 仅在顶层写入路由字段与提取流式遥测。
2. **`cmr-core` 纯净性**：`crates/cmr-core` 不包含网络 I/O、磁盘 I/O 或异步运行时依赖，所有时间相关逻辑显式传入 `DateTime<Utc>`。
3. **与 `weizyyy/model-price-index` 严格一致**：筛选项、周度 UTC 计价时段切分与成本公式须与上游 `dist/pricing.js` 保持一致。
4. **面向支持自定义 API 端点的客户端**：`cmr-harnesses` 收录支持配置自定义 OpenAI、Anthropic 或 OpenRouter 兼容地址的工具。
5. **排除首条的缓存异常检测与 RAII 在途排空屏障**：每个会话第 1 条请求不计入缓存未命中；异常供应商移入备选库（`standby_pool`）的操作通过 `InFlightGuard` 在 `in_flight_count == 0` 时原子执行。
6. **密钥留在环境变量中**：真实 API 密钥不得写入代码、测试夹具、日志或管理端 JSON 响应。
7. **接口与双语文档同步更新**：行为或配置变化时，必须在同一合并请求中同步更新 `docs/<file>.md` 与 `docs/zh-CN/<file>.md`。

## 4. 代码规范与测试分层

- **Rust**：Edition 2021，统一使用标准 `rustfmt` 格式化，并通过 `cargo clippy --workspace --all-targets -- -D warnings` 零告警检查。
- **注释与界面多语言**：源码注释与文档注释默认使用英文；Web 控制台界面文案统一维护在 `crates/cmr-server/assets/app.js` 的 `I18N`（`en` / `zh`）字典中，DeepSeek Harness 插件文案维护在 `plugins/dsh-cheapest-model-router/locale/{en-US,zh-CN}.json` 中。
- **测试分层**：
  - `crates/cmr-core`：基于固定 UTC 时间戳的确定性单测（比价、跨时段切分、`429` 阶梯扩容、在途排空隔离、预算等待窗口）。
  - `crates/cmr-harnesses`：临时目录多格式日志夹具测试（含多帧 Zstandard `.jsonl.zstd` 解压验证）。
  - `crates/cmr-server/tests/proxy_e2e.rs`：启动模拟 OpenRouter HTTP/SSE 上游服务，通过真实 TCP 连接验证三套协议代理转发、流式遥测提取与管理端接口。
