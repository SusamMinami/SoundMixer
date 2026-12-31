// node --experimental-strip-types --test scripts/test-joint-placement-analysis.mjs
import test from 'node:test'
import assert from 'node:assert/strict'
import { analyzePlacement } from '../src/models/placementAnalysis.ts'

const CHANNELS = {
  'front-left': { label: '左前置音箱', output_channel: 0 },
  'front-right': { label: '右前置音箱', output_channel: 1 },
  center: { label: '中置音箱', output_channel: 2 },
  subwoofer: { label: '低频效果声道', output_channel: 3 },
  'surround-left': { label: '左环绕音箱', output_channel: 4 },
  'surround-right': { label: '右环绕音箱', output_channel: 5 },
}

const frequencies = Array.from({ length: 16 }, (_, index) => 200 + index * 200)
const flat = (value = 0, count = 16) => Array(count).fill(value)
const alternating = (peak = 6) => (
  Array.from({ length: 16 }, (_, index) => (index % 2 === 0 ? peak : -peak))
)

function response(magnitudeDb, count = magnitudeDb.length) {
  return {
    sample_rate: 48_000,
    sweep_offset_samples: 0,
    impulse_response: [],
    frequencies_hz: frequencies.slice(0, count),
    magnitude_db: [...magnitudeDb],
    residual_db: null,
  }
}

function reading(id, options = {}) {
  const channel = CHANNELS[id] ?? { label: id, output_channel: 0 }
  const label = options.label ?? channel.label
  const arrival = options.arrival ?? 0
  const repeat = options.repeat ?? 0.1
  const magnitudes = options.magnitudes ?? flat()
  return {
    id,
    label,
    response: options.response ?? response(magnitudes),
    timing: {
      id,
      label,
      output_channel: channel.output_channel,
      arrival_offset_ms: arrival,
      relative_distance_m: arrival / 1_000 * 343,
      compensation_delay_ms: 0,
      repeatability_ms: repeat,
    },
  }
}

const speaker = (result, id) => result.speakers.find((item) => item.id === id)
const pair = (result, label) => result.pairs.find((item) => item.label === label)
const closeTo = (actual, expected, epsilon = 1e-9) => {
  assert.ok(
    Math.abs(actual - expected) <= epsilon,
    `expected ${actual} to be within ${epsilon} of ${expected}`,
  )
}

function fiveChannelReadings(overrides = {}) {
  return [
    reading('front-left', overrides['front-left']),
    reading('front-right', overrides['front-right']),
    reading('center', overrides.center),
    reading('surround-left', overrides['surround-left']),
    reading('surround-right', overrides['surround-right']),
  ]
}

test('balanced front pair passes without attenuation and is pure over its inputs', () => {
  const readings = [
    reading('front-left', { arrival: 0 }),
    reading('front-right', { arrival: 0.05 }),
  ]
  const snapshot = structuredClone(readings)
  const result = analyzePlacement(readings)

  assert.equal(result.passed, true)
  assert.equal(result.pairs.length, 1)
  const front = pair(result, '前置')
  assert.equal(front.left, 'front-left')
  assert.equal(front.right, 'front-right')
  assert.equal(front.levelDifferenceDb, 0)
  closeTo(front.arrivalDifferenceMs, -0.05)
  assert.equal(front.shapeDifferenceDb, 0)
  assert.equal(front.passed, true)
  for (const id of ['front-left', 'front-right']) {
    const item = speaker(result, id)
    assert.equal(item.trimDb, 0)
    assert.equal(item.needsCheck, false)
    assert.ok(item.details.some((text) => /成对核查通过/.test(text)))
  }
  assert.deepEqual(readings, snapshot)
})

