/**
 * Cordis plugin entry point for DeepSeek Harness (`@deepseek-ai/dsh`).
 *
 * Implements reversible spatiotemporal effects:
 * 1. `llm-pi-ai/request-headers` waterfall — attaches `x-session-id` & `x-harness-name`
 *    without altering model-visible prompt prefixes (preserving KV cache locality).
 * 2. `session/event` listener — streams DSH disjoint token & cache usage (`assistant/message`)
 *    to `cheapest-model-router` in real time.
 * 3. Background SSE subscriber — forwards 429 rate-limit escalation & cache-hit anomaly alerts
 *    into the harness logger and Cordis event bus (`cheapest-router/alert`).
 * 4. Optional daemon auto-start & optional harness tools (`cmr_router_status`, `cmr_router_manage`).
 *
 * @module dsh-cheapest-model-router
 */

import { spawn, type ChildProcess } from 'node:child_process'
import { CheapestRouterClient } from './client.ts'
import type {
  CordisContextLike,
  DshSessionEventLike,
  PiAiRequestHeaderContextLike,
  PluginConfig,
  RouterAlertAction,
} from './types.ts'

export const name = 'cheapest-model-router'

export { CheapestRouterClient } from './client.ts'
export type * from './types.ts'

const DEFAULT_ROUTES = ['cheapest-router', 'cheapest-router-messages'] as const

const JSON_OBJECT_TOOL_OUTPUT = {
  schema: { type: 'object' as const },
  render(_args: unknown, value: unknown) {
    return [
      {
        type: 'text',
        text: typeof value === 'string' ? value : JSON.stringify(value, null, 2),
      },
    ]
  },
}

export function apply(ctx: CordisContextLike, config: PluginConfig = {}): () => void {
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
            info: (...args: unknown[]) => console.info(`[${name}]`, ...args),
            warn: (...args: unknown[]) => console.warn(`[${name}]`, ...args),
            error: (...args: unknown[]) => console.error(`[${name}]`, ...args),
          }

  const client = new CheapestRouterClient(baseUrl)
  ctx.provide?.('cheapestModelRouter')
  ctx.cheapestModelRouter = client

  const disposers: Array<() => void> = []
  const abortController = new AbortController()
  let childDaemon: ChildProcess | null = null

  // 1. Synchronous `llm-pi-ai/request-headers` waterfall contributor.
  const offHeaders = ctx.on(
    'llm-pi-ai/request-headers',
    (request: PiAiRequestHeaderContextLike, headers: Headers, next: () => Headers) => {
      if (routeSet.has(request.provider)) {
        headers.set('x-harness-name', 'deepseek-harness')
        if (typeof request.sessionId === 'string' && request.sessionId.length > 0) {
          headers.set('x-session-id', request.sessionId.slice(0, 256))
        }
      }
      return next()
    },
  )
  disposers.push(offHeaders)

  // 2. Reactive `session/event` listener for real-time DSH token & cache hit telemetry.
  if (syncTelemetry) {
    const offSession = ctx.on(
      'session/event',
      (sessionOrEvent: unknown, maybeEvent?: DshSessionEventLike) => {
        const ev = (
          typeof sessionOrEvent === 'object' &&
          sessionOrEvent !== null &&
          'type' in sessionOrEvent
            ? sessionOrEvent
            : maybeEvent
        ) as DshSessionEventLike | undefined

        if (!ev || ev.type !== 'assistant/message') return
        const usage = ev.data?.usage
        const source = ev.data?.message?.source
        const model = source?.model
        if (!usage || typeof model !== 'string' || model.length === 0) return
        // Skip turns already forwarded through a `cheapest-model-router` proxy route,
        // since the gateway's own SSE/JSON telemetry tap has already recorded them.
        if (typeof source?.provider === 'string' && routeSet.has(source.provider)) return

        // DSH `TokenUsage` counts are disjoint: `inputTokens` is uncached input only.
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
          typeof (sessionOrEvent as { id?: unknown })?.id === 'string'
            ? ((sessionOrEvent as { id: string }).id)
            : ev.data?.sessionId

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
          .catch(() => {
            // Non-blocking telemetry: never disrupt DSH agent turns if router is offline.
          })
      },
    )
    disposers.push(offSession)
  }

  // 3. Optional daemon auto-launch + real-time SSE alert listener.
  void (async () => {
    if (autoStart && !(await client.isHealthy(1200)) && !abortController.signal.aborted) {
      const bin = config.daemonBinary ?? 'cheapest-model-router'
      const args = config.daemonArgs ? [...config.daemonArgs] : ['serve']
      log.info(`Starting local router daemon: ${bin} ${args.join(' ')}`)
      childDaemon = spawn(bin, args, {
        stdio: 'ignore',
        windowsHide: true,
      })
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
        () => {
          // Quietly retry while waiting for daemon startup
        },
      )
    }
  })()

  // 4. Optional DSH tool registrations when a tool registry seam is mounted.
  const mountTools = (toolCtx: CordisContextLike) => {
    if (typeof toolCtx.tools?.register !== 'function') return
    const offStatusTool = toolCtx.tools.register({
      name: 'cmr_router_status',
      description:
        'Inspect Cheapest Model Router active OpenRouter provider order pools, standby (quarantined) providers, observed cache hit ratios, and unresolved 429/cache-anomaly alerts.',
      parameters: {
        type: 'object',
        properties: {
          model: {
            type: 'string',
            description: 'Optional substring filter for model ID or name.',
          },
        },
      },
      output: JSON_OBJECT_TOOL_OUTPUT,
      execute: async (args: { model?: string }) => {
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
          poolOp: {
            type: 'string',
            enum: ['restore', 'exclude', 'promote', 'resume'],
          },
          providerTag: { type: 'string', description: 'OpenRouter provider endpoint tag.' },
        },
      },
      output: JSON_OBJECT_TOOL_OUTPUT,
      execute: async (args: {
        alertId?: string
        alertAction?: RouterAlertAction
        modelId?: string
        poolOp?: 'restore' | 'exclude' | 'promote' | 'resume'
        providerTag?: string
      }) => {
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
      } catch {
        // Ensure every disposer unwinds
      }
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
    } catch {
      // Ignore if host fiber already revoked service ownership
    }
  }

  ctx.effect?.(() => cleanup)
  return cleanup
}

export default { name, apply }
