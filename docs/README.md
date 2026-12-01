# Documentation

**English** · [简体中文](zh-CN/README.md)

## Using Cheapest Model Router

| Document                              | Contents                                                                      |
| ------------------------------------- | ----------------------------------------------------------------------------- |
| [Getting started](getting-started.md) | Installation, API key setup, first run, connecting BYOM harnesses             |
| [Configuration](configuration.md)     | Every section of `config.toml` and supported environment variables            |
| [Data governance](data-governance.md) | Local read-only harness scanning, stored state, outbound destinations         |
| [Troubleshooting](troubleshooting.md) | `429` bursts, `503` cache-anomaly halts, model aliases, budget waits, popups  |

## Understanding and changing the code

| Document                              | Contents                                                                      |
| ------------------------------------- | ----------------------------------------------------------------------------- |
| [Architecture](architecture.md)       | Workspace crates, `model-price-index` math, pool state machine, drain barrier |
| [Interface reference](interfaces.md)  | CLI subcommands, OpenAI/Anthropic proxy routes, Admin REST/SSE, DSH hooks     |
| [Development](development.md)         | Commands, CI path classification, project rules, coding conventions           |

## Companion Plugin & AI Agent Guides

| Document                                                                       | Contents                                                          |
| ------------------------------------------------------------------------------ | ----------------------------------------------------------------- |
| [DeepSeek Harness Plugin](../plugins/dsh-cheapest-model-router/README.md)      | Cordis v1 manifest, route patch, sticky session headers, SSE sync |
| [AGENTS.md](../AGENTS.md)                                                      | Condensed actionable rules and invariants for AI coding agents    |
| [llms.txt](../llms.txt)                                                        | Machine-readable documentation index following llmstxt.org        |

The English and Chinese editions under `docs/` and `docs/zh-CN/` share file names and section numbers.
