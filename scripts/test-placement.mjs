import test from 'node:test'
import assert from 'node:assert/strict'
import { compareResponses, pairHints } from '../src/models/placementAdvice.ts'

const response = (...values) => ({
  frequencies_hz: values.map((_, i) => 200 + i * 200),
  magnitude_db: values,
})
const reference = response(0,0,0,0,0,0,0,0)
const pair = (...args) => pairHints('front-left', 'front-right', ...args)

test('level difference alone points to the quieter speaker without claiming rotation', () => {
  const result = compareResponses(reference, response(4,4,4,4,4,4,4,4))
  assert.equal(result.shapeDifferenceDb, 0)
  assert.deepEqual(pair(result).map(h => [h.channel, h.action]), [['front-left','move']])
})

test('spectral mismatch flags symmetry on both sides, without guessing which is rotated', () => {
  const result = compareResponses(reference, response(6,-6,6,-6,6,-6,6,-6))
  assert.deepEqual(pair(result).map(h => h.action), ['rotate','rotate'])
  assert.deepEqual(pair(compareResponses(reference, reference)), [])
  assert.equal(compareResponses(reference, response(1,2)), null)
})

test('relative delay advice respects timing uncertainty', () => {
  const timing = [0, 1].map(arrival_offset_ms => ({ arrival_offset_ms, repeatability_ms: 0.1 }))
  assert.equal(pair(null, timing)[0].channel, 'front-right')
  timing[0].repeatability_ms = 1
  assert.deepEqual(pair(null, timing), [])
})
