# Security Policy

## Supported versions

Security fixes are applied to the latest release series only.

| Version | Supported |
| ------- | --------- |
| 0.1.x   | Yes       |

## Reporting a vulnerability

Please do not open a public issue. Report vulnerabilities privately through a
[private security advisory](https://github.com/weizyyy/cheapest-model-router/security/advisories/new).
Include the affected version or commit, a description of the impact, and steps to reproduce it if
possible. You can expect an initial response within a week.

## Deployment notes

Cheapest Model Router is designed as a **local workstation daemon** (`127.0.0.1:18420` by default).

- **Loopback binding by default.** The embedded Web Control Plane (`/`) and administrative APIs
  (`/api/admin/*`) have **no built-in user authentication** in `0.1.x`. Anyone who can reach the
  port can view active routing pools, alter filter/budget settings, and send requests using any
  fallback `OPENROUTER_API_KEY` configured on the server. Keep `server.listen_addr` bound to
  `127.0.0.1` (or `[::1]`). If you intentionally expose the router on a shared LAN, place it behind
  an HTTPS reverse proxy with authentication and restrict `/api/admin/*`.
- **API key handling.** Prefer passing your key via the `OPENROUTER_API_KEY` environment variable or
  forwarding per-client `Authorization: Bearer ...` / `x-api-key` headers from each harness rather
  than storing `server.openrouter_api_key` in plain text on disk. `GET /api/admin/status` always
  redacts `server.openrouter_api_key` to `null` (exposing only the boolean `hasApiKey`), and
  `PUT /api/admin/config` preserves an existing in-memory key when `null` is submitted.
- **Read-only local harness scanning.** `cmr-harnesses` opens local BYOM harness session files in
  read-only mode solely to aggregate model names, timestamps, and integer token counters (`input`,
  `cached`, `output`). Prompt text, code diffs, and assistant replies in your local harness logs are
  never stored or transmitted by the scanner; see [docs/data-governance.md](docs/data-governance.md).
- **Outbound destinations.** Proxied inference requests are sent to `server.openrouter_base_url`
  (`https://openrouter.ai/api/v1` by default), where OpenRouter forwards them to the selected
  provider endpoints in `provider.order`. Use `filters.data_policies = ["private"]` if you want to
  restrict routing strictly to zero-retention endpoints that neither log nor train on prompts.
  Catalog synchronization queries OpenRouter's public model and endpoint metadata without sending
  user prompts.
- **Local state directory.** `<data_dir>` (`~/.cheapest-model-router` by default, or `CMR_DATA_DIR`)
  holds `config.toml`, `model_index.json`, `catalog_snapshot.json`, and `usage_ledger.jsonl` (token
  counts, session hash/ID, model, and serving provider tag — no prompt text). Protect filesystem
  permissions on that directory.

---

# 安全策略

## 支持的版本

安全修复仅针对最新发布的版本系列。

| 版本  | 是否支持 |
| ----- | -------- |
| 0.1.x | 是       |

## 报告漏洞

请不要公开提交议题。请通过
[私密安全公告](https://github.com/weizyyy/cheapest-model-router/security/advisories/new)私下报告漏洞，
并说明受影响的版本或提交号、问题影响范围以及（如有可能）复现步骤。通常会在一周内给出初步答复。

## 部署须知

Cheapest Model Router 面向**本机工作站守护进程**场景设计（默认仅监听 `127.0.0.1:18420`）。

- **默认仅绑定本地回环地址**。在 `0.1.x` 中，内嵌 Web 控制台（`/`）与管理接口（`/api/admin/*`）**默认不设身份认证**。任何能够访问该端口的进程或用户都可以查看路由池状态、修改筛选与预算配置，或在服务端配置了回退 `OPENROUTER_API_KEY` 时通过代理发起请求。请保持 `server.listen_addr` 为 `127.0.0.1`（或 `[::1]`）；若确需在受信局域网内共享，请务必前置带身份认证的 HTTPS 反向代理并限制 `/api/admin/*` 访问。
- **API 密钥保护**。建议通过环境变量 `OPENROUTER_API_KEY` 提供密钥，或由各款 Harness 在请求头中自行携带 `Authorization: Bearer ...` / `x-api-key`，避免将明文密钥写入磁盘配置文件。`GET /api/admin/status` 始终将 `server.openrouter_api_key` 脱敏为 `null`（仅返回布尔值 `hasApiKey`），且 `PUT /api/admin/config` 在收到 `null` 时会自动保留原有内存密钥。
- **只读扫描本地客户端用量**。`cmr-harnesses` 仅以只读方式解析本机客户端会话文件，提取模型名称、时间戳与整数 Token 计数（输入、缓存命中、输出），不读取、存储或外发本地日志中的提示词正文、代码片段与模型回复内容；详见[数据治理](docs/zh-CN/data-governance.md)。
- **数据外发去向**。代理转发的推理请求会发往 `server.openrouter_base_url`（默认 `https://openrouter.ai/api/v1`），并由 OpenRouter 转发至 `provider.order` 中选定的供应商端点。若需严格限制数据留存，可将 `filters.data_policies` 设为 `["private"]`，仅路由至不记录日志且不用于训练的零留存供应商。价格与目录同步仅直连查询 OpenRouter 公开模型与端点元数据接口，不包含任何用户对话数据。
- **本机数据目录**。`<data_dir>`（默认 `~/.cheapest-model-router`，或由 `CMR_DATA_DIR` 指定）保存 `config.toml`、`model_index.json`、`catalog_snapshot.json` 与 `usage_ledger.jsonl`（仅记录 Token 计数、会话标识、模型与实际响应供应商标签，不含对话内容），请妥善保护该目录的文件系统权限。
