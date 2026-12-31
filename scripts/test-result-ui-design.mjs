// Offline regression for the real /complete UI, seeded with synthetic calibration data.
// Set PLAYWRIGHT_CORE and SOUNDMIXER_MOCK_TAURI to the existing browser acceptance tooling.
// Never connects to audio hardware, system EQ, or the external network.
import assert from 'node:assert/strict'
import { existsSync, mkdirSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'
import { tmpdir } from 'node:os'
import { createServer } from 'vite'
import vue from '@vitejs/plugin-vue'

const root = fileURLToPath(new URL('../', import.meta.url))
const playwright = process.env.PLAYWRIGHT_CORE || join(root, 'node_modules/playwright-core/index.mjs')
const mock = process.env.SOUNDMIXER_MOCK_TAURI || join(root, 'scripts/fixtures/mock-tauri-ui.js')
assert(existsSync(playwright), 'Set PLAYWRIGHT_CORE to the local playwright-core entry')
assert(existsSync(mock), 'Set SOUNDMIXER_MOCK_TAURI to an isolated fake Tauri fixture')
const output = process.env.RESULT_UI_SHOTS || join(tmpdir(), 'soundmixer-result-ui-design')
mkdirSync(output, { recursive: true })
const port = Number(process.env.RESULT_UI_PORT || 43246)
const baseUrl = `http://127.0.0.1:${port}`
const server = await createServer({
  configFile: false,
  root,
  cacheDir: join(output, 'vite-cache'),
  plugins: [vue()],
  server: { host: '127.0.0.1', port, strictPort: true },
  logLevel: 'error',
})

async function launchRealChrome() {
  const { chromium } = await import(pathToFileURL(playwright).href)
  return chromium.launch({
    channel: process.env.PLAYWRIGHT_CHANNEL || 'chrome',
    headless: true,
    args: ['--enable-unsafe-swiftshader', '--force-device-scale-factor=1'],
  })
}

async function newAppPage(browser, { baseUrl, width, height, reducedMotion }) {
  const context = await browser.newContext({
    viewport: { width, height },
    deviceScaleFactor: 1,
    locale: 'zh-CN',
    colorScheme: 'light',
    reducedMotion,
  })
  const page = await context.newPage()
  page.setDefaultTimeout(15000)
  await page.addInitScript({ path: mock })
  const diagnostics = { pageErrors: [], consoleErrors: [] }
  const networkAudit = { externalRequests: [], externalWebSockets: [] }
  page.on('pageerror', error => diagnostics.pageErrors.push(error.message))
  page.on('console', message => { if (message.type() === 'error') diagnostics.consoleErrors.push(message.text()) })
  page.on('request', request => {
    const url = new URL(request.url())
    if (/^https?:$/.test(url.protocol) && url.origin !== baseUrl) networkAudit.externalRequests.push(request.url())
  })
  page.on('websocket', socket => {
    if (new URL(socket.url()).host !== new URL(baseUrl).host) networkAudit.externalWebSockets.push(socket.url())
  })
  return { page, context, diagnostics, networkAudit }
}

async function blockExternalNetwork(page, baseUrl) {
  await page.route(/^https?:\/\//, route => (
    new URL(route.request().url()).origin === baseUrl ? route.continue() : route.abort('blockedbyclient')
  ))
}

function assertNoDiagnostics(diagnostics, label) {
  assert.deepEqual(diagnostics, { pageErrors: [], consoleErrors: [] }, label)
}

async function gotoDashboard(page, baseUrl) {
  await page.goto(`${baseUrl}/?resetMock=1#/`, { waitUntil: 'domcontentloaded' })
  await page.locator('#welcome-profile').waitFor({ state: 'visible' })
  await page.waitForFunction(() => {
    const select = document.querySelector('#welcome-profile')
    const output = document.querySelector('#welcome-output')
    return select instanceof HTMLSelectElement
      && select.dataset.smSelectEnhanced === 'true'
      && [...select.options].some(option => option.value.length > 0)
      && output?.value
  })
}

