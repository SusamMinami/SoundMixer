import { invoke, isTauri } from '@tauri-apps/api/core'

export interface ServerInfo {
  transport: 'webrtc-datachannel'
  secure_mobile_url: string | null
  local_api_url: string | null
  local_ca_url: string | null
  lan_address: string | null
  local_error: string | null
  cloud_mobile_url: string
  cloud_api_url: string
}

export type AppPlatform = 'windows' | 'macos' | 'unsupported'

export interface PlatformCapabilities {
  platform: AppPlatform
  display_name: string
  audio_backend: string
  supports_system_eq_apply: boolean
  supports_system_eq_toggle: boolean
  supports_system_upmix: boolean
  supports_device_selector: boolean
  supports_endpoint_metadata: boolean
  supports_embedded_local_pairing: boolean
  supports_native_input_capture: boolean
  supports_channel_verification: boolean
  supports_post_correction_verification: boolean
}

export interface AuthStatus {
  signed_in: boolean
  is_guest: boolean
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

export interface AuthClientConfig {
  api_url: string | null
}

export interface AuthCapabilities {
  email_login: boolean
  social_login: {
    wechat: boolean
    alipay: boolean
    qq: boolean
  }
}

export type PaymentProvider = 'wechat' | 'alipay'
export type SocialProvider = PaymentProvider | 'qq'
export type PaymentStatus = 'pending' | 'paid' | 'closed' | 'expired'

export interface SocialLoginStart {
  login_id: string
  provider: SocialProvider
  authorization_url: string
  poll_secret: string
  expires_at: number
  poll_interval_seconds: number
}

export interface SocialLoginCheck {
  status: 'pending' | 'complete' | 'failed' | 'expired'
  message: string | null
  auth_status: AuthStatus | null
}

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
  channels: MeasurementChannel[]
  listening_mode: ListeningMode
  measurement_points: MeasurementPoint[]
  raw_directory: string
}

export interface MeasurementSessionContext {
  device_type: string
  output_device_id: string | null
  connection_mode: string
}

export type RawRecordingKind =
  | 'ambient'
  | 'auxiliary'
  | 'distance'
  | 'measurement'
  | 'room-scan'
  | 'verification'

export interface RawRecordingInfo {
  id: string
  kind: RawRecordingKind
  measurement_key: number | null
  attempt: number
  file_name: string
  sample_rate: number
  sample_count: number
  duration_seconds: number
  bytes: number
  status: 'pending' | 'accepted' | 'failed'
  error: string | null
  created_at: number
}

export interface FailedMeasurementInfo {
  measurement_key: number
  point_index: number | null
  channel_index: number
  channel_label: string
  attempt: number
  error: string
  failed_at: number
}

export interface MeasurementRecoveryInfo {
  session: MeasurementSessionInfo
  context: MeasurementSessionContext
  updated_at: number
  measurements: Record<string, MeasurementResult>
  failed_measurements: FailedMeasurementInfo[]
  raw_recordings: RawRecordingInfo[]
  raw_directory: string
  noise_profile: NoiseProfileSummary | null
  distance_compensation: DistanceCompensationResult | null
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
  hf_restore_enabled: boolean
}

export interface MeasurementChannel {
  id: string
  label: string
  output_channel: number
  apo_channel: string
  is_lfe: boolean
}

export interface MeasurementPoint {
  id: string
  label: string
  offset_cm: [number, number, number]
  weight: number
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
  is_usb: boolean
  speaker_mask: number | null
  speaker_positions: string[]
}

export type EncodedAudioCodec = 'ac3' | 'eac3' | 'dts-core'
export type AudioOutputMode = 'auto' | 'lpcm' | EncodedAudioCodec
export type EncodedPhysicalFormatKind =
  | 'linear-pcm'
  | 'iec60958-ac3'
  | 'ac3'
  | 'dts'
  | 'enhanced-ac3'
  | 'other-encoded'

export interface EncodedPhysicalFormat {
  stream_id: number
  format_id_raw: number
  format_id: string
  format_id_hex: string
  format_flags: number
  sample_rate_min: number
  sample_rate_max: number
  bytes_per_packet: number
  frames_per_packet: number
  bytes_per_frame: number
  channels_per_frame: number
  bits_per_channel: number
  is_current: boolean
  kind: EncodedPhysicalFormatKind
}

export interface EncodedAudioCapabilities {
  platform: string
  probe_supported: boolean
  device_id: number | null
  device_name: string
  stream_count: number
  total_format_count: number
  truncated: boolean
  formats: EncodedPhysicalFormat[]
  has_encoded_physical_format: boolean
  supports_ac3_transport: boolean
  supports_eac3_transport: boolean
  supports_dts_transport: boolean
  dts_receiver_test_required: boolean
  safe_to_stream: boolean
  message: string
}

