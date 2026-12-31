// Offline visual and geometry regression for the actual application routes.
// PLAYWRIGHT_CORE=/absolute/path/to/playwright-core/index.mjs node scripts/test-page-top-bar.mjs
import assert from 'node:assert/strict'
import { mkdir, mkdtemp } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'
import { createServer } from 'vite'
import vue from '@vitejs/plugin-vue'
const root = fileURLToPath(new URL('../', import.meta.url))
const output = process.env.TOP_BAR_SHOTS || await mkdtemp(join(tmpdir(), 'soundmixer-topbar-'))
await mkdir(output, { recursive: true })
const server = await createServer({
  root, configFile: false, plugins: [vue()],
  cacheDir: join(output, '.vite-cache'), logLevel: 'error',
  server: { host: '127.0.0.1', port: 0 },
})
let browser, count = 0
try {
  await server.listen()
  const origin = `http://127.0.0.1:${server.httpServer.address().port}`
  const { chromium } = await import(process.env.PLAYWRIGHT_CORE
    ? pathToFileURL(process.env.PLAYWRIGHT_CORE).href : 'playwright-core')
  browser = await chromium.launch({ channel: 'chrome', headless: true,
    args: ['--enable-unsafe-swiftshader', '--force-device-scale-factor=1'] })
  for (const [width,height] of [[900,750],[800,650]]) {
    const context = await browser.newContext({ viewport:{width,height}, reducedMotion:'reduce', locale:'zh-CN' })
    const page = await context.newPage()
    await page.route(/^https?:\/\//, route => new URL(route.request().url()).origin === origin ? route.continue() : route.abort())
    page.on('pageerror', error => console.error('page error:',error.message))
    await page.addInitScript({path: join(root,'scripts/fixtures/mock-tauri-ui.js')})
    await page.goto(origin + '/?resetMock=1#/')
    await page.getByRole('button',{name:'新建测量',exact:true}).waitFor()
    await page.waitForTimeout(200)
    let baseline, progressBaseline
    for (const route of ['/device','/channels','/connect','/ambient','/level','/placement','/subwoofer','/hdmi-50','/measure','/curve','/complete']) {
      await page.evaluate(async route => {
        const t = await import('/src/stores/tuning.ts')
        const profile = window.__acceptance.snapshot().profiles[0]
        t.config.deviceType = route === '/subwoofer' ? '2.1' : '5.1'
        t.config.listeningMode = 'fixed-position'
        t.config.outputDeviceId = profile.output_device_id
        if (route === '/complete') {
          t.calibrationResult.value = structuredClone(profile.correction)
          t.loadedProfileId.value = null
          t.loadedProfileName.value = ''
          t.verificationResults.value = []
        }
        if (route !== '/device') location.hash = '#' + route
      }, route)
      if (route === '/device') await page.getByRole('button',{name:'新建测量',exact:true}).click()
      await page.waitForTimeout(450)
      try {
        await page.waitForFunction(route => location.hash.split('?')[0] === '#' + route && document.querySelectorAll('.route-frame').length === 1 && !!document.querySelector('.page-top-bar'), route, {timeout:8000})
      } catch (error) {
        console.error(route, await page.evaluate(() => ({hash:location.hash, topBar:!!document.querySelector('.page-top-bar'), frames:document.querySelectorAll('.route-frame').length, text:document.body.innerText.slice(0,300)})))
        throw error
      }
      const dimensions = await page.locator('.page-top-bar').evaluate(el => {
        const get = selector => el.querySelector(selector)
        const rect = node => {
          const r = node.getBoundingClientRect()
          return [r.x,r.y,r.width,r.height].map(x => Math.round(x * 10)/10)
        }
        const s = getComputedStyle(el)
        const title = get('.page-top-title')
        const back = get('.page-back-button')
        const step = get('.page-top-progress') || get('.page-top-trailing')
        const titleBox = title.getBoundingClientRect()
        const stepBox = step?.getBoundingClientRect() ?? {left:el.getBoundingClientRect().right - parseFloat(s.paddingRight),right:el.getBoundingClientRect().right - parseFloat(s.paddingRight)}
        return {
          header:rect(el), back:rect(back), divider:rect(get('.page-top-divider')),
          titleStart:[rect(title)[0], Math.round((titleBox.y+titleBox.height/2)*10)/10], weight:getComputedStyle(title).fontWeight,
          font:getComputedStyle(title).fontSize, background:s.backgroundColor, border:s.borderBottomColor,
          rightEdge:Math.round(stepBox.right * 10)/10,
          overlap: titleBox.right > stepBox.left,
          hit:back.contains(document.elementFromPoint(back.getBoundingClientRect().x + 12,back.getBoundingClientRect().y + 12)),
        }
      })
      assert.deepEqual(dimensions.header,[0,0,width,54], `full viewport header ${route}`)
      assert.equal(dimensions.overlap,false, `overlapping title and right content ${route}`)
      assert.equal(dimensions.hit,true, `back is clickable ${route}`)
      if (!baseline) baseline = dimensions
      else assert.deepEqual(dimensions, baseline, `geometry/typography drift ${route}`)
      if (!['/complete','/hdmi-50'].includes(route)) {
        const progress = page.locator('.page-top-progress-track[role="progressbar"]')
        assert.equal(await progress.count(),1)
        const geometry = await progress.evaluate(el => {
          const r = el.getBoundingClientRect()
          return {x:r.x,y:r.y,width:r.width,height:r.height,color:getComputedStyle(el.firstElementChild).backgroundColor}
        })
        if (!progressBaseline) progressBaseline = geometry
        else assert.deepEqual(geometry, progressBaseline, `progress track alignment/color drift ${route}`)
      }
      else {
        assert.equal(await page.locator('.page-top-progress').count(),0)
        if (route === '/complete') assert(await page.getByLabel('当前方案').isVisible())
      }
      assert.equal(await page.locator('.global-tools').count(),0)
      await page.locator('.page-top-bar').screenshot({path:join(output,`${route.slice(1)}-${width}x${height}.png`)})
      count++
    }
    await context.close()
  }
  console.log(`PASS ${count} actual route/viewport header checks. ${output}`)
} finally {
  await browser?.close()
  await server.close()
}
