import { invoke, isTauri } from '@tauri-apps/api/core'

export interface ServerInfo {
  transport: 'webrtc-datachannel'
  secure_mobile_url: string
  local_api_url: string
}

export interface AuthStatus {
  signed_in: boolean
  user_id: string | null
  email: string | null
  display_name: string | null
  plan: 'free' | 'pro'
  is_pro: boolean
  offline: boolean
  offline_expires_at: number | null
  api_configured: boolean
  message: string
}

export type PaymentProvider = 'wechat' | 'alipay'
export type PaymentStatus = 'pending' | 'paid' | 'closed' | 'expired'

export interface PaymentOrder {
  order_id: string
  provider: PaymentProvider
  status: PaymentStatus
  qr_code_url: string
  amount_cny_fen: number
  expires_at: number
}

export interface MeasurementSessionInfo {
  id: string
  sample_rate: number
  sweep_duration_seconds: number
  sweep_samples: number[]
  channels: MeasurementChannel[]
}

export type ChannelLayout = 'stereo' | 'surround-5.1'

export interface MeasurementChannel {
  id: string
  label: string
  output_channel: number
  apo_channel: string
  is_lfe: boolean
}

export interface NoiseProfileSummary {
  sample_rate: number
  duration_seconds: number
  rms_dbfs: number
  peak_dbfs: number
}

export interface AudioOutputDevice {
  id: string
  name: string
  is_default: boolean
  sample_rate: number
  channels: number
  endpoint_id: string | null
  apo_enabled: boolean | null
}

export interface AudioInputDevice {
  id: string
  name: string
  is_default: boolean
  sample_rate: number
  channels: number
}

export interface MicrophoneCalibrationPoint {
  frequency_hz: number
  gain_db: number
  phase_deg: number | null
}

export interface MicrophoneCalibrationProfile {
  file_name: string
  points: MicrophoneCalibrationPoint[]
  sensitivity_db: number | null
  min_frequency_hz: number
  max_frequency_hz: number
  min_gain_db: number
  max_gain_db: number
}

export interface MeasurementResult {
  sample_rate: number
  sweep_offset_samples: number
  impulse_response: number[]
  frequencies_hz: number[]
  magnitude_db: number[]
}

export interface BiquadFilter {
  filter_type: 'peak' | 'low-shelf' | 'high-shelf'
  frequency_hz: number
  gain_db: number
  q: number
}

export interface CalibrationResult {
  session_id: string
  frequencies_hz: number[]
  measured_magnitude_db: number[]
  target_magnitude_db: number[]
  predicted_magnitude_db: number[]
  channel_results: Array<{
    id: string
    label: string
    output_channel: number
    is_lfe: boolean
    measured_magnitude_db: number[]
    target_magnitude_db: number[]
    predicted_magnitude_db: number[]
  }>
  peq_channels: BiquadFilter[][]
  preamp_db: number
  fir_channels: Array<{
    taps: number[]
    sample_rate: number
    pre_delay_ms: number
  }>
  noise_profile: NoiseProfileSummary | null
}

export interface CalibrationRequest {
  target_curve: 'harman' | 'bk' | 'flat'
  bass_adjust_db: number
  treble_adjust_db: number
  use_mixed_phase: boolean
  fir_length_ms: number
}

export interface EqBackendStatus {
  backend: string
  installed: boolean
  configured: boolean
  enabled: boolean
  selected_device_id: string | null
  selected_device_name: string | null
  device_apo_enabled: boolean | null
  root_include_registered: boolean
  message: string
}

const defaultServerInfo: ServerInfo = {
  transport: 'webrtc-datachannel',
  secure_mobile_url: import.meta.env.VITE_MOBILE_URL
    || 'https://tuning-expert-mobile.soundmixer-lab.workers.dev',
  local_api_url: import.meta.env.VITE_SIGNALING_URL
    || import.meta.env.VITE_MOBILE_URL
    || 'https://tuning-expert-mobile.soundmixer-lab.workers.dev',
}