export interface PrototypeCodecAvailability {
  codec: EncodedAudioCodec
  codec_name: string
  encoder: string
  available: boolean
  experimental: boolean
  nominal_bitrate_kbps: number
}

export interface FfmpegPrototypeAvailability {
  ffmpeg_available: boolean
  executable: string | null
  version: string | null
  gpl_enabled: boolean
  ac3_available: boolean
  eac3_available: boolean
  dts_core_available: boolean
  codecs: PrototypeCodecAvailability[]
  prototype_only: boolean
  message: string
}

export interface EncodedAudioSelfTestResult {
  codec: EncodedAudioCodec
  codec_name: string
  encoder: string
  sample_rate: number
  channels: number
  input_frames: number
  encoded_frames: number
  encoded_bytes: number
  average_bitrate_kbps: number
  samples_per_encoded_frame: number
  iec61937_data_type: number
  iec61937_burst_bytes: number
  iec61937_payload_bits: number
  round_trip_decode_passed: boolean
  prototype_only: boolean
  warnings: string[]
}

export interface EncodedReceiverTestArm {
  token: string
  codec: EncodedAudioCodec
  codec_name: string
  device_name: string
  duration_ms: number
  expires_at: number
  warning: string
}

export interface EncodedReceiverTestReport {
  sweep_50: boolean
  test_id: string
  codec: EncodedAudioCodec
  codec_name: string
  device_name: string
  fixture_duration_ms: number
  burst_count: number
  encoded_bytes: number
  carrier_bytes: number
  callbacks: number
  bytes_written: number
  actual_duration_ms: number
  format_restored: boolean
  hog_released: boolean
  awaiting_receiver_confirmation: boolean
}

export interface EncodedReceiverObservation {
  test_id: string
  codec: EncodedAudioCodec
  device_name: string
  receiver_locked: boolean
  observed_format: string | null
  recorded_at: number
}

export type EncodedStreamingPhase =
  | 'idle'
  | 'priming'
  | 'streaming'
  | 'recovering-underrun'
  | 'restoring-pcm'
  | 'faulted'

export interface RealtimeEncoderDiagnostics {
  codec: EncodedAudioCodec
  state: 'starting' | 'running' | 'faulted' | 'stopped'
  pcm_frames_queued: number
  pcm_frames_consumed: number
  pcm_frames_dropped: number
  pcm_invalid_callbacks: number
  pcm_high_water_frames: number
  encoded_frames: number
  burst_high_water: number
  burst_queue_full_waits: number
  output_audio_bytes: number
  output_pause_bytes: number
  output_pause_bursts: number
  encoder_errors: number
  last_error: string | null
}

export interface EncodedStreamingStatus {
  silence_bypass?: boolean
  phase: EncodedStreamingPhase
  session_id: string | null
  codec: EncodedAudioCodec | null
  device_name: string | null
  prefill_target_bursts: number
  prefill_actual_bursts: number
  capture_device?: string | null
  capture_callbacks: number
  capture_dropped_frames: number
  encoder: RealtimeEncoderDiagnostics | null
  output_callbacks: number
  output_bytes: number
  output_pause_bytes: number
  last_error: string | null
  prototype_only: boolean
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
  residual_db?: number | null
}

export interface SubwooferIntegrationResult {
  recommended_crossover_hz: number
  recommended_phase_deg: 0 | 180
  phase_advantage_db: number
  level_adjustment_db: number
  crossover_integration_db: number
}

export interface VerificationChannelResult {
  id: string
  label: string
  output_channel: number
  is_lfe: boolean
  frequencies_hz: number[]
  before_magnitude_db: number[]
  verified_magnitude_db: number[]
  target_magnitude_db: number[]
  before_error_db: number
  verified_error_db: number
  improvement_db: number
  before_reference_level_db: number
  verified_reference_level_db: number
  low_mid_before_error_db?: number | null
  low_mid_verified_error_db?: number | null
  midrange_before_error_db?: number | null
  midrange_verified_error_db?: number | null
  before_residual_db?: number | null
  verified_residual_db?: number | null
}

export interface BiquadFilter {
  filter_type: 'peak' | 'low-shelf' | 'high-shelf'
  frequency_hz: number
  gain_db: number
  q: number
}

