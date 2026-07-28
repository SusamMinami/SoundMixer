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
  SOCIAL_CALLBACK_BASE_URL?: string
  WECHAT_LOGIN_APPID?: string
  WECHAT_LOGIN_SECRET?: string
  ALIPAY_LOGIN_APP_ID?: string
  ALIPAY_LOGIN_PRIVATE_KEY?: string
  ALIPAY_LOGIN_PUBLIC_KEY?: string
  QQ_LOGIN_APP_ID?: string
  QQ_LOGIN_APP_KEY?: string
}

type Plan = 'free' | 'pro'
type PaymentProvider = 'wechat' | 'alipay'
type SocialProvider = PaymentProvider | 'qq'
type OrderStatus = 'pending' | 'paid' | 'closed' | 'expired'

const PASSWORD_HASH_ITERATIONS = 100_000

interface UserRow {
  id: string
  email: string
  password_hash: string
  password_salt: string
  display_name: string | null
  plan: Plan
}

interface OrderRow {
  id: string
  user_id: string
  provider: PaymentProvider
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
  provider?: PaymentProvider
  product_id?: string
}

interface SocialStartBody {
  provider?: SocialProvider
  client?: string
}

interface SocialPollBody {
  login_id?: string
  poll_secret?: string
}

interface SocialLoginRow {
  id: string
  provider: SocialProvider
  state_hash: string
  poll_secret_hash: string
  status: 'pending' | 'approved' | 'consumed' | 'failed' | 'expired'
  user_id: string | null
  error_message: string | null
  expires_at: number
}

