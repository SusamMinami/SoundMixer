interface Env {
  DB: D1Database
  LICENSE_PRIVATE_KEY_PKCS8: string
  SESSION_PEPPER: string
  PRO_PRICE_CNY_FEN: string
  OFFLINE_LICENSE_DAYS: string
  WECHAT_MCHID?: string
  WECHAT_APPID?: string
  WECHAT_MERCHANT_CERT_SERIAL?: string
  WECHAT_MERCHANT_PRIVATE_KEY?: string
  WECHAT_PLATFORM_PUBLIC_KEY?: string
  WECHAT_NOTIFY_URL?: string
  ALIPAY_APP_ID?: string
  ALIPAY_PRIVATE_KEY?: string
  ALIPAY_PUBLIC_KEY?: string
  ALIPAY_NOTIFY_URL?: string
}

type Plan = 'free' | 'pro'
type Provider = 'wechat' | 'alipay'
type OrderStatus = 'pending' | 'paid' | 'closed' | 'expired'

const PASSWORD_HASH_ITERATIONS = 100_000

interface UserRow {
  id: string
  email: string
  password_hash: string
  password_salt: string
  plan: Plan
}

interface OrderRow {
  id: string
  user_id: string
  provider: Provider
  provider_order_id: string | null
  status: OrderStatus
  amount_cny_fen: number
  qr_code_url: string
  expires_at: number
}

interface Credentials {
  email?: string
  password?: string
}

interface CreateOrderBody {
  provider?: Provider
  product_id?: string
}

export default {
  async fetch(request: Request, env: Env): Promise<Response> {
    if (request.method === 'OPTIONS') return new Response(null, { status: 204, headers: cors() })
    const url = new URL(request.url)
    try {
      if (request.method === 'POST' && url.pathname === '/v1/auth/register') {
        return json(await register(request, env), 201)
      }
      if (request.method === 'POST' && url.pathname === '/v1/auth/login') {
        return json(await login(request, env))
      }
      if (request.method === 'POST' && url.pathname === '/v1/payments/orders') {
        const user = await requireUser(request, env)
        return json(await createOrder(request, env, user), 201)
      }
      const orderMatch = url.pathname.match(/^\/v1\/payments\/orders\/([a-zA-Z0-9-]+)$/)
      if (request.method === 'GET' && orderMatch) {
        const user = await requireUser(request, env)
        return json(await checkOrder(env, user, orderMatch[1]))
      }
      return json({ message: '接口不存在' }, 404)
    } catch (error) {
      const apiError = error instanceof ApiError
        ? error
        : new ApiError(500, error instanceof Error ? error.message : String(error))
      return json({ message: apiError.message }, apiError.status)
    }
  },
} satisfies ExportedHandler<Env>

async function register(request: Request, env: Env) {
  const { email, password } = validateCredentials(await request.json<Credentials>())
  const exists = await env.DB.prepare('SELECT id FROM users WHERE email = ?').bind(email).first()
  if (exists) throw new ApiError(409, '该邮箱已经注册')

  const id = crypto.randomUUID()
  const salt = randomBase64Url(16)
  const hash = await passwordHash(password, salt)
  const now = nowUnix()
  await env.DB.prepare(`
    INSERT INTO users (id, email, password_hash, password_salt, plan, created_at, updated_at)
    VALUES (?, ?, ?, ?, 'free', ?, ?)
  `).bind(id, email, hash, salt, now, now).run()
  return issueSessionAndLicense(env, { id, email, plan: 'free' })
}

async function login(request: Request, env: Env) {
  const { email, password } = validateCredentials(await request.json<Credentials>())
  const user = await env.DB.prepare(`
    SELECT id, email, password_hash, password_salt, plan FROM users WHERE email = ?
  `).bind(email).first<UserRow>()
  if (!user || !timingSafeEqual(await passwordHash(password, user.password_salt), user.password_hash)) {
    throw new ApiError(401, '邮箱或密码错误')
  }
  return issueSessionAndLicense(env, user)
}

