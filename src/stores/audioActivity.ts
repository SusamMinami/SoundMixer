import { reactive } from 'vue'

// Global playback activity used by the scene's waveform ring.
// `streaming` stays true while the software is playing processed audio;
// `pulseUntil` briefly activates the ring for short one-shot sounds.
export const audioActivity = reactive({
  streaming: false,
  pulseUntil: 0,
})

export function setStreamingAudio(active: boolean) {
  audioActivity.streaming = active
}

export function pulseAudioActivity(durationMs = 1200) {
  const until = performance.now() + durationMs
  if (until > audioActivity.pulseUntil) audioActivity.pulseUntil = until
}

export function isAudioActive(now = performance.now()): boolean {
  return audioActivity.streaming || now < audioActivity.pulseUntil
}