async function chooseSelectValue(page, selector, value) {
  const select = page.locator(selector)
  const option = await select.evaluate((element, nextValue) => {
    const next = [...element.options].find(option => option.value === nextValue)
    return next ? { label: next.label || next.textContent.trim(), disabled: next.disabled } : null
  }, value)
  assert(option && !option.disabled, `Cannot choose ${selector}=${value}`)
  if (await select.inputValue() === value) return
  await select.click()
  const popup = page.locator('.sm-select-popup:not(.is-measuring)')
  await popup.getByRole('option', { name: option.label, exact: true }).click()
  await popup.waitFor({ state: 'detached' })
  assert.equal(await select.inputValue(), value)
}

async function openProfile(page, baseUrl) {
  await gotoDashboard(page, baseUrl)
  const id = await page.locator('#welcome-profile').evaluate(element =>
    [...element.options].find(option => option.value)?.value)
  assert(id, 'Fixture needs at least one saved profile')
  await chooseSelectValue(page, '#welcome-profile', id)
  await page.getByRole('button', { name: '调整方案', exact: true }).click()
  await page.locator('.equalizer-component canvas').waitFor({ state: 'visible' })
  await page.waitForFunction(() => document.querySelectorAll('.route-frame').length === 1)
}

let browser
const report = { assertions: [], screenshots: [] }
const check = (condition, description) => { assert.ok(condition, description); report.assertions.push(description) }
async function screenshot(page, name) {
  await page.mouse.move(1, 1)
  await page.waitForTimeout(160)
  const file = join(output, name + '.png')
  await page.screenshot({ path: file, animations: 'disabled', caret: 'hide' })
  report.screenshots.push(file)
}
async function draft(page) {
  await gotoDashboard(page, baseUrl)
  // Seed synthetic correction into the real app store before entering actual route.
  // No audio, no system writes. Existing mock returns deterministic curves.
  await page.evaluate(async () => {
    const t = await import('/src/stores/tuning.ts')
    window.__resultFixtureStore = t
    const state = window.__acceptance.snapshot()
    const profile = state.profiles[0]
    t.calibrationResult.value = structuredClone(profile.correction)
    t.loadedProfileId.value = null
    t.loadedProfileName.value = ''
    t.config.outputDeviceId = profile.output_device_id
    t.config.deviceType = profile.device_type
    t.config.listeningMode = profile.listening_mode
    t.verificationResults.value = []
    location.hash = '#/complete'
  })
  await page.locator('#response-panel').waitFor({ state: 'visible' })
  await page.waitForFunction(() => document.querySelectorAll('.route-frame').length === 1)
  await page.locator('.compact-comparison').waitFor({ state: 'visible' })
  await page.waitForFunction(() => document.querySelector('.response-chart canvas')?.clientHeight > 180)
  await page.evaluate(() => document.fonts.ready)
  await page.waitForTimeout(250)
}
async function metrics(page) {
  return page.evaluate(() => {
    const rows = [...document.querySelectorAll('.comparison-row')].map(row => {
      const box = row.querySelector('.comparison-track').getBoundingClientRect()
      const fill = row.querySelector('.comparison-fill')?.getBoundingClientRect()
      return {
        label: row.querySelector('span').innerText,
        text: row.querySelector('strong').innerText,
        track: { x: box.x, width: box.width },
        fill: fill ? { x: fill.x, width: fill.width, style: row.querySelector('.comparison-fill').getAttribute('style'), computed: getComputedStyle(row.querySelector('.comparison-fill')).width, transition:getComputedStyle(row.querySelector('.comparison-fill')).transition } : null,
      }
    })
    const r = (sel) => {
      const box = document.querySelector(sel).getBoundingClientRect()
      return { top: box.top, bottom: box.bottom, left: box.left, right: box.right, width: box.width, height: box.height }
    }
    return {
      rows,
      improvement: document.querySelector('.comparison-improvement').innerText,
      summary: r('.compact-comparison'),
      canvas: r('.compact-stage'),
      dock: r('.response-dock'),
      scroll: r('.response-scroll'),
      bodyWidth: document.body.scrollWidth,
      innerWidth,
      innerHeight,
      note: document.querySelector('.compact-note').innerText,
      disabled: document.querySelector('.compact-source-switch button:last-child').disabled,
      selected: document.querySelector('.compact-source-switch button[aria-selected="true"]').innerText,
    }
  })
}
async function setVerification(page) {
  await page.evaluate(() => {
    const t = window.__resultFixtureStore
    const r = t.calibrationResult.value
    const channel = r.channel_results.find(x => !x.is_lfe)
    t.verificationResults.value = [{
      id: channel.id, label: channel.label, output_channel: channel.output_channel, is_lfe: false,
      frequencies_hz: r.frequencies_hz.slice(),
      before_magnitude_db: channel.target_magnitude_db.map((x,i) => x + Math.sin(i/4) * 2),
      verified_magnitude_db: channel.target_magnitude_db.map((x,i) => x + Math.sin(i/4) * 3),
      target_magnitude_db: channel.target_magnitude_db.slice(),
      before_error_db: 2.0, verified_error_db: 3.0, improvement_db: -1.0,
      before_reference_level_db: 72, verified_reference_level_db: 70.5,
    }]
  })
}
try {
  await server.listen()
  browser = await launchRealChrome()
  for (const [width,height] of [[900,750],[800,650]]) {
    const { page, context, diagnostics, networkAudit } = await newAppPage(browser,{baseUrl,width,height,reducedMotion:'reduce'})
    try {
      await blockExternalNetwork(page, baseUrl)
      await draft(page)
      const result = await metrics(page)
      check(await page.locator('#response-tab').getAttribute('aria-selected') === 'true', `${width}: 新建校正默认频响`)
      check(result.disabled && result.selected === '设计预测', `${width}: 未复测只能看设计预测`)
      check(result.rows[0].label === '校正前误差' && result.rows[1].label === '预测后误差', `${width}: 明确预测语义`)
      check(result.note.includes('设计预测') && result.note.includes('复测'), `${width}: 预测免责声明仍显示`)
      check(Math.abs(result.rows[0].track.x - result.rows[1].track.x) < 1 && Math.abs(result.rows[0].track.width - result.rows[1].track.width) < 1, `${width}: 两条 track 同零基线与刻度`)
      const [before,after] = result.rows.map(r => Number.parseFloat(r.text))
      check(before >= 0 && after >= 0, `${width}: 真实 fixture 数据计算数值`)
      check(Math.abs(result.rows[0].fill.width / result.rows[0].track.width / (result.rows[1].fill.width / result.rows[1].track.width) - before / after) < 0.1, `${width}: 两条比例真实随误差变化`)
      check(result.summary.bottom <= result.canvas.top, `${width}: 误差面板在曲线上方`)
      check(result.canvas.bottom <= result.dock.top && result.dock.bottom <= height && result.bodyWidth === width, `${width}: 无折叠或横向溢出/遮挡`)
      check(result.canvas.height >= 200, `${width}: 主图高度充足 (${result.canvas.height})`)
      await screenshot(page,`prediction-${width}x${height}`)
      await page.locator('.response-dock .save-button').click()
      await page.locator('dialog.profile-save-dialog[open]').waitFor({state:'visible'})
      check(await page.locator('#profile-save-title').innerText() === '保存方案', `${width}: 保存动作仍打开真实对话框`)
      await page.keyboard.press('Escape')
      await page.locator('dialog.profile-save-dialog').waitFor({state:'detached'})
      await page.locator('#equalizer-tab').click()
      await page.locator('#equalizer-panel').waitFor({state:'visible'})
      check(await page.locator('.equalizer-component canvas').isVisible(), `${width}: 32段均衡器入口仍在`)
      await page.locator('#response-tab').click()
      await page.locator('#response-panel').waitFor({state:'visible'})
      await chooseSelectValue(page,'.response-view-select select','waterfall')
      check(await page.locator('.compact-waterfall-legend').isVisible(),`${width}: 时间衰减仍可访问`)
      check(await page.locator('.compact-comparison').count() === 0,`${width}: 瀑布图无误配误差对比`)
      await chooseSelectValue(page,'.response-view-select select','response')
      await page.locator('.compact-comparison').waitFor({state:'visible'})
      await setVerification(page)
      await page.waitForFunction(() => !document.querySelector('.compact-source-switch button:last-child').disabled)
      await page.locator('.compact-source-switch button:first-child').focus()
      await page.keyboard.press('ArrowRight')
      await page.waitForFunction(() => document.querySelector('.compact-comparison.is-verified'))
      await page.waitForTimeout(100); const verified = await metrics(page)
      check(verified.selected === '真实复测' && verified.rows[1].label === '主位实测后误差',`${width}: 键盘切换真实复测数据源`)
      check(verified.rows[0].text === '2.00 dB' && verified.rows[1].text === '3.00 dB' && verified.improvement.includes('-1.00 dB'), `${width}: 负改善如实显示`)
      check(Math.abs(verified.rows[0].fill.width / verified.rows[1].fill.width - 2/3) < 0.01, `${width}: 误差变大时后条更长`)
      await screenshot(page,`negative-verification-${width}x${height}`)
      const unverifiedId = await page.evaluate(() => window.__resultFixtureStore.calibrationResult.value.channel_results[1].id)
      await chooseSelectValue(page,'.channel-select select',unverifiedId)
      const fallback = await metrics(page)
      check(fallback.disabled && fallback.selected === '设计预测',`${width}: 切换无复测声道回退设计预测`)
      await chooseSelectValue(page,'.channel-select select','all')
      await page.evaluate(() => {
        const t = window.__resultFixtureStore
        t.calibrationResult.value = { ...t.calibrationResult.value, measured_magnitude_db: [] }
      })
      await page.waitForFunction(() => [...document.querySelectorAll('.comparison-row strong')].every(el => el.innerText === '—'))
      const missing = await metrics(page)
      check(missing.rows.every(r => r.text === '—' && r.fill === null) && missing.improvement.includes('—'),`${width}: 缺失数据显示破折号且不绘制伪零条`)
      await screenshot(page,`missing-${width}x${height}`)
      await page.locator('.response-tools-link').click()
      check(await page.getByRole('heading',{name:'校正工具'}).isVisible(), `${width}: 工具入口可访问`)
      check(await page.getByRole('button',{name:'新建测量',exact:true}).isVisible(), `${width}: 原有新建测量按钮未丢失`)
      check(await page.getByRole('heading',{name:'环绕上混'}).isVisible(), `${width}: 原有环绕上混工具未丢失`)
      check(await page.locator('.response-dock .save-button').isVisible(), `${width}: 滚动工具时 Save 保持可见`)
      const audioCommands = await page.evaluate(() => window.__acceptance.calls().filter(({ command }) =>
        /^(play_|start_pcm_upmix$|start_encoded_streaming$)/.test(command)))
      check(audioCommands.length === 0, `${width}: 未触发音频播放命令`)
      check(networkAudit.externalRequests.length === 0 && networkAudit.externalWebSockets.length === 0,`${width}: 未发生外部网络请求`)
      assertNoDiagnostics(diagnostics,`${width}: 实际 App 路由测例`)
    } finally { await context.close() }
    const {page:saved,context:savedCtx,diagnostics:savedDiag} = await newAppPage(browser,{baseUrl,width,height,reducedMotion:'reduce'})
    try{
      await blockExternalNetwork(saved,baseUrl)
      await openProfile(saved,baseUrl)
      check(await saved.locator('#equalizer-tab').getAttribute('aria-selected') === 'true',`${width}: 已保存方案仍默认均衡器`)
      await saved.locator('#response-tab').click()
      await saved.locator('.compact-comparison').waitFor({state:'visible'})
      check(await saved.locator('.response-dock .save-button').isEnabled(), `${width}: 已保存方案能访问结果及保存`)
      assertNoDiagnostics(savedDiag,`${width}: 已保存方案入口`)
    } finally {await savedCtx.close()}
  }
} catch(error) {
  report.error = error.stack || String(error)
  console.error(report.error)
  process.exitCode=1
} finally {
  if(browser) await browser.close()
  await server.close()
  writeFileSync(join(output,'report.json'),JSON.stringify(report,null,2))
  console.log(JSON.stringify(report,null,2))
}