async function issueSessionAndLicense(
  env: Env,
  user: Pick<UserRow, 'id' | 'email' | 'plan'>,
) {
  const accessToken = randomBase64Url(32)
  const now = nowUnix()
  const tokenHash = await sha256(`${accessToken}.${env.SESSION_PEPPER}`)
  await env.DB.prepare(`
    INSERT INTO sessions (token_hash, user_id, expires_at, created_at)
    VALUES (?, ?, ?, ?)
  `).bind(tokenHash, user.id, now + 30 * 24 * 60 * 60, now).run()
  return {
    access_token: accessToken,
    license_token: await issueLicense(env, user),
  }
}

async function requireUser(request: Request, env: Env): Promise<Pick<UserRow, 'id' | 'email' | 'plan'>> {
  const authorization = request.headers.get('authorization') || ''
  if (!authorization.startsWith('Bearer ')) throw new ApiError(401, '请重新登录')
  const hash = await sha256(`${authorization.slice(7)}.${env.SESSION_PEPPER}`)
  const now = nowUnix()
  const user = await env.DB.prepare(`
    SELECT users.id, users.email, users.plan
    FROM sessions
    JOIN users ON users.id = sessions.user_id
    WHERE sessions.token_hash = ? AND sessions.expires_at > ?
  `).bind(hash, now).first<Pick<UserRow, 'id' | 'email' | 'plan'>>()
  if (!user) throw new ApiError(401, '登录已过期，请重新登录')
  return user
}

async function createOrder(
  request: Request,
  env: Env,
  user: Pick<UserRow, 'id' | 'email' | 'plan'>,
) {
  if (user.plan === 'pro') throw new ApiError(409, '当前账户已经是专业版')
  const body = await request.json<CreateOrderBody>()
  if (body.product_id !== 'desktop_pro') throw new ApiError(400, '商品无效')
  if (body.provider !== 'wechat' && body.provider !== 'alipay') {
    throw new ApiError(400, '支付方式无效')
  }
  const amount = parsePositiveInt(env.PRO_PRICE_CNY_FEN, '专业版价格')
  const id = crypto.randomUUID()
  const expiresAt = nowUnix() + 10 * 60
  const payment = body.provider === 'wechat'
    ? await createWechatNativeOrder(env, id, amount)
    : await createAlipayPrecreateOrder(env, id, amount)
  await env.DB.prepare(`
    INSERT INTO payment_orders
      (id, user_id, provider, provider_order_id, status, amount_cny_fen, qr_code_url, expires_at, created_at)
    VALUES (?, ?, ?, ?, 'pending', ?, ?, ?, ?)
  `).bind(
    id,
    user.id,
    body.provider,
    payment.providerOrderId,
    amount,
    payment.qrCodeUrl,
    expiresAt,
    nowUnix(),
  ).run()
  return publicOrder({
    id,
    user_id: user.id,
    provider: body.provider,
    provider_order_id: payment.providerOrderId,
    status: 'pending',
    amount_cny_fen: amount,
    qr_code_url: payment.qrCodeUrl,
    expires_at: expiresAt,
  })
}

