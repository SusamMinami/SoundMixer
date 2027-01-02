// Offline Vue integration. All Tauri commands, including start, are mocked.
import assert from 'node:assert/strict'
import { mkdtemp, readFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'
import { createServer } from 'vite'
import vue from '@vitejs/plugin-vue'

const root = fileURLToPath(new URL('../', import.meta.url))
const output = await mkdtemp(join(tmpdir(), 'soundmixer-home-'))
console.log(output)
const { chromium } = await import(process.env.PLAYWRIGHT_CORE
  ? pathToFileURL(process.env.PLAYWRIGHT_CORE).href : 'playwright-core')
const server = await createServer({
  root, configFile: false, plugins: [vue()], cacheDir: join(output, '.vite-cache'),
  server: { host: '127.0.0.1', port: 0 },
})
let browser
try {
  await server.listen()
  const origin = 'http://127.0.0.1:' + server.httpServer.address().port
  browser = await chromium.launch({ channel: 'chrome', args: ['--enable-unsafe-swiftshader'] })
  for (const [width, height, same] of [[800, 650, true], [900, 750, false], [1366, 1100, false]]) {
    const page = await browser.newPage({ viewport: { width, height }, deviceScaleFactor: same ? 2 : 1, reducedMotion: 'no-preference' })
    page.setDefaultTimeout(6000)
    const errors = []
    page.on('pageerror', error => errors.push(error.message))
    page.on('console', msg => { if (/Shader Error|VALIDATE_STATUS/.test(msg.text())) errors.push(msg.text()) })
    await page.route(/^https?:\/\//, route => new URL(route.request().url()).origin === origin ? route.continue() : route.abort())
    const mock = await readFile(join(root, 'scripts/fixtures/mock-tauri-ui.js'), 'utf8')
    const configure = same => {
      const { invoke } = window.__TAURI_INTERNALS__
      window.__TAURI_INTERNALS__.invoke = async (command, args) => {
        if (command === 'plugin:event|listen' && args.event === 'soundmixer-control') {
          window.prepareMock = () => window['_' + args.handler]({ payload: {
            method: 'upmix.prepare', expires: Date.now() + 5000,
            reply: 'soundmixer-reply-' + crypto.randomUUID(),
            params: { device: 'hdmi-living', preset: 'movie', cuts: '{}', source: 'mac-speakers' },
          } })
        }
        if (command === 'read_upmix_levels') {
          window.monitorDevice = args.device
          return window.peaks || [0,0,0,0,0,0]
        }
        if (command === 'audition_upmix_channel') {
          window.liveClick = args
          return null
        }
        if (command === 'arm_encoded_receiver_test') return { token: 'test' }
        if (command === 'run_encoded_receiver_tone_test') {
          window.mockTone = args
          return { codec: 'ac3', format_restored: true, hog_released: true, callbacks: 5, bytes_written: 10, carrier_bytes: 10 }
        }
        if (command === 'start_encoded_streaming') {
          window.mockStart = args
          throw new Error('模拟播放失败')
        }
        const data = await invoke(command, args)
        if (command === 'get_encoded_streaming_status' && window.live)
          return { ...data, phase: 'streaming', session_id: 'test1', silence_bypass: false, codec: 'dts-core' }
        if (command === 'list_saved_profiles') return same ? [...data, {
          id: 'five', name: '单点五声道', channel_count: 5, output_device_id: 'hdmi-living',
          device_type: '5.0', active: false, upmix_config: null,
        }] : []
        if (command === 'get_eq_status' && !same) return { ...data, configured: false, enabled: false }
        if (command === 'get_output_devices') return data.map(device => ({
          ...device, channels: device.is_hdmi ? 2 : device.channels,
          is_default: same ? device.is_hdmi : device.id === 'mac-speakers',
        }))
        if (command === 'probe_encoded_audio_encoders') return { ...data, ffmpeg_available: true, dts_core_available: true, ac3_available: true }
        if (command === 'get_encoded_audio_capabilities') return { ...data, supports_dts_transport: true }
        return data
      }
    }
    await page.addInitScript({ content: mock + `\n;(${configure})(${same})` })
    await page.goto(origin + '/?resetMock=1#/')
    await page.locator('#welcome-output').selectOption('hdmi-living')
    await page.locator('.speaker-layout .stage canvas').first().waitFor()
    await page.waitForTimeout(500)
    const canvas = await page.locator('.speaker-layout .stage canvas').first().elementHandle()
    await canvas.evaluate(node => {
      window.sceneWidths = new Set()
      const observer = new ResizeObserver(() => window.sceneWidths.add(node.clientWidth))
      observer.observe(node)
      window.sceneObserver = observer
    })
    await page.locator('.upmix-trigger').click()
    await page.locator('.upmix-console').waitFor()
    await page.waitForTimeout(800)
    assert(await canvas.evaluate(node => {
      window.sceneObserver.disconnect()
      return node.isConnected && window.sceneWidths.size > 2
    }), 'Drawer should animate the existing 3D viewport through intermediate widths')
    for (const selector of ['.power-button', '.switch-track', '.output-mode-picker', '.bottom-layer .btn']) {
      assert.equal(await page.locator(selector).first().evaluate(node => getComputedStyle(node).borderRadius), '0px')
    }
    const account = page.locator('.account-entry')
    const menu = await page.locator('.upmix-trigger').boundingBox()
    const header = await page.locator('.top-layer').boundingBox()
    const drawer = await page.locator('.upmix-drawer').boundingBox()
    assert.equal(header.height, 34)
    assert(Math.abs(drawer.y - header.y - header.height) < 1)
    assert.equal((await account.boundingBox()).height, header.height)
    assert.equal(await page.locator('.upmix-trigger').evaluate(el => getComputedStyle(el).backgroundColor), 'rgba(0, 0, 0, 0)')
    assert(menu.x + menu.width <= (await account.boundingBox()).x + 1)
    assert.equal(await page.locator('.version-chip').count(), 0)
    assert.match(await account.innerText(), /^v/)
    const power = await page.locator('.power-button').boundingBox()
    assert(power.y + power.height <= (await page.locator('.bottom-layer').boundingBox()).y, 'Power button must fit above footer')
    await page.screenshot({ path: join(output, width + '.png') })
    const source = page.getByLabel('音频来源', { exact: true })
    assert.equal(await source.count(), 0)
    const route = page.locator('.signal-path span')
    assert.match(await route.first().innerText(), same ? /HDMI/ : /Mac/)
    assert.match(await route.last().innerText(), /HDMI/)
    assert.match(await page.locator('.fade-note').innerText(), /6 秒/)
    if (!same) {
      assert.equal(await page.locator('.room-empty').innerText(), '尚未校正')
      assert.equal(await page.locator('.room-section select').count(), 0)
    } else {
      assert.equal(await page.locator('.room-section option').first().innerText(), '暂不使用校正')
    }
    assert.equal(await page.locator('.source-hint').count(), same ? 1 : 0)
    // Rotate the persistent WebGL view with a real pointer drag. Count
    // draw calls per frame separately from timings on software renderers.
    const before = await canvas.screenshot()
    await page.evaluate(() => {
      const proto = WebGL2RenderingContext.prototype
      const draw = proto.drawElements
      window.frameStats = []
      let calls = 0
      proto.drawElements = function (...args) {
        calls++
        return draw.apply(this, args)
      }
      const sample = time => {
        if (calls) window.frameStats.push({ time, calls })
        calls = 0
        window.sampleFrame = requestAnimationFrame(sample)
      }
      window.sampleFrame = requestAnimationFrame(sample)
      window.stopSampling = () => {
        cancelAnimationFrame(window.sampleFrame)
        proto.drawElements = draw
        return window.frameStats
      }
    })
    const box = await canvas.boundingBox()
    const x = box.x + box.width / 2
    const y = box.y + box.height / 2
    await page.mouse.move(x, y)
    const fullWidth = await canvas.evaluate(node => node.width)
    await page.mouse.down()
    await page.mouse.move(x + 110, y + 25, { steps: 24 })
    if (same) {
      await page.waitForFunction(([node, full]) => node.width <= full / 2 + 1, [canvas, fullWidth])
    }
    await page.mouse.up()
    if (same) await page.waitForFunction(([node, full]) => node.width === full, [canvas, fullWidth])
    await page.waitForTimeout(350)
    const frames = await page.evaluate(() => window.stopSampling())
    assert(frames.length > 1)
    assert(!(await canvas.screenshot()).equals(before), 'Dragging must rotate the scene')
    console.log(width, 'median indexed draws/frame', frames.map(f => f.calls).sort((a,b) => a-b)[Math.floor(frames.length / 2)])
    await page.locator('.safety-confirmation').click()
    await page.locator('.power-button').click()
    await page.waitForFunction(() => window.mockStart)
    const args = await page.evaluate(() => window.mockStart)
    assert.equal(args.outputDeviceId, 'hdmi-living')
    assert.equal(args.captureDeviceId, null)
    assert.equal(args.startupFade, true)
    // Even a temporary audition with empty EQ cuts must preserve test levels.
    await page.evaluate(() => {
      window.mockStart = null
      return window.prepareMock()
    })
    await page.locator('.audition-note').waitFor()
    assert.equal(await page.locator('.fade-note').count(), 0)
    await page.locator('.safety-confirmation input').check()
    await page.locator('.power-button').click()
    await page.waitForFunction(() => window.mockStart)
    const audition = await page.evaluate(() => window.mockStart)
    assert.equal(audition.startupFade, false)
    assert.equal(audition.captureDeviceId, 'mac-speakers')
    await page.locator('.audition-note button').click()
    assert.match(await route.first().innerText(), same ? /HDMI/ : /Mac/)
    await page.locator('.upmix-trigger').click()
    await page.evaluate(() => { window.mockStart = null })
    await page.locator('#speaker-layout').selectOption('5.0')
    assert.equal(await page.locator('.upmix-trigger').getAttribute('aria-expanded'), 'true')
    assert.equal(await page.locator('.safety-confirmation input').isChecked(), false)
    assert.equal(await page.evaluate(() => window.mockStart), null)
    await page.locator('.scene-hotspot[data-overlay-id="center"]').dispatchEvent('click')
    await page.locator('dialog.hdmi-audition[open]').waitFor()
    await page.locator('.hdmi-audition .confirm-row').waitFor()
    assert(await page.locator('.hdmi-audition .primary').isDisabled())
    await page.locator('.hdmi-audition .confirm-row').click()
    await page.locator('.hdmi-audition .primary').click()
    await page.waitForFunction(() => window.mockTone)
    assert.deepEqual(await page.evaluate(() => window.mockTone), {
      token: 'test', safetyConfirmed: true, channel: 2, duration: 2, frequency: 1000, level: -48,
    })
    assert.equal(await page.evaluate(() => window.mockStart), null)
    await page.locator('.hdmi-audition .close-button').click()
    if (same) {
      await page.locator('#welcome-profile').selectOption('five')
      await page.waitForFunction(() => document.querySelector('.room-section select')?.value === 'five')
      await page.locator('.safety-confirmation input').check()
      await page.locator('.power-button').click()
      await page.waitForFunction(() => window.mockStart)
      const five = await page.evaluate(() => window.mockStart)
      assert.equal(five.profileId, 'five')
      assert.equal(five.upmixConfig.lfe_enabled, false)
    }
    if (!same) await page.locator('#speaker-layout').selectOption('5.1')
    await page.evaluate(() => { window.live = true })
    await page.waitForFunction(() => window.monitorDevice === 'hdmi-living')
    await page.locator('.scene-hotspot[data-overlay-id="surround-left"]').dispatchEvent('click')
    await page.waitForFunction(() => window.liveClick)
    assert.deepEqual(await page.evaluate(() => window.liveClick), { device: 'hdmi-living', channel: 4 })
    assert.equal(await page.locator('dialog.hdmi-audition').count(), 0)
    if (!same) {
      await page.locator('.scene-hotspot[data-overlay-id="subwoofer"]').dispatchEvent('click')
      await page.waitForFunction(() => window.liveClick.channel === 3)
    }
    await page.waitForTimeout(1100)
    // Ignore subpixel jitter in WebGL shadows and compare blue perimeter pixels.
    const blue = async phase => page.evaluate(async png => {
      const bitmap = await createImageBitmap(await (await fetch('data:image/png;base64,' + png)).blob())
      const ctx = new OffscreenCanvas(bitmap.width, bitmap.height).getContext('2d')
      ctx.drawImage(bitmap, 0, 0)
      const {data} = ctx.getImageData(0, 0, bitmap.width, bitmap.height)
      let count = 0
      for (let i = 0; i < data.length; i += 4)
        if (data[i+2] > 210 && data[i+2] - data[i] > 55) count++
      return count
    }, (await canvas.screenshot({path:join(output, width + '-' + phase + '.png')})).toString('base64'))
    const quiet = await blue('quiet')
    await page.evaluate(() => { window.peaks = [.42,.19,.34,0,.15,.5] })
    await page.waitForTimeout(520)
    await page.screenshot({ path: join(output, width + '-live.png') })
    const loud = await blue('playing')
    await page.evaluate(() => { window.peaks = [0,0,0,0,.12,0] })
    await page.waitForTimeout(820)
    const single = await blue('single-channel')
    assert(single > quiet && single < loud, 'One surround should light a smaller portion of the ring')
    assert(loud > quiet + 100, 'Audio should light up the speaker perimeter')
    await page.evaluate(() => { window.peaks = [0,0,0,0,0,0] })
    await page.waitForTimeout(600)
    const paused = await blue('paused')
    console.log({ quiet, loud, single, paused })
    assert(Math.abs(paused - quiet) < (loud - quiet) * 0.05, 'Silence must remove the reactive ring')
    await page.evaluate(() => { window.live = false })
    await page.waitForFunction(() => !document.querySelector('#speaker-layout').disabled)
    await account.click()
    await page.locator('.account-page .app-version').waitFor()
    assert.deepEqual(errors, [])
    await page.close()
    console.log('PASS', width)
  }
} finally {
  await browser?.close()
  await server.close()
}
