import { computed } from 'vue'
import { compareResponses, pairHints, type PlacementHint } from '../models/placementAdvice'
import { layoutForDeviceType, speakerLayouts, type SpeakerChannelId } from '../models/speakerLayouts'
import { calibrationResult, config, distanceCompensation, failedMeasurements, measurementRecordResults, measurementResults, measurementSession } from './tuning'

export const placementHints = computed<PlacementHint[]>(() => {
  if (config.listeningMode !== 'fixed-position') return []
  const layout = speakerLayouts[layoutForDeviceType(config.deviceType)]
  const session = measurementSession.value
  const result = calibrationResult.value
  const points = session?.measurement_points ?? []
  const center = points.findIndex(p => p.offset_cm.every(n => n === 0))
  const complete = session && session.listening_mode === 'fixed-position' &&
    (!result || result.session_id === session.id) && center >= 0 &&
    !failedMeasurements.value.length && points.every((_, i) => measurementResults.value[i])
  if (!complete && !result) return []
  const timing = result ? result.distance_compensation : distanceCompensation.value
  function data(id: SpeakerChannelId) {
    const channel = layout.speakers.find(s => s.id === id)?.outputChannel
    if (channel == null) return {}
    const index = session?.channels.findIndex(c => c.output_channel === channel) ?? -1
    return {
      response: complete && session && index >= 0
        ? measurementRecordResults.value[center * session.channels.length + index + 1] : null,
      time: timing?.channels.find(c => c.output_channel === channel),
    }
  }
  function pair(left: SpeakerChannelId, right: SpeakerChannelId) {
    const a = data(left)
    const b = data(right)
    return pairHints(left, right,
      a.response && b.response ? compareResponses(a.response, b.response) : null,
      a.time && b.time ? [a.time, b.time] : undefined)
  }
  return [...pair('front-left', 'front-right'), ...pair('surround-left', 'surround-right')]
})
