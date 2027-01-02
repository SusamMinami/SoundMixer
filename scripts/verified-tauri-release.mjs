// tauri-action invokes this wrapper instead of the raw CLI. It returns success
// only after the new archive is signed by the pinned public trust root, BEFORE
// tauri-action discovers/uploads release assets or constructs latest.json.
import { spawnSync } from 'node:child_process';
import { existsSync, lstatSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { loadReleaseKey, verifyUpdaterArtifact } from './verify-updater-artifact.mjs';

export async function buildVerifiedRelease(root, args, launch) {
  if (args.length !== 3 || args[0] !== 'build' || args[1] !== '--target' ||
      args[2] !== 'aarch64-apple-darwin') {
    throw new Error('Only the configured Apple Silicon macOS release build is supported');
  }
  const publicKey = loadReleaseKey(root);
  const overlayPath = resolve(root, 'src-tauri/tauri.macos.conf.json');
  if (existsSync(overlayPath)) {
    const overlay = JSON.parse(readFileSync(overlayPath, 'utf8'));
    // Platform config is free to adjust the UI; prevent a merge-patch from
    // replacing or nulling the official plugin configuration/trust root.
    if (Object.hasOwn(overlay, 'plugins')) throw new Error('macOS platform config must not override the pinned release public key/plugins');
    if (overlay.bundle === null || (overlay.bundle?.createUpdaterArtifacts !== undefined && overlay.bundle.createUpdaterArtifacts !== true)) {
      throw new Error('macOS platform config disables release updater artifacts');
    }
    // The expected artifact basename must remain the same as the base config.
    if (overlay.productName !== undefined) throw new Error('macOS release product name override is unsupported');
  }
  const config = JSON.parse(readFileSync(resolve(root, 'src-tauri/tauri.conf.json'), 'utf8'));
  const name = config.productName;
  if (typeof name !== 'string' || !name || /[/\\]/.test(name) || name === '.' || name === '..') {
    throw new Error('Unexpected release product name');
  }
  const artifact = resolve(root, 'src-tauri/target/aarch64-apple-darwin/release/bundle/macos', name + '.app.tar.gz');
  const signature = artifact + '.sig';
  // Never accept an archive left by an earlier build, even with a valid signature.
  if (existsSync(artifact) || existsSync(signature)) throw new Error('Stale updater outputs; use a fresh release build directory');
  const result = await launch(args);
  if (result !== 0) throw new Error('Tauri release build failed');
  const id = await verifyUpdaterArtifact(artifact, signature, publicKey);
  return id;
}


// Independent platform signing and integrity checks, in addition to the
// updater signature above. Fail before tauri-action can upload any asset.
export function verifyMacOSReleaseAssets(root, run) {
  const config = JSON.parse(readFileSync(resolve(root, 'src-tauri/tauri.conf.json'), 'utf8'));
  const base = resolve(root, 'src-tauri/target/aarch64-apple-darwin/release/bundle');
  const app = resolve(base, 'macos', config.productName + '.app');
  const dmg = resolve(base, 'dmg', config.productName + '_' + config.version + '_aarch64.dmg');
  if (!lstatSync(app).isDirectory()) throw new Error('Missing release application bundle');
  const dmgStat = lstatSync(dmg);
  if (!dmgStat.isFile() || dmgStat.size === 0) throw new Error('Missing release DMG');
  const developerId = 'anchor apple generic and certificate 1[field.1.2.840.113635.100.6.2.6] exists and certificate leaf[field.1.2.840.113635.100.6.1.13] exists';
  const verify = (command, args, label) => {
    if (run(command, args) !== 0) throw new Error(label + ' failed');
  };
  verify('lipo', ['-verify_arch', 'arm64', resolve(app, 'Contents/MacOS/tuning-expert')], 'Apple Silicon binary architecture');
  verify('codesign', ['--verify', '--deep', '--strict', app], 'Application code signature');
  verify('codesign', ['--verify', '-R', developerId, app], 'Application Developer ID identity');
  verify('xcrun', ['stapler', 'validate', app], 'Application notarization staple');
  verify('hdiutil', ['verify', dmg], 'DMG integrity check');
  verify('codesign', ['--verify', '--strict', dmg], 'DMG code signature');
  verify('codesign', ['--verify', '-R', developerId, dmg], 'DMG Developer ID identity');
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    if (process.env.CARGO_TARGET_DIR) {
      throw new Error('Release wrapper requires the standard clean Cargo target directory');
    }
    const root = fileURLToPath(new URL('../', import.meta.url));
    const id = await buildVerifiedRelease(root, process.argv.slice(2), (args) => {
      // The existing CI environment supplies its formal signing credential to
      // Tauri directly. This wrapper never reads or prints any secret.
      const result = spawnSync('npm', ['run', 'tauri', '--', ...args], {
        cwd: root, stdio: 'inherit',
      });
      if (result.error) throw result.error;
      return result.status;
    });
    verifyMacOSReleaseAssets(root, (command, args) => {
      // Do not emit certificate identity or any signing diagnostics containing
      // local account details into public action logs.
      const result = spawnSync(command, args, { cwd: root, stdio: 'ignore' });
      if (result.error) throw result.error;
      return result.status;
    });
    console.log(`Release updater archive verified with pinned key ${id}; app/DMG Developer ID, app notarization, DMG integrity verified. Release upload may proceed.`);
  } catch (error) {
    console.error(`Release blocked before upload: ${error.message}`);
    process.exitCode = 1;
  }
}
