// node --experimental-strip-types --test scripts/test-acoustic-fusion.mjs
import test from 'node:test'
import assert from 'node:assert/strict'
import { compareResponses, pairHints } from '../src/models/placementAdvice.ts'
import { suggestTargets } from '../src/models/roomTargets.ts'

const response = (...values) => ({
  frequencies_hz: values.map((_, index) => 200 + index * 200),
  magnitude_db: values,
})
const reference = response(0, 0, 0, 0, 0, 0, 0, 0)
const timing = (leftMs, rightMs, uncertaintyMs = 0.1) => [
  { arrival_offset_ms: leftMs, repeatability_ms: uncertaintyMs },
  { arrival_offset_ms: rightMs, repeatability_ms: uncertaintyMs },
]
const scan = (speakers, earHeight = 1) => ({ earHeight, speakers })
const targetFor = (result, id) => result.targets.find(target => target.id === id)

test('placement evidence carries confidence, source and response metadata', () => {
  const comparison = compareResponses(reference, response(5, 5, 5, 5, 5, 5, 5, 5))
  const level = pairHints('front-left', 'front-right', comparison)[0]
  assert.equal(level.channel, 'front-left')
  assert.equal(level.confidence, 'medium')
  assert.deepEqual(level.sources, ['level'])
  assert.equal(level.response.kind, 'level')

  const arrival = pairHints('front-left', 'front-right', null, timing(0, 1))[0]
  assert.equal(arrival.channel, 'front-right')
  assert.equal(arrival.confidence, 'high')
  assert.deepEqual(arrival.sources, ['arrival'])
  assert.equal(arrival.delay.other, 'front-left')
})

test('consistent scan, arrival and level evidence strengthens a move toward the listener', () => {
  const room = scan([
    { id: 'front-left', x: -1.5, y: 1, z: -2, yaw: 30 },
    { id: 'front-right', x: 1.2, y: 1, z: -2, yaw: -30 },
  ])
  const comparison = compareResponses(reference, response(5, 5, 5, 5, 5, 5, 5, 5))
  const evidence = pairHints(
    'front-left',
    'front-right',
    comparison,
    timing(0.8, 0, 0.1),
  )
  const result = suggestTargets(room, evidence)
  const left = targetFor(result, 'front-left')

  assert.ok(left)
  assert.equal(left.confidence, 'high')
  assert.deepEqual(left.sources, ['visual', 'arrival', 'level'])
  assert.ok(left.x > room.speakers[0].x)
  assert.ok(left.z < room.speakers[0].z)
  const move = result.hints.find(hint => hint.channel === 'front-left' && hint.action === 'move')
  assert.ok(move)
  assert.match(move.text, /可信度：高/)
  assert.match(move.text, /到达时间差/)
  assert.match(move.text, /左右电平差/)
  assert.doesNotMatch(move.text, /约 \d+\.\d+ cm/)
})

test('two weak acoustic cues agree on direction without inflating confidence', () => {
  const room = scan([
    { id: 'front-left', x: -1.5, y: 1, z: -2, yaw: 30 },
    { id: 'front-right', x: 1.2, y: 1, z: -2, yaw: -30 },
  ])
  const comparison = compareResponses(reference, response(4, 4, 4, 4, 4, 4, 4, 4))
  const result = suggestTargets(
    room,
    pairHints('front-left', 'front-right', comparison, timing(0.8, 0, 0.1)),
  )
  const left = targetFor(result, 'front-left')

  assert.ok(left)
  assert.equal(left.confidence, 'medium')
  assert.deepEqual(left.sources, ['visual', 'arrival', 'level'])
})

test('arrival direction conflict pauses the pair even when the magnitude is within tolerance', () => {
  const room = scan([
    { id: 'front-left', x: -0.98, y: 1, z: -2, yaw: 26 },
    { id: 'front-right', x: 1.1, y: 1, z: -2, yaw: -29 },
  ])
  const evidence = pairHints(
    'front-left',
    'front-right',
    null,
    timing(0.55, 0, 0.05),
  )
  const result = suggestTargets(room, evidence)

  assert.deepEqual(result.targets, [])
  assert.match(result.checked[0].text, /不符/)
  assert.match(result.checked[0].text, /暂停/)
})

