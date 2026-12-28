import { computed, reactive, ref } from 'vue'
import type {
  CalibrationResult,
  DistanceCompensationResult,
  FailedMeasurementInfo,
  GraphicEqBand,
  MeasurementResult,
  MeasurementRecoveryInfo,
  MeasurementSessionInfo,
  MeasurementSessionContext,
  ListeningMode,
  MicrophoneCalibrationProfile,
  NoiseProfileSummary,
  RawRecordingInfo,
  SubwooferIntegrationResult,
  UpmixConfig,
  UpmixMode,
  VerificationChannelResult,
} from '../services/backend'
import { getMeasurementRecovery } from '../services/backend'

export type DeviceType = 'wired' | 'bluetooth-pc' | 'bluetooth-phone' | '2.1' | '4.0' | '5.1'
export type ConnectionMode = 'web' | 'app' | 'usb'
export type TargetCurve = 'harman' | 'bk' | 'flat'

export const GRAPHIC_EQ_FREQUENCIES = [
  20, 25, 31.5, 40, 50, 63, 80, 100,
  125, 160, 200, 250, 315, 400, 500, 630,
  800, 1_000, 1_250, 1_600, 2_000, 2_500, 3_150, 4_000,
  5_000, 6_300, 8_000, 10_000, 12_500, 16_000, 18_000, 20_000,
] as const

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
  upmixHfRestoreEnabled: boolean
}

export const config = reactive<TuningConfig>({
  deviceType: null,
  outputDeviceId: null,
  usbInputDeviceId: null,
  listeningMode: 'fixed-position',
  connectionMode: 'web',
  hasKnobs: false,
  hasOfficialApp: false,
  eqBands: 32,
  targetCurve: 'harman',
  customCurve: GRAPHIC_EQ_FREQUENCIES.map(() => 0),
  measurementPoints: 7,
  useMixedPhase: true,
  bassAdjust: 0,
  trebleAdjust: 0,
  upmixEnabled: false,
  upmixMode: 'music',
  upmixCenterGain: -3,
  upmixSurroundGain: -6,
  upmixAmbience: 0.62,
  upmixLfeEnabled: false,
  upmixHfRestoreEnabled: false,
})

export const phoneConnected = ref(false)
export const serverUrl = ref('')
export const channelVerificationDeviceId = ref<string | null>(null)
export const verifiedOutputChannels = ref<number[]>([])
export const usbMicrophoneCalibration = ref<MicrophoneCalibrationProfile | null>(null)
export const microphoneLevelCalibration = ref<MicrophoneLevelCalibration | null>(null)
export const measurementSession = ref<MeasurementSessionInfo | null>(null)
export const ambientNoiseProfile = ref<NoiseProfileSummary | null>(null)
export const subwooferIntegration = ref<SubwooferIntegrationResult | null>(null)
export const subwooferHardwareValidated = ref(false)
export const distanceCompensation = ref<DistanceCompensationResult | null>(null)
export const measurementResults = ref<MeasurementResult[]>([])
export const roomScanResults = ref<MeasurementResult[]>([])
export const measurementRecordResults = ref<Record<number, MeasurementResult>>({})
export const failedMeasurements = ref<FailedMeasurementInfo[]>([])
export const rawRecordings = ref<RawRecordingInfo[]>([])
export const rawRecordingDirectory = ref('')
export const measurementRecoveryUpdatedAt = ref<number | null>(null)
export const hasResumableMeasurement = computed(() => (
  !!measurementSession.value
  && (
    Object.keys(measurementRecordResults.value).length > 0
    || failedMeasurements.value.length > 0
  )
))
export const calibrationResult = ref<CalibrationResult | null>(null)
export const verificationResults = ref<VerificationChannelResult[]>([])
export const correctionEnabled = ref(false)
export const activeProfileId = ref<string | null>(null)
export const activeProfileName = ref('')
export const loadedProfileId = ref<string | null>(null)
export const loadedProfileName = ref('')

export function currentMeasurementContext(): MeasurementSessionContext {
  return {
    device_type: config.deviceType ?? 'wired',
    output_device_id: config.outputDeviceId,
    connection_mode: config.connectionMode,
  }
}

export function setMeasurementSession(session: MeasurementSessionInfo): void {
  measurementSession.value = session
  rawRecordingDirectory.value = session.raw_directory
}

export function applyMeasurementRecovery(recovery: MeasurementRecoveryInfo): void {
  setMeasurementSession(recovery.session)
  if (
    ['wired', 'bluetooth-pc', 'bluetooth-phone', '2.1', '4.0', '5.1']
      .includes(recovery.context.device_type)
  ) {
    config.deviceType = recovery.context.device_type as DeviceType
  }
  if (['web', 'app', 'usb'].includes(recovery.context.connection_mode)) {
    config.connectionMode = recovery.context.connection_mode as ConnectionMode
  }
  config.outputDeviceId = recovery.context.output_device_id
  config.listeningMode = recovery.session.listening_mode
  ambientNoiseProfile.value = recovery.noise_profile
  distanceCompensation.value = recovery.distance_compensation
  measurementRecordResults.value = Object.fromEntries(
    Object.entries(recovery.measurements).map(([key, value]) => [Number(key), value]),
  )
  failedMeasurements.value = recovery.failed_measurements
  rawRecordings.value = recovery.raw_recordings
  rawRecordingDirectory.value = recovery.raw_directory
  measurementRecoveryUpdatedAt.value = recovery.updated_at
  rebuildMeasurementSummaries()
}