async function checkOrder(
  env: Env,
  user: Pick<UserRow, 'id' | 'email' | 'plan'>,
  orderId: string,
) {
  const order = await env.DB.prepare(`
    SELECT id, user_id, provider, provider_order_id, status, amount_cny_fen, qr_code_url, expires_at
    FROM payment_orders WHERE id = ? AND user_id = ?
  `).bind(orderId, user.id).first<OrderRow>()
  if (!order) throw new ApiError(404, '支付订单不存在')

  let status = order.status
  if (status === 'pending' && nowUnix() >= order.expires_at) status = 'expired'
  if (status === 'pending') {
    status = order.provider === 'wechat'
      ? await queryWechatOrder(env, order)
      : await queryAlipayOrder(env, order)
  }
  let licenseToken: string | undefined
  if (status !== order.status) {
    await env.DB.prepare(`
      UPDATE payment_orders SET status = ?, paid_at = CASE WHEN ? = 'paid' THEN ? ELSE paid_at END
      WHERE id = ?
    `).bind(status, status, nowUnix(), order.id).run()
  }
  if (status === 'paid') {
    await env.DB.prepare(`
      UPDATE users SET plan = 'pro', updated_at = ? WHERE id = ?
    `).bind(nowUnix(), user.id).run()
    licenseToken = await issueLicense(env, { ...user, plan: 'pro' })
  }
  return {
    ...publicOrder({ ...order, status }),
    license_token: licenseToken,
  }
}

async function issueLicense(
  env: Env,
  user: Pick<UserRow, 'id' | 'email' | 'plan'>,
): Promise<string> {
  const now = nowUnix()
  const offlineDays = parsePositiveInt(env.OFFLINE_LICENSE_DAYS, '离线许可证天数')
  const payload = base64UrlEncode(JSON.stringify({
    license_id: crypto.randomUUID(),
    user_id: user.id,
    email: user.email,
    display_name: null,
    plan: user.plan,
    issued_at: now,
    offline_expires_at: now + offlineDays * 24 * 60 * 60,
  }))
  const keyBytes = base64UrlDecode(env.LICENSE_PRIVATE_KEY_PKCS8)
  const key = await crypto.subtle.importKey(
    'pkcs8',
    keyBytes,
    { name: 'Ed25519' },
    false,
    ['sign'],
  )
  const signature = await crypto.subtle.sign('Ed25519', key, new TextEncoder().encode(payload))
  return `${payload}.${base64UrlEncode(signature)}`
}

async function createWechatNativeOrder(env: Env, orderId: string, amount: number) {
  requireValues(env, [
    'WECHAT_MCHID',
    'WECHAT_APPID',
    'WECHAT_MERCHANT_CERT_SERIAL',
    'WECHAT_MERCHANT_PRIVATE_KEY',
    'WECHAT_NOTIFY_URL',
  ])
  const path = '/v3/pay/transactions/native'
  const body = JSON.stringify({
    appid: env.WECHAT_APPID,
    mchid: env.WECHAT_MCHID,
    description: '调音专家桌面专业版',
    out_trade_no: orderId.replaceAll('-', ''),
    notify_url: env.WECHAT_NOTIFY_URL,
    amount: { total: amount, currency: 'CNY' },
  })
  const response = await wechatRequest(env, 'POST', path, body)
  const data = JSON.parse(response.body) as { code_url?: string }
  if (!data.code_url) throw new ApiError(502, '微信支付未返回二维码')
  return { providerOrderId: orderId.replaceAll('-', ''), qrCodeUrl: data.code_url }
}

async function queryWechatOrder(env: Env, order: OrderRow): Promise<OrderStatus> {
  requireValues(env, [
    'WECHAT_MCHID',
    'WECHAT_MERCHANT_CERT_SERIAL',
    'WECHAT_MERCHANT_PRIVATE_KEY',
    'WECHAT_PLATFORM_PUBLIC_KEY',
  ])
  const path = `/v3/pay/transactions/out-trade-no/${order.provider_order_id}?mchid=${env.WECHAT_MCHID}`
  const response = await wechatRequest(env, 'GET', path, '', true)
  if (response.status === 404) return 'pending'
  const data = JSON.parse(response.body) as { trade_state?: string }
  return {
    SUCCESS: 'paid',
    CLOSED: 'closed',
    REVOKED: 'closed',
    PAYERROR: 'closed',
  }[data.trade_state || ''] as OrderStatus || 'pending'
}

