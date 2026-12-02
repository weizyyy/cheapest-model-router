import assert from 'node:assert/strict'
import http from 'node:http'
import { readFile } from 'node:fs/promises'
import test from 'node:test'
import { apply, name } from '../lib/index.js'

test('manifest conforms to @deepseek-ai/dsh-package-manifest v1 contract', async () => {
  const pkg = JSON.parse(await readFile(new URL('../package.json', import.meta.url), 'utf8'))
  assert.equal(pkg.name, 'dsh-cheapest-model-router')
  assert.equal(pkg.dsh?.manifestVersion, 1)
  assert.equal(pkg.dsh?.bundle?.patch, './cordis.patch.yml')

  const patch = await readFile(new URL('../cordis.patch.yml', import.meta.url), 'utf8')
  assert.match(patch, /- id: llm-pi-ai/)
  assert.match(patch, /providers:\s*\n\s*cheapest-router:/)
  assert.match(patch, /dsh-cheapest-model-router/)
})

test('Cordis plugin hooks request headers, streams disjoint DSH telemetry, bridges SSE alerts, and unwinds cleanly', async () => {
  const ingested = []
  const resolvedActions = []

  const server = http.createServer(async (req, res) => {
    if (req.url === '/healthz') {
      res.writeHead(200, { 'Content-Type': 'application/json' })
      res.end(JSON.stringify({ status: 'ok' }))
      return
    }
    if (req.url === '/api/admin/telemetry/ingest' && req.method === 'POST') {
      let body = ''
      for await (const chunk of req) body += chunk
      ingested.push(JSON.parse(body))
      res.writeHead(200, { 'Content-Type': 'application/json' })
      res.end(JSON.stringify({ ok: true }))
      return
    }
    if (req.url === '/api/admin/status') {
      res.writeHead(200, { 'Content-Type': 'application/json' })
      res.end(
        JSON.stringify({
          now: new Date().toISOString(),
          hasApiKey: true,
          pools: [{ modelId: 'deepseek/deepseek-v4', modelName: 'DeepSeek V4', activeOrder: ['a', 'b'] }],
          alerts: [],
          harnessScan: { totalRecords: 5, recordsByHarness: { deepseek_harness: 5 } },
        }),
      )
      return
    }
    if (req.url?.startsWith('/api/admin/alerts/') && req.method === 'POST') {
      let body = ''
      for await (const chunk of req) body += chunk
      resolvedActions.push(JSON.parse(body))
      res.writeHead(200, { 'Content-Type': 'application/json' })
      res.end(JSON.stringify({ ok: true }))
      return
    }
    if (req.url === '/api/admin/events') {
      res.writeHead(200, { 'Content-Type': 'text/event-stream', 'Cache-Control': 'no-cache' })
      res.write(
        `data: ${JSON.stringify({
          event: 'alert_created',
          alert: {
            id: 'alert-99',
            createdAt: new Date().toISOString(),
            modelId: 'deepseek/deepseek-v4',
            modelName: 'DeepSeek V4',
            resolved: false,
            kind: { type: 'rate_limit_escalation' },
          },
        })}\n\n`,
      )
      return
    }
    res.writeHead(404).end()
  })

  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve))
  const { port } = server.address()
  const baseUrl = `http://127.0.0.1:${port}`

  const listeners = new Map()
  const emitted = []
  const registeredTools = new Map()

  const mockCtx = {
    on(ev, fn) {
      listeners.set(ev, fn)
      return () => listeners.delete(ev)
    },
    emit(ev, payload) {
      emitted.push([ev, payload])
    },
    tools: {
      register(def) {
        registeredTools.set(def.name, def)
        return () => registeredTools.delete(def.name)
      },
    },
    logger: () => ({ info() {}, warn() {}, error() {} }),
  }

  assert.equal(name, 'cheapest-model-router')
  const dispose = apply(mockCtx, { routerBaseUrl: baseUrl })

  // 1. Verify `llm-pi-ai/request-headers` sets sticky `x-session-id` only on matching routes
  const hdrs = new Headers()
  listeners.get('llm-pi-ai/request-headers')(
    { provider: 'cheapest-router', model: 'deepseek/deepseek-v4', sessionId: 'dsh-sess-777' },
    hdrs,
    () => hdrs,
  )
  assert.equal(hdrs.get('x-session-id'), 'dsh-sess-777')
  assert.equal(hdrs.get('x-harness-name'), 'deepseek-harness')

  // 2. Verify disjoint DSH `TokenUsage` sums `inputTokens + cacheReadTokens + cacheWriteTokens`
  //    for non-proxied turns while skipping duplicate ingestion on proxied `cheapest-router` turns.
  listeners.get('session/event')(
    { id: 'dsh-sess-777' },
    {
      type: 'assistant/message',
      data: {
        message: { source: { kind: 'model', provider: 'cheapest-router', model: 'deepseek/deepseek-v4' } },
        usage: { inputTokens: 800, cacheReadTokens: 9000, cacheWriteTokens: 200, outputTokens: 250 },
      },
    },
  )
  listeners.get('session/event')(
    { id: 'dsh-sess-777' },
    {
      type: 'assistant/message',
      data: {
        message: { source: { kind: 'model', provider: 'openrouter-direct', model: 'deepseek/deepseek-v4' } },
        usage: { inputTokens: 800, cacheReadTokens: 9000, cacheWriteTokens: 200, outputTokens: 250 },
      },
    },
  )

  await new Promise((r) => setTimeout(r, 120))
  assert.equal(ingested.length, 1)
  assert.equal(ingested[0].totalInputTokens, 10000)
  assert.equal(ingested[0].cachedInputTokens, 9000)
  assert.equal(ingested[0].outputTokens, 250)

  // 3. Verify SSE alert arrived on Cordis bus
  assert.ok(emitted.some(([ev, a]) => ev === 'cheapest-router/alert' && a.id === 'alert-99'))

  // 4. Verify registered DSH tools conform to ToolDefinition.output & return canonical JSON objects
  const statusTool = registeredTools.get('cmr_router_status')
  assert.equal(statusTool.output?.schema?.type, 'object')
  const statusRes = await statusTool.execute({})
  assert.equal(statusRes.pools.length, 1)
  const rendered = statusTool.output.render({}, statusRes)
  assert.equal(rendered[0].type, 'text')
  assert.equal(JSON.parse(rendered[0].text).pools.length, 1)

  const manageTool = registeredTools.get('cmr_router_manage')
  assert.equal(manageTool.output?.schema?.type, 'object')
  await manageTool.execute({
    alertId: 'alert-99',
    alertAction: 'accept_candidate',
  })
  assert.equal(resolvedActions[0].action, 'accept_candidate')

  // 5. Verify reversible Cordis unmount cleans up all listeners, tools, and service properties
  dispose()
  assert.equal(listeners.size, 0)
  assert.equal(registeredTools.size, 0)
  assert.equal(mockCtx.cheapestModelRouter, undefined)

  await new Promise((resolve) => server.close(resolve))
})
