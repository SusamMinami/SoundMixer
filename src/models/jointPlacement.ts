import type { DistanceChannelCompensation, MeasurementResult } from '../services/backend'
import type { SpeakerChannelId } from './speakerLayouts'

export interface JointProgress {
  stage: 'distance' | 'sweep' | 'analysis'
  message: string
  /** Fraction within this stage. */
  progress: number
  activeChannels: SpeakerChannelId[]
}

export interface JointReading {
  id: SpeakerChannelId
  label: string
  response: MeasurementResult
  timing: DistanceChannelCompensation
}

export interface JointSpeaker {
  id: SpeakerChannelId
  label: string
  timing: DistanceChannelCompensation
  /** Negative dB for recommended attenuation, zero when none. */
  trimDb: number
  needsCheck: boolean
  details: string[]
}

export interface JointPair {
  label: '前置' | '环绕'
  left: SpeakerChannelId
  right: SpeakerChannelId
  /** Signed left minus right, both for level and time. */
  levelDifferenceDb: number
  arrivalDifferenceMs: number
  shapeDifferenceDb: number
  passed: boolean
}

export interface JointResult {
  passed: boolean
  speakers: JointSpeaker[]
  pairs: JointPair[]
}
