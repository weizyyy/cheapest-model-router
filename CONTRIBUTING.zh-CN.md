# 贡献指南

[English](CONTRIBUTING.md) · **简体中文**

感谢关注本项目。欢迎提交问题报告、文档修订、自备模型类（BYOM）Harness 扫描适配与代码贡献。议题和合并请求可以使用中文或英文。在此仓库中协作的 AI 编程代理请先阅读 [AGENTS.md](AGENTS.md)。

## 报告问题与提出需求

- 提交之前请先搜索[已有的议题](https://github.com/weizyyy/cheapest-model-router/issues)，确认相关问题或想法是否已在讨论中。
- 安装配置、Harness 接入方面的疑问和早期想法，请发到 [Discussions](https://github.com/weizyyy/cheapest-model-router/discussions)。
- 请使用议题模板。报告问题时请提供版本或提交号、操作系统、所使用的客户端 Harness 与接口协议（`OpenAI Chat`、`OpenAI Responses` 或 `Anthropic Messages`）、模型 ID 以及相关日志。
- 粘贴日志前请务必隐去 OpenRouter API 密钥、本机私人目录路径以及对话提示词内容。
- 安全问题请私下报告，见 [SECURITY.md](SECURITY.md)。

## 开发环境

前置依赖：Rust 1.89+（stable 工具链）以及 Node.js 24+（用于运行 DeepSeek Harness 插件测试）。

```bash
git clone https://github.com/weizyyy/cheapest-model-router.git
cd cheapest-model-router
```

全部自动化检查均可离线运行，无需真实的 OpenRouter API 密钥或外网连接：

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
node --test plugins/dsh-cheapest-model-router/test/plugin.test.mjs
```

工作区结构、代码规范、CI 变更路径分流规则与测试方法详见 [docs/zh-CN/development.md](docs/zh-CN/development.md)。

## 合并请求

1. 小修小补以外的改动，请先开一个议题讨论方案。
2. 从 `main` 创建分支，每个合并请求只聚焦一件事。
3. 在 `crates/cmr-core`、`crates/cmr-harnesses` 或 `crates/cmr-server/tests/proxy_e2e.rs` 中补充或更新自动化测试场景。
4. 当行为、命令行参数、接口或配置项发生变化时，同时更新 `docs/` 与 `docs/zh-CN/` 下的文档（保持文件名与章节编号一致），并在 `CHANGELOG.md` 的 `[Unreleased]` 一节中添加条目。
5. 确认全平台 CI 通过。

以下项目规则在代码评审中严格把关：

- **三协议原生透传**：不将 Anthropic Messages 或 OpenAI Responses 转译为 Chat Completions；`cmr-core::protocol` 仅做顶层路由字段注入与流式遥测旁路提取。
- **`cmr-core` 纯净性**：`crates/cmr-core` 不包含网络或文件系统 I/O。
- **与 `model-price-index` 严格对齐**：比价公式、筛选项和周度 UTC 时段切分算法须与 [`weizyyy/model-price-index`](https://github.com/weizyyy/model-price-index) 保持一致。
- **面向支持自定义 API 端点的客户端**：`cmr-harnesses` 收录支持配置自定义 OpenAI、Anthropic 或 OpenRouter 兼容地址的工具，使统计到的用量特征与可路由流量一致。
- **密钥留在环境变量中**：API 密钥不得写入源码、测试样例、日志或 `/api/admin/status` 响应。

## 提交说明

第一行用一句话概括改动内容；原因不明显时，在正文中说明。中文或英文均可。

本仓库是公开的。提交说明和合并请求中不要出现 AI 工具会话链接、会话编号、代理署名尾注、本机路径和个人联系方式。

## 许可

提交贡献即表示同意以 [MIT 许可](LICENSE)发布所贡献的内容。
