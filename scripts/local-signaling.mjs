import { spawnSync } from 'node:child_process'
import {
  chmodSync,
  existsSync,
  mkdirSync,
  readFileSync,
  writeFileSync,
} from 'node:fs'
import { createServer as createHttpServer } from 'node:http'
import { createServer as createHttpsServer } from 'node:https'
import { networkInterfaces } from 'node:os'
import { dirname, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const scriptDirectory = dirname(fileURLToPath(import.meta.url))
const projectRoot = resolve(scriptDirectory, '..')
const mobilePagePath = resolve(projectRoot, 'mobile-web/index.html')
const certificateDirectory = resolve(projectRoot, '.tooling/local-https')
const host = argumentValue('--host') || detectLanAddress()
const httpPort = parsePort(argumentValue('--http-port') || '8765')
const httpsPort = parsePort(argumentValue('--https-port') || '8443')
const sessionLifetimeMs = 10 * 60 * 1000
const maximumBodyBytes = 256 * 1024
const sessions = new Map()

if (!host) {
  throw new Error('No private LAN IPv4 address found. Pass one with --host 192.168.x.x.')
}

const certificates = ensureCertificates(host)
const mobilePage = readFileSync(mobilePagePath)
const httpServer = createHttpServer((request, response) => {
  void handleRequest(request, response, false)
})
const httpsServer = createHttpsServer({
  key: readFileSync(certificates.serverKey),
  cert: readFileSync(certificates.serverCertificate),
}, (request, response) => {
  void handleRequest(request, response, true)
})

httpServer.listen(httpPort, '0.0.0.0', () => {
  console.log(`Local signaling API: http://127.0.0.1:${httpPort}`)
  console.log(`Install local CA:     http://${host}:${httpPort}/ca.crt`)
})
httpsServer.listen(httpsPort, '0.0.0.0', () => {
  console.log(`Mobile HTTPS page:    https://${host}:${httpsPort}`)
  console.log('Press Ctrl+C to stop.')
})

const cleanupTimer = setInterval(removeExpiredSessions, 60_000)
cleanupTimer.unref()

for (const signal of ['SIGINT', 'SIGTERM']) {
  process.on(signal, () => {
    httpServer.close()
    httpsServer.close()
    process.exit(0)
  })
}

async function handleRequest(request, response, secure) {
  try {
    const requestUrl = new URL(
      request.url || '/',
      `${secure ? 'https' : 'http'}://${request.headers.host || 'localhost'}`,
    )

    if (requestUrl.pathname === '/health') {
      return sendJson(response, 200, { ok: true, secure, host })
    }

    if (requestUrl.pathname === '/ca.crt') {
      response.writeHead(200, {
        'cache-control': 'no-store',
        'content-disposition': 'attachment; filename="soundmixer-local-ca.crt"',
        'content-type': 'application/x-x509-ca-cert',
      })
      return response.end(readFileSync(certificates.caCertificate))
    }

    if (requestUrl.pathname.startsWith('/api/pair/')) {
      return await handlePairRequest(request, response, requestUrl.pathname)
    }

    if (requestUrl.pathname === '/' || requestUrl.pathname === '/index.html') {
      if (!secure) {
        response.writeHead(302, {
          location: `https://${host}:${httpsPort}/${requestUrl.search}`,
        })
        return response.end()
      }
      response.writeHead(200, {
        'cache-control': 'no-store',
        'content-security-policy': [
          "default-src 'self'",
          "connect-src 'self' https://stun.cloudflare.com",
          "script-src 'self' 'unsafe-inline' blob:",
          "style-src 'self' 'unsafe-inline'",
          "media-src 'self' blob:",
          'worker-src blob:',
        ].join('; '),
        'content-type': 'text/html; charset=utf-8',
        'referrer-policy': 'no-referrer',
        'x-content-type-options': 'nosniff',
      })
      return response.end(mobilePage)
    }

    return sendJson(response, 404, { error: 'not found' })
  } catch (error) {
    if (error instanceof ClientError) {
      return sendJson(response, 400, { error: error.message })
    }
    console.error(error)
    return sendJson(response, 500, { error: 'local signaling server error' })
  }
}

async function handlePairRequest(request, response, pathname) {
  if (request.method === 'OPTIONS') {
    response.writeHead(204, corsHeaders())
    return response.end()
  }

  const code = pathname.slice('/api/pair/'.length)
  if (!/^[a-zA-Z0-9_-]{16,96}$/.test(code)) {
    return sendJson(response, 400, { error: 'invalid pairing code' })
  }

  const existing = sessions.get(code)
  if (existing && existing.expiresAt <= Date.now()) {
    sessions.delete(code)
    return sendJson(response, 410, { error: 'pairing session expired' })
  }

  if (request.method === 'GET') {
    return sendJson(response, 200, existing || {
      expiresAt: Date.now() + sessionLifetimeMs,
    })
  }

  if (request.method !== 'PUT') {
    return sendJson(response, 405, { error: 'method not allowed' })
  }

  const patch = await readJsonBody(request)
  validateSessionDescription(patch.offer, 'offer')
  validateSessionDescription(patch.answer, 'answer')
  if (!patch.offer && !patch.answer) {
    return sendJson(response, 400, { error: 'offer or answer is required' })
  }

  const next = {
    ...existing,
    ...(patch.offer ? { offer: patch.offer } : {}),
    ...(patch.answer ? { answer: patch.answer } : {}),
    expiresAt: Date.now() + sessionLifetimeMs,
  }
  sessions.set(code, next)
  return sendJson(response, 200, next)
}

function validateSessionDescription(description, expectedType) {
  if (description === undefined) return
  if (
    !description
    || description.type !== expectedType
    || typeof description.sdp !== 'string'
    || description.sdp.length > 128 * 1024
  ) {
    throw new ClientError(`invalid ${expectedType}`)
  }
}

function readJsonBody(request) {
  return new Promise((resolveBody, rejectBody) => {
    const chunks = []
    let size = 0
    let rejected = false
    request.on('data', (chunk) => {
      if (rejected) return
      size += chunk.length
      if (size > maximumBodyBytes) {
        rejected = true
        rejectBody(new ClientError('request body too large'))
        return
      }
      chunks.push(chunk)
    })
    request.on('end', () => {
      if (rejected) return
      try {
        resolveBody(JSON.parse(Buffer.concat(chunks).toString('utf8')))
      } catch {
        rejectBody(new ClientError('invalid JSON'))
      }
    })
    request.on('error', rejectBody)
  })
}

function sendJson(response, status, value) {
  response.writeHead(status, {
    ...corsHeaders(),
    'cache-control': 'no-store',
    'content-type': 'application/json; charset=utf-8',
    'x-content-type-options': 'nosniff',
  })
  response.end(JSON.stringify(value))
}

function corsHeaders() {
  return {
    'access-control-allow-headers': 'content-type',
    'access-control-allow-methods': 'GET, PUT, OPTIONS',
    'access-control-allow-origin': '*',
  }
}

function removeExpiredSessions() {
  const now = Date.now()
  for (const [code, record] of sessions.entries()) {
    if (record.expiresAt <= now) sessions.delete(code)
  }
}

function ensureCertificates(lanAddress) {
  mkdirSync(certificateDirectory, { recursive: true, mode: 0o700 })
  const caKey = resolve(certificateDirectory, 'soundmixer-local-ca-key.pem')
  const caCertificate = resolve(certificateDirectory, 'soundmixer-local-ca.crt')
  const caConfig = resolve(certificateDirectory, 'soundmixer-local-ca.conf')
  const caSerial = resolve(certificateDirectory, 'soundmixer-local-ca.srl')
  const addressSlug = lanAddress.replaceAll('.', '-')
  const serverKey = resolve(certificateDirectory, `server-v2-${addressSlug}-key.pem`)
  const serverRequest = resolve(certificateDirectory, `server-v2-${addressSlug}.csr`)
  const serverCertificate = resolve(certificateDirectory, `server-v2-${addressSlug}.crt`)
  const extensionFile = resolve(certificateDirectory, `server-v2-${addressSlug}.ext`)

  if (!existsSync(caKey) || !existsSync(caCertificate)) {
    writeFileSync(caConfig, [
      '[req]',
      'distinguished_name=distinguished_name',
      'x509_extensions=v3_ca',
      'prompt=no',
      '[distinguished_name]',
      'CN=SoundMixer Local Test CA',
      '[v3_ca]',
      'basicConstraints=critical,CA:TRUE',
      'keyUsage=critical,keyCertSign,cRLSign',
      'subjectKeyIdentifier=hash',
      'authorityKeyIdentifier=keyid:always,issuer',
      '',
    ].join('\n'))
    runOpenSsl([
      'req',
      '-x509',
      '-newkey',
      'rsa:2048',
      '-sha256',
      '-nodes',
      '-keyout',
      caKey,
      '-out',
      caCertificate,
      '-config',
      caConfig,
      '-days',
      '3650',
    ])
  }

  if (!existsSync(serverKey) || !existsSync(serverCertificate)) {
    writeFileSync(extensionFile, [
      'authorityKeyIdentifier=keyid,issuer',
      'basicConstraints=CA:FALSE',
      'keyUsage=digitalSignature,keyEncipherment',
      'extendedKeyUsage=serverAuth',
      `subjectAltName=IP:${lanAddress},DNS:localhost`,
      '',
    ].join('\n'))
    runOpenSsl([
      'req',
      '-newkey',
      'rsa:2048',
      '-nodes',
      '-keyout',
      serverKey,
      '-out',
      serverRequest,
      '-subj',
      `/CN=${lanAddress}`,
    ])
    runOpenSsl([
      'x509',
      '-req',
      '-in',
      serverRequest,
      '-CA',
      caCertificate,
      '-CAkey',
      caKey,
      '-CAserial',
      caSerial,
      '-CAcreateserial',
      '-out',
      serverCertificate,
      '-days',
      '825',
      '-sha256',
      '-extfile',
      extensionFile,
    ])
  }

  chmodSync(caKey, 0o600)
  chmodSync(serverKey, 0o600)
  return {
    caCertificate,
    serverCertificate,
    serverKey,
  }
}

function runOpenSsl(argumentsList) {
  const result = spawnSync('openssl', argumentsList, {
    encoding: 'utf8',
    stdio: ['ignore', 'pipe', 'pipe'],
  })
  if (result.status !== 0) {
    throw new Error(`OpenSSL failed: ${result.stderr || result.stdout}`)
  }
}

function detectLanAddress() {
  const candidates = []
  for (const [name, addresses] of Object.entries(networkInterfaces())) {
    for (const address of addresses || []) {
      if (address.family !== 'IPv4' || address.internal || !isPrivateIpv4(address.address)) continue
      candidates.push({ address: address.address, name })
    }
  }
  candidates.sort((left, right) => interfacePriority(left.name) - interfacePriority(right.name))
  return candidates[0]?.address || ''
}

function isPrivateIpv4(address) {
  const parts = address.split('.').map(Number)
  return parts[0] === 10
    || (parts[0] === 172 && parts[1] >= 16 && parts[1] <= 31)
    || (parts[0] === 192 && parts[1] === 168)
}

function interfacePriority(name) {
  if (/^en\d+$/.test(name)) return 0
  if (/^bridge\d+$/.test(name)) return 1
  return 2
}

function argumentValue(name) {
  const exactIndex = process.argv.indexOf(name)
  if (exactIndex >= 0) return process.argv[exactIndex + 1]
  const prefix = `${name}=`
  return process.argv.find((argument) => argument.startsWith(prefix))?.slice(prefix.length) || ''
}

function parsePort(value) {
  const port = Number(value)
  if (!Number.isInteger(port) || port < 1 || port > 65_535) {
    throw new Error(`Invalid port: ${value}`)
  }
  return port
}

class ClientError extends Error {}
