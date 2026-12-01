# Getting started

**English** · [简体中文](zh-CN/getting-started.md)

## 1. Requirements and installation

- **Prebuilt binaries**: Download the archive for Linux (`x86_64`), Windows (`x86_64`), or macOS
  (`aarch64`) from [GitHub Releases](https://github.com/weizyyy/cheapest-model-router/releases).
- **Build from source**: Rust 1.85+ (stable toolchain).

```bash
git clone https://github.com/weizyyy/cheapest-model-router.git
cd cheapest-model-router
cargo build --release
```

The standalone binary is produced at `target/release/cheapest-model-router` (or
`target\release\cheapest-model-router.exe` on Windows). It embeds the bilingual Web Control Plane,
requiring no external static asset folder at runtime.

## 2. API key and initial configuration

Set your OpenRouter API key in the environment (recommended so secrets stay out of config files):

```bash
# Linux / macOS
export OPENROUTER_API_KEY="sk-or-v1-..."

# Windows PowerShell
$env:OPENROUTER_API_KEY = "sk-or-v1-..."
```

Alternatively, individual client harnesses can send their own `Authorization: Bearer sk-or-v1-...`
or `x-api-key: sk-or-v1-...` headers directly to the router, in which case no server-side fallback
key is required.

To generate a customizable configuration file (optional — sensible defaults work out of the box):

```bash
./target/release/cheapest-model-router init-config ~/.cheapest-model-router/config.toml
```

See [configuration.md](configuration.md) for every field in `config.toml`.

## 3. Inspecting local workloads and live rankings

Before routing live traffic, verify what `cheapest-model-router` observes across your local BYOM
harnesses and how it ranks providers at the current UTC minute:

```bash
# 1. Scan local BYOM harness logs (14-day rolling window by default)
./target/release/cheapest-model-router scan-harnesses

# 2. Query live OpenRouter endpoint quotes + rank current UTC period providers
./target/release/cheapest-model-router rank deepseek
```

## 4. Running the router and Web Control Plane

```bash
./target/release/cheapest-model-router serve
```

By default the server listens on `http://127.0.0.1:18420`:

- **Web Control Plane (`EN` / `中文`)**: <http://127.0.0.1:18420/>
- **OpenAI Chat Completions**: `http://127.0.0.1:18420/v1/chat/completions`
- **OpenAI Responses API**: `http://127.0.0.1:18420/v1/responses`
- **Anthropic Messages API**: `http://127.0.0.1:18420/v1/messages`

> [!IMPORTANT]
> The administrative Web UI and `/api/admin/*` routes have no user authentication in `0.1.x`. Keep
> `server.listen_addr` bound to `127.0.0.1` unless protected behind an authenticated HTTPS reverse
> proxy; see [SECURITY.md](../SECURITY.md).

## 5. Connecting BYOM harnesses

### 5.1 Claude Code (`Anthropic Messages API`)

```bash
export ANTHROPIC_BASE_URL="http://127.0.0.1:18420"
export ANTHROPIC_AUTH_TOKEN="$OPENROUTER_API_KEY"   # or "cmr-local" if set on the server
```

If Claude Code sends shorthand model names (such as `sonnet`), map them in `[workload.model_aliases]`
inside `config.toml`.

### 5.2 OpenAI Codex CLI (`OpenAI Responses API`)

Add a custom provider in `~/.codex/config.toml`:

```toml
model_provider = "cmr"

[model_providers.cmr]
name = "Cheapest Model Router"
base_url = "http://127.0.0.1:18420/v1"
env_key = "OPENROUTER_API_KEY"
wire_api = "responses"
```

### 5.3 DeepSeek Harness (`@deepseek-ai/dsh`)

Launch DeepSeek Harness with the bundled standard Cordis plugin
([plugin guide](../plugins/dsh-cheapest-model-router/README.md)):

```bash
npx @deepseek-ai/dsh web --patch ./plugins/dsh-cheapest-model-router/cordis.patch.yml
```

The plugin automatically injects `cheapest-router` (OpenAI) and `cheapest-router-messages`
(Anthropic Messages) provider routes, attaches sticky `x-session-id` headers to preserve
prompt-cache locality, streams live token usage back to the router, and surfaces `429` escalation
and cache-anomaly alerts.

### 5.4 Cline, Roo Code, Kilo Code, Pi Coding Agent, Goose, Continue, and Aider

- **OpenAI-compatible mode**: Set Base URL to `http://127.0.0.1:18420/v1`, API Key to your
  `OPENROUTER_API_KEY` (or `cmr-local`), and Model ID to any OpenRouter slug (e.g.
  `deepseek/deepseek-v3.2`, `qwen/qwen3-coder`).
- **Anthropic-compatible mode**: Set Base URL to `http://127.0.0.1:18420`.