async function wechatRequest(
  env: Env,
  method: string,
  path: string,
  body: string,
  allowNotFound = false,
): Promise<{ status: number; body: string }> {
  const timestamp = String(nowUnix())
  const nonce = randomBase64Url(12)
  const message = `${method}\n${path}\n${timestamp}\n${nonce}\n${body}\n`
  const signature = await rsaSign(env.WECHAT_MERCHANT_PRIVATE_KEY!, message, 'SHA-256')
  const authorization = `WECHATPAY2-SHA256-RSA2048 mchid="${env.WECHAT_MCHID}",nonce_str="${nonce}",timestamp="${timestamp}",serial_no="${env.WECHAT_MERCHANT_CERT_SERIAL}",signature="${signature}"`
  const response = await fetch(`https://api.mch.weixin.qq.com${path}`, {
    method,
    headers: {
      authorization,
      accept: 'application/json',
      'content-type': 'application/json',
      'user-agent': 'TuningExpert/1.0',
    },
    body: body || undefined,
  })
  const responseBody = await response.text()
  await verifyWechatResponse(env, response.headers, responseBody)
  if (allowNotFound && response.status === 404) {
    return { status: response.status, body: responseBody }
  }
  if (!response.ok) throw new ApiError(502, `微信支付接口返回 ${response.status}`)
  return { status: response.status, body: responseBody }
}

async function createAlipayPrecreateOrder(env: Env, orderId: string, amount: number) {
  requireValues(env, ['ALIPAY_APP_ID', 'ALIPAY_PRIVATE_KEY', 'ALIPAY_NOTIFY_URL'])
  const params = alipayParams(env, 'alipay.trade.precreate', {
    out_trade_no: orderId.replaceAll('-', ''),
    total_amount: (amount / 100).toFixed(2),
    subject: '调音专家桌面专业版',
  })
  const response = await fetch('https://openapi.alipay.com/gateway.do', {
    method: 'POST',
    headers: { 'content-type': 'application/x-www-form-urlencoded;charset=UTF-8' },
    body: await signAlipayParams(env, params),
  })
  const responseBody = await response.text()
  await verifyAlipayResponse(env, responseBody, 'alipay_trade_precreate_response')
  const data = JSON.parse(responseBody) as {
    alipay_trade_precreate_response?: { code?: string; qr_code?: string; msg?: string }
  }
  const result = data.alipay_trade_precreate_response
  if (result?.code !== '10000' || !result.qr_code) {
    throw new ApiError(502, result?.msg || '支付宝未返回二维码')
  }
  return { providerOrderId: orderId.replaceAll('-', ''), qrCodeUrl: result.qr_code }
}

async function queryAlipayOrder(env: Env, order: OrderRow): Promise<OrderStatus> {
  requireValues(env, ['ALIPAY_APP_ID', 'ALIPAY_PRIVATE_KEY', 'ALIPAY_PUBLIC_KEY'])
  const params = alipayParams(env, 'alipay.trade.query', {
    out_trade_no: order.provider_order_id,
  })
  const response = await fetch('https://openapi.alipay.com/gateway.do', {
    method: 'POST',
    headers: { 'content-type': 'application/x-www-form-urlencoded;charset=UTF-8' },
    body: await signAlipayParams(env, params),
  })
  const responseBody = await response.text()
  await verifyAlipayResponse(env, responseBody, 'alipay_trade_query_response')
  const data = JSON.parse(responseBody) as {
    alipay_trade_query_response?: { code?: string; trade_status?: string }
  }
  const result = data.alipay_trade_query_response
  if (result?.code !== '10000') return 'pending'
  return {
    TRADE_SUCCESS: 'paid',
    TRADE_FINISHED: 'paid',
    TRADE_CLOSED: 'closed',
  }[result.trade_status || ''] as OrderStatus || 'pending'
}

function alipayParams(env: Env, method: string, bizContent: object): Record<string, string> {
  return {
    app_id: env.ALIPAY_APP_ID!,
    method,
    format: 'JSON',
    charset: 'utf-8',
    sign_type: 'RSA2',
    timestamp: new Date().toISOString().replace('T', ' ').slice(0, 19),
    version: '1.0',
    notify_url: env.ALIPAY_NOTIFY_URL || '',
    biz_content: JSON.stringify(bizContent),
  }
}