export async function getServerInfo(): Promise<ServerInfo> {
  return isTauri() ? invoke<ServerInfo>('get_server_info') : defaultServerInfo
}

export async function getAuthStatus(): Promise<AuthStatus> {
  if (!isTauri()) {
    return {
      signed_in: false,
      user_id: null,
      email: null,
      display_name: null,
      plan: 'free',
      is_pro: false,
      offline: false,
      offline_expires_at: null,
      api_configured: false,
      message: '账户功能需要在桌面应用中运行',
    }
  }
  return invoke<AuthStatus>('get_auth_status')
}

export function login(email: string, password: string): Promise<AuthStatus> {
  return requireTauri<AuthStatus>('login', { email, password })
}

export function register(email: string, password: string): Promise<AuthStatus> {
  return requireTauri<AuthStatus>('register', { email, password })
}

export function logout(): Promise<void> {
  return requireTauri<void>('logout')
}

export function createPaymentOrder(
  provider: PaymentProvider,
): Promise<PaymentOrder> {
  return requireTauri<PaymentOrder>('create_payment_order', { provider })
}

export function checkPaymentOrder(orderId: string): Promise<PaymentOrder> {
  return requireTauri<PaymentOrder>('check_payment_order', { orderId })
}

export function createMeasurementSession(
  channelLayout: ChannelLayout,
  microphoneCalibration: MicrophoneCalibrationProfile | null = null,
): Promise<MeasurementSessionInfo> {
  return requireTauri<MeasurementSessionInfo>('create_measurement_session', {
    channelLayout,
    microphoneCalibration,
  })
}

export function submitAmbientRecording(
  sampleRate: number,
  samples: number[],
): Promise<NoiseProfileSummary> {
  return requireTauri<NoiseProfileSummary>('submit_ambient_recording', {
    sampleRate,
    samples,
  })
}

export function getOutputDevices(): Promise<AudioOutputDevice[]> {
  return requireTauri<AudioOutputDevice[]>('get_output_devices')
}

export function getInputDevices(): Promise<AudioInputDevice[]> {
  return requireTauri<AudioInputDevice[]>('get_input_devices')
}

export function importMicrophoneCalibration(
  fileName: string,
  contents: string,
): Promise<MicrophoneCalibrationProfile> {
  return requireTauri<MicrophoneCalibrationProfile>('import_microphone_calibration', {
    fileName,
    contents,
  })
}

export function playLevelCalibrationSignal(deviceId: string | null): Promise<void> {
  return requireTauri<void>('play_level_calibration_signal', { deviceId })
}

export function playMeasurementSweep(
  channel: number,
  deviceId: string | null,
): Promise<void> {
  return requireTauri<void>('play_measurement_sweep', { channel, deviceId })
}

export function submitMeasurementRecording(
  point: number,
  sampleRate: number,
  samples: number[],
): Promise<MeasurementResult> {
  return requireTauri<MeasurementResult>('submit_measurement_recording', {
    point,
    sampleRate,
    samples,
  })
}

export function generateCorrection(
  request: CalibrationRequest,
): Promise<CalibrationResult> {
  return requireTauri<CalibrationResult>('generate_correction', { request })
}

export function getEqStatus(
  outputDeviceId: string | null,
): Promise<EqBackendStatus> {
  return requireTauri<EqBackendStatus>('get_eq_status', { outputDeviceId })
}

export function applyCorrection(
  profileName: string,
  outputDeviceId: string | null,
): Promise<void> {
  return requireTauri<void>('apply_correction', { profileName, outputDeviceId })
}

export function setCorrectionEnabled(enabled: boolean): Promise<void> {
  return requireTauri<void>('set_correction_enabled', { enabled })
}

export function openApoDeviceSelector(): Promise<void> {
  return requireTauri<void>('open_apo_device_selector')
}

function requireTauri<T>(
  command: string,
  args?: Record<string, unknown>,
): Promise<T> {
  if (!isTauri()) {
    return Promise.reject(new Error('此功能需要在桌面应用中运行'))
  }
  return invoke<T>(command, args)
}
