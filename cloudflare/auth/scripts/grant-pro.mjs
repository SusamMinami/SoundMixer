import { randomUUID } from 'node:crypto'
import { chmodSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { spawnSync } from 'node:child_process'

const email = String(process.env.MEMBER_EMAIL || '').trim().toLowerCase()
const paymentReference = String(process.env.PAYMENT_REFERENCE || '').trim()
const grantedBy = String(process.env.GRANTED_BY || 'SoundMixer Owner').trim()
const note = String(process.env.GRANT_NOTE || '').trim()

if (!/^[^@\s]+@[^@\s]+\.[^@\s]+$/.test(email) || email.length > 254) {
  throw new Error('MEMBER_EMAIL 不是有效邮箱地址')
}
if (
  paymentReference.length < 4
  || paymentReference.length > 128
  || /[\u0000-\u001f\u007f]/.test(paymentReference)
) {
  throw new Error('PAYMENT_REFERENCE 必须为 4–128 个可见字符')
}
if (!grantedBy || grantedBy.length > 80 || /[\u0000-\u001f\u007f]/.test(grantedBy)) {
  throw new Error('GRANTED_BY 必须为 1–80 个可见字符')
}
if (note.length > 500 || /[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f]/.test(note)) {
  throw new Error('GRANT_NOTE 最多 500 个字符')
}

const projectDirectory = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const executable = process.platform === 'win32' ? 'npx.cmd' : 'npx'
const quote = (value) => `'${String(value).replaceAll("'", "''")}'`

function runWrangler(arguments_, stdio = ['ignore', 'pipe', 'pipe']) {
  const result = spawnSync(executable, ['wrangler', ...arguments_], {
    cwd: projectDirectory,
    env: process.env,
    encoding: 'utf8',
    stdio,
  })
  if (result.status !== 0) {
    throw new Error(result.stderr || result.stdout || 'Wrangler D1 执行失败')
  }
  return result.stdout
}

function query(sql) {
  const output = runWrangler([
    'd1',
    'execute',
    'tuning-expert-auth',
    '--remote',
    '--json',
    '--command',
    sql,
  ])
  const parsed = JSON.parse(output)
  return parsed.flatMap((entry) => entry.results || [])
}

const users = query(`
  SELECT id, email, plan
  FROM users
  WHERE email = ${quote(email)}
`)
if (users.length !== 1) {
  throw new Error('该邮箱尚未注册，不能人工开通会员')
}

const existingGrant = query(`
  SELECT email
  FROM membership_grants
  WHERE source = 'manual_payment'
    AND payment_reference = ${quote(paymentReference)}
`)
if (existingGrant.length && existingGrant[0].email !== email) {
  throw new Error('该付款参考号已经用于其他会员邮箱')
}

const now = Math.floor(Date.now() / 1000)
const sql = `
INSERT INTO membership_grants
  (id, user_id, email, source, payment_reference, note, granted_by, created_at)
SELECT
  ${quote(randomUUID())},
  id,
  email,
  'manual_payment',
  ${quote(paymentReference)},
  ${note ? quote(note) : 'NULL'},
  ${quote(grantedBy)},
  ${now}
FROM users
WHERE email = ${quote(email)}
ON CONFLICT(source, payment_reference) DO NOTHING;

UPDATE users
SET plan = 'pro', updated_at = ${now}
WHERE email = ${quote(email)};

DELETE FROM sessions
WHERE user_id = (SELECT id FROM users WHERE email = ${quote(email)});
`

const temporaryDirectory = mkdtempSync(join(tmpdir(), 'soundmixer-grant-'))
const sqlPath = join(temporaryDirectory, 'grant-pro.sql')
writeFileSync(sqlPath, sql, { mode: 0o600 })
chmodSync(sqlPath, 0o600)

try {
  runWrangler([
    'd1',
    'execute',
    'tuning-expert-auth',
    '--remote',
    '--file',
    sqlPath,
  ], 'inherit')
  const updated = query(`
    SELECT plan
    FROM users
    WHERE email = ${quote(email)}
  `)
  if (updated.length !== 1 || updated[0].plan !== 'pro') {
    throw new Error('会员升级后的远端状态校验失败')
  }
  console.log(`专业版会员已开通：${email}`)
  console.log('旧在线会话已失效，请通知用户重新登录。')
} finally {
  rmSync(temporaryDirectory, { recursive: true, force: true })
}
