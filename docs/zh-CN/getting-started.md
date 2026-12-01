# 入门指南

[English](../getting-started.md) · **简体中文**

## 1. 环境要求与安装

- **预编译二进制包**：可直接从 [GitHub Releases](https://github.com/weizyyy/cheapest-model-router/releases) 下载适用于 Linux（`x86_64`）、Windows（`x86_64`）或 macOS（`aarch64`）的单文件可执行程序。
- **从源码构建**：需要 Rust 1.85 及以上稳定版工具链。

```bash
git clone https://github.com/weizyyy/cheapest-model-router.git
cd cheapest-model-router
cargo build --release
```

编译产物位于 `target/release/cheapest-model-router`（Windows 下为 `target\release\cheapest-model-router.exe`）。中英双语 Web 控制台已直接内嵌于单个二进制文件中，运行时不依赖外部静态资源目录。

## 2. API 密钥与初始配置

推荐通过环境变量提供 OpenRouter API 密钥，避免将密钥明文写入配置文件：

```bash
# Linux / macOS
export OPENROUTER_API_KEY="sk-or-v1-..."

# Windows PowerShell
$env:OPENROUTER_API_KEY = "sk-or-v1-..."
```

如果各款客户端 Harness 在请求头中已自行携带真实的 `Authorization: Bearer sk-or-v1-...` 或 `x-api-key: sk-or-v1-...`，服务端也可以不配置回退密钥，直接透传客户端凭证。

如需生成带完整默认值的配置文件（可选，开箱即带合理默认值）：

```bash
./target/release/cheapest-model-router init-config ~/.cheapest-model-router/config.toml
```

全部配置项说明见[配置说明](configuration.md)。

## 3. 检查本地负载与实时比价排名

在正式接入流量前，可以先验证网关从本机各 BYOM Harness 读取到的真实比例以及当前 UTC 时刻的供应商排名：

```bash
# 1. 扫描本机近期（默认 14 天）各 BYOM Harness 的 Token 用量与缓存命中率
./target/release/cheapest-model-router scan-harnesses

# 2. 直连 OpenRouter 查询实时报价并打印当前 UTC 时段的供应商比价排序
./target/release/cheapest-model-router rank deepseek
```

## 4. 启动网关与双语 Web 控制台

```bash
./target/release/cheapest-model-router serve
```

服务默认监听 `http://127.0.0.1:18420`：

- **中英双语 Web 控制台**：<http://127.0.0.1:18420/>
- **OpenAI Chat Completions**：`http://127.0.0.1:18420/v1/chat/completions`
- **OpenAI Responses API**：`http://127.0.0.1:18420/v1/responses`
- **Anthropic Messages API**：`http://127.0.0.1:18420/v1/messages`

> [!IMPORTANT]
> `0.1.x` 版本的 Web 控制台与 `/api/admin/*` 管理接口默认不设登录鉴权。除非前置带身份认证的 HTTPS 反向代理，否则请保持 `server.listen_addr` 绑定在 `127.0.0.1`；详见 [SECURITY.md](../../SECURITY.md)。

## 5. 接入各款自备模型类（BYOM）Harness

### 5.1 Claude Code（`Anthropic Messages API`）

```bash
export ANTHROPIC_BASE_URL="http://127.0.0.1:18420"
export ANTHROPIC_AUTH_TOKEN="$OPENROUTER_API_KEY"   # 若服务端已设环境变量，也可填 "cmr-local"
```

若客户端发送简写模型名（例如 `sonnet`），可在 `config.toml` 的 `[workload.model_aliases]` 中配置到 OpenRouter 模型 ID 的映射。

### 5.2 OpenAI Codex CLI（`OpenAI Responses API`）

在 `~/.codex/config.toml` 中添加自定义模型提供商：

```toml
model_provider = "cmr"

[model_providers.cmr]
name = "Cheapest Model Router"
base_url = "http://127.0.0.1:18420/v1"
env_key = "OPENROUTER_API_KEY"
wire_api = "responses"
```

### 5.3 DeepSeek Harness（`@deepseek-ai/dsh`）

使用仓库内置的标准 Cordis 插件启动 DeepSeek Harness（详见[插件说明](../../plugins/dsh-cheapest-model-router/README.zh-CN.md)）：

```bash
npx @deepseek-ai/dsh web --patch ./plugins/dsh-cheapest-model-router/cordis.patch.yml
```

插件会自动注入 `cheapest-router`（OpenAI 协议）与 `cheapest-router-messages`（Anthropic Messages 协议）路由、附加保持缓存亲和性的 `x-session-id` 请求头、实时上报会话 Token 统计，并同步接收 `429` 扩容提醒与缓存异常告警。

### 5.4 Cline、Roo Code、Kilo Code、Pi Coding Agent、Goose、Continue 与 Aider

- **OpenAI 兼容模式**：将 Base URL 设为 `http://127.0.0.1:18420/v1`，API Key 填入 `OPENROUTER_API_KEY`（或占位符 `cmr-local`），模型填写 OpenRouter 模型 ID（如 `deepseek/deepseek-v3.2`、`qwen/qwen3-coder`）。
- **Anthropic 兼容模式**：将 Base URL 设为 `http://127.0.0.1:18420`。
