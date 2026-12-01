/**
 * HTTP + SSE client communicating with the local `cheapest-model-router` Rust daemon.
 *
 * @module dsh-cheapest-model-router/client
 */

import type {
  CheapestRouterService,
  RouterAlertAction,
  RouterAlertSummary,
  RouterStatusSnapshot,
} from './types.ts'

export class CheapestRouterClient implements CheapestRouterService {
  readonly baseUrl: string

  constructor(baseUrl = 'http://127.0.0.1:18420') {
    this.baseUrl = baseUrl.replace(/\/+$/, '')
  }

  async isHealthy(timeoutMs = 2000): Promise<boolean> {
    try {
      const resp = await fetch(`${this.baseUrl}/healthz`, {
        signal: AbortSignal.timeout(timeoutMs),
      })
      return resp.ok
    } catch {
      return false
    }
  }

  async getStatus(signal?: AbortSignal): Promise<RouterStatusSnapshot> {
    const resp = await fetch(`${this.baseUrl}/api/admin/status`, {
      headers: { Accept: 'application/json' },
      signal: signal ?? AbortSignal.timeout(8000),
    })
    if (!resp.ok) {
      throw new Error(`Cheapest Model Router returned HTTP ${resp.status} on /api/admin/status`)
    }
    return (await resp.json()) as RouterStatusSnapshot
  }

  async resolveAlert(
    alertId: string,
    action: RouterAlertAction,
    signal?: AbortSignal,
  ): Promise<unknown> {
    const resp = await fetch(
      `${this.baseUrl}/api/admin/alerts/${encodeURIComponent(alertId)}/action`,
      {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ action }),
        signal: signal ?? AbortSignal.timeout(8000),
      },
    )
    if (!resp.ok) {
      throw new Error(`Failed to apply alert action (${resp.status})`)
    }
    return resp.json()
  }

  async mutatePool(
    modelId: string,
    op: 'restore' | 'exclude' | 'promote' | 'resume',
    providerTag?: string,
    signal?: AbortSignal,
  ): Promise<unknown> {
    const resp = await fetch(`${this.baseUrl}/api/admin/pools/mutate`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ modelId, providerTag: providerTag ?? null, op }),
      signal: signal ?? AbortSignal.timeout(8000),
    })
    if (!resp.ok) {
      throw new Error(`Failed to mutate provider pool (${resp.status})`)
    }
    return resp.json()
  }

  async ingestTelemetry(payload: {
    harness: string
    model: string
    sessionId?: string
    totalInputTokens: number
    cachedInputTokens: number
    cacheWriteTokens: number
    outputTokens: number
  }): Promise<void> {
    const resp = await fetch(`${this.baseUrl}/api/admin/telemetry/ingest`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(payload),
      signal: AbortSignal.timeout(4000),
    })
    if (!resp.ok) {
      throw new Error(`Telemetry ingest HTTP ${resp.status}`)
    }
  }

  /**
   * Stream SSE events from `/api/admin/events` with automatic reconnect until `signal` aborts.
   */
  async subscribeEvents(
    signal: AbortSignal,
    onEvent: (eventPayload: { event: string; alert?: RouterAlertSummary }) => void,
    onError?: (err: unknown) => void,
  ): Promise<void> {
    while (!signal.aborted) {
      try {
        const resp = await fetch(`${this.baseUrl}/api/admin/events`, {
          headers: { Accept: 'text/event-stream' },
          signal,
        })
        if (!resp.ok || !resp.body) {
          throw new Error(`SSE connect failed with HTTP ${resp.status}`)
        }
        const reader = resp.body.getReader()
        const decoder = new TextDecoder()
        let buffer = ''

        while (!signal.aborted) {
          const { value, done } = await reader.read()
          if (done) break
          buffer += decoder.decode(value, { stream: true })
          let idx: number
          while ((idx = buffer.indexOf('\n')) >= 0) {
            const line = buffer.slice(0, idx).trim()
            buffer = buffer.slice(idx + 1)
            if (!line.startsWith('data:')) continue
            const rawData = line.slice(5).trim()
            if (!rawData || rawData === 'keep-alive') continue
            try {
              onEvent(JSON.parse(rawData))
            } catch {
              // Ignore malformed keep-alive frames
            }
          }
        }
      } catch (err) {
        if (signal.aborted) return
        onError?.(err)
        await new Promise<void>((resolve) => {
          const timer = setTimeout(resolve, 3000)
          signal.addEventListener(
            'abort',
            () => {
              clearTimeout(timer)
              resolve()
            },
            { once: true },
          )
        })
      }
    }
  }
}
