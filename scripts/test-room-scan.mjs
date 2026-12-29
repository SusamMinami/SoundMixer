// node --experimental-strip-types --test scripts/test-room-scan.mjs
import test from 'node:test'
import assert from 'node:assert/strict'
import '../mobile-web/depth-scan.js'
import { suggestTargets } from '../src/models/roomTargets.ts'

const channels = [{id:'front-left'}, {id:'front-right'}]
const view = {
  transform: {matrix: [1,0,0,0, 0,1,0,0, 0,0,1,0, 0,1.2,0,1]},
  projectionMatrix: [1,0,0,0, 0,1,0,0, 0,0,0,-1, 0,0,0,0],
}
test('depth silhouettes require repeatable observations and preserve metric scale', () => {
  const scan = createDepthScan()
  const depth = {getDepthInMeters(u,v) {
    return v>.5 && v<.78 && Math.abs(Math.abs(u-.5)-.29)<.04 ? 2 : 4
  }}
  for (let i=0;i<3;i++) scan.observe(i*200,view,depth,p=>p)
  assert.deepEqual(scan.candidates(channels),[])
  scan.observe(600,view,depth,p=>p)
  const speakers = scan.candidates(channels)
  assert.equal(speakers.length,2)
  assert.ok(Math.abs(speakers[0].x+1.16)<.05)
  assert.ok(Math.abs(speakers[1].y-1.2)<.05)
  assert.equal(speakers[0].z,-2)
  assert.equal(speakers[1].yaw,0)
})
test('empty depth and a flat wall are not speakers', () => {
  for (const value of [0,2,NaN]) {
    const scan = createDepthScan()
    for(let i=0;i<8;i++) scan.observe(i*200,view,{getDepthInMeters:()=>value},p=>p)
    assert.deepEqual(scan.candidates(channels),[])
  }
})
test('stereo targets face the listener and do not reposition subwoofers', () => {
  const scan = {speakers:[
    {id:'front-left',x:-1,y:1.1,z:-2,yaw:0},
    {id:'front-right',x:1.8,y:1.1,z:-2,yaw:0},
    {id:'subwoofer',x:0,y:.4,z:-2,yaw:90},
  ]}
  const {targets}=suggestTargets(scan,[])
  assert.equal(targets.length,2)
  assert.equal(targets[0].x,-targets[1].x)
  assert.ok(Math.abs(targets[0].yaw-30)<.01)
  assert.ok(Math.abs(targets[1].yaw+30)<.01)
  assert.equal(scan.speakers[0].x,-1)
})
test('an acoustic mismatch prompts a smaller visual alignment trial', () => {
  const scan = {speakers:[
    {id:'front-left',x:-1,y:1,z:-Math.sqrt(3),yaw:20},
    {id:'front-right',x:1,y:1,z:-Math.sqrt(3),yaw:-30},
  ]}
  assert.equal(suggestTargets(scan,[]).targets.length,0)
  const result = suggestTargets(scan,[{channel:'front-left',action:'rotate'}])
  assert.equal(result.targets.length,1)
  assert.equal(result.targets[0].id,'front-left')
})
test('incompatible arrival delay suppresses geometric corrections for the pair', () => {
  const scan = {earHeight:1,speakers:[
    {id:'front-left',x:-1,y:1,z:-2,yaw:0},
    {id:'front-right',x:1.8,y:1,z:-2,yaw:0},
  ]}
  const result = suggestTargets(scan,[{channel:'front-left',action:'move',
    delay:{other:'front-right',ms:2,uncertaintyMs:.1}}])
  assert.deepEqual(result.targets,[])
  assert.match(result.checked[0].text,/不符/)
})

import { parseRoomScan, getRoomScan, setRoomScan, clearRoomScan } from '../src/stores/roomScan.ts'
import { speakerLayouts } from '../src/models/speakerLayouts.ts'

test('validated scans stay with the physical output and layout, including 5.0', () => {
  for (const layout of Object.keys(speakerLayouts)) {
    const speakers = speakerLayouts[layout].speakers.map(({id},i)=>({id,x:i,y:1,z:-2,yaw:0}))
    const scan = {version:1,layout,earHeight:1.1,speakers}
    assert.equal(parseRoomScan({...scan,version:2}), null)
    assert.equal(parseRoomScan({...scan,speakers:speakers.slice(1)}), null)
    assert.equal(parseRoomScan({...scan,speakers:speakers.map(()=>speakers[0])}), null)
    for(const invalid of [{x:NaN},{y:4},{z:Infinity},{yaw:181},{id:'unknown'}]) {
      assert.equal(parseRoomScan({...scan,speakers:[{...speakers[0],...invalid},...speakers.slice(1)]}),null)
    }
    setRoomScan('hdmi',layout,{...scan,speakers:[...speakers].reverse()})
    assert.deepEqual(getRoomScan('hdmi',layout),scan)
    assert.equal(getRoomScan('other',layout),null)
    assert.equal(getRoomScan('hdmi',layout==='2.0'?'5.0':'2.0'),null)
    clearRoomScan('hdmi',layout)
    assert.equal(getRoomScan('hdmi',layout),null)
  }
})

test('camera rotation carries the surface normal into listener coordinates', () => {
  const scan = createDepthScan()
  const a = Math.PI/6, c = Math.cos(a), s = Math.sin(a)
  const rotated = {...view,transform:{matrix:[c,0,-s,0, 0,1,0,0, s,0,c,0, 0,1.2,0,1]}}
  const depth = {getDepthInMeters:(u,v)=>v>.5 && v<.78 && Math.abs(u-.5)<.04 ? 2 : 4}
  for (let i=0;i<5;i++) scan.observe(i*200,rotated,depth,p=>p)
  const [speaker] = scan.candidates(channels)
  assert.equal(speaker.id,'front-left')
  assert.ok(Math.abs(speaker.yaw-30)<.01)
  assert.ok(Math.abs(speaker.x+1)<.01)
})

test('iOS 5.0 reference payload faces the seat and matches the desktop contract', async () => {
  const { readFile } = await import('node:fs/promises')
  const fixture = new URL('./fixtures/arkit-room-scan-5.0.json', import.meta.url)
  const message = JSON.parse(await readFile(fixture, 'utf8'))
  assert.equal(message.type, 'room-scan')
  const scan = parseRoomScan(message, '5.0')
  assert.ok(scan)
  assert.equal(parseRoomScan(message, '5.1'), null)
  for (const speaker of scan.speakers) {
    const facing = Math.atan2(-speaker.x, -speaker.z) * 180 / Math.PI
    assert.ok(Math.abs(speaker.yaw - facing) < 0.05, speaker.id)
  }
  assert.deepEqual(suggestTargets(scan, []).targets, [])
})