test('a quieter speaker that is visually closer pauses horizontal displacement', () => {
  const room = scan([
    { id: 'front-left', x: -1, y: 1, z: -2, yaw: 30 },
    { id: 'front-right', x: 1.8, y: 1, z: -2, yaw: -30 },
  ])
  const comparison = compareResponses(reference, response(4, 4, 4, 4, 4, 4, 4, 4))
  const result = suggestTargets(
    room,
    pairHints('front-left', 'front-right', comparison),
  )

  assert.deepEqual(result.targets, [])
  assert.match(result.checked[0].text, /反而更近/)
  assert.match(result.checked[0].text, /暂停/)
})

test('level difference with nearly equal scanned distances is not converted into movement', () => {
  const room = scan([
    { id: 'front-left', x: -1, y: 1, z: -Math.sqrt(3), yaw: 30 },
    { id: 'front-right', x: 1, y: 1, z: -Math.sqrt(3), yaw: -30 },
  ])
  const comparison = compareResponses(reference, response(4, 4, 4, 4, 4, 4, 4, 4))
  const result = suggestTargets(
    room,
    pairHints('front-left', 'front-right', comparison),
  )

  assert.deepEqual(result.targets, [])
  assert.match(result.checked[0].text, /距离接近/)
  assert.match(result.checked[0].text, /暂不建议/)
})

test('shape difference does not force rotation when the scan is already aligned', () => {
  const room = scan([
    { id: 'front-left', x: -1, y: 1, z: -Math.sqrt(3), yaw: 30 },
    { id: 'front-right', x: 1, y: 1, z: -Math.sqrt(3), yaw: -30 },
  ])
  const comparison = compareResponses(
    reference,
    response(6, -6, 6, -6, 6, -6, 6, -6),
  )
  const result = suggestTargets(
    room,
    pairHints('front-left', 'front-right', comparison),
  )

  assert.deepEqual(result.targets, [])
  assert.equal(result.checked.length, 2)
  for (const hint of result.checked) {
    assert.match(hint.text, /暂不旋转本侧/)
    assert.ok(hint.sources.includes('visual'))
  }
})

test('shape evidence only reinforces the visually misaligned side', () => {
  const room = scan([
    { id: 'front-left', x: -1, y: 1, z: -Math.sqrt(3), yaw: 0 },
    { id: 'front-right', x: 1, y: 1, z: -Math.sqrt(3), yaw: -30 },
  ])
  const comparison = compareResponses(
    reference,
    response(6, -6, 6, -6, 6, -6, 6, -6),
  )
  const result = suggestTargets(
    room,
    pairHints('front-left', 'front-right', comparison),
  )
  const left = targetFor(result, 'front-left')

  assert.ok(left)
  assert.equal(targetFor(result, 'front-right'), undefined)
  assert.deepEqual(left.sources, ['visual', 'shape'])
  const rotate = result.hints.find(hint => hint.channel === 'front-left')
  assert.match(rotate.text, /逆时针旋转约 30°/)
})

test('height asymmetry produces a cautious 3D suggestion for the outlier only', () => {
  const room = scan([
    { id: 'front-left', x: -1, y: 1.1, z: -Math.sqrt(3), yaw: 30 },
    { id: 'front-right', x: 1, y: 1.5, z: -Math.sqrt(3), yaw: -30 },
  ], 1.15)
  const result = suggestTargets(room, [])
  const right = targetFor(result, 'front-right')

  assert.ok(right)
  assert.equal(targetFor(result, 'front-left'), undefined)
  assert.equal(right.y, 1.1)
  assert.equal(right.confidence, 'low')
  assert.deepEqual(right.sources, ['visual'])
  const move = result.hints.find(hint => hint.channel === 'front-right')
  assert.match(move.text, /向下约 40 cm/)
  assert.match(move.text, /箱顶高度只是近似值/)
})

test('arrival evidence can support a vertical 3D correction when the path difference agrees', () => {
  const room = scan([
    { id: 'front-left', x: -1, y: 1.1, z: -Math.sqrt(3), yaw: 30 },
    { id: 'front-right', x: 1, y: 1.7, z: -Math.sqrt(3), yaw: -30 },
  ], 1.15)
  const evidence = pairHints(
    'front-left',
    'front-right',
    null,
    timing(0, 0.55, 0.05),
  )
  const result = suggestTargets(room, evidence)
  const right = targetFor(result, 'front-right')

  assert.ok(right)
  assert.equal(right.y, 1.1)
  assert.deepEqual(right.sources, ['visual', 'arrival'])
  const move = result.hints.find(hint => hint.channel === 'front-right')
  assert.match(move.text, /到达时间差/)
  assert.match(move.text, /向下约 60 cm/)
})
