// Compiled ESM runtime artifact for `dsh-cheapest-model-router` (Node.js >= 24).
import { spawn } from 'node:child_process'

export class CheapestRouterClient {
  constructor(baseUrl = 'http://127.0.0.1:18420') {
    this.baseUrl = baseUrl.replace(/\/+$/, '')
  }

  async isHealthy(timeoutMs = 2000) {
    try {
      const resp = await fetch(`${this.baseUrl}/healthz`, {
        signal: AbortSignal.timeout(timeoutMs),
      })
      return resp.ok
    } catch {
      return false
    }
  }

  async getStatus(signal) {
    const resp = await fetch(`${this.baseUrl}/api/admin/status`, {
      headers: { Accept: 'application/json' },
      signal: signal ?? AbortSignal.timeout(8000),
    })
    if (!resp.ok) {
      throw new Error(`Cheapest Model Router returned HTTP ${resp.status} on /api/admin/status`)
    }
    return resp.json()
  }

  async resolveAlert(alertId, action, signal) {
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

  async mutatePool(modelId, op, providerTag, signal) {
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

  async ingestTelemetry(payload) {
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

  async subscribeEvents(signal, onEvent, onError) {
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
          let idx
          while ((idx = buffer.indexOf('\n')) >= 0) {
            const line = buffer.slice(0, idx).trim()
            buffer = buffer.slice(idx + 1)
            if (!line.startsWith('data:')) continue
            const rawData = line.slice(5).trim()
            if (!rawData || rawData === 'keep-alive') continue
            try {
              onEvent(JSON.parse(rawData))
            } catch {
              // ignore heartbeat
            }
          }
        }
      } catch (err) {
        if (signal.aborted) return
        onError?.(err)
        await new Promise((resolve) => {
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

export const name = 'cheapest-model-router'

const DEFAULT_ROUTES = ['cheapest-router', 'cheapest-router-messages']

const JSON_OBJECT_TOOL_OUTPUT = {
  schema: { type: 'object' },
  render(_args, value) {
    return [
      {
        type: 'text',
        text: typeof value === 'string' ? value : JSON.stringify(value, null, 2),
      },
    ]
  },
}

export function apply(ctx, config = {}) {
  const baseUrl = config.routerBaseUrl ?? 'http://127.0.0.1:18420'
  const routeSet = new Set(config.routePrefixes ?? DEFAULT_ROUTES)
  const syncTelemetry = config.syncSessionTelemetry !== false
  const subscribeAlerts = config.subscribeAlerts !== false
  const autoStart = config.autoStartDaemon === true
  const registerTools = config.registerTools !== false

  const log =
    typeof ctx.logger === 'function'
      ? ctx.logger(name)
      : ctx.logger && typeof ctx.logger === 'object'
        ? ctx.logger
        : {
            info: (...args) => console.info(`[${name}]`, ...args),
            warn: (...args) => console.warn(`[${name}]`, ...args),
            error: (...args) => console.error(`[${name}]`, ...args),
          }

  const client = new CheapestRouterClient(baseUrl)
  ctx.provide?.('cheapestModelRouter')
  ctx.cheapestModelRouter = client

  const disposers = []
  const abortController = new AbortController()
  let childDaemon = null

  const offHeaders = ctx.on('llm-pi-ai/request-headers', (request, headers, next) => {
    if (routeSet.has(request.provider)) {
      headers.set('x-harness-name', 'deepseek-harness')
      if (typeof request.sessionId === 'string' && request.sessionId.length > 0) {
        headers.set('x-session-id', request.sessionId.slice(0, 256))
      }
    }
    return next()
  })
  disposers.push(offHeaders)

  if (syncTelemetry) {
    const offSession = ctx.on('session/event', (sessionOrEvent, maybeEvent) => {
      const ev =
        typeof sessionOrEvent === 'object' &&
        sessionOrEvent !== null &&
        'type' in sessionOrEvent
          ? sessionOrEvent
          : maybeEvent

      if (!ev || ev.type !== 'assistant/message') return
      const usage = ev.data?.usage
      const source = ev.data?.message?.source
      const model = source?.model
      if (!usage || typeof model !== 'string' || model.length === 0) return
      if (typeof source?.provider === 'string' && routeSet.has(source.provider)) return

      const uncached = Number.isFinite(usage.inputTokens) ? Math.max(0, usage.inputTokens) : 0
      const cacheRead = Number.isFinite(usage.cacheReadTokens)
        ? Math.max(0, usage.cacheReadTokens ?? 0)
        : 0
      const cacheWrite = Number.isFinite(usage.cacheWriteTokens)
        ? Math.max(0, usage.cacheWriteTokens ?? 0)
        : 0
      const output = Number.isFinite(usage.outputTokens) ? Math.max(0, usage.outputTokens) : 0
      const totalInput = uncached + cacheRead + cacheWrite
      if (totalInput === 0 && output === 0) return

      const sessionId =
        typeof sessionOrEvent?.id === 'string' ? sessionOrEvent.id : ev.data?.sessionId

      void client
        .ingestTelemetry({
          harness: 'deepseek_harness',
          model,
          sessionId,
          totalInputTokens: totalInput,
          cachedInputTokens: cacheRead,
          cacheWriteTokens: cacheWrite,
          outputTokens: output,
        })
        .catch(() => {})
    })
    disposers.push(offSession)
  }

  void (async () => {
    if (autoStart && !(await client.isHealthy(1200)) && !abortController.signal.aborted) {
      const bin = config.daemonBinary ?? 'cheapest-model-router'
      const args = config.daemonArgs ? [...config.daemonArgs] : ['serve']
      log.info(`Starting local router daemon: ${bin} ${args.join(' ')}`)
      childDaemon = spawn(bin, args, { stdio: 'ignore', windowsHide: true })
      childDaemon.on('error', (err) => {
        log.warn(`Could not auto-start ${bin}: ${err.message}`)
      })
    }

    if (subscribeAlerts && !abortController.signal.aborted) {
      await client.subscribeEvents(
        abortController.signal,
        (payload) => {
          if (payload.event === 'alert_created' && payload.alert) {
            const alert = payload.alert
            const kindType = String(alert.kind.type ?? 'alert')
            log.warn(
              `[Router Alert · ${kindType}] model=${alert.modelName} (${alert.modelId}) id=${alert.id} — review at ${client.baseUrl}`,
            )
            ctx.emit?.('cheapest-router/alert', alert)
          } else if (payload.event === 'pools_changed') {
            ctx.emit?.('cheapest-router/pools-changed')
          }
        },
        () => {},
      )
    }
  })()

  const mountTools = (toolCtx) => {
    if (typeof toolCtx.tools?.register !== 'function') return
    const offStatusTool = toolCtx.tools.register({
      name: 'cmr_router_status',
      description:
        'Inspect Cheapest Model Router active OpenRouter provider order pools, standby (quarantined) providers, observed cache hit ratios, and unresolved 429/cache-anomaly alerts.',
      parameters: {
        type: 'object',
        properties: {
          model: { type: 'string', description: 'Optional substring filter for model ID or name.' },
        },
      },
      output: JSON_OBJECT_TOOL_OUTPUT,
      execute: async (args) => {
        const status = await client.getStatus(abortController.signal)
        const q = (args?.model ?? '').toLowerCase().trim()
        const pools = q
          ? status.pools.filter((p) =>
              `${String(p.modelId ?? '')} ${String(p.modelName ?? '')}`.toLowerCase().includes(q),
            )
          : status.pools.slice(0, 15)
        return {
          unresolvedAlerts: status.alerts.filter((a) => !a.resolved),
          harnessScan: status.harnessScan,
          pools,
        }
      },
    })
    if (typeof offStatusTool === 'function') disposers.push(offStatusTool)

    const offManageTool = toolCtx.tools.register({
      name: 'cmr_router_manage',
      description:
        'Resolve a Cheapest Model Router 429/cache-anomaly alert, or promote/exclude/restore/resume a provider in a model routing pool.',
      parameters: {
        type: 'object',
        properties: {
          alertId: { type: 'string', description: 'Alert ID when resolving an alert.' },
          alertAction: {
            type: 'string',
            enum: [
              'accept_candidate',
              'dismiss_keep_state',
              'restore_evicted_provider',
              'resume_forwarding',
            ],
          },
          modelId: { type: 'string', description: 'Canonical model ID for direct pool mutation.' },
          poolOp: { type: 'string', enum: ['restore', 'exclude', 'promote', 'resume'] },
          providerTag: { type: 'string', description: 'OpenRouter provider endpoint tag.' },
        },
      },
      output: JSON_OBJECT_TOOL_OUTPUT,
      execute: async (args) => {
        if (args.alertId && args.alertAction) {
          const res = await client.resolveAlert(
            args.alertId,
            args.alertAction,
            abortController.signal,
          )
          return res !== null && typeof res === 'object' && !Array.isArray(res)
            ? res
            : { result: res }
        }
        if (args.modelId && args.poolOp) {
          const res = await client.mutatePool(
            args.modelId,
            args.poolOp,
            args.providerTag,
            abortController.signal,
          )
          return res !== null && typeof res === 'object' && !Array.isArray(res)
            ? res
            : { result: res }
        }
        throw new Error('Provide either (alertId + alertAction) or (modelId + poolOp).')
      },
    })
    if (typeof offManageTool === 'function') disposers.push(offManageTool)
  }

  if (registerTools) {
    if (typeof ctx.inject === 'function') {
      const offInject = ctx.inject(['tools'], mountTools)
      if (typeof offInject === 'function') disposers.push(offInject)
    } else {
      mountTools(ctx)
    }
  }

  const cleanup = () => {
    abortController.abort()
    while (disposers.length > 0) {
      const fn = disposers.pop()
      try {
        fn?.()
      } catch {}
    }
    if (childDaemon && !childDaemon.killed) {
      childDaemon.kill()
      childDaemon = null
    }
    try {
      if (ctx.cheapestModelRouter === client) {
        ctx.cheapestModelRouter = undefined
        if (typeof ctx.provide !== 'function') {
          delete ctx.cheapestModelRouter
        }
      }
    } catch {}
  }

  ctx.effect?.(() => cleanup)
  return cleanup
}

export default { name, apply }
