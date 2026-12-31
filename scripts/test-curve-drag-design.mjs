// Browser-only regression using the repository Vite modules and isolated fake Tauri backend.
// Set PLAYWRIGHT_CORE and SOUNDMIXER_MOCK_TAURI if the existing local acceptance tooling is elsewhere.
import assert from 'node:assert/strict'
import { existsSync, mkdirSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'
import { createServer } from 'vite'
import vue from '@vitejs/plugin-vue'
const root = fileURLToPath(new URL('../', import.meta.url))
const playwright = process.env.PLAYWRIGHT_CORE || join(root, 'node_modules/playwright-core/index.mjs')
const mock = process.env.SOUNDMIXER_MOCK_TAURI || join(root, 'scripts/fixtures/mock-tauri-ui.js')
assert(existsSync(playwright), 'Set PLAYWRIGHT_CORE to existing playwright-core entry')
assert(existsSync(mock), 'Set SOUNDMIXER_MOCK_TAURI to an isolated fake Tauri acceptance fixture')
const artifacts = process.env.CURVE_TEST_ARTIFACTS || join(tmpdir(), 'soundmixer-curve-design')
mkdirSync(artifacts, { recursive: true })
const vite = await createServer({ root, configFile: false, plugins: [vue()], cacheDir: mkdtempSync(join(tmpdir(), 'curve-vite-')), logLevel: 'error', server: { host: '127.0.0.1', port: Number(process.env.CURVE_TEST_PORT || 43317), strictPort: true } })
let browser
let assertions = 0
const check = (condition, message) => { assert(condition, message); assertions++ }
const equal = (a,b,message) => { assert.deepEqual(a,b,message); assertions++ }
try {
  await vite.listen()
  const { chromium } = await import(pathToFileURL(playwright).href)
  browser = await chromium.launch({ channel: process.env.PLAYWRIGHT_CHANNEL || 'chrome', headless: true, args: ['--enable-unsafe-swiftshader','--force-device-scale-factor=1'] })
  for (const [width,height] of [[900,750],[800,650]]) {
    const context = await browser.newContext({ viewport: {width,height}, locale:'zh-CN', reducedMotion:'reduce', hasTouch:true })
    const page = await context.newPage()
    page.on('pageerror', error => console.error('pageerror',error.message))
    await page.route(/^https?:\/\//, route => new URL(route.request().url()).origin === `http://127.0.0.1:${vite.httpServer.address().port}` ? route.continue() : route.abort())
    await page.addInitScript({path: mock})
    // Generate is intercepted before mount. No actual audio/backend calls.
    await page.addInitScript(() => {
      window.__curveCorrectionRequests = []
      const invoke = window.__TAURI_INTERNALS__.invoke
      window.__TAURI_INTERNALS__.invoke = (command,args) => {
        if (command === 'generate_correction') {
          window.__curveCorrectionRequests.push(args.request)
          return Promise.reject(new Error('测试拦截：不执行真实校正'))
        }
        return invoke(command,args)
      }
    })
    await page.goto(`http://127.0.0.1:${vite.httpServer.address().port}/?resetMock=1#/curve`)
    await page.locator('.target-graph').waitFor()
    await page.evaluate(async () => {
      const { config, measurementResults, measurementSession, measurementRecordResults } = await import('/src/stores/tuning.ts')
      Object.assign(config,{ deviceType:'5.1', listeningMode:'fixed-position', hasKnobs:false, targetCurve:'harman', bassAdjust:0, trebleAdjust:0, useMixedPhase:false })
      const frequencies_hz = Array.from({length:301},(_,i)=>20*10**(3*i/300))
      measurementResults.value = [0,1,2].map(n=>({sample_rate:48000,sweep_offset_samples:0,impulse_response:[],frequencies_hz,magnitude_db:frequencies_hz.map((f,i)=>3/(1+f/100)-2*Math.max(0,Math.log10(f/2000))+.45*Math.sin(i/21+n))}))
      measurementSession.value = {id:'curve-fixture',sample_rate:48000,sweep_duration_seconds:2,listening_mode:'fixed-position',raw_directory:'',channels:[0,1,2,3,4,5].map(output_channel=>({id:`ch${output_channel}`,label:`声道${output_channel}`,output_channel,apo_channel: ['L','R','C','SUB','SL','SR'][output_channel],is_lfe:output_channel===3})),measurement_points:[0,1,2].map(i=>({id:`p${i}`,label:`位置${i}`,offset_cm: [i*10,0,0],weight:1}))}
      measurementRecordResults.value = Object.fromEntries(Array.from({length:18},(_,i)=>[i+1,measurementResults.value[Math.floor(i/6)]]))
    })
    await page.locator('.measured-line').waitFor()
    await page.waitForTimeout(150)
    await page.screenshot({ path: join(artifacts,`curve-${width}x${height}.png`) })
    check(await page.getByText('测量已完成',{exact:true}).isVisible(),'complete status uses real fixture records')
    const bass = page.getByRole('slider',{name:'低频偏好'})
    const treble = page.getByRole('slider',{name:'高频偏好'})
    const value = locator => locator.getAttribute('aria-valuenow').then(Number)
    const center = locator => locator.locator('.node-dot').evaluate(e=>{const r=e.getBoundingClientRect();return {x:r.x+r.width/2,y:r.y+r.height/2}})
    const start = await center(bass)
    await bass.focus(); await page.keyboard.press('ArrowUp'); equal(await value(bass),.5,'keyboard step')
    await page.waitForTimeout(100); const half = await center(bass)
    check(half.y < start.y,'positive preference moves up')
    equal(half.x,start.x,'x fixed')
    await page.keyboard.press('Home'); equal(await value(bass),-3,'home min')
    await page.keyboard.press('End'); equal(await value(bass),3,'end max')
    await page.keyboard.press('ArrowUp'); equal(await value(bass),3,'clamp max')
    await page.getByRole('button',{name:'重置偏好'}).click()
    equal(await value(bass),0,'reset bass'); equal(await value(treble),0,'reset treble')
    await page.waitForTimeout(100)
    const p = await center(bass)
    const bounds = await page.locator('.graph-border').boundingBox()
    const bassWeight = 1 - (Math.log10(40/20))**1.5
    // 1.5 dB of preference is a smaller physical delta at 40 Hz.
    await page.mouse.move(p.x,p.y); await page.mouse.down(); await page.mouse.move(p.x+65,p.y-bounds.height/24*bassWeight*1.5,{steps:5}); await page.mouse.up()
    equal(await value(bass),1.5,'inverse taper bass drag'); equal(await value(treble),0,'treble unaffected')
    await page.waitForTimeout(100)
    const p2 = await center(treble)
    const trebleWeight = Math.log10(10000/2000)
    await page.mouse.move(p2.x,p2.y); await page.mouse.down(); await page.mouse.move(p2.x-65,p2.y+bounds.height/24*trebleWeight*2,{steps:5}); await page.mouse.up()
    equal(await value(treble),-2,'inverse taper treble drag'); equal(await value(bass),1.5,'bass unchanged')
    check((await page.locator('.curve-node.dragging').count())===0,'released pointer state')
    await page.getByRole('button',{name:'重置偏好'}).click(); await page.waitForTimeout(100)
    const touch = await context.newCDPSession(page)
    const pt = await center(bass)
    await touch.send('Input.dispatchTouchEvent',{type:'touchStart',touchPoints:[{x:pt.x,y:pt.y}]})
    await touch.send('Input.dispatchTouchEvent',{type:'touchMove',touchPoints:[{x:pt.x,y:pt.y-bounds.height/24*bassWeight*2}]})
    await touch.send('Input.dispatchTouchEvent',{type:'touchEnd',touchPoints:[]})
    equal(await value(bass),2,'touch inverse taper')
    await touch.detach()
    await page.getByRole('radio',{name:'B&K 风格'}).click(); equal(await value(bass),0,'preset resets bass'); equal(await value(treble),0,'preset resets treble')
    await page.getByRole('radio',{name:'Flat 平直'}).click(); await bass.focus(); await page.keyboard.press('ArrowDown'); await treble.focus(); await page.keyboard.press('ArrowUp')
    await page.getByRole('button',{name:'生成校正'}).click(); await page.getByRole('alert').filter({hasText:'测试拦截'}).waitFor()
    equal(await page.evaluate(()=>window.__curveCorrectionRequests.at(-1)),{target_curve:'flat',bass_adjust_db:-.5,treble_adjust_db:.5,use_mixed_phase:false,fir_length_ms:120},'existing generation payload')
    await page.evaluate(async()=>{const {config}=await import('/src/stores/tuning.ts');config.listeningMode='whole-room';config.hasKnobs=true})
    check(await page.getByText('全屋模式只用空间平均 PEQ',{exact:false}).isVisible(),'whole-room restriction')
    check(await page.getByText('调整后返回重新测量').isVisible(),'hardware remeasure retained')
    equal(await page.getByRole('button',{name:'混合相位 FIR',exact:false}).getAttribute('aria-disabled'),'true','whole-room FIR gate')
    await page.evaluate(async()=>{const {measurementRecordResults}=await import('/src/stores/tuning.ts');measurementRecordResults.value={}})
    check(await page.getByText('测量数据可用',{exact:true}).isVisible(),'partial record does not claim completion')
    await page.evaluate(async()=>{const {measurementResults}=await import('/src/stores/tuning.ts');measurementResults.value=[]})
    check(await page.getByText('暂无校正前测量',{exact:true}).isVisible(),'no fake curve without data')
    equal(await page.locator('.measured-line').count(),0,'no fabricated measured line')
    await context.close()
  }
  console.log(`PASS ${assertions} browser assertions, screenshots ${artifacts}`)
} finally { await browser?.close(); await vite.close() }
