/**
 * Shared configuration, router API DTOs, and Cordis event contracts for
 * `dsh-cheapest-model-router`.
 *
 * @module dsh-cheapest-model-router/types
 */

export interface PluginConfig {
  /** Base HTTP URL of the local `cheapest-model-router` Rust daemon. Default: `http://127.0.0.1:18420`. */
  routerBaseUrl?: string
  /** Provider route names registered on `@deepseek-ai/dsh-llm-pi-ai` that point to this router. */
  routePrefixes?: readonly string[]
  /** Stream completed DSH `assistant/message` token usage into the router's workload ledger. */
  syncSessionTelemetry?: boolean
  /** Subscribe to the router's SSE alert feed (`/api/admin/events`). */
  subscribeAlerts?: boolean
  /** Automatically launch `cheapest-model-router serve` if `/healthz` is unreachable on mount. */
  autoStartDaemon?: boolean
  /** Executable path or command name when `autoStartDaemon` is true. */
  daemonBinary?: string
  /** Extra CLI arguments passed to `daemonBinary`. */
  daemonArgs?: readonly string[]
  /** Register read/control tools (`cmr_router_status`, `cmr_router_manage`) when `ctx.tools` is present. */
  registerTools?: boolean
}

export interface PiAiRequestHeaderContextLike {
  readonly provider: string
  readonly model: string
  readonly sessionId?: string
  readonly purpose?: string
}

export interface DshTokenUsageLike {
  readonly inputTokens: number
  readonly outputTokens: number
  readonly cacheReadTokens?: number
  readonly cacheWriteTokens?: number
}

export interface DshSessionEventLike {
  readonly type: string
  readonly seq?: number
  readonly time?: number
  readonly data?: {
    readonly sessionId?: string
    readonly message?: {
      readonly source?: {
        readonly kind?: string
        readonly provider?: string
        readonly model?: string
      }
    }
    readonly usage?: DshTokenUsageLike
  }
}

export type RouterAlertAction =
  | 'accept_candidate'
  | 'dismiss_keep_state'
  | 'restore_evicted_provider'
  | 'resume_forwarding'

export interface RouterAlertSummary {
  readonly id: string
  readonly createdAt: string
  readonly modelId: string
  readonly modelName: string
  readonly resolved: boolean
  readonly resolution?: string | null
  readonly kind: Record<string, unknown>
}

export interface RouterStatusSnapshot {
  readonly now: string
  readonly hasApiKey: boolean
  readonly pools: readonly Record<string, unknown>[]
  readonly alerts: readonly RouterAlertSummary[]
  readonly harnessScan: {
    readonly totalRecords: number
    readonly recordsByHarness: Record<string, number>
  }
}

export interface CordisLoggerLike {
  info: (...args: any[]) => void
  warn: (...args: any[]) => void
  error: (...args: any[]) => void
}

/** Minimal structural Cordis `Context` contract so the plugin stays decoupled from internal host versions. */
export interface CordisContextLike {
  on(event: string, listener: (...args: any[]) => any): () => void
  emit?(event: string, ...args: any[]): void
  effect?(setup: () => () => void): void
  provide?(name: string): void
  inject?(deps: readonly string[], callback: (ctx: CordisContextLike) => void): (() => void) | unknown
  logger?: CordisLoggerLike | ((name: string) => CordisLoggerLike)
  tools?: {
    register?: (definition: Record<string, unknown>) => (() => void) | void
  }
  cheapestModelRouter?: CheapestRouterService
}

export interface CheapestRouterService {
  readonly baseUrl: string
  getStatus(signal?: AbortSignal): Promise<RouterStatusSnapshot>
  resolveAlert(alertId: string, action: RouterAlertAction, signal?: AbortSignal): Promise<unknown>
  mutatePool(
    modelId: string,
    op: 'restore' | 'exclude' | 'promote' | 'resume',
    providerTag?: string,
    signal?: AbortSignal,
  ): Promise<unknown>
  ingestTelemetry(payload: {
    harness: string
    model: string
    sessionId?: string
    totalInputTokens: number
    cachedInputTokens: number
    cacheWriteTokens: number
    outputTokens: number
  }): Promise<void>
}
