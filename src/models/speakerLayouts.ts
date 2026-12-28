import type { ChannelLayout } from '../services/backend'

export type SpeakerLayoutId = '2.0' | '2.1' | '4.0' | '5.0' | '5.1'

export type SpeakerChannelId =
  | 'front-left'
  | 'front-right'
  | 'center'
  | 'subwoofer'
  | 'surround-left'
  | 'surround-right'

export type SpeakerModelKind = 'tower' | 'center' | 'subwoofer'

export interface SpeakerPlacement {
  id: SpeakerChannelId
  label: string
  shortLabel: string
  kind: SpeakerModelKind
  position: [number, number, number]
  azimuthDeg: number
  toeInDeg: number
  outputChannel: number | null
}

export interface SpeakerLayout {
  id: SpeakerLayoutId
  label: string
  description: string
  listenerPosition: [number, number, number]
  speakers: SpeakerPlacement[]
}

const frontLeft: SpeakerPlacement = {
  id: 'front-left',
  label: '左前置音箱',
  shortLabel: 'L',
  kind: 'tower',
  position: [-2.15, 0, -2.05],
  azimuthDeg: -30,
  toeInDeg: 18,
  outputChannel: 0,
}

const frontRight: SpeakerPlacement = {
  id: 'front-right',
  label: '右前置音箱',
  shortLabel: 'R',
  kind: 'tower',
  position: [2.15, 0, -2.05],
  azimuthDeg: 30,
  toeInDeg: 18,
  outputChannel: 1,
}

const center: SpeakerPlacement = {
  id: 'center',
  label: '中置音箱',
  shortLabel: 'C',
  kind: 'center',
  position: [0, 0, -2.48],
  azimuthDeg: 0,
  toeInDeg: 0,
  outputChannel: 2,
}

const subwoofer: SpeakerPlacement = {
  id: 'subwoofer',
  label: '低音炮',
  shortLabel: 'SUB',
  kind: 'subwoofer',
  position: [-1.18, 0, -2.58],
  azimuthDeg: -12,
  toeInDeg: 0,
  outputChannel: null,
}

const lfe: SpeakerPlacement = {
  ...subwoofer,
  label: '低频效果声道',
  shortLabel: 'LFE',
  outputChannel: 3,
}

const surroundLeft: SpeakerPlacement = {
  id: 'surround-left',
  label: '左环绕音箱',
  shortLabel: 'SL',
  kind: 'tower',
  position: [-2.4, 0, 1.62],
  azimuthDeg: -110,
  toeInDeg: 24,
  outputChannel: 4,
}

const surroundRight: SpeakerPlacement = {
  id: 'surround-right',
  label: '右环绕音箱',
  shortLabel: 'SR',
  kind: 'tower',
  position: [2.4, 0, 1.62],
  azimuthDeg: 110,
  toeInDeg: 24,
  outputChannel: 5,
}

const quadSurroundLeft: SpeakerPlacement = {
  ...surroundLeft,
  label: '左后环绕音箱',
  shortLabel: 'RL',
  outputChannel: 2,
}

const quadSurroundRight: SpeakerPlacement = {
  ...surroundRight,
  label: '右后环绕音箱',
  shortLabel: 'RR',
  outputChannel: 3,
}

const fiveZeroSurroundLeft: SpeakerPlacement = {
  ...surroundLeft,
  outputChannel: 3,
}

const fiveZeroSurroundRight: SpeakerPlacement = {
  ...surroundRight,
  outputChannel: 4,
}

export const speakerLayouts: Record<SpeakerLayoutId, SpeakerLayout> = {
  '2.0': {
    id: '2.0',
    label: '2.0 立体声',
    description: '左右音箱与主听音位形成约 60° 夹角',
    listenerPosition: [0, 0, 1.72],
    speakers: [frontLeft, frontRight],
  },
  '2.1': {
    id: '2.1',
    label: '2.1 立体声',
    description: '左右音箱负责定位，低音炮由系统分频联动',
    listenerPosition: [0, 0, 1.72],
    speakers: [frontLeft, frontRight, subwoofer],
  },
  '4.0': {
    id: '4.0',
    label: '4.0 四声道',
    description: '左右前置与约 110° 左右后环绕组成的无中置、无低音炮布局',
    listenerPosition: [0, 0, 0.92],
    speakers: [frontLeft, frontRight, quadSurroundLeft, quadSurroundRight],
  },
  '5.0': {
    id: '5.0',
    label: '5.0 环绕声',
    description: '前方三声道与约 110° 左右环绕组成，无独立低音炮',
    listenerPosition: [0, 0, 0.92],
    speakers: [
      frontLeft,
      center,
      frontRight,
      fiveZeroSurroundLeft,
      fiveZeroSurroundRight,
    ],
  },
  '5.1': {
    id: '5.1',
    label: '5.1 环绕声',
    description: '前方三声道、低音炮与约 110° 后环绕布局',
    listenerPosition: [0, 0, 0.92],
    speakers: [
      frontLeft,
      center,
      frontRight,
      lfe,
      surroundLeft,
      surroundRight,
    ],
  },
}

export function layoutForDeviceType(
  deviceType: string | null | undefined,
): SpeakerLayoutId {
  if (deviceType === '2.1') return '2.1'
  if (deviceType === '4.0') return '4.0'
  if (deviceType === '5.0') return '5.0'
  if (deviceType === '5.1') return '5.1'
  return '2.0'
}

export function channelLayoutForDeviceType(
  deviceType: string | null | undefined,
): ChannelLayout {
  if (deviceType === '4.0') return 'surround-4.0'
  if (deviceType === '5.1') return 'surround-5.1'
  // Measurement sessions only support stereo, 4.0 and 5.1 PCM. A 5.0
  // decoder layout must not be opened as a six-channel 5.1 measurement.
  return 'stereo'
}

export function activeChannelsForSweep(
  layout: SpeakerLayoutId,
  channel: number,
): SpeakerChannelId[] {
  const speaker = speakerLayouts[layout].speakers.find(
    (item) => item.outputChannel === channel,
  )
  if (!speaker) return []
  return layout === '2.1' && channel < 2
    ? [speaker.id, 'subwoofer']
    : [speaker.id]
}