async function signAlipayParams(env: Env, params: Record<string, string>): Promise<URLSearchParams> {
  const content = Object.entries(params)
    .filter(([, value]) => value)
    .sort(([left], [right]) => left.localeCompare(right))
    .map(([key, value]) => `${key}=${value}`)
    .join('&')
  const body = new URLSearchParams(params)
  body.set('sign', await rsaSign(env.ALIPAY_PRIVATE_KEY!, content, 'SHA-256'))
  return body
}

async function rsaSign(pem: string, message: string, hash: 'SHA-256'): Promise<string> {
  const der = pemToDer(pem)
  const key = await crypto.subtle.importKey(
    'pkcs8',
    der,
    { name: 'RSASSA-PKCS1-v1_5', hash },
    false,
    ['sign'],
  )
  const signature = await crypto.subtle.sign(
    { name: 'RSASSA-PKCS1-v1_5' },
    key,
    new TextEncoder().encode(message),
  )
  return base64Encode(signature)
}

async function verifyWechatResponse(env: Env, headers: Headers, body: string): Promise<void> {
  requireValues(env, ['WECHAT_PLATFORM_PUBLIC_KEY'])
  const timestamp = headers.get('wechatpay-timestamp')
  const nonce = headers.get('wechatpay-nonce')
  const signature = headers.get('wechatpay-signature')
  if (!timestamp || !nonce || !signature) {
    throw new ApiError(502, '微信支付响应缺少签名头')
  }
  const message = `${timestamp}\n${nonce}\n${body}\n`
  if (!await rsaVerify(env.WECHAT_PLATFORM_PUBLIC_KEY!, message, signature)) {
    throw new ApiError(502, '微信支付响应签名验证失败')
  }
}

async function verifyAlipayResponse(env: Env, body: string, responseKey: string): Promise<void> {
  requireValues(env, ['ALIPAY_PUBLIC_KEY'])
  const parsed = JSON.parse(body) as { sign?: string }
  const content = extractJsonObject(body, responseKey)
  if (!parsed.sign || !content) throw new ApiError(502, '支付宝响应缺少签名')
  if (!await rsaVerify(env.ALIPAY_PUBLIC_KEY!, content, parsed.sign)) {
    throw new ApiError(502, '支付宝响应签名验证失败')
  }
}

async function rsaVerify(pem: string, message: string, signature: string): Promise<boolean> {
  const key = await crypto.subtle.importKey(
    'spki',
    pemToDer(pem),
    { name: 'RSASSA-PKCS1-v1_5', hash: 'SHA-256' },
    false,
    ['verify'],
  )
  return crypto.subtle.verify(
    { name: 'RSASSA-PKCS1-v1_5' },
    key,
    Uint8Array.from(atob(signature), (character) => character.charCodeAt(0)),
    new TextEncoder().encode(message),
  )
}

function extractJsonObject(body: string, key: string): string | null {
  const keyIndex = body.indexOf(`"${key}"`)
  if (keyIndex < 0) return null
  const start = body.indexOf('{', keyIndex)
  if (start < 0) return null
  let depth = 0
  let inString = false
  let escaped = false
  for (let index = start; index < body.length; index++) {
    const character = body[index]
    if (inString) {
      if (escaped) escaped = false
      else if (character === '\\') escaped = true
      else if (character === '"') inString = false
      continue
    }
    if (character === '"') inString = true
    else if (character === '{') depth++
    else if (character === '}' && --depth === 0) return body.slice(start, index + 1)
  }
  return null
}

function publicOrder(order: OrderRow) {
  return {
    order_id: order.id,
    provider: order.provider,
    status: order.status,
    qr_code_url: order.qr_code_url,
    amount_cny_fen: order.amount_cny_fen,
    expires_at: order.expires_at,
  }
}