export interface GraphicEqBand {
  frequency_hz: number
  gain_db: number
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
    residual_db?: number | null
  }>
  peq_channels: BiquadFilter[][]
  preamp_db: number
  fir_channels: Array<{
    taps: number[]
    sample_rate: number
    pre_delay_ms: number
  }>
  noise_profile: NoiseProfileSummary | null
  level_trim_channels_db: number[]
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
  upmix_enabled: boolean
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
  user_eq_enabled: boolean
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
  user_eq: GraphicEqBand[]
  channel_names: string[]
  correction: CalibrationResult
}

export interface SaveProfileRequest {
  name: string
  output_device_id: string
  output_device_name: string
  device_type: string
  upmix_config: UpmixConfig | null
  user_eq: GraphicEqBand[]
  mark_active: boolean
  profile_id?: string | null
  create_only?: boolean
  correction?: CalibrationResult | null
  channel_names?: string[] | null
}

export interface UpmixPreview {
  output_frames: number
  latency_samples: number
  channel_rms_db: number[]
  downmix_error_db: number
}

const defaultServerInfo: ServerInfo = {
  transport: 'webrtc-datachannel',
  secure_mobile_url: null,
  local_api_url: null,
  local_ca_url: null,
  lan_address: null,
  local_error: null,
  cloud_mobile_url: import.meta.env.VITE_MOBILE_URL
    || 'https://mobile.samluo.top',
  cloud_api_url: import.meta.env.VITE_SIGNALING_URL
    || import.meta.env.VITE_MOBILE_URL
    || 'https://mobile.samluo.top',
}

export async function getServerInfo(): Promise<ServerInfo> {
  return isTauri() ? invoke<ServerInfo>('get_server_info') : defaultServerInfo
}

export async function getPlatformCapabilities(): Promise<PlatformCapabilities> {
  if (isTauri()) return invoke<PlatformCapabilities>('get_platform_capabilities')
  const windows = navigator.userAgent.includes('Windows')
  return {
    platform: windows ? 'windows' : 'macos',
    display_name: windows ? 'Windows' : 'macOS',
    audio_backend: windows ? 'equalizer-apo' : 'core-audio-process-tap',
    supports_system_eq_apply: true,
    supports_system_eq_toggle: true,
    supports_system_upmix: true,
    supports_device_selector: windows,
    supports_endpoint_metadata: windows,
    supports_embedded_local_pairing: false,
    supports_native_input_capture: false,
    supports_channel_verification: true,
    supports_post_correction_verification: true,
  }
}

