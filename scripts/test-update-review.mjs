// node --experimental-strip-types --test scripts/test-update-review.mjs
// All updater operations are injected fakes. No Tauri IPC or network calls.
import test from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import * as Vue from 'vue'
import { compile } from '@vue/compiler-dom'
import { parse } from '@vue/compiler-sfc'
import { renderToString } from '@vue/server-renderer'
import {
  createUpdateController,
  createUpdateState,
  displayUpdateNotes,
} from '../src/services/updateController.ts'

function fixture({ notes = '修复 A\n新增 B', version = '0.1.2', failInstall = false, failRelaunch = false } = {}) {
  const calls = { checks: 0, downloads: 0, closes: 0, relaunches: 0 }
  const candidate = {
    currentVersion: '0.1.1',
    version,
    body: notes,
    async close() { calls.closes++ },
    async downloadAndInstall(onEvent) {
      calls.downloads++
      if (failInstall) throw new Error('签名验证失败')
      onEvent({ event: 'Started', data: { contentLength: 20 } })
      onEvent({ event: 'Progress', data: { chunkLength: 20 } })
      onEvent({ event: 'Finished' })
    },
  }
  const state = createUpdateState()
  const adapter = {
    available: () => true,
    async check() { calls.checks++; return candidate },
    async relaunch() {
      calls.relaunches++
      if (failRelaunch) throw new Error('restart failed')
    },
  }
  return { state, adapter, candidate, calls, controller: createUpdateController(state, adapter) }
}

test('startup metadata check only; opening, reading and dismissing never installs', async () => {
  const { state, calls, controller } = fixture()
  assert.equal(await controller.checkForUpdates(false), true)
  assert.equal(state.status, 'available')
  assert.equal(state.reviewId, null)
  assert.equal(await controller.confirmUpdate(null), false)
  assert.equal(await controller.confirmUpdate(1), false)
  assert.equal(controller.openUpdateReview(), true)
  assert.equal(state.currentVersion, '0.1.1')
  assert.equal(state.availableVersion, '0.1.2')
  assert.equal(state.notes, '修复 A\n新增 B')
  const firstToken = state.reviewId
  controller.dismissUpdate()
  assert.equal(state.dismissed, true)
  assert.equal(state.reviewId, null)
  assert.equal(await controller.confirmUpdate(firstToken), false)
  controller.openUpdateReview()
  assert.notEqual(state.reviewId, firstToken)
  assert.equal(await controller.confirmUpdate(firstToken), false)
  assert.deepEqual(calls, { checks: 1, downloads: 0, closes: 0, relaunches: 0 })
})

test('manual check opens notes; confirm the exact review once before signed installation', async () => {
  const { state, calls, controller } = fixture()
  assert.equal(await controller.checkForUpdates(true), true)
  const reviewedId = state.reviewId
  assert.notEqual(reviewedId, null)
  assert.equal(calls.downloads, 0)
  const installation = controller.confirmUpdate(reviewedId)
  assert.equal(await controller.confirmUpdate(reviewedId), false)
  assert.equal(await installation, true)
  assert.equal(state.reviewId, null)
  assert.equal(state.status, 'installing')
  assert.equal(state.downloadedBytes, 20)
  assert.equal(calls.downloads, 1)
  assert.equal(calls.relaunches, 1)
  assert.equal(calls.closes, 1)
})

test('manual request joins in-flight silent check and does not allow a delayed duplicate startup check', async () => {
  const { state, candidate, calls, adapter } = fixture()
  let release
  adapter.check = () => {
    calls.checks++
    return new Promise(resolve => { release = resolve })
  }
  const controller = createUpdateController(state, adapter)
  const background = controller.checkForUpdates(false)
  const manual = controller.checkForUpdates(true)
  assert.equal(background, manual)
  await new Promise(resolve => setImmediate(resolve))
  release(candidate)
  assert.equal(await manual, true)
  assert.notEqual(state.reviewId, null)
  const token = state.reviewId
  assert.equal(await controller.checkForUpdates(false), true)
  assert.equal(state.reviewId, token)
  assert.equal(calls.checks, 1)
  assert.equal(calls.downloads, 0)
})

