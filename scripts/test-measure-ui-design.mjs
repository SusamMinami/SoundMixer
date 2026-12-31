// Offline browser regression of the real /measure route. No device/audio access.
// Usage: PLAYWRIGHT_CORE=/absolute/path/to/playwright-core/index.mjs node scripts/test-measure-ui-design.mjs
import assert from 'node:assert/strict'
import { mkdtemp, mkdir } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { pathToFileURL } from 'node:url'
import { createServer } from 'vite'
import vue from '@vitejs/plugin-vue'
const { chromium } = await import(process.env.PLAYWRIGHT_CORE
  ? pathToFileURL(process.env.PLAYWRIGHT_CORE).href : 'playwright-core')
const output = process.env.MEASURE_UI_SHOTS || await mkdtemp(join(tmpdir(), 'formal-measurement-shots-'))
await mkdir(output, { recursive: true })
const server = await createServer({
  configFile: false, root: process.cwd(), plugins: [vue()],
  cacheDir: join(output, '.vite-cache'), logLevel: 'error',
  server: { host: '127.0.0.1', port: 0 },
})
await server.listen()
const address = server.httpServer.address()
const origin = `http://127.0.0.1:${address.port}`
const browser = await chromium.launch({
  channel: 'chrome', headless: true,
  args: ['--enable-unsafe-swiftshader', '--force-device-scale-factor=1'],
})
const channels = [
  ['front-left', '左前置音箱'], ['front-right', '右前置音箱'],
  ['center', '中置音箱'], ['subwoofer', '低频效果声道'],
  ['surround-left', '左环绕音箱'], ['surround-right', '右环绕音箱'],
].map(([id, label], output_channel) => ({ id, label, output_channel, apo_channel: String(output_channel + 1), is_lfe: output_channel === 3 }))
const result = {
  sample_rate: 48000, sweep_offset_samples: 0, impulse_response: [0, 1, 0],
  frequencies_hz: [20, 50, 100, 200, 400, 800, 1600, 3200, 6400, 10000, 20000],
  magnitude_db: [1, 2, 1, 0, 0, 1, -1, 0, 1, -1, -2],
}