export async function getAuthStatus(): Promise<AuthStatus> {
  if (!isTauri()) {
    return {
      signed_in: false,
      is_guest: false,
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

export function getAuthCapabilities(): Promise<AuthCapabilities> {
  return requireTauri<AuthCapabilities>('get_auth_capabilities')
}

export function getAuthClientConfig(): Promise<AuthClientConfig> {
  return requireTauri<AuthClientConfig>('get_auth_client_config')
}

export function login(email: string, password: string): Promise<AuthStatus> {
  return requireTauri<AuthStatus>('login', { email, password })
}

export function register(email: string, password: string): Promise<AuthStatus> {
  return requireTauri<AuthStatus>('register', { email, password })
}

export function startGuestSession(): Promise<AuthStatus> {
  return requireTauri<AuthStatus>('start_guest_session')
}

export function acceptPairedAuth(
  accessToken: string,
  licenseToken: string,
): Promise<AuthStatus> {
  return requireTauri<AuthStatus>('accept_paired_auth', {
    accessToken,
    licenseToken,
  })
}

export function startSocialLogin(provider: SocialProvider): Promise<SocialLoginStart> {
  return requireTauri<SocialLoginStart>('start_social_login', { provider })
}

export function checkSocialLogin(
  loginId: string,
  pollSecret: string,
): Promise<SocialLoginCheck> {
  return requireTauri<SocialLoginCheck>('check_social_login', {
    loginId,
    pollSecret,
  })
}

export function openSocialLoginUrl(url: string): Promise<void> {
  return requireTauri<void>('open_social_login_url', { url })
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
  context: MeasurementSessionContext,
  microphoneCalibration: MicrophoneCalibrationProfile | null = null,
): Promise<MeasurementSessionInfo> {
  return requireTauri<MeasurementSessionInfo>('create_measurement_session', {
    channelLayout,
    listeningMode,
    microphoneCalibration,
    context,
  })
}

export function getMeasurementRecovery(): Promise<MeasurementRecoveryInfo | null> {
  return requireTauri<MeasurementRecoveryInfo | null>('get_measurement_recovery')
}

export function markMeasurementFailed(
  measurementKey: number,
  roomScan: boolean,
  error: string,
): Promise<void> {
  return requireTauri<void>('mark_measurement_failed', {
    measurementKey,
    roomScan,
    error,
  })
}

export function clearFormalMeasurements(): Promise<void> {
  return requireTauri<void>('clear_formal_measurements')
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

export function getEncodedAudioCapabilities(
  outputDeviceId: string | null,
): Promise<EncodedAudioCapabilities> {
  return requireTauri<EncodedAudioCapabilities>('get_encoded_audio_capabilities', {
    outputDeviceId,
  })
}

export function probeEncodedAudioEncoders(): Promise<FfmpegPrototypeAvailability> {
  return requireTauri<FfmpegPrototypeAvailability>('probe_encoded_audio_encoders')
}

export function runEncodedAudioSelfTest(
  codec: EncodedAudioCodec,
): Promise<EncodedAudioSelfTestResult> {
  return requireTauri<EncodedAudioSelfTestResult>('run_encoded_audio_self_test', {
    codec,
  })
}

export function armEncodedReceiverTest(
  outputDeviceId: string,
  codec: EncodedAudioCodec,
  sweepMode = false,
): Promise<EncodedReceiverTestArm> {
  return requireTauri<EncodedReceiverTestArm>('arm_encoded_receiver_test', {
    sweepMode,
    outputDeviceId,
    codec,
  })
}

export function runEncodedReceiverTest(
  token: string,
  safetyConfirmed: boolean,
): Promise<EncodedReceiverTestReport> {
  return requireTauri<EncodedReceiverTestReport>('run_encoded_receiver_test', {
    token,
    safetyConfirmed,
  })
}

export function recordEncodedReceiverObservation(
  testId: string,
  receiverLocked: boolean,
  observedFormat: string | null,
): Promise<EncodedReceiverObservation> {
  return requireTauri<EncodedReceiverObservation>('record_encoded_receiver_observation', {
    testId,
    receiverLocked,
    observedFormat,
  })
}

export function getEncodedStreamingStatus(): Promise<EncodedStreamingStatus> {
  return requireTauri<EncodedStreamingStatus>('get_encoded_streaming_status')
}

export function startPcmUpmix(
  profileId: string | null,
  outputDeviceId: string,
  upmixConfig: UpmixConfig,
): Promise<EqBackendStatus> {
  return requireTauri<EqBackendStatus>('start_pcm_upmix', {
    profileId,
    outputDeviceId,
    upmixConfig,
  })
}

export type AuditionCuts = Record<string, { trim_db?: number; peaks?: { hz: number; db: number; q: number }[] }>

export function startEncodedStreaming(
  profileId: string | null,
  outputDeviceId: string,
  codec: EncodedAudioCodec,
  upmixConfig: UpmixConfig,
  safetyConfirmed: boolean,
  auditionCuts: AuditionCuts | null = null,
  captureDeviceId: string | null = null,
  startupFade = false,
): Promise<EncodedStreamingStatus> {
  return requireTauri<EncodedStreamingStatus>('start_encoded_streaming', {
    profileId,
    outputDeviceId,
    codec,
    upmixConfig,
    safetyConfirmed,
    auditionCuts,
    captureDeviceId,
    startupFade,
  })
}

export function stopEncodedStreaming(): Promise<EncodedStreamingStatus> {
  return requireTauri<EncodedStreamingStatus>('stop_encoded_streaming')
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

export function playChannelVerificationSignal(
  channel: number,
  deviceId: string,
  expectedChannels: number,
): Promise<void> {
  return requireTauri<void>('play_channel_verification_signal', {
    channel,
    deviceId,
    expectedChannels,
  })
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

export function playVerificationSweep(
  channel: number,
  deviceId: string | null,
): Promise<void> {
  return requireTauri<void>('play_verification_sweep', { channel, deviceId })
}

export function playVerificationRoomScanSignal(
  channel: number,
  durationSeconds: number,
  deviceId: string | null,
): Promise<void> {
  return requireTauri<void>('play_verification_room_scan_signal', {
    channel,
    durationSeconds,
    deviceId,
  })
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

export function submitVerificationRecording(
  channelIndex: number,
  sampleRate: number,
  samples: number[],
): Promise<VerificationChannelResult> {
  return requireTauri<VerificationChannelResult>('submit_verification_recording', {
    channelIndex,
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
  userEq: GraphicEqBand[] = [],
): Promise<void> {
  return requireTauri<void>('apply_correction', {
    profileName,
    outputDeviceId,
    upmixConfig,
    userEq,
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
