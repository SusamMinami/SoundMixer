import type { SpeakerLayoutId } from './speakerLayouts'
import type { EncodedStreamingStatus, EqBackendStatus } from '../services/backend'

export type LayoutChoice = 'auto' | SpeakerLayoutId

export function rememberLayout(outputId: string, layout: LayoutChoice) {
  if (!outputId) return
  try {
    const key = 'soundmixer.speakers.' + outputId
    if (layout === 'auto') localStorage.removeItem(key)
    else localStorage.setItem(key, layout)
  } catch { /* The current selection still works when storage is disabled. */ }
}

export function readLayout(outputId: string): LayoutChoice {
  if (!outputId) return 'auto'
  try {
    const value = localStorage.getItem('soundmixer.speakers.' + outputId)
    if (
      value === '2.0'
      || value === '2.1'
      || value === '4.0'
      || value === '5.0'
      || value === '5.1'
    ) return value
  } catch { /* Fall back to the output and profile. */ }
  return 'auto'
}

type PlaybackOutput = { id: string, name: string, channels: number }
type EncodedPlaybackStatus = Pick<EncodedStreamingStatus, 'phase' | 'device_name'>
type PcmPlaybackStatus = Pick<EqBackendStatus, 'upmix_enabled' | 'selected_device_id'>

// Encoded realtime upmix always emits a 5.1 AC-3/DTS stream. This describes
// the stream, independently from the decoder's actual speaker layout.
export function encodedPlaybackLayout(
  output: PlaybackOutput | null,
  stream: EncodedPlaybackStatus | null,
): SpeakerLayoutId | null {
  if (!output) return null
  return stream?.phase === 'streaming' && stream.device_name === output.name ? '5.1' : null
}

// PCM upmix can only run on a 4- or 6-channel endpoint owned by the active
// output. A stereo HDMI endpoint does not become multichannel PCM because a
// 5.0/5.1 speaker layout is selected for its decoder.
export function pcmPlaybackLayout(
  output: PlaybackOutput | null,
  pcm: PcmPlaybackStatus | null,
): SpeakerLayoutId | null {
  if (!output || !pcm?.upmix_enabled) return null
  if (pcm.selected_device_id && pcm.selected_device_id !== output.id) return null
  return output.channels === 4 ? '4.0' : output.channels === 6 ? '5.1' : null
}

// Encoded status is global, while PCM status is requested for an individual output.
// Preparing, recovering, stopping and a failed start are not active playback.
export function runningLayout(
  output: PlaybackOutput | null,
  stream: EncodedPlaybackStatus | null,
  pcm: PcmPlaybackStatus | null,
): SpeakerLayoutId | null {
  return encodedPlaybackLayout(output, stream) ?? pcmPlaybackLayout(output, pcm)
}
