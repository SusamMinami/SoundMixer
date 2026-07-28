import { pbkdf2Sync, randomBytes, randomUUID } from 'node:crypto'
import { chmodSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { spawnSync } from 'node:child_process'

const email = String(process.env.OWNER_EMAIL || '').trim().toLowerCase()
const password = String(process.env.OWNER_PASSWORD || '')
const displayName = String(process.env.OWNER_DISPLAY_NAME || 'SoundMixer Owner').trim()

if (!/^[^@\s]+@[^@\s]+\.[^@\s]+$/.test(email) || email.length > 254) {
  throw new Error('OWNER_EMAIL 不是有效邮箱地址')
}
if (password.length < 12 || password.length > 128) {
  throw new Error('OWNER_PASSWORD 必须为 12–128 个字符')
}
if (!displayName || displayName.length > 48 || /[\u0000-\u001f\u007f]/.test(displayName)) {
  throw new Error('OWNER_DISPLAY_NAME 必须为 1–48 个可见字符')
}

const salt = randomBytes(16)
const passwordHash = pbkdf2Sync(password, salt, 100_000, 32, 'sha256').toString('base64url')
const passwordSalt = salt.toString('base64url')
const userId = randomUUID()
const now = Math.floor(Date.now() / 1000)
const quote = (value) => `'${String(value).replaceAll("'", "''")}'`
const sql = `
INSERT INTO users
  (id, email, password_hash, password_salt, display_name, plan, created_at, updated_at)
VALUES (
  ${quote(userId)},
  ${quote(email)},
  ${quote(passwordHash)},
  ${quote(passwordSalt)},
  ${quote(displayName)},
  'pro',
  ${now},
  ${now}
)
ON CONFLICT(email) DO UPDATE SET
  password_hash = excluded.password_hash,
  password_salt = excluded.password_salt,
  display_name = excluded.display_name,
  plan = 'pro',
  updated_at = excluded.updated_at;

DELETE FROM sessions
WHERE user_id = (SELECT id FROM users WHERE email = ${quote(email)});
`

const temporaryDirectory = mkdtempSync(join(tmpdir(), 'soundmixer-owner-'))
const sqlPath = join(temporaryDirectory, 'provision-owner.sql')
writeFileSync(sqlPath, sql, { mode: 0o600 })
chmodSync(sqlPath, 0o600)

try {
  const projectDirectory = resolve(dirname(fileURLToPath(import.meta.url)), '..')
  const executable = process.platform === 'win32' ? 'npx.cmd' : 'npx'
  const result = spawnSync(
    executable,
    [
      'wrangler',
      'd1',
      'execute',
      'tuning-expert-auth',
      '--remote',
      '--file',
      sqlPath,
    ],
    {
      cwd: projectDirectory,
      env: process.env,
      encoding: 'utf8',
      stdio: ['ignore', 'pipe', 'pipe'],
    },
  )
  if (result.status !== 0) {
    throw new Error(result.stderr || result.stdout || 'Wrangler D1 执行失败')
  }
  process.stdout.write(result.stdout)
  console.log(`Owner 专业版账户已配置：${email}`)
  console.log('旧在线会话已失效，请使用新密码重新登录。')
} finally {
  rmSync(temporaryDirectory, { recursive: true, force: true })
}
