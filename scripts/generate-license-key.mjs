import {
  chmodSync,
  mkdirSync,
  writeFileSync,
} from 'node:fs'
import { resolve } from 'node:path'
import { generateKeyPairSync } from 'node:crypto'

const outputDirectory = resolve(process.argv[2] || '.tooling/license-keys')
mkdirSync(outputDirectory, { recursive: true })

const { privateKey, publicKey } = generateKeyPairSync('ed25519')
const privatePem = privateKey.export({ type: 'pkcs8', format: 'pem' })
const privateDer = privateKey.export({ type: 'pkcs8', format: 'der' })
const publicDer = publicKey.export({ type: 'spki', format: 'der' })
const rawPublicKey = publicDer.subarray(publicDer.length - 32)

const files = {
  'license-private.pem': privatePem,
  'license-private.pk8': privateDer,
  'license-public.der': publicDer,
  'license-public.base64url': rawPublicKey.toString('base64url'),
}

for (const [name, content] of Object.entries(files)) {
  const path = resolve(outputDirectory, name)
  writeFileSync(path, content, { mode: name.startsWith('license-private') ? 0o600 : 0o644 })
  chmodSync(path, name.startsWith('license-private') ? 0o600 : 0o644)
}

console.log(`License keys generated in ${outputDirectory}`)
console.log(`TUNING_EXPERT_LICENSE_PUBLIC_KEY=${rawPublicKey.toString('base64url')}`)
