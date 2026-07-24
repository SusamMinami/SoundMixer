import { reactive, ref } from 'vue'
import type {
  CalibrationResult,
  MeasurementResult,
  MeasurementSessionInfo,
  MicrophoneCalibrationProfile,
  NoiseProfileSummary,
} from '../services/backend'

export type DeviceType = 'wired' | 'bluetooth-pc' | 'bluetooth-phone' | '2.1' | '5.1'
export type ConnectionMode = 'web' | 'app' | 'usb'
export type TargetCurve = 'harman' | 'bk' | 'flat'

export interface TuningConfig {
  deviceType: DeviceType | null
  outputDeviceId: string | null
  usbInputDeviceId: string | null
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
}

export const config = reactive<TuningConfig>({
  deviceType: null,
  outputDeviceId: null,
  usbInputDeviceId: null,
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
})

export const phoneConnected = ref(false)
export const serverUrl = ref('')
export const usbMicrophoneCalibration = ref<MicrophoneCalibrationProfile | null>(null)
export const measurementSession = ref<MeasurementSessionInfo | null>(null)
export const ambientNoiseProfile = ref<NoiseProfileSummary | null>(null)
export const measurementResults = ref<MeasurementResult[]>([])
export const calibrationResult = ref<CalibrationResult | null>(null)
export const correctionEnabled = ref(false)
