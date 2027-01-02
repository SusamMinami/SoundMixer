// Read-only verification of Tauri's base64-wrapped Minisign update signatures.
// No signing secret is needed or accessed by this verifier.
import { createHash, createPublicKey, verify } from 'node:crypto';
import { createReadStream, lstatSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

// Public trust root used by installed 0.1.1 clients and the public v0.1.0 release.
// Pin the canonical decoded packet, not the formatting or just the 64-bit key ID.
export const RELEASE_KEY_SHA256 =
  '0f06ec4802b49a865c05cd696e8ae8847f130debad8872827a387f8025235d0f';
export const RELEASE_KEY_ID = '19BC6C94B70C8CE1';

function decodeBase64(value, label) {
  if (typeof value !== 'string' || value.length === 0 ||
      !/^[A-Za-z0-9+/]+={0,2}$/.test(value) || value.length % 4 !== 0) {
    throw new Error(`Invalid base64: ${label}`);
  }
  const result = Buffer.from(value, 'base64');
  if (result.toString('base64') !== value) throw new Error(`Noncanonical base64: ${label}`);
  return result;
}

function decodeLines(value, label, length) {
  const text = value.trim();
  const decoded = text.startsWith('untrusted comment: ')
    ? text : decodeBase64(text, label).toString('utf8').trim();
  const lines = decoded.split(/\r?\n/);
  if (lines.length !== length || !lines[0].startsWith('untrusted comment: ')) {
    throw new Error(`Invalid Minisign ${label} structure`);
  }
  return lines;
}

function keyId(packet) {
  return Buffer.from(packet.subarray(2, 10)).reverse().toString('hex').toUpperCase();
}

export function decodePublicKey(value) {
  const lines = decodeLines(value, 'public key', 2);
  const packet = decodeBase64(lines[1], 'public key packet');
  if (packet.length !== 42 || packet.subarray(0, 2).toString('ascii') !== 'Ed') {
    throw new Error('Invalid Minisign public key packet');
  }
  return packet;
}

export function assertReleaseKey(value) {
  const packet = decodePublicKey(value);
  if (createHash('sha256').update(packet).digest('hex') !== RELEASE_KEY_SHA256 ||
      keyId(packet) !== RELEASE_KEY_ID) {
    throw new Error('Updater configuration does not match the pinned release public key');
  }
  return packet;
}

function publicKeyObject(packet) {
  return createPublicKey({
    key: Buffer.concat([Buffer.from('302a300506032b6570032100', 'hex'), packet.subarray(10)]),
    type: 'spki', format: 'der',
  });
}

function requireFile(path) {
  let stat;
  try { stat = lstatSync(path); } catch (error) {
    if (error.code === 'ENOENT') throw new Error(`Missing updater artifact: ${path}`);
    throw error;
  }
  if (!stat.isFile() || stat.size === 0) throw new Error(`Not a nonempty regular file: ${path}`);
  return stat;
}

// The Tauri CLI uses Minisign's prehashed ED mode. Reject unsupported modes
// instead of guessing a format. Also verify the trusted-comment signature.
export async function verifyUpdaterArtifact(artifact, signaturePath, publicKeyPacket) {
  requireFile(artifact);
  const signatureStat = requireFile(signaturePath);
  if (signatureStat.size > 16 * 1024) throw new Error('Updater signature exceeds safe size');
  const lines = decodeLines(readFileSync(signaturePath, 'utf8'), 'signature', 4);
  const packet = decodeBase64(lines[1], 'signature packet');
  const prefix = 'trusted comment: ';
  if (packet.length !== 74 || packet.subarray(0, 2).toString('ascii') !== 'ED' ||
      !lines[2].startsWith(prefix)) {
    throw new Error('Unsupported or malformed Minisign signature');
  }
  if (!packet.subarray(2, 10).equals(publicKeyPacket.subarray(2, 10))) {
    throw new Error(`Updater signature key ID ${keyId(packet)} does not match expected ${keyId(publicKeyPacket)}`);
  }
  const globalSignature = decodeBase64(lines[3], 'trusted-comment signature');
  if (globalSignature.length !== 64) throw new Error('Invalid trusted-comment signature length');
  const publicKey = publicKeyObject(publicKeyPacket);
  const signature = packet.subarray(10);
  if (!verify(null, Buffer.concat([signature, Buffer.from(lines[2].slice(prefix.length), 'utf8')]),
      publicKey, globalSignature)) {
    throw new Error('Updater trusted-comment signature verification failed');
  }
  const digest = createHash('blake2b512');
  for await (const chunk of createReadStream(artifact)) digest.update(chunk);
  if (!verify(null, digest.digest(), publicKey, signature)) {
    throw new Error('Updater archive signature verification failed');
  }
  return keyId(packet);
}

// No user-supplied trust root for release verification.
export function loadReleaseKey(root) {
  const config = JSON.parse(readFileSync(resolve(root, 'src-tauri/tauri.conf.json'), 'utf8'));
  if (config.bundle?.createUpdaterArtifacts !== true) throw new Error('Release updater artifacts are disabled');
  return assertReleaseKey(config.plugins?.updater?.pubkey);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    if (process.argv.length !== 3) throw new Error('Usage: node scripts/verify-updater-artifact.mjs <updater-archive>');
    const root = fileURLToPath(new URL('../', import.meta.url));
    const artifact = resolve(process.argv[2]);
    const id = await verifyUpdaterArtifact(artifact, artifact + '.sig', loadReleaseKey(root));
    console.log(`Updater archive signature verified with pinned release key ${id}`);
  } catch (error) {
    console.error(`Updater verification refused: ${error.message}`);
    process.exitCode = 1;
  }
}