test('software trim attenuates only the louder side, capped at 6 dB', () => {
  const leftLouder = analyzePlacement([
    reading('front-left', { magnitudes: flat(4) }),
    reading('front-right', { magnitudes: flat(0) }),
  ])
  assert.equal(leftLouder.passed, false)
  assert.equal(speaker(leftLouder, 'front-left').trimDb, -4)
  assert.equal(speaker(leftLouder, 'front-right').trimDb, 0)
  assert.equal(speaker(leftLouder, 'front-left').needsCheck, false)
  assert.equal(speaker(leftLouder, 'front-right').needsCheck, true)
  assert.match(
    speaker(leftLouder, 'front-left').details.join('\n'),
    /只衰减较响的本声道约 4\.0 dB.*不提升较轻侧/,
  )
  assert.match(
    speaker(leftLouder, 'front-right').details.join('\n'),
    /比另一侧低 4\.0 dB/,
  )

  const rightLouder = analyzePlacement([
    reading('front-left', { magnitudes: flat(-9) }),
    reading('front-right', { magnitudes: flat(0) }),
  ])
  assert.equal(speaker(rightLouder, 'front-left').trimDb, 0)
  assert.equal(speaker(rightLouder, 'front-right').trimDb, -6)
  assert.match(
    speaker(rightLouder, 'front-right').details.join('\n'),
    /上限为 6\.0 dB/,
  )
  assert.equal(
    rightLouder.speakers.filter((item) => item.trimDb < 0).length,
    1,
  )

  const tinyDifference = analyzePlacement([
    reading('front-left', { magnitudes: flat(0.4) }),
    reading('front-right', { magnitudes: flat(0) }),
  ])
  assert.equal(tinyDifference.passed, true)
  assert.ok(tinyDifference.speakers.every((item) => item.trimDb === 0))
})

test('spectral shape mismatch asks both sides to check symmetry without trimming', () => {
  const result = analyzePlacement([
    reading('front-left', { magnitudes: flat(0) }),
    reading('front-right', { magnitudes: alternating(6) }),
  ])
  const front = pair(result, '前置')

  assert.equal(result.passed, false)
  closeTo(front.levelDifferenceDb, 0)
  closeTo(front.shapeDifferenceDb, 6)
  assert.equal(front.passed, false)
  for (const id of ['front-left', 'front-right']) {
    const item = speaker(result, id)
    assert.equal(item.trimDb, 0)
    assert.equal(item.needsCheck, true)
    assert.match(item.details.join('\n'), /频响形状/)
  }
})

test('pair arrival difference uses repeatability as combined uncertainty', () => {
  const flagged = analyzePlacement([
    reading('front-left', { arrival: 1, repeat: 0.1 }),
    reading('front-right', { arrival: 0, repeat: 0.1 }),
  ])
  const flaggedPair = pair(flagged, '前置')
  assert.equal(flagged.passed, false)
  closeTo(flaggedPair.arrivalDifferenceMs, 1)
  assert.equal(flaggedPair.passed, false)
  assert.equal(speaker(flagged, 'front-left').needsCheck, true)
  assert.equal(speaker(flagged, 'front-right').needsCheck, false)
  assert.match(
    speaker(flagged, 'front-left').details.join('\n'),
    /到达时间差/,
  )

  const tolerated = analyzePlacement([
    reading('front-left', { arrival: 0.8, repeat: 0.5 }),
    reading('front-right', { arrival: 0, repeat: 0.5 }),
  ])
  assert.equal(tolerated.passed, true)
  assert.equal(pair(tolerated, '前置').passed, true)
  assert.ok(tolerated.speakers.every((item) => !item.needsCheck))
  assert.doesNotMatch(
    tolerated.speakers.flatMap((item) => item.details).join('\n'),
    /依据：到达时间差/,
  )
})

test('unstable pair repeatability fails arrival quality and asks for retest', () => {
  const result = analyzePlacement([
    reading('front-left', { arrival: 0, repeat: 0.9 }),
    reading('front-right', { arrival: 0, repeat: 0.1 }),
  ])
  assert.equal(result.passed, false)
  assert.equal(pair(result, '前置').passed, false)
  assert.equal(speaker(result, 'front-left').needsCheck, true)
  assert.match(
    speaker(result, 'front-left').details.join('\n'),
    /重复性为 0\.90 ms.*超出 0\.75 ms/,
  )
})

