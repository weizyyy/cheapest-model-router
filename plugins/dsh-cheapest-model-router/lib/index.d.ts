import type {
  CheapestRouterService,
  CordisContextLike,
  PluginConfig,
} from '../src/types.ts'

export declare const name = 'cheapest-model-router'
export declare class CheapestRouterClient implements CheapestRouterService {
  readonly baseUrl: string
  constructor(baseUrl?: string)
  isHealthy(timeoutMs?: number): Promise<boolean>
  getStatus(signal?: AbortSignal): Promise<import('../src/types.ts').RouterStatusSnapshot>
  resolveAlert(
    alertId: string,
    action: import('../src/types.ts').RouterAlertAction,
    signal?: AbortSignal,
  ): Promise<unknown>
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
export declare function apply(ctx: CordisContextLike, config?: PluginConfig): () => void
declare const _default: { name: typeof name; apply: typeof apply }
export default _default
