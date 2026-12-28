import { DurableObject } from 'cloudflare:workers'

export interface Env {
  ASSETS: Fetcher
  PAIR_SESSIONS: DurableObjectNamespace<PairSession>
}

interface SessionDescription {
  type: string
  sdp?: string
}

interface PairRecord {
  offer?: SessionDescription
  answer?: SessionDescription
  expiresAt: number
}

export class PairSession extends DurableObject<Env> {
  private readonly expiresInMs = 10 * 60 * 1000

  async fetch(request: Request): Promise<Response> {
    const record = await this.ctx.storage.get<PairRecord>('pair')
    if (record && record.expiresAt <= Date.now()) {
      await this.ctx.storage.deleteAll()
      return json({ error: 'pairing session expired' }, 410)
    }

    if (request.method === 'GET') {
      return json(record ?? { expiresAt: Date.now() + this.expiresInMs })
    }
    if (request.method !== 'PUT') {
      return json({ error: 'method not allowed' }, 405)
    }

    let patch: Partial<PairRecord>
    try {
      patch = await request.json<Partial<PairRecord>>()
    } catch {
      return json({ error: 'invalid JSON' }, 400)
    }
    if (!patch.offer && !patch.answer) {
      return json({ error: 'offer or answer is required' }, 400)
    }
    if (patch.offer && !validDescription(patch.offer, 'offer')) {
      return json({ error: 'invalid offer' }, 400)
    }
    if (patch.answer && !validDescription(patch.answer, 'answer')) {
      return json({ error: 'invalid answer' }, 400)
    }
    const next: PairRecord = {
      ...record,
      ...patch,
      expiresAt: Date.now() + this.expiresInMs,
    }
    await this.ctx.storage.put('pair', next)
    await this.ctx.storage.setAlarm(next.expiresAt)
    return json(next)
  }

  async alarm(): Promise<void> {
    await this.ctx.storage.deleteAll()
  }
}

export default {
  async fetch(request: Request, env: Env): Promise<Response> {
    const url = new URL(request.url)
    if (request.method === 'GET' && url.pathname === '/health') {
      return json({ ok: true, service: 'tuning-expert-mobile' })
    }
    if (url.pathname.startsWith('/api/pair/')) {
      if (request.method === 'OPTIONS') {
        return new Response(null, { status: 204, headers: corsHeaders() })
      }
      const code = url.pathname.slice('/api/pair/'.length)
      if (!/^[a-zA-Z0-9_-]{16,96}$/.test(code)) {
        return json({ error: 'invalid pairing code' }, 400)
      }
      const id = env.PAIR_SESSIONS.idFromName(code)
      return env.PAIR_SESSIONS.get(id).fetch(request)
    }
    const response = await env.ASSETS.fetch(request)
    const headers = new Headers(response.headers)
    headers.set('content-security-policy', "default-src 'self'; connect-src 'self' https://stun.cloudflare.com https://api.samluo.top; script-src 'self' 'unsafe-inline' blob:; style-src 'self' 'unsafe-inline'; media-src 'self' blob:; worker-src blob:")
    headers.set('referrer-policy', 'no-referrer')
    headers.set('x-content-type-options', 'nosniff')
    return new Response(response.body, {
      status: response.status,
      statusText: response.statusText,
      headers,
    })
  },
} satisfies ExportedHandler<Env>

function validDescription(
  description: SessionDescription,
  expectedType: 'offer' | 'answer',
): boolean {
  return description.type === expectedType
    && typeof description.sdp === 'string'
    && description.sdp.length <= 128 * 1024
}

function json(value: unknown, status = 200): Response {
  return Response.json(value, {
    status,
    headers: {
      'cache-control': 'no-store',
      'cross-origin-resource-policy': 'same-origin',
      ...corsHeaders(),
    },
  })
}

function corsHeaders(): Record<string, string> {
  return {
    'access-control-allow-origin': '*',
    'access-control-allow-methods': 'GET, PUT, OPTIONS',
    'access-control-allow-headers': 'content-type',
  }
}
