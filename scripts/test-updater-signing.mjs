import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createHash, generateKeyPairSync, sign } from 'node:crypto';
import { mkdtempSync, mkdirSync, readFileSync, writeFileSync, rmSync, existsSync, readdirSync, copyFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { spawnSync } from 'node:child_process';
import { assertReleaseKey, loadReleaseKey, decodePublicKey, verifyUpdaterArtifact, RELEASE_KEY_ID } from './verify-updater-artifact.mjs';
import { buildVerifiedRelease, verifyMacOSReleaseAssets } from './verified-tauri-release.mjs';

const root = fileURLToPath(new URL('../', import.meta.url));
const config = JSON.parse(readFileSync(join(root, 'src-tauri/tauri.conf.json'), 'utf8'));
const wrap = (s) => Buffer.from(s, 'utf8').toString('base64');

// Ephemeral synthetic fixtures only; no real signing credential or repository
// key file is read or created by these tests.
function fixture(id = Buffer.from('0807060504030201', 'hex')) {
  const { publicKey, privateKey } = generateKeyPairSync('ed25519');
  const packet = Buffer.concat([Buffer.from('Ed'), id, publicKey.export({format:'der',type:'spki'}).subarray(-32)]);
  const publicText = wrap('untrusted comment: synthetic\n' + packet.toString('base64') + '\n');
  function signature(bytes, { fakeId = id, comment = 'timestamp:0\tfile:synthetic' } = {}) {
    const sig = sign(null, createHash('blake2b512').update(bytes).digest(), privateKey);
    const global = sign(null, Buffer.concat([sig, Buffer.from(comment)]), privateKey);
    const sigPacket = Buffer.concat([Buffer.from('ED'),fakeId,sig]);
    return wrap('untrusted comment: synthetic\n' + sigPacket.toString('base64') + '\ntrusted comment: ' + comment + '\n' + global.toString('base64') + '\n');
  }
  return { packet, publicText, signature };
}

function sandbox(t) {
  const dir = mkdtempSync(join(tmpdir(),'soundmixer-updater-'));
  t.after(() => rmSync(dir, {recursive:true, force:true}));
  return dir;
}
const content = Buffer.from('synthetic updater data');
function pair(dir, signature, payload = content) {
  const artifact = join(dir,'test.app.tar.gz');
  writeFileSync(artifact,payload);
  writeFileSync(artifact+'.sig',signature);
  return artifact;
}

test('repository trust root is pinned, alternate public key rejected', () => {
  const release = loadReleaseKey(root);
  assert.equal(Buffer.from(release.subarray(2,10)).reverse().toString('hex').toUpperCase(),RELEASE_KEY_ID);
  assert.throws(() => assertReleaseKey(fixture().publicText),/pinned release public key/);
  const spoof = fixture(release.subarray(2,10));
  assert.throws(() => assertReleaseKey(spoof.publicText),/pinned release public key/);
});

test('CI workflow invokes verified release wrapper with existing formal secret names', () => {
  const workflow = readFileSync(join(root, '.github/workflows/release-macos.yml'), 'utf8');
  assert.match(workflow, /tauriScript:\s+node scripts\/verified-tauri-release\.mjs/);
  assert.match(workflow, /args:\s+--target aarch64-apple-darwin/);
  assert.ok(workflow.includes('TAURI_SIGNING_PRIVATE_KEY: ${{ secrets.TAURI_SIGNING_PRIVATE_KEY }}'));
  assert.ok(workflow.includes('TAURI_SIGNING_PRIVATE_KEY_PASSWORD: ${{ secrets.TAURI_SIGNING_PRIVATE_KEY_PASSWORD }}'));
});

test('same-version existing release or draft blocks publish, wrong tag rejected', async () => {
  const workflow = readFileSync(join(root, '.github/workflows/release-macos.yml'), 'utf8');
  const guard = workflow.match(/name: Refuse an existing release for this version[\s\S]+?script: \|\n([\s\S]+?)(?=\n      - uses:)/);
  assert.ok(guard);
  const run = new (Object.getPrototypeOf(async function(){}).constructor)(
    'require', 'github', 'context', 'core', guard[1]
  );
  const tag = 'v' + config.version;
  async function scenario(ref, releases) {
    const failures = [];
    let queried = 0;
    await run(() => ({readFileSync: () => JSON.stringify(config)}), {
      paginate: async () => { queried++; return releases; },
      rest: {repos: {listReleases: () => {}}}
    }, {ref,repo:{owner:'synthetic',repo:'test'}}, {
      setFailed: message => failures.push(message)
    });
    return {failures,queried};
  }
  for (const draft of [true,false]) {
    const result = await scenario('refs/tags/' + tag,[{tag_name:tag,draft}]);
    assert.match(result.failures[0],/refusing to overwrite/);
    assert.equal(result.queried,1);
  }
  const wrong = await scenario('refs/tags/v999.0.0',[]);
  assert.match(wrong.failures[0],/version differ/);
  assert.equal(wrong.queried,0);
  assert.deepEqual(await scenario('refs/tags/' + tag,[{tag_name:'v0.0.1',draft:true}]),{failures:[],queried:1});
});

test('valid synthetic prehashed Minisign archive and trusted comment verify', async t => {
  const f=fixture();
  const artifact=pair(sandbox(t),f.signature(content));
  assert.equal(await verifyUpdaterArtifact(artifact,artifact+'.sig',decodePublicKey(f.publicText)),'0102030405060708');
});

test('wrong key ID fails, even with syntactically valid signature', async t => {
  const f=fixture();
  const other=fixture(Buffer.from('1111111111111111','hex'));
  const artifact=pair(sandbox(t),other.signature(content));
  await assert.rejects(verifyUpdaterArtifact(artifact,artifact+'.sig',f.packet),/key ID.*does not match/);
});

test('matching key ID alone is insufficient: fake signer fails verification', async t => {
  const f=fixture();
  const other=fixture(f.packet.subarray(2,10));
  const artifact=pair(sandbox(t),other.signature(content));
  await assert.rejects(verifyUpdaterArtifact(artifact,artifact+'.sig',f.packet),/trusted-comment signature verification failed/);
});

test('modified payload fails cryptographic verification', async t => {
  const f=fixture();
  const artifact=pair(sandbox(t),f.signature(content),Buffer.from('tampered updater bytes'));
  await assert.rejects(verifyUpdaterArtifact(artifact,artifact+'.sig',f.packet),/archive signature verification failed/);
});

test('modified trusted comment fails cryptographic verification', async t => {
  const f=fixture();
  const s=Buffer.from(f.signature(content),'base64').toString('utf8').replace('timestamp:0','timestamp:1');
  const artifact=pair(sandbox(t),wrap(s));
  await assert.rejects(verifyUpdaterArtifact(artifact,artifact+'.sig',f.packet),/trusted-comment signature verification failed/);
});

test('missing signature, missing archive, malformed and empty signatures fail closed', async t => {
  const f=fixture(), dir=sandbox(t);
  const artifact=join(dir,'missing.app.tar.gz');
  await assert.rejects(verifyUpdaterArtifact(artifact,artifact+'.sig',f.packet),/Missing updater artifact/);
  writeFileSync(artifact, content);
  await assert.rejects(verifyUpdaterArtifact(artifact,artifact+'.sig',f.packet),/Missing updater artifact/);
  writeFileSync(artifact+'.sig','bad');
  await assert.rejects(verifyUpdaterArtifact(artifact,artifact+'.sig',f.packet),/Invalid base64/);
  writeFileSync(artifact+'.sig','');
  await assert.rejects(verifyUpdaterArtifact(artifact,artifact+'.sig',f.packet),/nonempty regular file/);
});

function fakeRelease(t) {
  const dir=sandbox(t);
  const dist=join(dir,'src-tauri/target/aarch64-apple-darwin/release/bundle/macos');
  mkdirSync(dist,{recursive:true});
  writeFileSync(join(dir,'src-tauri/tauri.conf.json'),JSON.stringify(config));
  return {dir,artifact:join(dist,config.productName+'.app.tar.gz')};
}
const args=['build','--target','aarch64-apple-darwin'];

test('release wrapper refuses stale archive/signature, unsupported arguments, and changed trust root before build',async t=>{
  const {dir,artifact}=fakeRelease(t);
  let invoked=0;
  const launch=()=>{invoked++;return 0;};
  await assert.rejects(buildVerifiedRelease(dir,['build','--debug'],launch),/Only the configured Apple Silicon/);
  writeFileSync(artifact+'.sig','stale');
  await assert.rejects(buildVerifiedRelease(dir,args,launch),/Stale updater outputs/);
  writeFileSync(join(dir,'src-tauri/tauri.conf.json'),JSON.stringify({...config,plugins:{updater:{pubkey:fixture().publicText}}}));
  await assert.rejects(buildVerifiedRelease(dir,args,launch),/pinned release public key/);
  assert.equal(invoked,0);
});

test('release wrapper refuses a successful CLI build without signed artifacts',async t=>{
  const {dir}=fakeRelease(t);
  await assert.rejects(buildVerifiedRelease(dir,args,()=>0),/Missing updater artifact/);
});

test('release wrapper refuses output signed by an obsolete different key',async t=>{
  const {dir,artifact}=fakeRelease(t);
  const old=fixture(Buffer.from('dce2573371a71a49','hex'));
  await assert.rejects(buildVerifiedRelease(dir,args,()=>{
    writeFileSync(artifact,content);
    writeFileSync(artifact+'.sig',old.signature(content));
    return 0;
  }),/key ID 491AA7713357E2DC does not match expected 19BC6C94B70C8CE1/);
});

test('release wrapper refuses build failure and macOS config override',async t=>{
  const {dir}=fakeRelease(t);
  await assert.rejects(buildVerifiedRelease(dir,args,()=>1),/Tauri release build failed/);
  writeFileSync(join(dir,'src-tauri/tauri.macos.conf.json'),JSON.stringify({plugins:{updater:{pubkey:fixture().publicText}}}));
  await assert.rejects(buildVerifiedRelease(dir,args,()=>{throw Error('unexpected launch')}),/pinned release public key/);
  writeFileSync(join(dir,'src-tauri/tauri.macos.conf.json'),JSON.stringify({plugins:null}));
  await assert.rejects(buildVerifiedRelease(dir,args,()=>{throw Error('unexpected launch')}),/pinned release public key/);
});

test('platform release verification requires app, DMG, Developer ID, notarization and integrity', t => {
  const {dir} = fakeRelease(t);
  const base=join(dir,'src-tauri/target/aarch64-apple-darwin/release/bundle');
  mkdirSync(join(base,'macos',config.productName+'.app'));
  assert.throws(() => verifyMacOSReleaseAssets(dir,()=>0),/ENOENT/);
  mkdirSync(join(base,'dmg'));
  const dmg=join(base,'dmg',config.productName+'_'+config.version+'_aarch64.dmg');
  writeFileSync(dmg,'synthetic dmg');
  const calls=[];
  verifyMacOSReleaseAssets(dir,(cmd,args)=>{calls.push([cmd,args]);return 0;});
  assert.deepEqual(calls.map(x=>x[0]),['lipo','codesign','codesign','xcrun','hdiutil','codesign','codesign']);
  assert.ok(calls[2][1][2].includes('certificate leaf'));
  for (let fail=0;fail<calls.length;fail++) {
    let count=0;
    assert.throws(() => verifyMacOSReleaseAssets(dir,()=> count++ === fail ? 1 : 0),/failed/);
    assert.equal(count,fail+1);
  }
});

test('local manual test and authenticated entrypoints both avoid updater signing and revise stale outputs',t=>{
  const dir=sandbox(t);
  const scripts=join(dir,'scripts'), bin=join(dir,'bin');
  const base=join(dir,'src-tauri/target/debug/bundle/macos');
  for(const path of [scripts,bin,base,join(dir,'.tooling/license-keys')]) mkdirSync(path,{recursive:true});
  for(const name of ['build-macos-test.sh','build-macos-authenticated.sh','build-macos-manual-bundle.sh']) copyFileSync(join(root,'scripts',name),join(scripts,name));
  writeFileSync(join(dir,'.tooling/license-keys/license-public.base64url'),'synthetic-public');
  const archive=join(base,'调音专家.app.tar.gz');
  writeFileSync(archive,'old archive');writeFileSync(archive+'.sig','old signature');
  const log=join(dir,'stub.log');
  writeFileSync(join(bin,'npm'), [
    '#!/bin/sh','set -eu','[ "$#" -eq 9 ]',
    '[ "$1" = run ] && [ "$2" = tauri ] && [ "$3" = -- ] && [ "$4" = build ] && [ "$5" = --debug ] && [ "$6" = --bundles ] && [ "$7" = app ] && [ "$8" = --config ]',
    "[ \"$9\" = '{\"bundle\":{\"createUpdaterArtifacts\":false}}' ]",
    '[ "${TAURI_SIGNING_PRIVATE_KEY+x}" != x ] && [ "${TAURI_SIGNING_PRIVATE_KEY_PASSWORD+x}" != x ]',
    '[ "${APPLE_SIGNING_IDENTITY:-}" = "-" ]',
    'mkdir -p "./src-tauri/target/debug/bundle/macos/调音专家.app"',
    'printf "build passed\\n" >> "$STUB_LOG"',''
  ].join('\n'),{mode:0o755});
  writeFileSync(join(bin,'codesign'),[
    '#!/bin/sh','set -eu','[ "$1" = --verify ] && [ "$2" = --deep ] && [ "$3" = --strict ]',
    'printf "code signing verified\\n" >> "$STUB_LOG"',''
  ].join('\n'),{mode:0o755});
  const env={PATH:bin+':/usr/bin:/bin',HOME:dir,STUB_LOG:log,TAURI_SIGNING_PRIVATE_KEY:'synthetic-must-not-forward',TAURI_SIGNING_PRIVATE_KEY_PASSWORD:'synthetic-must-not-forward'};
  for(const name of ['build-macos-test.sh','build-macos-authenticated.sh']){
    const result=spawnSync('/bin/sh',[join(scripts,name)],{env,encoding:'utf8'});
    assert.equal(result.status,0,result.stderr);
    assert.match(result.stdout,/Manual-only macOS app/);
    assert.equal(existsSync(archive),false);
    assert.equal(existsSync(archive+'.sig'),false);
  }
  const preserved=readdirSync(join(dir,'src-tauri/target/debug')).filter(n=>n.startsWith('legacy-updater.'));
  assert.equal(preserved.length,1);
  assert.equal(readFileSync(join(dir,'src-tauri/target/debug',preserved[0],'调音专家.app.tar.gz'),'utf8'),'old archive');
  assert.equal(readFileSync(join(dir,'src-tauri/target/debug',preserved[0],'调音专家.app.tar.gz.sig'),'utf8'),'old signature');
  assert.equal(readFileSync(log,'utf8'),'build passed\ncode signing verified\nbuild passed\ncode signing verified\n');
});
