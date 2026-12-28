// node --experimental-strip-types --test scripts/test-playback-layout.mjs
import test from 'node:test'
import assert from 'node:assert/strict'
import {
  encodedPlaybackLayout,
  pcmPlaybackLayout,
  readLayout,
  rememberLayout,
  runningLayout,
} from '../src/models/playbackLayout.ts'
import {
  activeChannelsForSweep,
  channelLayoutForDeviceType,
  layoutForDeviceType,
  speakerLayouts,
} from '../src/models/speakerLayouts.ts'

const tv = { id: 'HDMI', name: 'Living Room', channels: 2 }
const stream = { phase: 'streaming', device_name: tv.name }

test('HDMI can carry 5.1 while the PCM endpoint advertises stereo', () => {
  assert.equal(encodedPlaybackLayout(tv, stream), '5.1')
  assert.equal(runningLayout(tv, stream, null), '5.1')
  assert.equal(runningLayout(tv, { ...stream, device_name: 'Other' }, null), null)
  for (const phase of ['idle', 'priming', 'recovering-underrun', 'restoring-pcm', 'faulted']) {
    assert.equal(encodedPlaybackLayout(tv, { ...stream, phase }), null)
    assert.equal(runningLayout(tv, { ...stream, phase }, null), null)
  }
})

test('PCM follows the active output only', () => {
  const pcm = { upmix_enabled: true, selected_device_id: tv.id }
  for (const [channels, layout] of [[2, null], [4, '4.0'], [6, '5.1']]) {
    const device = { ...tv, channels }
    assert.equal(pcmPlaybackLayout(device, pcm), layout)
    assert.equal(runningLayout(device, null, pcm), layout)
    assert.equal(runningLayout(device, null, { ...pcm, upmix_enabled: false }), null)
    assert.equal(runningLayout(device, null, { ...pcm, selected_device_id: 'Other' }), null)
  }
})

test('5.0 is an actual five-speaker decoder layout without faking a 5.1 measurement', () => {
  const layout = speakerLayouts['5.0']
  assert.deepEqual(
    layout.speakers.map(speaker => speaker.id),
    ['front-left', 'center', 'front-right', 'surround-left', 'surround-right'],
  )
  assert.equal(layout.speakers.some(speaker => speaker.id === 'subwoofer'), false)
  assert.deepEqual(
    layout.speakers.map(speaker => speaker.outputChannel),
    [0, 2, 1, 3, 4],
  )
  assert.equal(layoutForDeviceType('5.0'), '5.0')
  assert.equal(channelLayoutForDeviceType('5.0'), 'stereo')
  assert.deepEqual(activeChannelsForSweep('5.0', 3), ['surround-left'])
  assert.deepEqual(activeChannelsForSweep('5.0', 4), ['surround-right'])
})

test('physical layout preferences are isolated and resettable per output', () => {
  const store = new Map()
  Object.defineProperty(globalThis, 'localStorage', { configurable: true, value: {
    getItem: key => store.get(key), setItem: (key, value) => store.set(key, value),
    removeItem: key => store.delete(key),
  } })
  try {
    rememberLayout(tv.id, '5.0')
    rememberLayout('USB', '2.1')
    assert.equal(readLayout(tv.id), '5.0')
    // The selected decoder wiring does not change the PCM or encoded stream capability.
    assert.equal(runningLayout(tv, stream, null), '5.1')
    assert.equal(runningLayout(tv, null, {
      upmix_enabled: true,
      selected_device_id: tv.id,
    }), null)
    rememberLayout(tv.id, 'auto')
    assert.equal(readLayout(tv.id), 'auto')
    assert.equal(readLayout('USB'), '2.1')
  } finally {
    delete globalThis.localStorage
  }
})