async function fixture(width, height, { mode = 'fixed-position', multiple = false, fail = false, fallback = false } = {}) {
  const context = await browser.newContext({ viewport: { width, height }, reducedMotion: 'reduce' })
  const page = await context.newPage()
  const errors = []
  page.on('pageerror', error => errors.push(error.message))
  await page.route(/^https?:\/\//, route => new URL(route.request().url()).origin === origin ? route.continue() : route.abort())
  const points = [{ id: 'center', label: '主听音位', offset_cm: [0,0,0], weight: multiple ? .5 : 1 }]
  if (multiple) points.push(...[
    ['front','前方 30 cm',[0,30,0]], ['back','后方 30 cm',[0,-30,0]],
    ['left','左侧 30 cm',[-30,0,0]], ['right','右侧 30 cm',[30,0,0]],
    ['above','上方 15 cm',[0,0,15]], ['below','下方 15 cm',[0,0,-15]],
  ].map(([id,label,offset_cm])=>({ id,label,offset_cm,weight:1/12 })))
  const recovery = {
    session: { id: 'fixture-measure', sample_rate: 48000, sweep_duration_seconds: 2.4,
      channels, listening_mode: mode, measurement_points: points, raw_directory: '/mock/recordings' },
    context: { device_type: '5.1', output_device_id: 'fixture-out', connection_mode: 'web' },
    updated_at: 0, measurements: Object.fromEntries([1,2,3,5,6].map(k => [k,result])),
    failed_measurements: [], raw_recordings: [], raw_directory: '/mock/recordings',
    noise_profile: null, distance_compensation: null,
  }
  await page.addInitScript(({ recovery, result, fail, fallback }) => {
    if (fallback) {
      const getContext = HTMLCanvasElement.prototype.getContext
      HTMLCanvasElement.prototype.getContext = function(type, ...args) {
        return String(type).includes('webgl') ? null : getContext.call(this,type,...args)
      }
    }
    let failNext = fail
    const calls = []
    window.__fixture = { calls, recovery, workflow: [], setFail: value => { failNext = value } }
    window.isTauri = true
    window.__TAURI_INTERNALS__ = {
      metadata: { currentWindow: { label: 'main' }, currentWebview: { label: 'main' } },
      transformCallback(callback) { const id = Math.floor(Math.random() * 1e8); window['_' + id] = callback; return id },
      invoke: async (command, args = {}) => {
        calls.push({ command, args: { ...args, samples: args.samples?.length } })
        switch (command) {
          case 'get_measurement_recovery': return structuredClone(recovery)
          case 'get_platform_capabilities': return {}
          case 'get_auth_status': return { signed_in: true, is_pro: true, plan: 'pro' }
          case 'plugin:app|version': return '0.1.1'
          case 'play_measurement_sweep':
          case 'play_room_scan_signal': await new Promise(resolve => setTimeout(resolve, 200)); return null
          case 'submit_measurement_recording':
          case 'submit_room_scan_recording': {
            if (failNext) { failNext = false; throw new Error('模拟录音分析失败') }
            const key = command === 'submit_room_scan_recording' ? args.channelIndex + 1 : args.point
            recovery.measurements[key] = structuredClone(result)
            recovery.failed_measurements = recovery.failed_measurements.filter(x => x.measurement_key !== key)
            return structuredClone(result)
          }
          case 'mark_measurement_failed': {
            const key = args.measurementKey
            delete recovery.measurements[key]
            const channel = recovery.session.channels[(key-1) % recovery.session.channels.length]
            recovery.failed_measurements = [{ measurement_key: key, point_index: args.roomScan ? null : Math.ceil(key/recovery.session.channels.length),
              channel_index: (key-1) % recovery.session.channels.length, channel_label: channel.label,
              attempt: 1, error: args.error, failed_at: 0 }]
            return null
          }
          default: return null
        }
      },
    }
  }, { recovery, result, fail, fallback })
  await page.goto(`${origin}/#/measure`, { waitUntil: 'domcontentloaded' })
  await page.locator('.formal-measurement').waitFor()
  await page.evaluate(async () => {
    // The mocked transport never creates a real RTC session or contacts a phone.
    const { measurementPeer: peer } = await import('/src/services/webrtc.ts')
    peer.channel = { readyState: 'open', send: encoded => {
      const command = JSON.parse(encoded)
      window.__fixture.workflow.push(command)
      if (command.type === 'start-measurement') {
        setTimeout(() => peer.audioListeners.forEach(listener => listener({
          sampleRate: 48000, samples: new Float32Array(1600).fill(.01),
        })), 50)
      }
      if (command.type === 'stop-measurement') {
        const stop = peer.pendingStops.get(command.captureId)
        if (stop) { clearTimeout(stop.timeout); peer.pendingStops.delete(command.captureId); stop.resolve() }
      }
    } }
    peer.microphoneReady = true
    peer.microphoneSampleRate = 48000
    peer.emitStatus()
  })
  await page.waitForFunction(() => document.querySelector('.formal-measurement .mic-status')?.textContent.includes('麦克风已就绪'))
  await page.waitForSelector(fallback ? '.workspace > .scene .fallback' : '.workspace > .scene canvas')
  await page.waitForTimeout(500)
  return { context, page, errors }
}
const progress = page => page.locator('[role="progressbar"][aria-label="本次测量进度"]')
const next = page => page.getByRole('button', { name: '选择目标曲线' })
async function visual(page, key) {
  await page.screenshot({ path: join(output, key + '.png'), animations: 'disabled' })
  assert(await page.evaluate(() => {
    const page = document.querySelector('.measure-page')
    const footer = document.querySelector('.first-step-footer')
    const viewport = document.documentElement.clientWidth
    return page.scrollWidth <= page.clientWidth + 1
      && footer.getBoundingClientRect().right <= viewport + 1
      && footer.getBoundingClientRect().bottom <= window.innerHeight + 1
  }), '测量页有横向溢出或底栏裁切')
}
try {
  for (const [width,height] of [[800,650],[900,750]]) {
    const { page, context, errors } = await fixture(width,height)
    assert.equal(await progress(page).count(), 0)
    assert.equal(await page.locator('.measurement-waveform').count(), 0)
    assert.equal(await page.getByRole('button', {name:'开始补测', exact:true}).count(), 1)
    assert.equal(await next(page).isDisabled(), true)
    assert.equal(await page.locator('.verification-check').count(), 5)
    assert.match(await page.locator('.verification-bubble').innerText(), /低频效果声道/)
    assert.deepEqual(await page.evaluate(() => window.__fixture.calls.filter(x => x.command.startsWith('play_'))), [])
    assert.equal(await page.evaluate(() => window.__fixture.workflow.filter(x => x.type === 'workflow-state').at(-1)?.progress), undefined)
    await visual(page, `ready-${width}x${height}`)
    await page.getByRole('button',{name:'开始补测',exact:true}).click()
    await progress(page).waitFor()
    assert.equal(await progress(page).getAttribute('aria-valuemax'), '1')
    assert.equal(await progress(page).getAttribute('aria-valuenow'), '0')
    assert.equal(await page.locator('.measurement-waveform').count(), 1)
    await visual(page,`running-${width}x${height}`)
    await page.waitForFunction(() => document.querySelector('.formal-measurement .measurement-feedback'))
    assert.equal(await progress(page).count(), 0)
    assert.equal(await page.locator('.measurement-waveform').count(), 0)
    assert.equal(await next(page).isEnabled(), true)
    const backend = await page.evaluate(() => window.__fixture.calls)
    assert.deepEqual(backend.filter(x => x.command === 'play_measurement_sweep').map(x => x.args.channel), [3])
    assert.deepEqual(backend.filter(x => x.command === 'submit_measurement_recording').map(x => x.args.point), [4])
    assert(backend.filter(x => x.command === 'submit_measurement_recording').every(x => x.args.samples > 0))
    assert.deepEqual(await page.evaluate(() => Object.keys(window.__fixture.recovery.measurements).map(Number).sort((a,b)=>a-b)), [1,2,3,4,5,6])
    await visual(page,`complete-${width}x${height}`)
    assert.deepEqual(errors,[])
    await context.close()
  }
  {
    const { page, context, errors } = await fixture(800,650,{fail:true})
    await page.getByRole('button',{name:'开始补测',exact:true}).click()
    await page.getByRole('button',{name:/只重测此声道/}).waitFor()
    assert.equal(await progress(page).count(),0)
    assert.equal(await next(page).isDisabled(),true)
    await visual(page,'retry-800x650')
    await page.getByRole('button',{name:/只重测此声道/}).click()
    await page.waitForSelector('.measurement-feedback')
    const calls=await page.evaluate(()=>window.__fixture.calls)
    assert.deepEqual(calls.filter(x=>x.command==='play_measurement_sweep').map(x=>x.args.channel),[3,3])
    assert.deepEqual(calls.filter(x=>x.command==='mark_measurement_failed').map(x=>x.args.measurementKey),[4])
    assert.deepEqual(errors,[])
    await context.close()
  }
  {
    const { page, context, errors } = await fixture(800,650,{multiple:true})
    assert.equal(await page.locator('.point').count(),7)
    await page.getByRole('button',{name:/前方 30 cm/}).click()
    assert.match(await page.locator('.measure-intro').innerText(),/前方 30 cm/)
    assert.equal(await progress(page).count(),0)
    await visual(page,'multi-ready-800x650')
    assert.deepEqual(errors,[])
    await context.close()
  }
  {
    const { page, context, errors } = await fixture(800,650,{mode:'whole-room'})
    assert.equal(await page.locator('.point').count(),6)
    assert.equal(await progress(page).count(),0)
    await page.getByRole('button',{name:/低频效果声道/}).click()
    await visual(page,'whole-room-ready-800x650')
    await page.getByRole('button',{name:'开始扫描此声道',exact:true}).click()
    await page.waitForSelector('.measurement-feedback')
    const calls=await page.evaluate(()=>window.__fixture.calls)
    assert.deepEqual(calls.filter(x=>x.command==='play_room_scan_signal').map(x=>[x.args.channel,x.args.durationSeconds]),[[3,12]])
    assert.deepEqual(calls.filter(x=>x.command==='submit_room_scan_recording').map(x=>x.args.channelIndex),[3])
    assert.deepEqual(errors,[])
    await context.close()
  }
  {
    const { page, context } = await fixture(800,650,{fallback:true})
    assert.equal(await page.locator('.fallback-check').count(),5)
    assert.match(await page.locator('.fallback-bubble').innerText(),/低频效果声道/)
    assert.equal(await progress(page).count(),0)
    assert.equal(await page.locator('.fallback-speaker:disabled').count(),6)
    const introRect = await page.locator('.measure-intro').boundingBox()
    const bubbleRect = await page.locator('.fallback-bubble').boundingBox()
    assert(bubbleRect.y >= introRect.y + introRect.height, '无 WebGL 时声道标记不得遮盖标题')
    await visual(page,'fallback-800x650')
    await context.close()
  }
  console.log('PASS actual /measure route: 2 responsive sizes, LFE-only + failure retry, fixed/multi/whole-room; screenshots:',output)
} finally {
  await browser.close()
  await server.close()
}
