# Troubleshooting

**English** · [简体中文](zh-CN/troubleshooting.md)

## 1. Requests fail with `401 Unauthorized`

- Verify either `OPENROUTER_API_KEY` is exported in the shell running `cheapest-model-router serve`
  (`hasApiKey: true` in `GET /api/admin/status`), or your client harness sends a real `sk-or-v1-...`
  token rather than an empty string.
- In Claude Code, ensure `ANTHROPIC_AUTH_TOKEN` is set (`ANTHROPIC_API_KEY` alone may be ignored in
  custom base-URL setups depending on Claude Code version).

## 2. Frequent `429` errors or repeated escalation alerts

- Because `"allow_fallbacks": false` pins traffic strictly to `provider.order` (initially the 2
  cheapest providers), bursts during peak hours can saturate ultra-low-cost endpoints (`flex` tiers
  in particular).
- Click **Accept & Add Provider** in the alert dialog (or Web Control Plane) to append the
  3rd-lowest provider; or set `escalation.auto_accept_within_budget = true` to expand automatically
  up to your active period's budget cap.
- If `flex` endpoints are too bursty for interactive coding, set
  `filters.include_non_standard_tiers = false`.

## 3. Harness receives `503` after a cache-hit anomaly

- You have `cache_anomaly.halt_forwarding_on_anomaly = true` enabled, and the active provider missed
  prompt caches beyond your configured threshold after in-flight requests drained.
- Open `http://127.0.0.1:18420/` and click **Resume Forwarding** on the halted model card (or
  promote/restore a provider in the pool panel).

## 4. Turn #1 shows `0%` cached tokens — why wasn't the provider evicted?

- This is expected behavior: on the first turn of a new task/session, no upstream KV prefix exists
  yet. `RouterEngine` excludes turn #1 of every session from cache-anomaly checks to prevent false
  evictions. Cache evaluation starts on turn #2 once `total_input >= min_prompt_tokens_for_check`
  (default `1024` tokens).
- If your harness rotates session IDs on every single turn, ensure it sends a stable `x-session-id`
  header (automatic when using `dsh-cheapest-model-router`).

## 5. Short model names (`sonnet`, `deepseek-chat`) don't match catalog entries

- Add an entry under `[workload.model_aliases]` in `config.toml`:
  ```toml
  [workload.model_aliases]
  "sonnet" = "anthropic/claude-sonnet-4.5"
  "deepseek-chat" = "deepseek/deepseek-v3.2"
  ```
- For any valid `author/slug` on OpenRouter, `catalog_sync` queries OpenRouter's live
  `/api/v1/models/{id}/endpoints` API on demand when the first request arrives (or via **Load Quotes**
  in the Web Control Plane) and refreshes active models periodically in the background.

## 6. Requests return `429` with `Retry-After` even when providers are healthy

- All eligible providers in the **current UTC pricing period** exceed your configured
  `budgets` ceiling (`per_million_total_tokens`).
- Inspect the model's `period-0` / `period-1` caps in the Web Control Plane, raise the peak-period
  ceiling, or switch `budgets.over_budget_behavior.mode = "wait_for_cheaper_period"` if you want
  background jobs to wait automatically for the next off-peak window.

## 7. Native OS popups do not appear on headless Linux / WSL / SSH

- Headless sessions without a display server (`DISPLAY` / `WAYLAND_DISPLAY`) cannot render `zenity`
  or `notify-send` windows. Set `server.enable_os_notifications = false` in `config.toml` and manage
  live alerts via the Web Control Plane (`http://127.0.0.1:18420/`) or the DeepSeek Harness plugin
  SSE stream.
