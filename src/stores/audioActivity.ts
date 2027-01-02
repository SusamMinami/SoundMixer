import { invoke } from '@tauri-apps/api/core'
import type { SpeakerChannelId } from '../models/speakerLayouts'

const silent = [0, 0, 0, 0, 0, 0] as const
const slots: Record<SpeakerChannelId, number> = {
  'front-left': 0, 'front-right': 1, center: 2, subwoofer: 3, 'surround-left': 4, 'surround-right': 5,
}
let latest: readonly number[] = silent
let updated = 0
let generation = 0
let timer: number | undefined

// Sample post-fader peaks, never the stream's running flag or a lifetime maximum.
export function monitorOutput(device: string | null) {
  const session = ++generation
  window.clearTimeout(timer)
  latest = silent
  if (!device) return
  async function sample() {
    let data: readonly number[] = silent
    try {
      data = await invoke<number[]>('read_upmix_levels', { device })
    } catch { /* A disappearing session must settle to silence. */ }
    if (generation !== session) return
    latest = data?.length === 6 ? data : silent
    updated = performance.now()
    timer = window.setTimeout(sample, document.hidden ? 250 : 40)
  }
  void sample()
}

export function readAudioLevels(): readonly number[] {
  return performance.now() - updated < 160 ? latest : silent
}

export function auditionUpmixChannel(device: string, speaker: SpeakerChannelId) {
  return invoke<void>('audition_upmix_channel', { device, channel: slots[speaker] })
}