export default {
  async fetch(request: Request, env: Env): Promise<Response> {
    if (request.method === 'OPTIONS') return new Response(null, { status: 204, headers: cors() })
    const url = new URL(request.url)
    try {
      if (request.method === 'GET' && url.pathname === '/health') {
        return json({ ok: true, service: 'tuning-expert-auth' })
      }
      if (request.method === 'GET' && url.pathname === '/v1/auth/config') {
        return json(authConfig(env))
      }
      if (request.method === 'POST' && url.pathname === '/v1/auth/register') {
        return json(await register(request, env), 201)
      }
      if (request.method === 'POST' && url.pathname === '/v1/auth/login') {
        return json(await login(request, env))
      }
      if (request.method === 'POST' && url.pathname === '/v1/auth/social/start') {
        return json(await startSocialLogin(request, env), 201)
      }
      if (request.method === 'POST' && url.pathname === '/v1/auth/social/status') {
        return json(await pollSocialLogin(request, env))
      }
      const socialCallback = url.pathname.match(/^\/v1\/auth\/social\/callback\/(wechat|alipay|qq)$/)
      if (request.method === 'GET' && socialCallback) {
        return await completeSocialLogin(
          socialCallback[1] as SocialProvider,
          url,
          env,
        )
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

function authConfig(env: Env) {
  const callbackConfigured = isHttpsBaseUrl(env.SOCIAL_CALLBACK_BASE_URL)
  return {
    email_login: true,
    social_login: {
      wechat: callbackConfigured && hasValues(env, [
        'WECHAT_LOGIN_APPID',
        'WECHAT_LOGIN_SECRET',
      ]),
      alipay: callbackConfigured && hasValues(env, [
        'ALIPAY_LOGIN_APP_ID',
        'ALIPAY_LOGIN_PRIVATE_KEY',
        'ALIPAY_LOGIN_PUBLIC_KEY',
      ]),
      qq: callbackConfigured && hasValues(env, [
        'QQ_LOGIN_APP_ID',
        'QQ_LOGIN_APP_KEY',
      ]),
    },
  }
}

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
    SELECT id, email, password_hash, password_salt, display_name, plan FROM users WHERE email = ?
  `).bind(email).first<UserRow>()
  if (!user || !timingSafeEqual(await passwordHash(password, user.password_salt), user.password_hash)) {
    throw new ApiError(401, '邮箱或密码错误')
  }
  return issueSessionAndLicense(env, user)
}

async function startSocialLogin(request: Request, env: Env) {
  const body = await request.json<SocialStartBody>()
  if (body.client !== 'desktop') throw new ApiError(400, '第三方登录客户端无效')
  if (
    body.provider !== 'wechat'
    && body.provider !== 'alipay'
    && body.provider !== 'qq'
  ) {
    throw new ApiError(400, '第三方登录方式无效')
  }
  const callbackBase = requireHttpsBaseUrl(env.SOCIAL_CALLBACK_BASE_URL)
  if (body.provider === 'wechat') {
    requireValues(env, ['WECHAT_LOGIN_APPID', 'WECHAT_LOGIN_SECRET'])
  } else if (body.provider === 'alipay') {
    requireValues(env, [
      'ALIPAY_LOGIN_APP_ID',
      'ALIPAY_LOGIN_PRIVATE_KEY',
      'ALIPAY_LOGIN_PUBLIC_KEY',
    ])
  } else {
    requireValues(env, ['QQ_LOGIN_APP_ID', 'QQ_LOGIN_APP_KEY'])
  }
  const id = crypto.randomUUID()
  const state = randomBase64Url(24)
  const pollSecret = randomBase64Url(32)
  const now = nowUnix()
  const expiresAt = now + 10 * 60
  await env.DB.prepare(`
    INSERT INTO social_login_requests
      (id, provider, state_hash, poll_secret_hash, status, expires_at, created_at)
    VALUES (?, ?, ?, ?, 'pending', ?, ?)
  `).bind(
    id,
    body.provider,
    await sha256(state),
    await sha256(pollSecret),
    expiresAt,
    now,
  ).run()
  const callback = `${callbackBase}/v1/auth/social/callback/${body.provider}`
  const authorizationUrl = body.provider === 'wechat'
    ? wechatAuthorizationUrl(env, callback, state)
    : body.provider === 'alipay'
      ? alipayAuthorizationUrl(env, callback, state)
      : qqAuthorizationUrl(env, callback, state)
  return {
    login_id: id,
    provider: body.provider,
    authorization_url: authorizationUrl,
    poll_secret: pollSecret,
    expires_at: expiresAt,
    poll_interval_seconds: 2,
  }
}

async function pollSocialLogin(request: Request, env: Env) {
  const body = await request.json<SocialPollBody>()
  const loginId = String(body.login_id || '')
  const pollSecret = String(body.poll_secret || '')
  if (!isUuid(loginId) || pollSecret.length < 32) {
    throw new ApiError(400, '第三方登录轮询参数无效')
  }
  const row = await env.DB.prepare(`
    SELECT id, provider, state_hash, poll_secret_hash, status, user_id, error_message, expires_at
    FROM social_login_requests WHERE id = ?
  `).bind(loginId).first<SocialLoginRow>()
  if (!row || !timingSafeEqual(await sha256(pollSecret), row.poll_secret_hash)) {
    throw new ApiError(404, '第三方登录请求不存在')
  }
  if (row.status === 'pending' && nowUnix() >= row.expires_at) {
    await env.DB.prepare(`
      UPDATE social_login_requests SET status = 'expired' WHERE id = ? AND status = 'pending'
    `).bind(row.id).run()
    return { status: 'expired', message: '登录二维码已过期，请重新生成' }
  }
  if (row.status === 'pending') return { status: 'pending' }
  if (row.status === 'failed') {
    return { status: 'failed', message: row.error_message || '第三方授权失败' }
  }
  if (row.status === 'expired') {
    return { status: 'expired', message: '登录二维码已过期，请重新生成' }
  }
  if (row.status === 'consumed') throw new ApiError(409, '登录结果已经领取')
  if (!row.user_id) throw new ApiError(500, '第三方登录缺少账户')

  const claimed = await env.DB.prepare(`
    UPDATE social_login_requests
    SET status = 'consumed', completed_at = ?
    WHERE id = ? AND status = 'approved'
  `).bind(nowUnix(), row.id).run()
  if (!claimed.meta.changes) throw new ApiError(409, '登录结果已经领取')
  const user = await env.DB.prepare(`
    SELECT id, email, password_hash, password_salt, display_name, plan
    FROM users WHERE id = ?
  `).bind(row.user_id).first<UserRow>()
  if (!user) throw new ApiError(404, '第三方登录账户不存在')
  return {
    status: 'complete',
    ...await issueSessionAndLicense(env, user),
  }
}

async function completeSocialLogin(
  provider: SocialProvider,
  url: URL,
  env: Env,
): Promise<Response> {
  const state = url.searchParams.get('state') || ''
  const code = provider === 'alipay'
    ? url.searchParams.get('auth_code') || ''
    : url.searchParams.get('code') || ''
  const stateHash = state ? await sha256(state) : ''
  const row = stateHash
    ? await env.DB.prepare(`
        SELECT id, provider, state_hash, poll_secret_hash, status, user_id, error_message, expires_at
        FROM social_login_requests WHERE state_hash = ? AND provider = ?
      `).bind(stateHash, provider).first<SocialLoginRow>()
    : null
  if (!row || row.status !== 'pending' || nowUnix() >= row.expires_at) {
    return socialCallbackPage(false, '登录请求无效或已经过期')
  }
  if (!code) {
    await failSocialLogin(env, row.id, '用户取消或第三方未返回授权码')
    return socialCallbackPage(false, '授权未完成，请返回桌面端重试')
  }
  try {
    const identity = provider === 'wechat'
      ? await exchangeWechatIdentity(env, code)
      : provider === 'alipay'
        ? await exchangeAlipayIdentity(env, code)
        : await exchangeQqIdentity(env, code)
    const user = await findOrCreateSocialUser(env, provider, identity.subject, identity.displayName)
    await env.DB.prepare(`
      UPDATE social_login_requests
      SET status = 'approved', user_id = ?, completed_at = ?
      WHERE id = ? AND status = 'pending'
    `).bind(user.id, nowUnix(), row.id).run()
    return socialCallbackPage(true, '授权成功，可以关闭此页面并返回调音专家')
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error)
    await failSocialLogin(env, row.id, message)
    return socialCallbackPage(false, '第三方授权验证失败，请返回桌面端重试')
  }
}

async function failSocialLogin(env: Env, id: string, message: string) {
  await env.DB.prepare(`
    UPDATE social_login_requests
    SET status = 'failed', error_message = ?, completed_at = ?
    WHERE id = ? AND status = 'pending'
  `).bind(message.slice(0, 500), nowUnix(), id).run()
}

function wechatAuthorizationUrl(env: Env, callback: string, state: string): string {
  const params = new URLSearchParams({
    appid: env.WECHAT_LOGIN_APPID!,
    redirect_uri: callback,
    response_type: 'code',
    scope: 'snsapi_login',
    state,
  })
  return `https://open.weixin.qq.com/connect/qrconnect?${params}#wechat_redirect`
}

function alipayAuthorizationUrl(env: Env, callback: string, state: string): string {
  const params = new URLSearchParams({
    app_id: env.ALIPAY_LOGIN_APP_ID!,
    scope: 'auth_user',
    redirect_uri: callback,
    state,
  })
  return `https://openauth.alipay.com/oauth2/publicAppAuthorize.htm?${params}`
}

function qqAuthorizationUrl(env: Env, callback: string, state: string): string {
  const params = new URLSearchParams({
    response_type: 'code',
    client_id: env.QQ_LOGIN_APP_ID!,
    redirect_uri: callback,
    state,
    scope: 'get_user_info',
  })
  return `https://graph.qq.com/oauth2.0/authorize?${params}`
}

async function exchangeWechatIdentity(env: Env, code: string) {
  const tokenUrl = new URL('https://api.weixin.qq.com/sns/oauth2/access_token')
  tokenUrl.search = new URLSearchParams({
    appid: env.WECHAT_LOGIN_APPID!,
    secret: env.WECHAT_LOGIN_SECRET!,
    code,
    grant_type: 'authorization_code',
  }).toString()
  const tokenResponse = await fetch(tokenUrl)
  const token = await tokenResponse.json<{
    access_token?: string
    openid?: string
    unionid?: string
    errcode?: number
    errmsg?: string
  }>()
  if (!tokenResponse.ok || !token.access_token || !token.openid) {
    throw new ApiError(502, token.errmsg || '微信登录未返回有效身份')
  }
  const userUrl = new URL('https://api.weixin.qq.com/sns/userinfo')
  userUrl.search = new URLSearchParams({
    access_token: token.access_token,
    openid: token.openid,
    lang: 'zh_CN',
  }).toString()
  const userResponse = await fetch(userUrl)
  const profile = await userResponse.json<{
    nickname?: string
    unionid?: string
    errcode?: number
    errmsg?: string
  }>()
  if (!userResponse.ok || profile.errcode) {
    throw new ApiError(502, profile.errmsg || '无法读取微信用户信息')
  }
  return {
    subject: profile.unionid || token.unionid || token.openid,
    displayName: cleanDisplayName(profile.nickname, '微信用户'),
  }
}

async function exchangeAlipayIdentity(env: Env, code: string) {
  const params = alipayApiParams(
    env.ALIPAY_LOGIN_APP_ID!,
    'alipay.system.oauth.token',
    {
      grant_type: 'authorization_code',
      code,
    },
  )
  const response = await fetch('https://openapi.alipay.com/gateway.do', {
    method: 'POST',
    headers: { 'content-type': 'application/x-www-form-urlencoded;charset=UTF-8' },
    body: await signParams(env.ALIPAY_LOGIN_PRIVATE_KEY!, params),
  })
  const responseBody = await response.text()
  await verifyAlipayResponseWithKey(
    env.ALIPAY_LOGIN_PUBLIC_KEY!,
    responseBody,
    'alipay_system_oauth_token_response',
  )
  const data = JSON.parse(responseBody) as {
    alipay_system_oauth_token_response?: {
      code?: string
      msg?: string
      user_id?: string
      open_id?: string
    }
  }
  const result = data.alipay_system_oauth_token_response
  const subject = result?.open_id || result?.user_id
  if (result?.code !== '10000' || !subject) {
    throw new ApiError(502, result?.msg || '支付宝登录未返回有效身份')
  }
  return {
    subject,
    displayName: '支付宝用户',
  }
}

async function exchangeQqIdentity(env: Env, code: string) {
  const callback = `${requireHttpsBaseUrl(env.SOCIAL_CALLBACK_BASE_URL)}/v1/auth/social/callback/qq`
  const tokenUrl = new URL('https://graph.qq.com/oauth2.0/token')
  tokenUrl.search = new URLSearchParams({
    grant_type: 'authorization_code',
    client_id: env.QQ_LOGIN_APP_ID!,
    client_secret: env.QQ_LOGIN_APP_KEY!,
    code,
    redirect_uri: callback,
    fmt: 'json',
  }).toString()
  const tokenResponse = await fetch(tokenUrl)
  const token = parseQqResponse(await tokenResponse.text())
  const accessToken = stringValue(token.access_token)
  if (!tokenResponse.ok || !accessToken) {
    throw new ApiError(
      502,
      stringValue(token.error_description) || stringValue(token.msg) || 'QQ 登录未返回访问令牌',
    )
  }

  const identityUrl = new URL('https://graph.qq.com/oauth2.0/me')
  identityUrl.search = new URLSearchParams({
    access_token: accessToken,
    fmt: 'json',
  }).toString()
  const identityResponse = await fetch(identityUrl)
  const identity = parseQqResponse(await identityResponse.text())
  const openId = stringValue(identity.openid)
  if (
    !identityResponse.ok
    || !openId
    || stringValue(identity.client_id) !== env.QQ_LOGIN_APP_ID
  ) {
    throw new ApiError(
      502,
      stringValue(identity.error_description) || stringValue(identity.msg) || 'QQ 登录未返回有效身份',
    )
  }

  const profileUrl = new URL('https://graph.qq.com/user/get_user_info')
  profileUrl.search = new URLSearchParams({
    access_token: accessToken,
    oauth_consumer_key: env.QQ_LOGIN_APP_ID!,
    openid: openId,
    format: 'json',
  }).toString()
  const profileResponse = await fetch(profileUrl)
  const profile = parseQqResponse(await profileResponse.text())
  if (!profileResponse.ok || Number(profile.ret) !== 0) {
    throw new ApiError(
      502,
      stringValue(profile.msg) || '无法读取 QQ 用户信息',
    )
  }
  return {
    subject: openId,
    displayName: cleanDisplayName(stringValue(profile.nickname), 'QQ 用户'),
  }
}

function parseQqResponse(body: string): Record<string, unknown> {
  const trimmed = body.trim()
  if (trimmed.startsWith('{')) {
    return JSON.parse(trimmed) as Record<string, unknown>
  }
  const jsonp = trimmed.match(/^callback\s*\(\s*(\{[\s\S]*\})\s*\)\s*;?$/)
  if (jsonp) return JSON.parse(jsonp[1]) as Record<string, unknown>
  return Object.fromEntries(new URLSearchParams(trimmed).entries())
}

function stringValue(value: unknown): string {
  return typeof value === 'string' ? value : ''
}

async function findOrCreateSocialUser(
  env: Env,
  provider: SocialProvider,
  subject: string,
  displayName: string,
): Promise<UserRow> {
  const existing = await env.DB.prepare(`
    SELECT users.id, users.email, users.password_hash, users.password_salt,
           users.display_name, users.plan
    FROM social_identities
    JOIN users ON users.id = social_identities.user_id
    WHERE social_identities.provider = ? AND social_identities.provider_subject = ?
  `).bind(provider, subject).first<UserRow>()
  if (existing) return existing

  const now = nowUnix()
  const id = crypto.randomUUID()
  const subjectHash = await sha256(`${provider}.${subject}`)
  const email = `${provider}.${subjectHash.slice(0, 32)}@social.tuning-expert.invalid`
  const salt = randomBase64Url(16)
  const passwordHashValue = await passwordHash(randomBase64Url(32), salt)
  await env.DB.batch([
    env.DB.prepare(`
      INSERT INTO users
        (id, email, password_hash, password_salt, display_name, plan, created_at, updated_at)
      VALUES (?, ?, ?, ?, ?, 'free', ?, ?)
    `).bind(id, email, passwordHashValue, salt, displayName, now, now),
    env.DB.prepare(`
      INSERT INTO social_identities
        (provider, provider_subject, user_id, created_at, updated_at)
      VALUES (?, ?, ?, ?, ?)
    `).bind(provider, subject, id, now, now),
  ])
  return {
    id,
    email,
    password_hash: passwordHashValue,
    password_salt: salt,
    display_name: displayName,
    plan: 'free',
  }
}

async function issueSessionAndLicense(
  env: Env,
  user: Pick<UserRow, 'id' | 'email' | 'plan'> & { display_name?: string | null },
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
  user: Pick<UserRow, 'id' | 'email' | 'plan'> & { display_name?: string | null },
): Promise<string> {
  const now = nowUnix()
  const offlineDays = parsePositiveInt(env.OFFLINE_LICENSE_DAYS, '离线许可证天数')
  const payload = base64UrlEncode(JSON.stringify({
    license_id: crypto.randomUUID(),
    user_id: user.id,
    email: user.email,
    display_name: user.display_name || null,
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
  return alipayApiParams(env.ALIPAY_APP_ID!, method, {
    notify_url: env.ALIPAY_NOTIFY_URL || '',
    biz_content: JSON.stringify(bizContent),
  })
}

function alipayApiParams(
  appId: string,
  method: string,
  businessParams: Record<string, string>,
): Record<string, string> {
  return {
    app_id: appId,
    method,
    format: 'JSON',
    charset: 'utf-8',
    sign_type: 'RSA2',
    timestamp: new Date().toISOString().replace('T', ' ').slice(0, 19),
    version: '1.0',
    ...businessParams,
  }
}

async function signAlipayParams(env: Env, params: Record<string, string>): Promise<URLSearchParams> {
  return signParams(env.ALIPAY_PRIVATE_KEY!, params)
}

async function signParams(
  privateKey: string,
  params: Record<string, string>,
): Promise<URLSearchParams> {
  const content = Object.entries(params)
    .filter(([, value]) => value)
    .sort(([left], [right]) => left.localeCompare(right))
    .map(([key, value]) => `${key}=${value}`)
    .join('&')
  const body = new URLSearchParams(params)
  body.set('sign', await rsaSign(privateKey, content, 'SHA-256'))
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
  return verifyAlipayResponseWithKey(env.ALIPAY_PUBLIC_KEY!, body, responseKey)
}

async function verifyAlipayResponseWithKey(
  publicKey: string,
  body: string,
  responseKey: string,
): Promise<void> {
  const parsed = JSON.parse(body) as { sign?: string }
  const content = extractJsonObject(body, responseKey)
  if (!parsed.sign || !content) throw new ApiError(502, '支付宝响应缺少签名')
  if (!await rsaVerify(publicKey, content, parsed.sign)) {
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
  if (missing.length) throw new ApiError(503, `服务配置不完整: ${missing.join(', ')}`)
}

function hasValues(env: Env, names: Array<keyof Env>): boolean {
  return names.every((name) => Boolean(env[name]))
}

function isHttpsBaseUrl(value: string | undefined): boolean {
  if (!value) return false
  try {
    const url = new URL(value)
    return url.protocol === 'https:' && !url.username && !url.password
  } catch {
    return false
  }
}

function requireHttpsBaseUrl(value: string | undefined): string {
  if (!value) throw new ApiError(503, '服务配置不完整: SOCIAL_CALLBACK_BASE_URL')
  let url: URL
  try {
    url = new URL(value)
  } catch {
    throw new ApiError(500, 'SOCIAL_CALLBACK_BASE_URL 不是有效 URL')
  }
  if (url.protocol !== 'https:' || url.username || url.password) {
    throw new ApiError(500, '第三方登录回调必须使用无凭据 HTTPS URL')
  }
  return url.origin
}

function isUuid(value: string): boolean {
  return /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i
    .test(value)
}

function cleanDisplayName(value: string | undefined, fallback: string): string {
  const normalized = String(value || '')
    .replace(/[\u0000-\u001f\u007f]/g, '')
    .trim()
    .slice(0, 48)
  return normalized || fallback
}

function socialCallbackPage(success: boolean, message: string): Response {
  const color = success ? '#187a31' : '#b42318'
  const title = success ? '登录授权成功' : '登录授权未完成'
  const escapedMessage = escapeHtml(message)
  const body = `<!doctype html><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>${title}</title><main><strong>${title}</strong><p>${escapedMessage}</p></main><style>body{margin:0;background:#f5f5f7;color:#1d1d1f;font:15px -apple-system,BlinkMacSystemFont,sans-serif}main{width:min(420px,calc(100% - 40px));margin:18vh auto;padding:28px;border:1px solid #ddd;border-radius:16px;background:#fff;text-align:center}strong{color:${color};font-size:22px}p{color:#6e6e73;line-height:1.6}</style>`
  return new Response(body, {
    status: success ? 200 : 400,
    headers: {
      'content-type': 'text/html;charset=UTF-8',
      'cache-control': 'no-store',
      'content-security-policy': "default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; frame-ancestors 'none'",
      'x-content-type-options': 'nosniff',
    },
  })
}

function escapeHtml(value: string): string {
  return value.replace(/[&<>"']/g, (character) => ({
    '&': '&amp;',
    '<': '&lt;',
    '>': '&gt;',
    '"': '&quot;',
    "'": '&#39;',
  })[character]!)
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