test('new check invalidates the old review and closes old metadata; errors cannot install stale resources', async () => {
  const { state, adapter, candidate, calls } = fixture()
  const controller = createUpdateController(state, adapter)
  assert.equal(await controller.checkForUpdates(true), true)
  const oldToken = state.reviewId
  adapter.check = async () => ({ ...candidate, version: '0.1.3', body: '新说明' })
  assert.equal(await controller.checkForUpdates(true), true)
  assert.equal(state.availableVersion, '0.1.3')
  assert.equal(state.notes, '新说明')
  assert.equal(calls.closes, 1)
  assert.equal(await controller.confirmUpdate(oldToken), false)
  const latestToken = state.reviewId
  adapter.check = async () => { throw Error('网络不可用') }
  assert.equal(await controller.checkForUpdates(true), false)
  assert.equal(state.status, 'error')
  assert.equal(state.reviewId, null)
  assert.equal(state.availableVersion, '')
  assert.equal(state.notes, '')
  assert.equal(await controller.confirmUpdate(latestToken), false)
  assert.equal(calls.downloads, 0)
  assert.equal(calls.relaunches, 0)
})

test('signature/install error is recoverable but cannot relaunch or reapply stale update', async () => {
  const { state, calls, controller } = fixture({ failInstall: true })
  await controller.checkForUpdates(true)
  const token = state.reviewId
  assert.equal(await controller.confirmUpdate(token), false)
  assert.equal(state.status, 'error')
  assert.equal(state.error, '签名验证失败')
  assert.equal(calls.relaunches, 0)
  assert.equal(await controller.confirmUpdate(token), false)
  assert.equal(calls.downloads, 1)
})

test('relaunch failure clearly distinguishes completed installation requiring manual restart', async () => {
  const { state, calls, controller } = fixture({ failRelaunch: true })
  await controller.checkForUpdates(true)
  assert.equal(await controller.confirmUpdate(state.reviewId), false)
  assert.match(state.error, /请手动重启/)
  assert.equal(calls.downloads, 1)
  assert.equal(calls.relaunches, 1)
})

test('no available update or notes: clear state and disclose missing release notes', async () => {
  const { state, adapter } = fixture({ notes: '\r\n ' })
  const controller = createUpdateController(state, adapter)
  await controller.checkForUpdates(true)
  assert.equal(displayUpdateNotes(state.notes), '发布者未提供更新说明。')
  const old = state.reviewId
  adapter.check = async () => null
  assert.equal(await controller.checkForUpdates(true), false)
  assert.equal(state.status, 'idle')
  assert.equal(state.reviewId, null)
  assert.equal(state.error, '当前已经是最新版本')
  assert.equal(await controller.confirmUpdate(old), false)
})

test('actual Vue notice template renders reviewed versions and all notes as escaped plain text', async () => {
  const source = readFileSync(new URL('../src/components/UpdateNotice.vue', import.meta.url), 'utf8')
  const { descriptor } = parse(source)
  const { code } = compile(descriptor.template.content, { mode: 'function', prefixIdentifiers: true })
  const render = new Function('Vue', code)(Vue)
  const rawNotes = '第一行\n<img src=x onerror=alert(1)>\n第三行\n第四行\nhttps://example.invalid'
  const state = { ...createUpdateState(), status: 'available', reviewId: 2,
    currentVersion: '0.1.1', availableVersion: '0.1.2', notes: rawNotes }
  const context = {
    visible: false, appUpdate: state, displayUpdateNotes,
    dismissUpdate() {}, confirmUpdate() {}, openUpdateReview() {},
  }
  const markup = await renderToString(Vue.createSSRApp({ data: () => context, render }))
  assert.match(markup, /<dialog/)
  assert.match(markup, /新版本 0\.1\.2/)
  assert.match(markup, /当前版本 0\.1\.1/)
  assert.ok(markup.includes('第一行\n&lt;img src=x onerror=alert(1)&gt;\n第三行\n第四行\nhttps://example.invalid'))
  assert.doesNotMatch(markup, /<img|<a href|<script/)
  assert.match(markup, /稍后/)
  assert.match(markup, /下载并更新/)
  assert.match(source, /white-space:\s*pre-wrap/)
  assert.match(source, /@click="confirmUpdate\(appUpdate\.reviewId\)"/)
  const app = readFileSync(new URL('../src/App.vue', import.meta.url), 'utf8')
  assert.doesNotMatch(app, /confirmUpdate\(|downloadAndInstall\(|installAvailableUpdate\(/)
  // The redesigned single version/account entry navigates to Account, where
  // the manual check opens the same review dialog instead of installing.
  assert.match(app, /@click="openAccount"/)
  assert.match(app, /router\.push\('\/account'\)/)
  const account = readFileSync(new URL('../src/views/Account.vue', import.meta.url), 'utf8')
  assert.match(account, /@click="checkForUpdates\(true\)"/)
  assert.doesNotMatch(account, /confirmUpdate\(|downloadAndInstall\(|installAvailableUpdate\(/)
})