export async function restoreMeasurementSession(): Promise<MeasurementRecoveryInfo | null> {
  const recovery = await getMeasurementRecovery()
  if (recovery) applyMeasurementRecovery(recovery)
  return recovery
}

export function updateMeasurementRecord(key: number, result: MeasurementResult): void {
  measurementRecordResults.value = {
    ...measurementRecordResults.value,
    [key]: result,
  }
  failedMeasurements.value = failedMeasurements.value.filter(
    (failure) => failure.measurement_key !== key,
  )
  rebuildMeasurementSummaries()
}

export function markMeasurementRecordFailed(
  key: number,
  failure: FailedMeasurementInfo,
): void {
  const records = { ...measurementRecordResults.value }
  delete records[key]
  measurementRecordResults.value = records
  failedMeasurements.value = [
    ...failedMeasurements.value.filter((item) => item.measurement_key !== key),
    failure,
  ]
  rebuildMeasurementSummaries()
}

export function resetMeasurementRecoveryState(): void {
  measurementRecordResults.value = {}
  failedMeasurements.value = []
  rawRecordings.value = []
  rawRecordingDirectory.value = ''
  measurementRecoveryUpdatedAt.value = null
}

export function resetFormalMeasurements(): void {
  measurementRecordResults.value = {}
  failedMeasurements.value = []
  measurementResults.value = []
  roomScanResults.value = []
  calibrationResult.value = null
  verificationResults.value = []
  correctionEnabled.value = false
}

export function rebuildMeasurementSummaries(): void {
  const session = measurementSession.value
  if (!session) {
    measurementResults.value = []
    roomScanResults.value = []
    return
  }
  const failed = new Set(failedMeasurements.value.map((item) => item.measurement_key))
  if (session.listening_mode === 'whole-room') {
    const scans: MeasurementResult[] = []
    session.channels.forEach((_, channelIndex) => {
      const key = channelIndex + 1
      const result = measurementRecordResults.value[key]
      if (result && !failed.has(key)) scans[channelIndex] = result
    })
    roomScanResults.value = scans
    const visible = session.channels
      .map((channel, index) => ({ channel, result: scans[index] }))
      .filter(({ channel, result }) => !channel.is_lfe && !!result)
    if (visible.length !== session.channels.filter((channel) => !channel.is_lfe).length) {
      measurementResults.value = []
      return
    }
    const reference = visible[0]?.result
    if (!reference) {
      measurementResults.value = []
      return
    }
    measurementResults.value = [{
      ...reference,
      magnitude_db: reference.magnitude_db.map((_, frequencyIndex) => {
        const power = visible.reduce(
          (sum, item) => sum + 10 ** (item.result!.magnitude_db[frequencyIndex] / 10),
          0,
        ) / visible.length
        return 10 * Math.log10(power)
      }),
    }]
    return
  }

  const points: MeasurementResult[] = []
  const channelCount = session.channels.length
  const pointCount = session.measurement_points.length || config.measurementPoints
  for (let pointIndex = 0; pointIndex < pointCount; pointIndex++) {
    const entries = session.channels.map((channel, channelIndex) => {
      const key = pointIndex * channelCount + channelIndex + 1
      return {
        channel,
        result: failed.has(key) ? undefined : measurementRecordResults.value[key],
      }
    })
    if (entries.some(({ result }) => !result)) continue
    const displayed = entries.filter(({ channel }) => !channel.is_lfe)
    const source = displayed.length ? displayed : entries
    const reference = source[0].result!
    points[pointIndex] = {
      ...reference,
      magnitude_db: reference.magnitude_db.map((_, frequencyIndex) => {
        const linear = source.reduce(
          (sum, item) => sum + 10 ** (item.result!.magnitude_db[frequencyIndex] / 20),
          0,
        ) / source.length
        return 20 * Math.log10(linear)
      }),
    }
  }
  measurementResults.value = points
  roomScanResults.value = []
}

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
    hf_restore_enabled: config.upmixHfRestoreEnabled,
  }
}

export function currentGraphicEqBands(): GraphicEqBand[] {
  return GRAPHIC_EQ_FREQUENCIES.map((frequency, index) => ({
    frequency_hz: frequency,
    gain_db: Number((config.customCurve[index] ?? 0).toFixed(1)),
  }))
}

export function restoreGraphicEqBands(bands: GraphicEqBand[]): void {
  config.customCurve = GRAPHIC_EQ_FREQUENCIES.map((frequency) => {
    const band = bands.find(
      (candidate) => Math.abs(candidate.frequency_hz - frequency) < 0.1,
    )
    return Number((band?.gain_db ?? 0).toFixed(1))
  })
}
