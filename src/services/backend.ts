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
  listening_mode: ListeningMode
}

export type ChannelLayout = 'stereo' | 'surround-4.0' | 'surround-5.1'
export type ListeningMode = 'fixed-position' | 'whole-room'
export type UpmixMode = 'music' | 'cinema' | 'ambient'

export interface UpmixConfig {
  sample_rate: number
  fft_size: number
  mode: UpmixMode
  center_gain_db: number
  surround_gain_db: number
  center_focus: number
  ambience: number
  lfe_enabled: boolean
  lfe_gain_db: number
  lfe_cutoff_hz: number
  output_gain_db: number
}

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

export interface DistanceTestInfo {
  duration_seconds: number
  channel_count: number
  repeats: number
}

export interface DistanceChannelCompensation {
  id: string
  label: string
  output_channel: number
  arrival_offset_ms: number
  relative_distance_m: number
  compensation_delay_ms: number
  repeatability_ms: number
}

export interface DistanceCompensationResult {
  clock_drift_ppm: number
  reference_channel: number
  channels: DistanceChannelCompensation[]
}

export interface AudioOutputDevice {
  id: string
  name: string
  is_default: boolean
  sample_rate: number
  channels: number
  endpoint_id: string | null
  apo_enabled: boolean | null
  is_hdmi: boolean
  speaker_mask: number | null
  speaker_positions: string[]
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

export interface SubwooferIntegrationResult {
  recommended_crossover_hz: number
  recommended_phase_deg: 0 | 180
  phase_advantage_db: number
  level_adjustment_db: number
  crossover_integration_db: number
}

export interface BiquadFilter {
  filter_type: 'peak' | 'low-shelf' | 'high-shelf'
  frequency_hz: number
  gain_db: number
  q: number
}

export interface CalibrationResult {
  session_id: string
  listening_mode: ListeningMode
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
  delay_channels_ms: number[]
  distance_compensation: DistanceCompensationResult | null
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

export interface SavedProfileSummary {
  id: string
  name: string
  created_at: number
  updated_at: number
  output_device_id: string
  output_device_name: string
  device_type: string
  listening_mode: ListeningMode
  upmix_config: UpmixConfig | null
  channel_count: number
  active: boolean
}

export interface SavedProfile {
  schema_version: number
  id: string
  name: string
  created_at: number
  updated_at: number
  output_device_id: string
  output_device_name: string
  device_type: string
  listening_mode: ListeningMode
  upmix_config: UpmixConfig | null
  channel_names: string[]
  correction: CalibrationResult
}

export interface SaveProfileRequest {
  name: string
  output_device_id: string
  output_device_name: string
  device_type: string
  upmix_config: UpmixConfig | null
  mark_active: boolean
}

export interface UpmixPreview {
  output_frames: number
  latency_samples: number
  channel_rms_db: number[]
  downmix_error_db: number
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
  listeningMode: ListeningMode,
  microphoneCalibration: MicrophoneCalibrationProfile | null = null,
): Promise<MeasurementSessionInfo> {
  return requireTauri<MeasurementSessionInfo>('create_measurement_session', {
    channelLayout,
    listeningMode,
    microphoneCalibration,
  })
}

export function playRoomScanSignal(
  channel: number,
  durationSeconds: number,
  deviceId: string | null,
): Promise<void> {
  return requireTauri<void>('play_room_scan_signal', {
    channel,
    durationSeconds,
    deviceId,
  })
}

export function submitRoomScanRecording(
  channelIndex: number,
  sampleRate: number,
  samples: number[],
): Promise<MeasurementResult> {
  return requireTauri<MeasurementResult>('submit_room_scan_recording', {
    channelIndex,
    sampleRate,
    samples,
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

export function prepareDistanceTest(): Promise<DistanceTestInfo> {
  return requireTauri<DistanceTestInfo>('prepare_distance_test')
}

export function playDistanceTestSignal(deviceId: string | null): Promise<void> {
  return requireTauri<void>('play_distance_test_signal', { deviceId })
}

export function submitDistanceRecording(
  sampleRate: number,
  samples: number[],
): Promise<DistanceCompensationResult> {
  return requireTauri<DistanceCompensationResult>('submit_distance_recording', {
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

export function playSubwooferTestSignal(deviceId: string | null): Promise<void> {
  return requireTauri<void>('play_subwoofer_test_signal', { deviceId })
}

export function submitAuxiliaryMeasurementRecording(
  sampleRate: number,
  samples: number[],
): Promise<MeasurementResult> {
  return requireTauri<MeasurementResult>('submit_auxiliary_measurement_recording', {
    sampleRate,
    samples,
  })
}

export function estimateSubwooferCrossover(
  baseline: MeasurementResult,
): Promise<number> {
  return requireTauri<number>('estimate_subwoofer_crossover_hz', { baseline })
}

export function analyzeSubwooferIntegration(
  baseline: MeasurementResult,
  phaseZero: MeasurementResult,
  phaseInverted: MeasurementResult,
): Promise<SubwooferIntegrationResult> {
  return requireTauri<SubwooferIntegrationResult>('analyze_subwoofer_integration', {
    baseline,
    phaseZero,
    phaseInverted,
  })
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
  upmixConfig: UpmixConfig | null = null,
): Promise<void> {
  return requireTauri<void>('apply_correction', {
    profileName,
    outputDeviceId,
    upmixConfig,
  })
}

export function setCorrectionEnabled(enabled: boolean): Promise<void> {
  return requireTauri<void>('set_correction_enabled', { enabled })
}

export function openApoDeviceSelector(): Promise<void> {
  return requireTauri<void>('open_apo_device_selector')
}

export function listSavedProfiles(): Promise<SavedProfileSummary[]> {
  return requireTauri<SavedProfileSummary[]>('list_saved_profiles')
}

export function saveCurrentProfile(request: SaveProfileRequest): Promise<SavedProfile> {
  return requireTauri<SavedProfile>('save_current_profile', { request })
}

export function loadSavedProfile(profileId: string): Promise<SavedProfile> {
  return requireTauri<SavedProfile>('load_saved_profile', { profileId })
}

export function applySavedProfile(profileId: string): Promise<void> {
  return requireTauri<void>('apply_saved_profile', { profileId })
}

export function deleteSavedProfile(profileId: string): Promise<void> {
  return requireTauri<void>('delete_saved_profile', { profileId })
}

export function previewUpmix(
  config: UpmixConfig,
  stereoSamples: number[],
): Promise<UpmixPreview> {
  return requireTauri<UpmixPreview>('preview_upmix', { config, stereoSamples })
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
