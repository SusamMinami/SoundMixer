import { reactive, ref } from 'vue'
import type {
  CalibrationResult,
  DistanceCompensationResult,
  MeasurementResult,
  MeasurementSessionInfo,
  ListeningMode,
  MicrophoneCalibrationProfile,
  NoiseProfileSummary,
  SubwooferIntegrationResult,
  UpmixConfig,
  UpmixMode,
} from '../services/backend'

export type DeviceType = 'wired' | 'bluetooth-pc' | 'bluetooth-phone' | '2.1' | '4.0' | '5.1'
export type ConnectionMode = 'web' | 'app' | 'usb'
export type TargetCurve = 'harman' | 'bk' | 'flat'

export interface MicrophoneLevelCalibration {
  noiseRmsDbfs: number
  signalRmsDbfs: number
  peakDbfs: number
  signalToNoiseDb: number
  sampleRate: number
  measuredAt: number
}

export interface TuningConfig {
  deviceType: DeviceType | null
  outputDeviceId: string | null
  usbInputDeviceId: string | null
  listeningMode: ListeningMode
  connectionMode: ConnectionMode
  hasKnobs: boolean
  hasOfficialApp: boolean
  eqBands: number
  targetCurve: TargetCurve
  customCurve: number[]
  measurementPoints: number
  useMixedPhase: boolean
  bassAdjust: number
  trebleAdjust: number
  upmixEnabled: boolean
  upmixMode: UpmixMode
  upmixCenterGain: number
  upmixSurroundGain: number
  upmixAmbience: number
  upmixLfeEnabled: boolean
}

export const config = reactive<TuningConfig>({
  deviceType: null,
  outputDeviceId: null,
  usbInputDeviceId: null,
  listeningMode: 'fixed-position',
  connectionMode: 'web',
  hasKnobs: false,
  hasOfficialApp: false,
  eqBands: 5,
  targetCurve: 'harman',
  customCurve: [],
  measurementPoints: 5,
  useMixedPhase: true,
  bassAdjust: 0,
  trebleAdjust: 0,
  upmixEnabled: false,
  upmixMode: 'music',
  upmixCenterGain: -3,
  upmixSurroundGain: -6,
  upmixAmbience: 0.62,
  upmixLfeEnabled: false,
})

export const phoneConnected = ref(false)
export const serverUrl = ref('')
export const usbMicrophoneCalibration = ref<MicrophoneCalibrationProfile | null>(null)
export const microphoneLevelCalibration = ref<MicrophoneLevelCalibration | null>(null)
export const measurementSession = ref<MeasurementSessionInfo | null>(null)
export const ambientNoiseProfile = ref<NoiseProfileSummary | null>(null)
export const subwooferIntegration = ref<SubwooferIntegrationResult | null>(null)
export const distanceCompensation = ref<DistanceCompensationResult | null>(null)
export const measurementResults = ref<MeasurementResult[]>([])
export const roomScanResults = ref<MeasurementResult[]>([])
export const calibrationResult = ref<CalibrationResult | null>(null)
export const correctionEnabled = ref(false)
export const activeProfileId = ref<string | null>(null)
export const activeProfileName = ref('')
export const loadedProfileId = ref<string | null>(null)
export const loadedProfileName = ref('')

export function currentUpmixConfig(sampleRate = 48_000): UpmixConfig | null {
  if (
    !config.upmixEnabled
    || (config.deviceType !== '4.0' && config.deviceType !== '5.1')
  ) return null
  const modeDefaults = {
    music: { centerFocus: 0.72, outputGain: -4 },
    cinema: { centerFocus: 0.90, outputGain: -5 },
    ambient: { centerFocus: 0.45, outputGain: -5 },
  }[config.upmixMode]
  return {
    sample_rate: sampleRate,
    fft_size: 2048,
    mode: config.upmixMode,
    center_gain_db: config.upmixCenterGain,
    surround_gain_db: config.upmixSurroundGain,
    center_focus: modeDefaults.centerFocus,
    ambience: config.upmixAmbience,
    lfe_enabled: config.deviceType === '5.1' && config.upmixLfeEnabled,
    lfe_gain_db: -10,
    lfe_cutoff_hz: 100,
    output_gain_db: modeDefaults.outputGain,
  }
}