test('surround level and arrival case flags only the quieter and later side', () => {
  const result = analyzePlacement(
    fiveChannelReadings({
      'surround-left': { magnitudes: flat(3.6), arrival: 0 },
      'surround-right': { magnitudes: flat(0), arrival: 1.8 },
    }),
  )
  const surround = pair(result, '环绕')

  assert.equal(result.passed, false)
  assert.equal(surround.passed, false)
  closeTo(surround.levelDifferenceDb, 3.6)
  closeTo(surround.arrivalDifferenceMs, -1.8)
  closeTo(speaker(result, 'surround-left').trimDb, -3.6)
  assert.equal(speaker(result, 'surround-left').needsCheck, false)
  assert.equal(speaker(result, 'surround-right').trimDb, 0)
  assert.equal(speaker(result, 'surround-right').needsCheck, true)
  assert.ok(
    result.speakers
      .filter((item) => item.needsCheck)
      .map((item) => item.id)
      .every((id) => id === 'surround-right'),
  )
  assert.match(
    speaker(result, 'surround-right').details.join('\n'),
    /到达时间差/,
  )
  assert.match(
    speaker(result, 'surround-right').details.join('\n'),
    /比另一侧低 3\.6 dB/,
  )
})

test('center checks valid response and relative arrival without producing trim', () => {
  const withinThreshold = analyzePlacement(
    fiveChannelReadings({ center: { arrival: -0.2 } }),
  )
  const center = speaker(withinThreshold, 'center')
  assert.equal(withinThreshold.passed, true)
  assert.equal(center.trimDb, 0)
  assert.equal(center.needsCheck, false)
  assert.match(center.details.join('\n'), /有效频响覆盖 200 Hz–4 kHz/)
  assert.match(center.details.join('\n'), /相对到达测量有效.*偏早 0\.20 ms/)
  assert.match(center.details.join('\n'), /三轮重复性 0\.10 ms/)
  assert.match(center.details.join('\n'), /不能换算绝对距离.*不能判断左右方向/)

  // A center speaker is normally closer than the front pair without a fault.
  const closerCenter = analyzePlacement(
    fiveChannelReadings({ center: { arrival: -1.4 } }),
  )
  const closerDraft = speaker(closerCenter, 'center')
  assert.equal(closerCenter.passed, true)
  assert.equal(closerDraft.trimDb, 0)
  assert.equal(closerDraft.needsCheck, false)
  assert.match(closerDraft.details.join('\n'), /偏早 1\.40 ms/)
  assert.match(closerDraft.details.join('\n'), /交由正式距离补偿统一对齐/)

  const unstableCenter = analyzePlacement(
    fiveChannelReadings({ center: { arrival: -0.2, repeat: 0.9 } }),
  )
  const flaggedCenter = speaker(unstableCenter, 'center')
  assert.equal(unstableCenter.passed, false)
  assert.equal(flaggedCenter.trimDb, 0)
  assert.equal(flaggedCenter.needsCheck, true)
  assert.match(flaggedCenter.details.join('\n'), /重复性为 0\.90 ms.*超出 0\.75 ms/)
})

test('center rejects insufficient effective response and invalid timing', () => {
  const shortResponse = analyzePlacement(
    fiveChannelReadings({
      center: { response: response(flat(0, 7), 7) },
    }),
  )
  assert.equal(shortResponse.passed, false)
  assert.equal(speaker(shortResponse, 'center').needsCheck, true)
  assert.match(
    speaker(shortResponse, 'center').details.join('\n'),
    /有效频响不足.*至少|有效频点少于 8 个/,
  )

  const invalidTiming = analyzePlacement(
    fiveChannelReadings({ center: { arrival: Number.NaN } }),
  )
  assert.equal(invalidTiming.passed, false)
  assert.equal(speaker(invalidTiming, 'center').needsCheck, true)
  assert.match(
    speaker(invalidTiming, 'center').details.join('\n'),
    /相对到达时间或重复性数据无效/,
  )
})

