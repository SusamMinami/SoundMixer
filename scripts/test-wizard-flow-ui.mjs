// Actual Vue route/header contract; offline synthetic profile, no audio hardware.
// PLAYWRIGHT_CORE=/absolute/path/to/playwright-core/index.mjs node scripts/test-wizard-flow-ui.mjs
import assert from 'node:assert/strict'
import { mkdtemp, mkdir } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'
import { createServer } from 'vite'
import vue from '@vitejs/plugin-vue'
const root=fileURLToPath(new URL('../',import.meta.url))
const output=process.env.WIZARD_UI_SHOTS || await mkdtemp(join(tmpdir(),'soundmixer-wizard-flow-'))
await mkdir(output,{recursive:true})
const server=await createServer({root,configFile:false,plugins:[vue()],cacheDir:join(output,'.vite-cache'),logLevel:'error',server:{host:'127.0.0.1',port:0}})
let browser
try{
  await server.listen()
  const origin='http://127.0.0.1:'+server.httpServer.address().port
  const {chromium}=await import(process.env.PLAYWRIGHT_CORE?pathToFileURL(process.env.PLAYWRIGHT_CORE).href:'playwright-core')
  browser=await chromium.launch({channel:'chrome',headless:true,args:['--enable-unsafe-swiftshader','--force-device-scale-factor=1']})
  const context=await browser.newContext({viewport:{width:800,height:650},reducedMotion:'reduce',locale:'zh-CN'})
  const page=await context.newPage()
  const pageErrors=[]
  page.on('pageerror',error=>pageErrors.push(error.message))
  await page.route(/^https?:\/\//,route=>new URL(route.request().url()).origin===origin?route.continue():route.abort())
  await page.addInitScript({path:join(root,'scripts/fixtures/mock-tauri-ui.js')})
  await page.goto(origin+'/?resetMock=1#/')
  await page.getByRole('button',{name:'新建测量',exact:true}).waitFor()
  await page.waitForFunction(()=>document.querySelector('#welcome-output')?.value==='hdmi-living')
  const base=['/device','/channels','/connect','/ambient','/level']
  let count=0
  async function visit(route, query = '') {
    const hash='#'+route+query
    await page.evaluate(hash=>{location.hash=hash},hash)
    try {
      await page.waitForFunction(hash=>location.hash===hash&&document.querySelectorAll('.route-frame').length===1&&!!document.querySelector(hash==='#/'?'#speaker-layout':'.page-top-bar'),hash,{timeout:8000})
      await page.waitForTimeout(400)
    } catch(error) {
      console.error('visit failed',hash,await page.evaluate(()=>({hash:location.hash,body:document.body.innerText.slice(0,200)})))
      throw error
    }
  }
  async function checkStep(step,total){
    const progress=page.locator('.page-top-progress')
    await page.waitForFunction(({step,total})=>{
      const bars=document.querySelectorAll('.page-top-progress')
      return document.querySelectorAll('.route-frame').length===1&&bars.length===1&&bars[0].querySelector('.page-top-step')?.textContent.replace(/\s+/g,' ').trim()===`步骤 ${step} / ${total}`
    },{step,total},{timeout:8000})
    assert.equal(await progress.locator('.page-top-step').innerText(),`步骤 ${step} / ${total}`)
    assert.equal(await progress.getByRole('progressbar').getAttribute('aria-valuenow'),String(Math.round(step/total*100)))
    const geometry=await page.locator('.page-top-bar').evaluate(el=>{
      const progress=el.querySelector('.page-top-progress')
      const trailing=el.querySelector('.page-top-trailing')
      const p=progress.getBoundingClientRect(), bar=el.getBoundingClientRect()
      const t=trailing?.getBoundingClientRect()
      return {right:p.right,headerRight:bar.right,overlap:t&&t.right>p.left}
    })
    assert(geometry.headerRight-geometry.right<=21 && !geometry.overlap)
    count++
  }
  // Explicit layout on a 6ch output survives actual entry into DeviceSelect.
  await page.locator('#speaker-layout').selectOption('2.1')
  await page.getByRole('button',{name:'新建测量',exact:true}).click()
  await page.waitForSelector('#deviceType')
  assert.equal(await page.locator('#deviceType').inputValue(),'2.1')
  await checkStep(1,10)
  // The real first page blocks unsupported physical layout rather than silently switching it.
  await page.locator('#deviceType').selectOption('5.1')
  await page.locator('#outputDevice').selectOption('mac-speakers')
  assert.equal(await page.locator('#deviceType').inputValue(),'5.1')
  assert.equal(await page.locator('.next-btn').isDisabled(),true)
  await visit('/')
  await page.waitForSelector('#speaker-layout')
  await page.locator('#welcome-output').selectOption('hdmi-living')
  await page.locator('#speaker-layout').selectOption('5.0')
  const sweepButton=page.getByRole('button',{name:'新建测量',exact:true})
  assert(await sweepButton.isEnabled())
  assert.equal(await page.locator('.action-dock .btn-primary').count(),1)
  assert.equal(await page.getByRole('button',{name:'5.0 正式校正暂不支持'}).count(),0)
  assert.equal(await page.getByRole('button',{name:'5.0 扫频测量'}).count(),0)
  assert.equal(await page.getByRole('button',{name:'HDMI 5.0 独立扫频'}).count(),0)
  await sweepButton.click()
  await page.waitForFunction(()=>location.hash.startsWith('#/connect?hdmi='))
  assert.equal(await page.locator('.page-top-progress').count(),0)
  assert.match(await page.locator('.page-top-title').innerText(),/独立诊断/)
  await visit('/hdmi-50','?hdmi=hdmi-living')
  assert.equal(await page.locator('.page-top-progress').count(),0)
  assert.match(await page.locator('.page-top-title').innerText(),/独立诊断/)
  const quickMode=page.getByRole('button',{name:'快速，仅录制 1 号点位',exact:true})
  const preciseMode=page.getByRole('button',{name:'精准，录制全部 5 个点位',exact:true})
  assert.equal(await quickMode.getAttribute('aria-pressed'),'true')
  assert.equal(await page.locator('.positions').count(),0)
  assert.equal(await page.locator('.position-index').count(),0)
  assert.deepEqual(
    await page.evaluate(async()=> (await import('/src/stores/speakerScene.ts')).speakerScene.value.measurementMarkers?.map(({index,label,status})=>[index,label,status])),
    [[1,'主听音位','current']],
  )
  await preciseMode.click()
  await page.locator('.positions button').nth(4).waitFor()
  assert.equal(await preciseMode.getAttribute('aria-pressed'),'true')
  assert.equal(await page.locator('.positions button').count(),5)
  assert.equal(await page.locator('.position-index').count(),0)
  await page.waitForFunction(async()=> (await import('/src/stores/speakerScene.ts')).speakerScene.value.measurementMarkers?.length===5)
  assert.deepEqual(
    await page.evaluate(async()=> (await import('/src/stores/speakerScene.ts')).speakerScene.value.measurementMarkers?.map(({index,label,status})=>[index,label,status])),
    [[1,'主听音位','current'],[2,'前方 20 cm','pending'],[3,'后方 20 cm','pending'],[4,'左侧 20 cm','pending'],[5,'右侧 20 cm','pending']],
  )
  await quickMode.click()
  await page.waitForFunction(async()=> (await import('/src/stores/speakerScene.ts')).speakerScene.value.measurementMarkers?.length===1)
  assert.equal(await quickMode.getAttribute('aria-pressed'),'true')
  assert.equal(await page.locator('.positions').count(),0)
  assert(await page.getByText('本页只测量并保存手机原始录音，不会自动生成房间校正方案。',{exact:true}).isVisible())
  assert(await page.getByRole('checkbox').isVisible())
  assert(await page.getByText('已调低音量，转码器设为 5.1，前置音箱已选转码器输入。',{exact:true}).isVisible())
  await page.locator('.page-top-bar').screenshot({path:join(output,'hdmi-independent.png')})
  await visit('/')
  await page.locator('#welcome-output').selectOption('usb-studio')
  await page.locator('#speaker-layout').selectOption('5.0')
  assert(await page.getByRole('button',{name:'5.0 正式校正暂不支持'}).isDisabled())
  assert.equal(await page.getByRole('button',{name:'5.0 扫频测量'}).count(),0)
  assert.equal(await page.getByRole('button',{name:'新建测量',exact:true}).count(),0)
  await visit('/')
  for(const type of process.env.WIZARD_UI_LAYOUTS?.split(',') ?? ['wired','2.1','4.0','5.1']){
    for(const mode of ['fixed-position','whole-room']){
      const expected=[...base,...(mode==='fixed-position'?['/placement']:[]),...(type==='2.1'?['/subwoofer']:[]),'/measure','/curve','/complete']
      const outputDevice=type==='5.1'?'hdmi-living':type==='4.0'?'usb-studio':'mac-speakers'
      await page.evaluate(async ({type,mode,outputDevice})=>{
        const t=await import('/src/stores/tuning.ts')
        const profile=window.__acceptance.snapshot().profiles[0]
        t.config.deviceType=type;t.config.listeningMode=mode;t.config.outputDeviceId=outputDevice
        t.measurementSession.value=null;t.loadedProfileId.value=null;t.calibrationResult.value=structuredClone(profile.correction)
      },{type,mode,outputDevice})
      for(const [i,route] of expected.entries()){
        const query=route==='/device'?`?type=${type}&output=${outputDevice}`:route==='/complete'?'?wizard=1':''
        await visit(route,query)
        await checkStep(i+1,expected.length)
      }
      assert(await page.locator('.device-display').isVisible())
      await page.locator('.page-top-bar').screenshot({path:join(output,`complete-${type}-${mode}.png`)})
      // Saved measurement reconnect keeps the formal measurement step number.
      await page.evaluate(async()=>{
        const t=await import('/src/stores/tuning.ts')
        t.measurementSession.value={id:'fixture-resume',sample_rate:48000,sweep_duration_seconds:2,channels:[],measurement_points:[],listening_mode:t.config.listeningMode,raw_directory:'/mock'}
      })
      await visit('/connect','?resume=1')
      assert.match(await page.locator('.page-top-title').innerText(),/恢复测量/)
      await checkStep(expected.indexOf('/measure')+1,expected.length)
      const recoveryId = await page.evaluate(async()=> (await import('/src/stores/tuning.ts')).measurementSession.value?.id)
      await page.getByRole('button',{name:'返回首页',exact:true}).click()
      await page.waitForFunction(()=>location.hash==='#/' && document.querySelectorAll('.route-frame').length===1 && document.querySelector('#speaker-layout'))
      assert.equal(await page.evaluate(async()=> (await import('/src/stores/tuning.ts')).measurementSession.value?.id),recoveryId)

    }
  }
  // Opening a previously saved scheme as a direct result is not a new wizard.
  await page.evaluate(async()=>{
    const t=await import('/src/stores/tuning.ts')
    const profile=window.__acceptance.snapshot().profiles[0]
    t.calibrationResult.value=structuredClone(profile.correction)
    t.loadedProfileId.value=profile.id
    t.loadedProfileName.value=profile.name
  })
  await visit('/complete')
  assert.equal(await page.locator('.page-top-progress').count(),0)
  assert(await page.locator('.device-display').isVisible())
  await page.locator('.page-top-bar').screenshot({path:join(output,'existing-profile-no-progress.png')})
  assert.deepEqual(pageErrors,[])
  console.log(`PASS ${count} formal route progress checks + non-diagnostic entry guards + saved profile, ${output}`)
  await context.close()
}finally{await browser?.close();await server.close()}