function validateCredentials(body: Credentials) {
  const email = String(body.email || '').trim().toLowerCase()
  const password = String(body.password || '')
  if (!/^[^@\s]+@[^@\s]+\.[^@\s]+$/.test(email) || email.length > 254) {
    throw new ApiError(400, '请输入有效邮箱地址')
  }
  if (password.length < 8 || password.length > 128) {
    throw new ApiError(400, '密码长度必须为 8–128 个字符')
  }
  return { email, password }
}

async function passwordHash(password: string, salt: string): Promise<string> {
  const material = await crypto.subtle.importKey(
    'raw',
    new TextEncoder().encode(password),
    'PBKDF2',
    false,
    ['deriveBits'],
  )
  const bits = await crypto.subtle.deriveBits({
    name: 'PBKDF2',
    hash: 'SHA-256',
    salt: base64UrlDecode(salt),
    iterations: PASSWORD_HASH_ITERATIONS,
  }, material, 256)
  return base64UrlEncode(bits)
}

function requireValues(env: Env, names: Array<keyof Env>) {
  const missing = names.filter((name) => !env[name])
  if (missing.length) throw new ApiError(503, `支付商户配置不完整: ${missing.join(', ')}`)
}

function parsePositiveInt(value: string, name: string): number {
  const parsed = Number.parseInt(value, 10)
  if (!Number.isSafeInteger(parsed) || parsed <= 0) throw new ApiError(500, `${name}配置无效`)
  return parsed
}

function timingSafeEqual(left: string, right: string): boolean {
  if (left.length !== right.length) return false
  let difference = 0
  for (let index = 0; index < left.length; index++) {
    difference |= left.charCodeAt(index) ^ right.charCodeAt(index)
  }
  return difference === 0
}

async function sha256(value: string): Promise<string> {
  return base64UrlEncode(await crypto.subtle.digest('SHA-256', new TextEncoder().encode(value)))
}

function randomBase64Url(length: number): string {
  return base64UrlEncode(crypto.getRandomValues(new Uint8Array(length)))
}

function base64UrlEncode(value: string | ArrayBuffer | Uint8Array): string {
  const bytes = typeof value === 'string'
    ? new TextEncoder().encode(value)
    : value instanceof Uint8Array
      ? value
      : new Uint8Array(value)
  return base64Encode(bytes).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '')
}

function base64Encode(value: ArrayBuffer | Uint8Array): string {
  const bytes = value instanceof Uint8Array ? value : new Uint8Array(value)
  let binary = ''
  for (const byte of bytes) binary += String.fromCharCode(byte)
  return btoa(binary)
}

function base64UrlDecode(value: string): Uint8Array {
  const padded = value.replace(/-/g, '+').replace(/_/g, '/').padEnd(Math.ceil(value.length / 4) * 4, '=')
  const binary = atob(padded)
  return Uint8Array.from(binary, (character) => character.charCodeAt(0))
}

function pemToDer(pem: string): Uint8Array {
  const base64 = pem.replace(/-----[^-]+-----/g, '').replace(/\s/g, '')
  return Uint8Array.from(atob(base64), (character) => character.charCodeAt(0))
}

function nowUnix(): number {
  return Math.floor(Date.now() / 1000)
}

function json(value: unknown, status = 200): Response {
  return Response.json(value, {
    status,
    headers: {
      ...cors(),
      'cache-control': 'no-store',
      'content-type': 'application/json;charset=UTF-8',
      'x-content-type-options': 'nosniff',
    },
  })
}

function cors(): Record<string, string> {
  return {
    'access-control-allow-origin': '*',
    'access-control-allow-methods': 'GET, POST, OPTIONS',
    'access-control-allow-headers': 'authorization, content-type',
  }
}

class ApiError extends Error {
  constructor(
    readonly status: number,
    message: string,
  ) {
    super(message)
  }
}