test('all project speaker layouts are supported', () => {
  const layouts = [
    {
      id: '2.0',
      ids: ['front-left', 'front-right'],
      pairLabels: ['前置'],
    },
    {
      id: '2.1',
      ids: ['front-left', 'front-right'],
      pairLabels: ['前置'],
    },
    {
      id: '4.0',
      ids: ['front-left', 'front-right', 'surround-left', 'surround-right'],
      pairLabels: ['前置', '环绕'],
    },
    {
      id: '5.0',
      ids: [
        'front-left',
        'front-right',
        'center',
        'surround-left',
        'surround-right',
      ],
      pairLabels: ['前置', '环绕'],
    },
    {
      id: '5.1',
      ids: [
        'front-left',
        'front-right',
        'center',
        'surround-left',
        'surround-right',
      ],
      pairLabels: ['前置', '环绕'],
    },
  ]

  for (const layout of layouts) {
    const result = analyzePlacement(layout.ids.map((id) => reading(id)))
    assert.equal(result.passed, true, `${layout.id} should pass`)
    assert.equal(result.speakers.length, layout.ids.length, layout.id)
    assert.deepEqual(
      result.pairs.map((item) => item.label),
      layout.pairLabels,
      layout.id,
    )
    assert.ok(
      result.speakers.every((item) => item.details.length > 0),
      `${layout.id} should provide details for every speaker`,
    )
  }

  const stereoWithSubwoofer = analyzePlacement([
    reading('front-left'),
    reading('front-right'),
    reading('subwoofer'),
  ])
  assert.equal(stereoWithSubwoofer.passed, true)
  assert.equal(speaker(stereoWithSubwoofer, 'subwoofer').trimDb, 0)
  assert.equal(speaker(stereoWithSubwoofer, 'subwoofer').needsCheck, false)
  assert.match(
    speaker(stereoWithSubwoofer, 'subwoofer').details.join('\n'),
    /不参与联合摆位/,
  )

  const fullFiveOne = analyzePlacement([
    ...fiveChannelReadings(),
    reading('subwoofer'),
  ])
  assert.equal(fullFiveOne.passed, true)
  assert.equal(fullFiveOne.speakers.length, 6)
  assert.equal(speaker(fullFiveOne, 'subwoofer').trimDb, 0)
})

test('incomplete pairs and too few response bins fail safely with retest advice', () => {
  const missingFrontRight = analyzePlacement([reading('front-left')])
  assert.equal(missingFrontRight.passed, false)
  assert.equal(missingFrontRight.pairs.length, 1)
  assert.equal(missingFrontRight.pairs[0].passed, false)
  assert.equal(speaker(missingFrontRight, 'front-left').needsCheck, true)
  assert.match(
    speaker(missingFrontRight, 'front-left').details.join('\n'),
    /缺少右前置/,
  )

  const sparse = analyzePlacement([
    reading('front-left', { response: response(flat(0, 7), 7) }),
    reading('front-right', { response: response(flat(0, 7), 7) }),
  ])
  assert.equal(sparse.passed, false)
  assert.equal(speaker(sparse, 'front-left').trimDb, 0)
  assert.equal(speaker(sparse, 'front-right').trimDb, 0)
  assert.ok(sparse.speakers.every((item) => item.needsCheck))
  assert.ok(
    sparse.speakers.every((item) => (
      /有效频响.*至少需要 8 个|有效频点少于 8 个/.test(item.details.join('\n'))
    )),
  )

  const missingSurroundRight = analyzePlacement([
    reading('front-left'),
    reading('front-right'),
    reading('surround-left'),
  ])
  assert.equal(missingSurroundRight.passed, false)
  assert.equal(pair(missingSurroundRight, '前置').passed, true)
  assert.equal(pair(missingSurroundRight, '环绕').passed, false)
  assert.equal(speaker(missingSurroundRight, 'surround-left').needsCheck, true)
  assert.match(
    speaker(missingSurroundRight, 'surround-left').details.join('\n'),
    /缺少右环绕/,
  )
})

test('details give relative actions without inventing geometry or left/right direction', () => {
  const result = analyzePlacement(
    fiveChannelReadings({
      'front-left': { magnitudes: flat(4), arrival: 1 },
      'front-right': { magnitudes: flat(0) },
      center: { arrival: 1.2, repeat: 0.9 },
      'surround-left': { magnitudes: flat(0) },
      'surround-right': { magnitudes: alternating(6) },
    }),
  )
  const details = result.speakers.flatMap((item) => item.details).join('\n')

  assert.equal(result.passed, false)
  assert.doesNotMatch(details, /\d+(\.\d+)?\s*(?:cm|厘米|°)\b/i)
  assert.doesNotMatch(details, /\d+(\.\d+)?\s*米/)
  assert.doesNotMatch(details, /左移|右移|向左移|向右移|更靠左|更靠右/)
  assert.match(details, /重新联合测试|重新测试/)
})
