#[cfg(target_os = "macos")]
use crate::macos_process_tap::MacEncodedCaptureEngine;
use crate::system_eq::EqProfile;
use encoded_audio_core::realtime::RealtimeEncoderDiagnostics;
#[cfg(any(target_os = "macos", target_os = "windows"))]
use encoded_audio_core::realtime::{
    spawn_streaming_realtime_encoder_with_fade, RealtimeEncoderConfig, RealtimeEncoderState,
    RealtimeEncoderThread,
};
use encoded_audio_core::EncodedAudioCodec;
#[cfg(any(target_os = "macos", target_os = "windows"))]
use encoded_audio_core::FfmpegPersistentEncoder;
#[cfg(any(target_os = "macos", target_os = "windows"))]
use encoded_audio_core::{
    build_channel_sequence_carrier_fixture, build_scaled_channel_sequence_carrier_fixture,
    build_selected_channel_sequence_carrier_fixture, build_silence_carrier_fixture,
    build_timed_channel_sequence_carrier_fixture,
};
use serde::{Deserialize, Serialize};
#[cfg(any(target_os = "macos", target_os = "windows", test))]
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const RECEIVER_TEST_DURATION_MS: u32 = 69_000;
const RECEIVER_TEST_ARM_SECONDS: u64 = 120;
#[cfg(any(target_os = "macos", target_os = "windows"))]
const STREAM_PREFILL_TIMEOUT: Duration = Duration::from_secs(8);
#[cfg(any(target_os = "macos", target_os = "windows"))]
const STREAM_MONITOR_INTERVAL: Duration = Duration::from_millis(20);
#[cfg(any(target_os = "macos", target_os = "windows", test))]
const STREAM_UNDERRUN_LIMIT: Duration = Duration::from_millis(100);
#[cfg(any(target_os = "macos", target_os = "windows", test))]
const STREAM_PAUSE_RATIO_WINDOW: Duration = Duration::from_secs(2);
#[cfg(any(target_os = "macos", target_os = "windows"))]
const STREAM_OUTPUT_STALL_LIMIT: Duration = Duration::from_millis(500);

#[cfg(target_os = "windows")]
#[path = "windows_encoded_audio.rs"]
mod windows;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum PhysicalFormatKind {
    LinearPcm,
    Iec60958Ac3,
    Ac3,
    Dts,
    EnhancedAc3,
    OtherEncoded,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct EncodedPhysicalFormat {
    pub stream_id: u32,
    pub format_id_raw: u32,
    pub format_id: String,
    pub format_id_hex: String,
    pub format_flags: u32,
    pub sample_rate_min: f64,
    pub sample_rate_max: f64,
    pub bytes_per_packet: u32,
    pub frames_per_packet: u32,
    pub bytes_per_frame: u32,
    pub channels_per_frame: u32,
    pub bits_per_channel: u32,
    pub is_current: bool,
    pub kind: PhysicalFormatKind,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct EncodedAudioCapabilities {
    pub platform: String,
    pub probe_supported: bool,
    pub device_id: Option<u32>,
    pub device_name: String,
    pub stream_count: u32,
    pub total_format_count: u32,
    pub truncated: bool,
    pub formats: Vec<EncodedPhysicalFormat>,
    pub has_encoded_physical_format: bool,
    pub supports_ac3_transport: bool,
    pub supports_eac3_transport: bool,
    pub supports_dts_transport: bool,
    pub dts_receiver_test_required: bool,
    pub safe_to_stream: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct EncodedReceiverTestArm {
    pub token: String,
    pub codec: EncodedAudioCodec,
    pub codec_name: String,
    pub device_name: String,
    pub duration_ms: u32,
    pub expires_at: u64,
    pub warning: String,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct EncodedReceiverTestReport {
    sweep_50: bool,
    pub test_id: String,
    pub codec: EncodedAudioCodec,
    pub codec_name: String,
    pub device_name: String,
    pub fixture_duration_ms: u32,
    pub burst_count: usize,
    pub encoded_bytes: usize,
    pub carrier_bytes: usize,
    pub callbacks: u64,
    pub bytes_written: u64,
    pub actual_duration_ms: u32,
    pub format_restored: bool,
    pub hog_released: bool,
    pub awaiting_receiver_confirmation: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct EncodedReceiverObservation {
    pub test_id: String,
    pub codec: EncodedAudioCodec,
    pub device_name: String,
    pub receiver_locked: bool,
    pub observed_format: Option<String>,
    pub recorded_at: u64,
}

#[derive(Debug, Clone)]
struct ArmedReceiverTest {
    sweep_50: bool,
    token: String,
    codec: EncodedAudioCodec,
    device_name: String,
    #[cfg(target_os = "windows")]
    endpoint_id: String,
    #[cfg(target_os = "macos")]
    target_format: EncodedPhysicalFormat,
    #[cfg(target_os = "macos")]
    original_format: EncodedPhysicalFormat,
    expires_at: Instant,
}

#[derive(Default)]
struct ReceiverTestState {
    armed: Option<ArmedReceiverTest>,
    pending_observation: Option<PendingReceiverObservation>,
    running: bool,
}

#[derive(Debug, Clone)]
struct PendingReceiverObservation {
    test_id: String,
    codec: EncodedAudioCodec,
    device_name: String,
}

#[cfg(target_os = "macos")]
#[derive(Debug, Clone, Serialize, Deserialize)]
struct EncodedRecoveryRecord {
    device_name: String,
    original_format: EncodedPhysicalFormat,
    created_at: u64,
}

#[cfg(target_os = "macos")]
fn recover_stale_encoded_output(recovery_path: &Path) -> Result<bool, String> {
    if !recovery_path.exists() {
        return Ok(false);
    }
    let contents = std::fs::read(recovery_path)
        .map_err(|error| format!("无法读取 encoded output 恢复记录: {error}"))?;
    let record: EncodedRecoveryRecord = serde_json::from_slice(&contents)
        .map_err(|error| format!("encoded output 恢复记录无效: {error}"))?;
    macos::restore_format(&record.device_name, &record.original_format)?;
    std::fs::remove_file(recovery_path)
        .map_err(|error| format!("无法清除 encoded output 恢复记录: {error}"))?;
    Ok(true)
}

#[cfg(target_os = "windows")]
fn recover_stale_encoded_output(_recovery_path: &Path) -> Result<bool, String> {
    Ok(false)
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn recover_stale_encoded_output(recovery_path: &Path) -> Result<bool, String> {
    if recovery_path.exists() {
        Err("encoded output 恢复只支持 macOS".to_string())
    } else {
        Ok(false)
    }
}

pub(crate) struct EncodedReceiverTestController {
    recovery_path: PathBuf,
    observation_path: PathBuf,
    state: Mutex<ReceiverTestState>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(not(any(target_os = "macos", target_os = "windows")), allow(dead_code))]
#[serde(rename_all = "kebab-case")]
pub(crate) enum EncodedStreamingPhase {
    Idle,
    Priming,
    Streaming,
    RecoveringUnderrun,
    RestoringPcm,
    Faulted,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct EncodedStreamingStatus {
    pub phase: EncodedStreamingPhase,
    pub session_id: Option<String>,
    pub codec: Option<EncodedAudioCodec>,
    pub device_name: Option<String>,
    pub prefill_target_bursts: usize,
    pub prefill_actual_bursts: usize,
    pub capture_device: Option<String>,
    pub non_silent_callbacks: u64,
    pub input_peak: f32,
    pub silence_bypass: bool,
    pub capture_callbacks: u64,
    pub capture_dropped_frames: u64,
    pub encoder: Option<RealtimeEncoderDiagnostics>,
    pub output_callbacks: u64,
    pub output_bytes: u64,
    pub output_pause_bytes: u64,
    pub last_error: Option<String>,
    pub prototype_only: bool,
}

struct EncodedStreamingControllerState {
    phase: EncodedStreamingPhase,
    starting_session_id: Option<String>,
    starting_codec: Option<EncodedAudioCodec>,
    starting_device_name: Option<String>,
    prefill_target_bursts: usize,
    prefill_actual_bursts: usize,
    last_error: Option<String>,
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    session: Option<EncodedStreamingSession>,
}

impl Default for EncodedStreamingControllerState {
    fn default() -> Self {
        Self {
            phase: EncodedStreamingPhase::Idle,
            starting_session_id: None,
            starting_codec: None,
            starting_device_name: None,
            prefill_target_bursts: 0,
            prefill_actual_bursts: 0,
            last_error: None,
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            session: None,
        }
    }
}

pub(crate) struct EncodedStreamingController {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    recovery_path: PathBuf,
    state: Arc<Mutex<EncodedStreamingControllerState>>,
}

#[cfg(target_os = "macos")]
struct EncodedStreamingSession {
    output_device_id: String,
    id: String,
    codec: EncodedAudioCodec,
    device_name: String,
    original_format: EncodedPhysicalFormat,
    prefill_target_bursts: usize,
    prefill_actual_bursts: usize,
    capture: Option<MacEncodedCaptureEngine>,
    encoder: Option<RealtimeEncoderThread>,
    output: Option<macos::EncodedOutputStream>,
    pause_started: Option<Instant>,
    last_audio_bytes: u64,
    last_pause_bytes: u64,
}

#[cfg(target_os = "windows")]
struct EncodedStreamingSession {
    output_device_id: String,
    id: String,
    codec: EncodedAudioCodec,
    device_name: String,
    prefill_target_bursts: usize,
    prefill_actual_bursts: usize,
    capture: Option<windows::WindowsEncodedCaptureEngine>,
    encoder: Option<RealtimeEncoderThread>,
    output: Option<windows::EncodedOutputStream>,
    pause_started: Option<Instant>,
    last_audio_bytes: u64,
    last_pause_bytes: u64,
}

#[cfg(target_os = "macos")]
mod macos {
    use super::{EncodedAudioCapabilities, EncodedPhysicalFormat, PhysicalFormatKind};
    use encoded_audio_core::realtime::Iec61937BurstQueueReader;
    use serde::Serialize;
    use std::ffi::{c_char, c_void, CStr, CString};
    use std::ptr::NonNull;

    const ERROR_BUFFER_SIZE: usize = 512;
    const MAX_FORMATS: usize = 128;
    const FORMAT_LINEAR_PCM: u32 = u32::from_be_bytes(*b"lpcm");
    const FORMAT_IEC60958_AC3: u32 = u32::from_be_bytes(*b"cac3");
    const FORMAT_AC3: u32 = u32::from_be_bytes(*b"ac-3");
    const FORMAT_ENHANCED_AC3: u32 = u32::from_be_bytes(*b"ec-3");

    pub(super) struct PlaybackOutcome {
        pub callbacks: u64,
        pub bytes_written: u64,
        pub actual_duration_ms: u32,
        pub format_restored: bool,
        pub hog_released: bool,
    }

    #[derive(Debug, Clone, Serialize)]
    pub(super) struct StreamOutcome {
        pub callbacks: u64,
        pub bytes_written: u64,
        pub provider_failures: u64,
        pub callback_error: bool,
        pub started: bool,
        pub format_restored: bool,
        pub hog_released: bool,
    }

    pub(super) struct EncodedOutputStream {
        handle: Option<NonNull<c_void>>,
        _reader: Box<Iec61937BurstQueueReader>,
    }

    unsafe impl Send for EncodedOutputStream {}

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct NativeEncodedFormat {
        stream_id: u32,
        format_id: u32,
        format_flags: u32,
        sample_rate_min: f64,
        sample_rate_max: f64,
        bytes_per_packet: u32,
        frames_per_packet: u32,
        bytes_per_frame: u32,
        channels_per_frame: u32,
        bits_per_channel: u32,
        is_current: u32,
    }

    impl NativeEncodedFormat {
        const ZERO: Self = Self {
            stream_id: 0,
            format_id: 0,
            format_flags: 0,
            sample_rate_min: 0.0,
            sample_rate_max: 0.0,
            bytes_per_packet: 0,
            frames_per_packet: 0,
            bytes_per_frame: 0,
            channels_per_frame: 0,
            bits_per_channel: 0,
            is_current: 0,
        };
    }

    #[repr(C)]
    struct NativeEncodedProbeResult {
        device_id: u32,
        stream_count: u32,
        format_count: u32,
        total_format_count: u32,
        truncated: u32,
        name: [c_char; 256],
    }

    #[repr(C)]
    struct NativeEncodedPlaybackReport {
        device_id: u32,
        stream_id: u32,
        callbacks: u64,
        requested_bytes: u64,
        bytes_written: u64,
        actual_duration_ms: u32,
        started: u32,
        format_restored: u32,
        hog_released: u32,
    }

    #[repr(C)]
    struct NativeEncodedStreamReport {
        callbacks: u64,
        bytes_written: u64,
        provider_failures: u64,
        callback_error: u32,
        started: u32,
        format_restored: u32,
        hog_released: u32,
    }

    impl NativeEncodedStreamReport {
        fn zero() -> Self {
            Self {
                callbacks: 0,
                bytes_written: 0,
                provider_failures: 0,
                callback_error: 0,
                started: 0,
                format_restored: 0,
                hog_released: 0,
            }
        }
    }

    impl NativeEncodedPlaybackReport {
        fn zero() -> Self {
            Self {
                device_id: 0,
                stream_id: 0,
                callbacks: 0,
                requested_bytes: 0,
                bytes_written: 0,
                actual_duration_ms: 0,
                started: 0,
                format_restored: 0,
                hog_released: 0,
            }
        }
    }

    impl NativeEncodedProbeResult {
        fn zero() -> Self {
            Self {
                device_id: 0,
                stream_count: 0,
                format_count: 0,
                total_format_count: 0,
                truncated: 0,
                name: [0; 256],
            }
        }
    }

    unsafe extern "C" {
        fn sm_encoded_audio_probe(
            device_name: *const c_char,
            formats: *mut NativeEncodedFormat,
            format_capacity: usize,
            result: *mut NativeEncodedProbeResult,
            error: *mut c_char,
            error_size: usize,
        ) -> bool;
        fn sm_encoded_audio_play_fixture(
            device_name: *const c_char,
            target_format: *const NativeEncodedFormat,
            carrier: *const u8,
            carrier_size: usize,
            report: *mut NativeEncodedPlaybackReport,
            error: *mut c_char,
            error_size: usize,
        ) -> bool;
        fn sm_encoded_audio_restore_format(
            device_name: *const c_char,
            format: *const NativeEncodedFormat,
            error: *mut c_char,
            error_size: usize,
        ) -> bool;
        fn sm_encoded_audio_start_stream(
            device_name: *const c_char,
            target_format: *const NativeEncodedFormat,
            provider_context: *mut c_void,
            provider: unsafe extern "C" fn(*mut c_void, *mut u8, usize) -> bool,
            error: *mut c_char,
            error_size: usize,
        ) -> *mut c_void;
        fn sm_encoded_audio_stream_status(
            handle: *mut c_void,
            report: *mut NativeEncodedStreamReport,
        ) -> bool;
        fn sm_encoded_audio_stop_stream(
            handle: *mut c_void,
            report: *mut NativeEncodedStreamReport,
            error: *mut c_char,
            error_size: usize,
        ) -> bool;
    }

    #[allow(dead_code)]
    impl EncodedOutputStream {
        pub(super) fn start(
            device_name: &str,
            target_format: &EncodedPhysicalFormat,
            reader: Iec61937BurstQueueReader,
        ) -> Result<Self, String> {
            let device_name = CString::new(device_name)
                .map_err(|_| "Core Audio 输出设备名称包含无效字符".to_string())?;
            let native_format = to_native_format(target_format);
            let mut reader = Box::new(reader);
            let provider_context = (&mut *reader as *mut Iec61937BurstQueueReader).cast::<c_void>();
            let mut error = [0_i8; ERROR_BUFFER_SIZE];
            let handle = unsafe {
                sm_encoded_audio_start_stream(
                    device_name.as_ptr(),
                    &native_format,
                    provider_context,
                    fill_encoded_carrier,
                    error.as_mut_ptr(),
                    error.len(),
                )
            };
            let handle = NonNull::new(handle).ok_or_else(|| native_error(&error))?;
            Ok(Self {
                handle: Some(handle),
                _reader: reader,
            })
        }

        pub(super) fn status(&self) -> Result<StreamOutcome, String> {
            let handle = self
                .handle
                .ok_or_else(|| "Core Audio encoded stream 已停止".to_string())?;
            let mut report = NativeEncodedStreamReport::zero();
            let success = unsafe { sm_encoded_audio_stream_status(handle.as_ptr(), &mut report) };
            if success {
                Ok(convert_stream_report(&report))
            } else {
                Err("Core Audio encoded stream 状态不可用".to_string())
            }
        }

        pub(super) fn stop(mut self) -> Result<StreamOutcome, String> {
            self.stop_inner()
        }

        fn stop_inner(&mut self) -> Result<StreamOutcome, String> {
            let Some(handle) = self.handle.take() else {
                return Err("Core Audio encoded stream 已停止".to_string());
            };
            let mut report = NativeEncodedStreamReport::zero();
            let mut error = [0_i8; ERROR_BUFFER_SIZE];
            let success = unsafe {
                sm_encoded_audio_stop_stream(
                    handle.as_ptr(),
                    &mut report,
                    error.as_mut_ptr(),
                    error.len(),
                )
            };
            if success {
                Ok(convert_stream_report(&report))
            } else {
                Err(native_error(&error))
            }
        }
    }

    impl Drop for EncodedOutputStream {
        fn drop(&mut self) {
            let _ = self.stop_inner();
        }
    }

    unsafe extern "C" fn fill_encoded_carrier(
        context: *mut c_void,
        destination: *mut u8,
        destination_size: usize,
    ) -> bool {
        if context.is_null() || destination.is_null() || destination_size == 0 {
            return false;
        }
        let destination = unsafe { std::slice::from_raw_parts_mut(destination, destination_size) };
        let reader = unsafe { &mut *context.cast::<Iec61937BurstQueueReader>() };
        let filled = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            reader.fill_carrier(destination).is_ok()
        }))
        .unwrap_or(false);
        if !filled {
            destination.fill(0);
        }
        filled
    }

    fn convert_stream_report(report: &NativeEncodedStreamReport) -> StreamOutcome {
        StreamOutcome {
            callbacks: report.callbacks,
            bytes_written: report.bytes_written,
            provider_failures: report.provider_failures,
            callback_error: report.callback_error != 0,
            started: report.started != 0,
            format_restored: report.format_restored != 0,
            hog_released: report.hog_released != 0,
        }
    }

    pub(super) fn probe(
        output_device_id: Option<&str>,
    ) -> Result<EncodedAudioCapabilities, String> {
        let device_name = output_device_id
            .map(|value| {
                CString::new(value).map_err(|_| "Core Audio 输出设备名称包含无效字符".to_string())
            })
            .transpose()?;
        let mut native_formats = [NativeEncodedFormat::ZERO; MAX_FORMATS];
        let mut native_result = NativeEncodedProbeResult::zero();
        let mut error = [0_i8; ERROR_BUFFER_SIZE];
        let success = unsafe {
            sm_encoded_audio_probe(
                device_name
                    .as_ref()
                    .map_or(std::ptr::null(), |name| name.as_ptr()),
                native_formats.as_mut_ptr(),
                native_formats.len(),
                &mut native_result,
                error.as_mut_ptr(),
                error.len(),
            )
        };
        if !success {
            return Err(native_error(&error));
        }
        if native_result.format_count as usize > native_formats.len() {
            return Err("Core Audio encoded format 探测返回了无效数量".to_string());
        }

        let formats = native_formats[..native_result.format_count as usize]
            .iter()
            .map(convert_format)
            .collect::<Vec<_>>();
        let supports_ac3_transport = formats.iter().any(super::is_iec61937_carrier);
        let supports_eac3_transport = formats.iter().any(|format| {
            matches!(format.kind, PhysicalFormatKind::EnhancedAc3)
                && (supports_48khz(format) || supports_192khz(format))
        });
        let has_encoded_physical_format = formats
            .iter()
            .any(|format| !matches!(format.kind, PhysicalFormatKind::LinearPcm));
        let supports_dts_transport = supports_ac3_transport;
        let dts_receiver_test_required = supports_dts_transport;
        let device_name = unsafe { CStr::from_ptr(native_result.name.as_ptr()) }
            .to_string_lossy()
            .into_owned();
        let message = if supports_eac3_transport && supports_ac3_transport {
            "Core Audio 已确认 Dolby Digital Plus 与 AC-3 IEC 61937 路径；自动模式将优先使用 Dolby Digital Plus"
                .to_string()
        } else if supports_eac3_transport {
            "Core Audio 已确认 Dolby Digital Plus IEC 61937 路径".to_string()
        } else if supports_ac3_transport {
            "Core Audio 已枚举到 48 kHz IEC 60958/61937 载波路径；可用于客户端 AC-3 实时上混，也可尝试 DTS Core，DTS 最终兼容性仍由电视与功放决定"
                .to_string()
        } else if has_encoded_physical_format {
            "Core Audio 枚举到非 PCM physical format，但没有确认 48 kHz AC-3 transport；DTS 仍需真实接收器锁定测试"
                .to_string()
        } else {
            "所选输出只公开了线性 PCM physical format，当前不能进入 HDMI 压缩源码输出测试"
                .to_string()
        };
        Ok(EncodedAudioCapabilities {
            platform: "macos".to_string(),
            probe_supported: true,
            device_id: Some(native_result.device_id),
            device_name,
            stream_count: native_result.stream_count,
            total_format_count: native_result.total_format_count,
            truncated: native_result.truncated != 0,
            formats,
            has_encoded_physical_format,
            supports_ac3_transport,
            supports_eac3_transport,
            supports_dts_transport,
            dts_receiver_test_required,
            safe_to_stream: supports_ac3_transport || supports_eac3_transport,
            message,
        })
    }

    pub(super) fn play_fixture(
        device_name: &str,
        target_format: &EncodedPhysicalFormat,
        carrier: &[u8],
    ) -> Result<PlaybackOutcome, String> {
        let device_name = CString::new(device_name)
            .map_err(|_| "Core Audio 输出设备名称包含无效字符".to_string())?;
        let native_format = to_native_format(target_format);
        let mut native_report = NativeEncodedPlaybackReport::zero();
        let mut error = [0_i8; ERROR_BUFFER_SIZE];
        let success = unsafe {
            sm_encoded_audio_play_fixture(
                device_name.as_ptr(),
                &native_format,
                carrier.as_ptr(),
                carrier.len(),
                &mut native_report,
                error.as_mut_ptr(),
                error.len(),
            )
        };
        if !success {
            return Err(native_error(&error));
        }
        if native_report.started == 0
            || native_report.requested_bytes != carrier.len() as u64
            || native_report.bytes_written != carrier.len() as u64
        {
            return Err("Core Audio encoded output 返回了不完整的播放报告".to_string());
        }
        Ok(PlaybackOutcome {
            callbacks: native_report.callbacks,
            bytes_written: native_report.bytes_written,
            actual_duration_ms: native_report.actual_duration_ms,
            format_restored: native_report.format_restored != 0,
            hog_released: native_report.hog_released != 0,
        })
    }

    pub(super) fn restore_format(
        device_name: &str,
        format: &EncodedPhysicalFormat,
    ) -> Result<(), String> {
        let device_name = CString::new(device_name)
            .map_err(|_| "Core Audio 输出设备名称包含无效字符".to_string())?;
        let native_format = to_native_format(format);
        let mut error = [0_i8; ERROR_BUFFER_SIZE];
        let success = unsafe {
            sm_encoded_audio_restore_format(
                device_name.as_ptr(),
                &native_format,
                error.as_mut_ptr(),
                error.len(),
            )
        };
        if success {
            Ok(())
        } else {
            Err(native_error(&error))
        }
    }

    fn to_native_format(format: &EncodedPhysicalFormat) -> NativeEncodedFormat {
        NativeEncodedFormat {
            stream_id: format.stream_id,
            format_id: format.format_id_raw,
            format_flags: format.format_flags,
            sample_rate_min: format.sample_rate_min,
            sample_rate_max: format.sample_rate_max,
            bytes_per_packet: format.bytes_per_packet,
            frames_per_packet: format.frames_per_packet,
            bytes_per_frame: format.bytes_per_frame,
            channels_per_frame: format.channels_per_frame,
            bits_per_channel: format.bits_per_channel,
            is_current: u32::from(format.is_current),
        }
    }

    fn convert_format(format: &NativeEncodedFormat) -> EncodedPhysicalFormat {
        EncodedPhysicalFormat {
            stream_id: format.stream_id,
            format_id_raw: format.format_id,
            format_id: fourcc(format.format_id),
            format_id_hex: format!("0x{:08x}", format.format_id),
            format_flags: format.format_flags,
            sample_rate_min: format.sample_rate_min,
            sample_rate_max: format.sample_rate_max,
            bytes_per_packet: format.bytes_per_packet,
            frames_per_packet: format.frames_per_packet,
            bytes_per_frame: format.bytes_per_frame,
            channels_per_frame: format.channels_per_frame,
            bits_per_channel: format.bits_per_channel,
            is_current: format.is_current != 0,
            kind: match format.format_id {
                FORMAT_LINEAR_PCM => PhysicalFormatKind::LinearPcm,
                FORMAT_IEC60958_AC3 => PhysicalFormatKind::Iec60958Ac3,
                FORMAT_AC3 => PhysicalFormatKind::Ac3,
                FORMAT_ENHANCED_AC3 => PhysicalFormatKind::EnhancedAc3,
                _ => PhysicalFormatKind::OtherEncoded,
            },
        }
    }

    fn supports_48khz(format: &EncodedPhysicalFormat) -> bool {
        format.sample_rate_min <= 48_000.0 && format.sample_rate_max >= 48_000.0
    }

    fn supports_192khz(format: &EncodedPhysicalFormat) -> bool {
        format.sample_rate_min <= 192_000.0 && format.sample_rate_max >= 192_000.0
    }

    fn fourcc(value: u32) -> String {
        let bytes = value.to_be_bytes();
        if bytes
            .iter()
            .all(|byte| byte.is_ascii_graphic() || *byte == b' ')
        {
            String::from_utf8_lossy(&bytes).into_owned()
        } else {
            format!("0x{value:08x}")
        }
    }

    fn native_error(buffer: &[c_char]) -> String {
        let message = unsafe { CStr::from_ptr(buffer.as_ptr()) }
            .to_string_lossy()
            .trim()
            .to_string();
        if message.is_empty() {
            "Core Audio encoded physical format 探测失败".to_string()
        } else {
            format!("Core Audio encoded format probe: {message}")
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn fourcc_conversion_preserves_core_audio_format_ids_bits_ut() {
            assert_eq!(fourcc(FORMAT_LINEAR_PCM), "lpcm");
            assert_eq!(fourcc(FORMAT_IEC60958_AC3), "cac3");
            assert_eq!(fourcc(FORMAT_AC3), "ac-3");
        }

        #[test]
        fn native_probe_enumerates_default_output_physical_formats_bits_ut() {
            let requested = std::env::var("SOUNDMIXER_TEST_OUTPUT_DEVICE").ok();
            let capabilities = probe(requested.as_deref())
                .expect("requested Core Audio output should be available");
            if requested.is_some() {
                eprintln!("{capabilities:#?}");
            }
            assert!(capabilities.probe_supported);
            assert!(capabilities.device_id.is_some());
            assert!(!capabilities.device_name.is_empty());
            assert!(capabilities.stream_count > 0);
            assert!(capabilities.total_format_count >= capabilities.formats.len() as u32);
            assert!(!capabilities.formats.is_empty());
            assert_eq!(
                capabilities.supports_dts_transport,
                capabilities.supports_ac3_transport
            );
            assert_eq!(
                capabilities.safe_to_stream,
                capabilities.supports_ac3_transport || capabilities.supports_eac3_transport
            );
        }
    }
}

fn validate_encoded_single_tone_parameters(
    channel: usize,
    duration: u32,
    frequency: u32,
    level: i32,
) -> Result<(), String> {
    if !matches!(channel, 0 | 1 | 2 | 4 | 5) {
        return Err("独立测试音声道只能是 0、1、2、4 或 5，禁止使用 3（LFE）".to_string());
    }
    if !(1..=10).contains(&duration) {
        return Err("独立测试音时长必须是 1 至 10 的整数秒".to_string());
    }
    if !(200..=2_000).contains(&frequency) {
        return Err("独立测试音频率必须是 200 至 2000 的整数赫兹".to_string());
    }
    if !(-60..=-30).contains(&level) {
        return Err("独立测试音电平必须是 -60 至 -30 的整数 dBFS".to_string());
    }
    Ok(())
}

impl EncodedReceiverTestController {
    pub(crate) fn new(state_dir: &Path) -> Self {
        Self {
            recovery_path: state_dir.join("encoded-output-recovery.json"),
            observation_path: state_dir.join("encoded-receiver-tests.json"),
            state: Mutex::new(ReceiverTestState::default()),
        }
    }

    pub(crate) fn recover_stale_output(&self) -> Result<bool, String> {
        recover_stale_encoded_output(&self.recovery_path)
    }

    pub(crate) fn arm(
        &self,
        output_device_id: String,
        codec: EncodedAudioCodec,
    ) -> Result<EncodedReceiverTestArm, String> {
        self.arm_with_mode(output_device_id, codec, false)
    }

    pub(crate) fn arm_with_mode(
        &self,
        output_device_id: String,
        codec: EncodedAudioCodec,
        sweep_50: bool,
    ) -> Result<EncodedReceiverTestArm, String> {
        if sweep_50 && codec != EncodedAudioCodec::Ac3 {
            return Err("5.0 扫频仅支持 AC-3".into());
        }
        let capabilities = probe_encoded_audio_capabilities(Some(&output_device_id))?;
        #[cfg(target_os = "windows")]
        {
            let supported = match codec {
                EncodedAudioCodec::Ac3 => capabilities.supports_ac3_transport,
                EncodedAudioCodec::Eac3 => capabilities.supports_eac3_transport,
                EncodedAudioCodec::DtsCore => capabilities.supports_dts_transport,
            };
            if !supported {
                return Err(format!(
                    "所选 Windows HDMI 驱动未公开 {} IEC 61937 独占格式",
                    codec.display_name()
                ));
            }
        }
        #[cfg(target_os = "macos")]
        let target_format = capabilities
            .formats
            .iter()
            .find(|format| macos_transport_format_matches(format, codec))
            .cloned()
            .ok_or_else(|| {
                format!(
                    "所选 HDMI 没有公开 {} 对应的 Core Audio physical format",
                    codec.display_name()
                )
            })?;
        #[cfg(target_os = "macos")]
        let original_format = capabilities
            .formats
            .iter()
            .find(|format| format.stream_id == target_format.stream_id && format.is_current)
            .cloned()
            .ok_or_else(|| "无法确定 HDMI 当前 PCM physical format".to_string())?;
        #[cfg(target_os = "macos")]
        if !matches!(original_format.kind, PhysicalFormatKind::LinearPcm) {
            return Err("HDMI 当前已处于 encoded 模式，拒绝覆盖未知码流会话".to_string());
        }

        let mut state = self.lock_state();
        if state.running {
            return Err("已有功放锁定测试正在运行".to_string());
        }
        if state.pending_observation.is_some() {
            return Err("请先记录上一轮功放是否锁定，再开始新的测试".to_string());
        }
        let token = uuid::Uuid::new_v4().to_string();
        let expires_at = unix_time_seconds().saturating_add(RECEIVER_TEST_ARM_SECONDS);
        state.armed = Some(ArmedReceiverTest {
            sweep_50,
            token: token.clone(),
            codec,
            device_name: capabilities.device_name.clone(),
            #[cfg(target_os = "windows")]
            endpoint_id: output_device_id,
            #[cfg(target_os = "macos")]
            target_format,
            #[cfg(target_os = "macos")]
            original_format,
            expires_at: Instant::now() + Duration::from_secs(RECEIVER_TEST_ARM_SECONDS),
        });
        Ok(EncodedReceiverTestArm {
            token,
            codec,
            codec_name: codec.display_name().to_string(),
            device_name: capabilities.device_name,
            duration_ms: if sweep_50 {
                32_000
            } else {
                RECEIVER_TEST_DURATION_MS
            },
            expires_at,
            warning: if sweep_50 {
                "先调低音量并开始手机录音。静音 2 秒后依次播放左前、右前、中置、左环绕、右环绕，每路 5 秒，间隔 1 秒。切换格式仍可能产生爆音。".into()
            } else {
                "测试会独占 HDMI，并按左前、右前、中置、低音炮、左环绕、右环绕发送低电平短音；若码流被错误解释为 PCM，仍可能产生强数字噪声。请先把功放音量调至最低。"
                    .to_string()
            },
        })
    }

    pub(crate) fn play(
        &self,
        token: String,
        safety_confirmed: bool,
    ) -> Result<EncodedReceiverTestReport, String> {
        self.play_with_tone(token, safety_confirmed, None)
    }

    pub(crate) fn play_with_tone(&self, token:String, safety_confirmed:bool, tone:Option<(usize,u32,u32,i32)>) -> Result<EncodedReceiverTestReport,String> {
        if !safety_confirmed {
            return Err("请先确认功放音量已调至最低并准备听辨各声道".to_string());
        }
        if let Some((channel, duration, frequency, level)) = tone {
            validate_encoded_single_tone_parameters(channel, duration, frequency, level)?;
        }
        let armed = {
            let mut state = self.lock_state();
            if state.running {
                return Err("已有功放锁定测试正在运行".to_string());
            }
            let armed = state
                .armed
                .take()
                .ok_or_else(|| "请先准备功放锁定测试".to_string())?;
            if armed.token != token {
                state.armed = Some(armed);
                return Err("功放锁定测试授权 token 无效".to_string());
            }
            if Instant::now() > armed.expires_at {
                return Err("功放锁定测试授权已过期，请重新准备".to_string());
            }
            state.running = true;
            armed
        };
        // All inputs here are already safety-confirmed and token-validated.
        // Record the commanded logical sequence, not a claim of physical output.
        let mut diagnostics = crate::diagnostic_log::Operation::begin(
            "encoded_receiver_playback",
            crate::diagnostic_log::Details {
                codec: Some(armed.codec.display_name()),
                actual_device: crate::diagnostic_log::device_alias(Some(&armed.device_name)),
                route: Some(if tone.is_some() {
                    "encoded_single_slot"
                } else if armed.sweep_50 {
                    "encoded_five_slot_sweep"
                } else {
                    "encoded_six_slot_sequence"
                }),
                channel: tone.map(|(channel, _, _, _)| channel),
                expected_channels: Some(if tone.is_none() && armed.sweep_50 { 5 } else { 6 }),
                safety_confirmed: Some(true),
                ..Default::default()
            },
        );
        diagnostics.stage("receiver_fixture_and_transport");
        let result = self.play_armed(armed.clone(), tone);
        if let Ok(report) = &result {
            diagnostics.receiver_report(crate::diagnostic_log::Details {
                codec: Some(report.codec.display_name()),
                receiver_bursts: Some(report.burst_count),
                receiver_carrier_bytes: Some(report.carrier_bytes),
                receiver_written_bytes: Some(report.bytes_written),
                receiver_fixture_duration_ms: Some(report.fixture_duration_ms),
                receiver_actual_duration_ms: Some(report.actual_duration_ms),
                receiver_format_restored: Some(report.format_restored),
                receiver_exclusive_released: Some(report.hog_released),
                receiver_awaiting_observation: Some(report.awaiting_receiver_confirmation),
                ..Default::default()
            });
        }
        diagnostics.finish(result.is_ok());
        let mut state = self.lock_state();
        state.running = false;
        if let Some(report) = result
            .as_ref()
            .ok()
            .filter(|report| report.awaiting_receiver_confirmation)
        {
            state.pending_observation = Some(PendingReceiverObservation {
                test_id: report.test_id.clone(),
                codec: report.codec,
                device_name: report.device_name.clone(),
            });
        }
        result
    }

    pub(crate) fn record_observation(
        &self,
        test_id: String,
        receiver_locked: bool,
        observed_format: Option<String>,
    ) -> Result<EncodedReceiverObservation, String> {
        let observed_format = observed_format
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        if observed_format
            .as_ref()
            .is_some_and(|value| value.len() > 64)
        {
            return Err("功放显示格式名称过长".to_string());
        }
        let pending = {
            let mut state = self.lock_state();
            let pending = state
                .pending_observation
                .take()
                .ok_or_else(|| "没有等待确认的功放锁定测试".to_string())?;
            if pending.test_id != test_id {
                state.pending_observation = Some(pending);
                return Err("功放锁定测试 ID 不匹配".to_string());
            }
            pending
        };
        let observation = EncodedReceiverObservation {
            test_id: pending.test_id,
            codec: pending.codec,
            device_name: pending.device_name,
            receiver_locked,
            observed_format,
            recorded_at: unix_time_seconds(),
        };
        if let Err(error) = self.append_observation(&observation) {
            self.lock_state().pending_observation = Some(PendingReceiverObservation {
                test_id: observation.test_id.clone(),
                codec: observation.codec,
                device_name: observation.device_name.clone(),
            });
            return Err(error);
        }
        Ok(observation)
    }

    #[cfg(target_os = "macos")]
    fn play_armed(
        &self,
        armed: ArmedReceiverTest,
        tone: Option<(usize, u32, u32, i32)>,
    ) -> Result<EncodedReceiverTestReport, String> {
        let fixture = build_armed_test_fixture(armed.codec, armed.sweep_50, tone)?;
        let recovery = EncodedRecoveryRecord {
            device_name: armed.device_name.clone(),
            original_format: armed.original_format.clone(),
            created_at: unix_time_seconds(),
        };
        write_json_atomic(&self.recovery_path, &recovery)?;
        let playback =
            match macos::play_fixture(&armed.device_name, &armed.target_format, &fixture.carrier) {
                Ok(playback) => playback,
                Err(error) => {
                    if macos::restore_format(&armed.device_name, &armed.original_format).is_ok() {
                        let _ = std::fs::remove_file(&self.recovery_path);
                    }
                    return Err(error);
                }
            };
        if !playback.format_restored || !playback.hog_released {
            return Err("测试结束后 HDMI PCM 格式或 hog mode 未恢复".to_string());
        }
        std::fs::remove_file(&self.recovery_path)
            .map_err(|error| format!("无法清除 encoded output 恢复记录: {error}"))?;
        Ok(EncodedReceiverTestReport {
            sweep_50: armed.sweep_50,
            test_id: uuid::Uuid::new_v4().to_string(),
            codec: armed.codec,
            codec_name: armed.codec.display_name().to_string(),
            device_name: armed.device_name,
            fixture_duration_ms: fixture.duration_ms,
            burst_count: fixture.burst_count,
            encoded_bytes: fixture.encoded_bytes,
            carrier_bytes: fixture.carrier.len(),
            callbacks: playback.callbacks,
            bytes_written: playback.bytes_written,
            actual_duration_ms: playback.actual_duration_ms,
            format_restored: playback.format_restored,
            hog_released: playback.hog_released,
            awaiting_receiver_confirmation: !armed.sweep_50 && tone.is_none(),
        })
    }

    #[cfg(target_os = "windows")]
    fn play_armed(
        &self,
        armed: ArmedReceiverTest,
        tone: Option<(usize, u32, u32, i32)>,
    ) -> Result<EncodedReceiverTestReport, String> {
        let fixture = build_armed_test_fixture(armed.codec, armed.sweep_50, tone)?;
        let playback = windows::play_fixture(&armed.endpoint_id, armed.codec, &fixture.carrier)?;
        if !playback.format_restored || !playback.hog_released {
            return Err("测试结束后 Windows HDMI 独占模式未释放".to_string());
        }
        Ok(EncodedReceiverTestReport {
            sweep_50: armed.sweep_50,
            test_id: uuid::Uuid::new_v4().to_string(),
            codec: armed.codec,
            codec_name: armed.codec.display_name().to_string(),
            device_name: armed.device_name,
            fixture_duration_ms: fixture.duration_ms,
            burst_count: fixture.burst_count,
            encoded_bytes: fixture.encoded_bytes,
            carrier_bytes: fixture.carrier.len(),
            callbacks: playback.callbacks,
            bytes_written: playback.bytes_written,
            actual_duration_ms: playback.actual_duration_ms,
            format_restored: playback.format_restored,
            hog_released: playback.hog_released,
            awaiting_receiver_confirmation: !armed.sweep_50 && tone.is_none(),
        })
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    fn play_armed(
        &self,
        _armed: ArmedReceiverTest,
        _tone: Option<(usize, u32, u32, i32)>,
    ) -> Result<EncodedReceiverTestReport, String> {
        Err("功放码流锁定测试只支持 Windows 与 macOS".to_string())
    }

    fn append_observation(&self, observation: &EncodedReceiverObservation) -> Result<(), String> {
        let mut observations = if self.observation_path.exists() {
            serde_json::from_slice::<Vec<EncodedReceiverObservation>>(
                &std::fs::read(&self.observation_path)
                    .map_err(|error| format!("无法读取功放锁定测试记录: {error}"))?,
            )
            .map_err(|error| format!("功放锁定测试记录无效: {error}"))?
        } else {
            Vec::new()
        };
        observations.push(observation.clone());
        if observations.len() > 100 {
            observations.drain(..observations.len() - 100);
        }
        write_json_atomic(&self.observation_path, &observations)
    }

    fn lock_state(&self) -> std::sync::MutexGuard<'_, ReceiverTestState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl EncodedStreamingController {
    pub(crate) fn feedback(&self, device: &str) -> Option<Arc<encoded_audio_core::feedback::PlaybackFeedback>> {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            let state = self.state.lock().ok()?;
            let session = state.session.as_ref()?;
            if state.phase != EncodedStreamingPhase::Streaming || session.output_device_id != device {
                return None;
            }
            Some(session.encoder.as_ref()?.feedback())
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = device;
            None
        }
    }


    pub(crate) fn new(state_dir: &Path) -> Self {
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        let _ = state_dir;
        Self {
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            recovery_path: state_dir.join("encoded-output-recovery.json"),
            state: Arc::new(Mutex::new(EncodedStreamingControllerState::default())),
        }
    }

    /// Snapshot only controller phase and selected codec for diagnostic logs;
    /// no hardware polling, audio reads, device identifiers or error text.
    pub(crate) fn diagnostic_mode(&self) -> (EncodedStreamingPhase, Option<EncodedAudioCodec>) {
        let state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        if let Some(session) = state.session.as_ref() {
            return (state.phase, Some(session.codec));
        }
        (state.phase, state.starting_codec)
    }

    pub(crate) fn status(&self) -> EncodedStreamingStatus {
        let state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        if let Some(session) = state.session.as_ref() {
            let capture = session
                .capture
                .as_ref()
                .map(|capture| capture.diagnostics());
            let encoder = session
                .encoder
                .as_ref()
                .map(RealtimeEncoderThread::diagnostics);
            let output = session
                .output
                .as_ref()
                .and_then(|output| output.status().ok());
            return EncodedStreamingStatus {
                phase: state.phase,
                session_id: Some(session.id.clone()),
                codec: Some(session.codec),
                device_name: Some(session.device_name.clone()),
                prefill_target_bursts: session.prefill_target_bursts,
                prefill_actual_bursts: session.prefill_actual_bursts,
                capture_device: session.capture.as_ref().map(|c| {
                    #[cfg(target_os = "macos")]
                    {
                        c.output_device_name().to_owned()
                    }
                    #[cfg(not(target_os = "macos"))]
                    {
                        c.source_device_name().to_owned()
                    }
                }),
                non_silent_callbacks: capture.as_ref().map_or(0, |c| c.non_silent_callback_count),
                input_peak: capture.as_ref().map_or(0.0, |c| c.input_peak),
                silence_bypass: {
                    #[cfg(target_os = "macos")]
                    {
                        capture.as_ref().is_some_and(|c| c.silence_bypass)
                    }
                    #[cfg(not(target_os = "macos"))]
                    {
                        capture
                            .as_ref()
                            .is_some_and(|c| c.callback_count > 0 && c.non_silent_callback_count == 0)
                    }
                },
                capture_callbacks: capture.as_ref().map_or(0, |value| value.callback_count),
                capture_dropped_frames: capture.as_ref().map_or(0, |value| value.dropped_frames),
                output_callbacks: output.as_ref().map_or(0, |value| value.callbacks),
                output_bytes: output.as_ref().map_or(0, |value| value.bytes_written),
                output_pause_bytes: encoder.as_ref().map_or(0, |value| value.output_pause_bytes),
                encoder,
                last_error: state.last_error.clone(),
                prototype_only: true,
            };
        }
        EncodedStreamingStatus {
            phase: state.phase,
            session_id: state.starting_session_id.clone(),
            codec: state.starting_codec,
            device_name: state.starting_device_name.clone(),
            prefill_target_bursts: state.prefill_target_bursts,
            prefill_actual_bursts: state.prefill_actual_bursts,
            capture_device: None,
            non_silent_callbacks: 0,
            input_peak: 0.0,
            silence_bypass: false,
            capture_callbacks: 0,
            capture_dropped_frames: 0,
            encoder: None,
            output_callbacks: 0,
            output_bytes: 0,
            output_pause_bytes: 0,
            last_error: state.last_error.clone(),
            prototype_only: true,
        }
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn start(
        &self,
        mut profile: EqProfile,
        codec: EncodedAudioCodec,
        safety_confirmed: bool,
        capture_device_id: Option<String>,
        startup_fade: bool,
    ) -> Result<EncodedStreamingStatus, String> {
        if !safety_confirmed {
            return Err("请先确认功放音量已调低，再启动实时 HDMI 压缩源码上混".to_string());
        }
        if self.recovery_path.exists() {
            return Err("存在未处理的 encoded output 恢复记录，拒绝开始新会话".to_string());
        }
        let output_device_id = profile
            .output_device_id
            .clone()
            .ok_or_else(|| "实时码流必须绑定明确的 HDMI 输出设备".to_string())?;
        let (device_name, target_format, original_format) =
            select_stream_formats(&output_device_id, codec)?;
        // Keep the transport bound to HDMI. A separate 48 kHz source lets
        // the tap retain a PCM clock when HDMI switches to IEC 61937.
        if let Some(source) = capture_device_id {
            if source.trim().is_empty() { return Err("采集设备不能为空".into()); }
            profile.output_device_id = Some(source);
        }
        let prefill_target_bursts = match codec {
            EncodedAudioCodec::Ac3 => 2,
            EncodedAudioCodec::Eac3 => 2,
            EncodedAudioCodec::DtsCore => 6,
        };
        let session_id = uuid::Uuid::new_v4().to_string();
        {
            let mut state = self
                .state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if state.phase != EncodedStreamingPhase::Idle
                && state.phase != EncodedStreamingPhase::Faulted
            {
                return Err("已有 encoded streaming 会话或启动操作正在运行".to_string());
            }
            #[cfg(target_os = "macos")]
            if state.session.is_some() {
                return Err("已有 encoded streaming 会话正在运行".to_string());
            }
            state.phase = EncodedStreamingPhase::Priming;
            state.starting_session_id = Some(session_id.clone());
            state.starting_codec = Some(codec);
            state.starting_device_name = Some(device_name.clone());
            state.prefill_target_bursts = prefill_target_bursts;
            state.prefill_actual_bursts = 0;
            state.last_error = None;
        }

        let start_result = (|| -> Result<EncodedStreamingSession, String> {
            let encoder =
                FfmpegPersistentEncoder::discover(codec).map_err(|error| error.to_string())?;
            let (writer, reader, encoder_thread) = spawn_streaming_realtime_encoder_with_fade(
                Box::new(encoder),
                RealtimeEncoderConfig::for_codec(codec),
                startup_fade,
            )
            .map_err(|error| error.to_string())?;
            let mut encoder_thread = Some(encoder_thread);
            let capture = match MacEncodedCaptureEngine::start(&profile, writer) {
                Ok(capture) => capture,
                Err(error) => {
                    if let Some(encoder) = encoder_thread.take() {
                        encoder.stop();
                    }
                    return Err(error);
                }
            };
            let mut capture = Some(capture);
            let mut reader = Some(reader);
            let deadline = Instant::now() + STREAM_PREFILL_TIMEOUT;
            let prefill_actual_bursts = loop {
                let actual = reader.as_ref().map_or(0, |reader| reader.queued_bursts());
                {
                    let mut state = self
                        .state
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    if state.starting_session_id.as_deref() != Some(&session_id) {
                        drop(capture.take());
                        if let Some(encoder) = encoder_thread.take() {
                            encoder.stop();
                        }
                        return Err("encoded streaming 启动已被取消".to_string());
                    }
                    state.prefill_actual_bursts = actual;
                }
                let diagnostics = encoder_thread
                    .as_ref()
                    .expect("encoder thread exists during priming")
                    .diagnostics();
                if diagnostics.state == RealtimeEncoderState::Faulted {
                    return Err(diagnostics
                        .last_error
                        .unwrap_or_else(|| "编码线程在预填充阶段失败".to_string()));
                }
                let capture_diagnostics = capture
                    .as_ref()
                    .expect("capture exists during priming")
                    .diagnostics();
                if capture_diagnostics.dropped_frames > 0 {
                    return Err("预填充阶段 PCM 队列已丢帧".to_string());
                }
                if actual >= prefill_target_bursts {
                    break actual;
                }
                if Instant::now() >= deadline {
                    let source = capture.as_ref().expect("active capture").output_device_name();
                    let hint = if capture_diagnostics.callback_count == 0 {
                        "未收到音频回调。请确认播放器正向该设备输出，并检查系统音频录制权限。"
                    } else if capture_diagnostics.non_silent_callback_count == 0 {
                        "仅收到静音。请检查视频是否暂停、静音或使用了其他输出。"
                    } else {
                        "已收到声音，请检查播放是否连续及编码器状态。"
                    };
                    return Err(format!(
                        "「{source}」码流预填充超时（{actual}/{prefill_target_bursts}）。{hint} 输入回调 {}，非静音 {}，入队帧 {}。",
                        capture_diagnostics.callback_count,
                        capture_diagnostics.non_silent_callback_count,
                        capture_diagnostics.queued_frames
                    ));
                }
                std::thread::sleep(Duration::from_millis(10));
            };

            let recovery = EncodedRecoveryRecord {
                device_name: device_name.clone(),
                original_format: original_format.clone(),
                created_at: unix_time_seconds(),
            };
            write_json_atomic(&self.recovery_path, &recovery)?;
            let output = match macos::EncodedOutputStream::start(
                &device_name,
                &target_format,
                reader.take().expect("prefilled reader exists"),
            ) {
                Ok(output) => output,
                Err(error) => {
                    if macos::restore_format(&device_name, &original_format).is_ok() {
                        let _ = std::fs::remove_file(&self.recovery_path);
                    }
                    drop(capture.take());
                    if let Some(encoder) = encoder_thread.take() {
                        encoder.stop();
                    }
                    return Err(error);
                }
            };
            Ok(EncodedStreamingSession {
                output_device_id,
                id: session_id.clone(),
                codec,
                device_name,
                original_format,
                prefill_target_bursts,
                prefill_actual_bursts,
                capture,
                encoder: encoder_thread,
                output: Some(output),
                pause_started: None,
                last_audio_bytes: 0,
                last_pause_bytes: 0,
            })
        })();

        let session = match start_result {
            Ok(session) => session,
            Err(error) => {
                self.fail_start(&session_id, error.clone());
                return Err(error);
            }
        };
        {
            let mut state = self
                .state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if state.starting_session_id.as_deref() != Some(&session_id) {
                drop(state);
                let _ = stop_streaming_session(session, &self.recovery_path);
                return Err("encoded streaming 启动状态已变化".to_string());
            }
            state.phase = EncodedStreamingPhase::Streaming;
            state.prefill_actual_bursts = session.prefill_actual_bursts;
            state.session = Some(session);
            state.starting_session_id = None;
        }
        spawn_stream_monitor(self.state.clone(), self.recovery_path.clone(), session_id);
        Ok(self.status())
    }

    #[cfg(target_os = "windows")]
    pub(crate) fn start(
        &self,
        profile: EqProfile,
        codec: EncodedAudioCodec,
        safety_confirmed: bool,
        capture_device_id: Option<String>,
        startup_fade: bool,
    ) -> Result<EncodedStreamingStatus, String> {
        if !safety_confirmed {
            return Err("请先确认功放音量已调低，再启动实时 HDMI 压缩源码上混".to_string());
        }
        let output_device_id = profile
            .output_device_id
            .clone()
            .ok_or_else(|| "实时码流必须绑定明确的 HDMI 输出设备".to_string())?;
        let capture_device_id = capture_device_id
            .filter(|value| !value.trim().is_empty())
            .ok_or_else(|| "Windows 源码输出需要选择独立的 48 kHz 立体声源".to_string())?;
        if output_device_id.eq_ignore_ascii_case(&capture_device_id) {
            return Err(
                "Windows 不能在独占 HDMI 的同时从同一端点回环采集；请选择虚拟声卡或另一个输出端点"
                    .to_string(),
            );
        }
        let capabilities = windows::probe(Some(&output_device_id))?;
        let codec_supported = match codec {
            EncodedAudioCodec::Ac3 => capabilities.supports_ac3_transport,
            EncodedAudioCodec::Eac3 => capabilities.supports_eac3_transport,
            EncodedAudioCodec::DtsCore => capabilities.supports_dts_transport,
        };
        if !codec_supported {
            return Err(format!(
                "所选 Windows HDMI 驱动未公开 {} IEC 61937 独占格式",
                codec.display_name()
            ));
        }
        let device_name = if capabilities.device_name.is_empty() {
            output_device_id.clone()
        } else {
            capabilities.device_name
        };
        let prefill_target_bursts = match codec {
            EncodedAudioCodec::Ac3 => 2,
            EncodedAudioCodec::Eac3 => 2,
            EncodedAudioCodec::DtsCore => 6,
        };
        let session_id = uuid::Uuid::new_v4().to_string();
        {
            let mut state = self
                .state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if state.phase != EncodedStreamingPhase::Idle
                && state.phase != EncodedStreamingPhase::Faulted
            {
                return Err("已有 encoded streaming 会话或启动操作正在运行".to_string());
            }
            if state.session.is_some() {
                return Err("已有 encoded streaming 会话正在运行".to_string());
            }
            state.phase = EncodedStreamingPhase::Priming;
            state.starting_session_id = Some(session_id.clone());
            state.starting_codec = Some(codec);
            state.starting_device_name = Some(device_name.clone());
            state.prefill_target_bursts = prefill_target_bursts;
            state.prefill_actual_bursts = 0;
            state.last_error = None;
        }

        let start_result = (|| -> Result<EncodedStreamingSession, String> {
            let encoder =
                FfmpegPersistentEncoder::discover(codec).map_err(|error| error.to_string())?;
            let (writer, reader, encoder_thread) = spawn_streaming_realtime_encoder_with_fade(
                Box::new(encoder),
                RealtimeEncoderConfig::for_codec(codec),
                startup_fade,
            )
            .map_err(|error| error.to_string())?;
            let mut encoder_thread = Some(encoder_thread);
            let capture = match windows::WindowsEncodedCaptureEngine::start(
                &capture_device_id,
                &profile,
                writer,
            ) {
                Ok(capture) => capture,
                Err(error) => {
                    if let Some(encoder) = encoder_thread.take() {
                        encoder.stop();
                    }
                    return Err(error);
                }
            };
            let mut capture = Some(capture);
            let mut reader = Some(reader);
            let deadline = Instant::now() + STREAM_PREFILL_TIMEOUT;
            let prefill_actual_bursts = loop {
                let actual = reader.as_ref().map_or(0, |reader| reader.queued_bursts());
                {
                    let mut state = self
                        .state
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    if state.starting_session_id.as_deref() != Some(&session_id) {
                        drop(capture.take());
                        if let Some(encoder) = encoder_thread.take() {
                            encoder.stop();
                        }
                        return Err("encoded streaming 启动已被取消".to_string());
                    }
                    state.prefill_actual_bursts = actual;
                }
                let diagnostics = encoder_thread
                    .as_ref()
                    .expect("encoder thread exists during priming")
                    .diagnostics();
                if diagnostics.state == RealtimeEncoderState::Faulted {
                    return Err(diagnostics
                        .last_error
                        .unwrap_or_else(|| "编码线程在预填充阶段失败".to_string()));
                }
                let capture_diagnostics = capture
                    .as_ref()
                    .expect("capture exists during priming")
                    .diagnostics();
                if capture_diagnostics.dropped_frames > 0 {
                    return Err("Windows loopback 预填充阶段发生 PCM 丢帧".to_string());
                }
                if actual >= prefill_target_bursts {
                    break actual;
                }
                if Instant::now() >= deadline {
                    return Err(
                        "Windows 源码预填充超时；请确认播放器正在向所选立体声源输出声音"
                            .to_string(),
                    );
                }
                std::thread::sleep(Duration::from_millis(10));
            };

            let output = match windows::EncodedOutputStream::start(
                &output_device_id,
                codec,
                reader.take().expect("prefilled reader exists"),
            ) {
                Ok(output) => output,
                Err(error) => {
                    drop(capture.take());
                    if let Some(encoder) = encoder_thread.take() {
                        encoder.stop();
                    }
                    return Err(error);
                }
            };
            Ok(EncodedStreamingSession {
                output_device_id,
                id: session_id.clone(),
                codec,
                device_name,
                prefill_target_bursts,
                prefill_actual_bursts,
                capture,
                encoder: encoder_thread,
                output: Some(output),
                pause_started: None,
                last_audio_bytes: 0,
                last_pause_bytes: 0,
            })
        })();

        let session = match start_result {
            Ok(session) => session,
            Err(error) => {
                self.fail_start(&session_id, error.clone());
                return Err(error);
            }
        };
        {
            let mut state = self
                .state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if state.starting_session_id.as_deref() != Some(&session_id) {
                drop(state);
                let _ = stop_streaming_session(session, &self.recovery_path);
                return Err("encoded streaming 启动状态已变化".to_string());
            }
            state.phase = EncodedStreamingPhase::Streaming;
            state.prefill_actual_bursts = session.prefill_actual_bursts;
            state.session = Some(session);
            state.starting_session_id = None;
        }
        spawn_stream_monitor(self.state.clone(), self.recovery_path.clone(), session_id);
        Ok(self.status())
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    pub(crate) fn start(
        &self,
        _profile: EqProfile,
        _codec: EncodedAudioCodec,
        _safety_confirmed: bool,
        _capture_device_id: Option<String>,
        _startup_fade: bool,
    ) -> Result<EncodedStreamingStatus, String> {
        Err("实时 HDMI 压缩源码 controller 当前只支持 Windows 与 macOS".to_string())
    }

    pub(crate) fn stop(&self) -> Result<EncodedStreamingStatus, String> {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            let session = {
                let mut state = self
                    .state
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                let session = state.session.take();
                if session.is_none() && !self.recovery_path.exists() {
                    state.phase = EncodedStreamingPhase::Idle;
                    state.starting_session_id = None;
                    state.last_error = None;
                    drop(state);
                    return Ok(self.status());
                }
                state.phase = EncodedStreamingPhase::RestoringPcm;
                state.starting_session_id = None;
                session
            };
            let Some(session) = session else {
                let recovery = recover_stale_encoded_output(&self.recovery_path);
                let mut state = self
                    .state
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                match recovery {
                    Ok(_) => {
                        state.phase = EncodedStreamingPhase::Idle;
                        state.last_error = None;
                    }
                    Err(error) => {
                        state.phase = EncodedStreamingPhase::Faulted;
                        state.last_error = Some(error.clone());
                        return Err(error);
                    }
                }
                drop(state);
                return Ok(self.status());
            };
            match stop_streaming_session(session, &self.recovery_path) {
                Ok(()) => {
                    let mut state = self
                        .state
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    state.phase = EncodedStreamingPhase::Idle;
                    state.last_error = None;
                }
                Err(error) => {
                    let mut state = self
                        .state
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    state.phase = EncodedStreamingPhase::Faulted;
                    state.last_error = Some(error.clone());
                    return Err(error);
                }
            }
            Ok(self.status())
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            Err("实时 HDMI 压缩源码 controller 当前只支持 Windows 与 macOS".to_string())
        }
    }

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    fn fail_start(&self, session_id: &str, error: String) {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if state.starting_session_id.as_deref() == Some(session_id) {
            state.phase = EncodedStreamingPhase::Faulted;
            state.starting_session_id = None;
            state.last_error = Some(error);
        }
    }
}

// The probe, receiver test and live encoder must agree on the carrier layout.
fn is_iec61937_carrier(format: &EncodedPhysicalFormat) -> bool {
    matches!(format.kind, PhysicalFormatKind::Iec60958Ac3)
        && format.sample_rate_min <= 48_000.0
        && format.sample_rate_max >= 48_000.0
        && format.bytes_per_frame == 4
        && format.channels_per_frame == 2
        && format.bits_per_channel == 16
}

#[cfg(target_os = "macos")]
fn select_stream_formats(
    output_device_id: &str,
    codec: EncodedAudioCodec,
) -> Result<(String, EncodedPhysicalFormat, EncodedPhysicalFormat), String> {
    let capabilities = probe_encoded_audio_capabilities(Some(output_device_id))?;
    let target = capabilities
        .formats
        .iter()
        .find(|format| macos_transport_format_matches(format, codec))
        .cloned()
        .ok_or_else(|| {
            format!(
                "所选 HDMI 没有公开 {} 对应的 Core Audio physical format",
                codec.display_name()
            )
        })?;
    let original = capabilities
        .formats
        .iter()
        .find(|format| format.stream_id == target.stream_id && format.is_current)
        .cloned()
        .ok_or_else(|| "无法确定 HDMI 当前 PCM physical format".to_string())?;
    if !matches!(original.kind, PhysicalFormatKind::LinearPcm) {
        return Err("HDMI 当前已处于 encoded 模式，拒绝覆盖未知会话".to_string());
    }
    Ok((capabilities.device_name, target, original))
}

#[cfg(target_os = "macos")]
fn macos_transport_format_matches(
    format: &EncodedPhysicalFormat,
    codec: EncodedAudioCodec,
) -> bool {
    let kind_matches = match codec {
        EncodedAudioCodec::Eac3 => matches!(format.kind, PhysicalFormatKind::EnhancedAc3),
        EncodedAudioCodec::Ac3 | EncodedAudioCodec::DtsCore => {
            matches!(format.kind, PhysicalFormatKind::Iec60958Ac3)
        }
    };
    let rate_matches = match codec {
        EncodedAudioCodec::Eac3 => {
            format.sample_rate_min <= 192_000.0 && format.sample_rate_max >= 192_000.0
        }
        EncodedAudioCodec::Ac3 | EncodedAudioCodec::DtsCore => {
            format.sample_rate_min <= 48_000.0 && format.sample_rate_max >= 48_000.0
        }
    };
    kind_matches
        && rate_matches
        && format.bytes_per_frame == 4
        && format.channels_per_frame == 2
        && format.bits_per_channel == 16
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn spawn_stream_monitor(
    state: Arc<Mutex<EncodedStreamingControllerState>>,
    recovery_path: PathBuf,
    session_id: String,
) {
    let mut output_health = EncodedOutputHealth::default();
    let mut last_output_callbacks = 0_u64;
    let mut last_input_callbacks = 0_u64;
    let mut input_progress_at = Instant::now();
    let mut output_progress_at = Instant::now();
    std::thread::Builder::new()
        .name("encoded-stream-monitor".to_string())
        .spawn(move || loop {
            std::thread::sleep(STREAM_MONITOR_INTERVAL);
            let fault = {
                let mut guard = state
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                let Some(session) = guard.session.as_mut() else {
                    return;
                };
                if session.id != session_id {
                    return;
                }
                let capture = session
                    .capture
                    .as_ref()
                    .expect("active session has capture")
                    .diagnostics();
                let encoder = session
                    .encoder
                    .as_ref()
                    .expect("active session has encoder")
                    .diagnostics();
                let output = match session
                    .output
                    .as_ref()
                    .expect("active session has output")
                    .status()
                {
                    Ok(output) => output,
                    Err(error) => {
                        drop(guard);
                        recover_streaming_fault(&state, &recovery_path, &session_id, error);
                        return;
                    }
                };
                let now = Instant::now();
                if output.callbacks > last_output_callbacks {
                    last_output_callbacks = output.callbacks;
                    output_progress_at = now;
                }
                if capture.callback_count > last_input_callbacks {
                    last_input_callbacks = capture.callback_count;
                    input_progress_at = now;
                }
                let output_stalled =
                    now.duration_since(output_progress_at) > STREAM_OUTPUT_STALL_LIMIT;
                let pause_ratio_exceeded = output_health.observe(
                    now,
                    encoder.output_audio_bytes,
                    encoder.output_pause_bytes,
                );
                let continuous_underrun = update_underrun_window(
                    &mut session.pause_started,
                    &mut session.last_audio_bytes,
                    &mut session.last_pause_bytes,
                    encoder.output_audio_bytes,
                    encoder.output_pause_bytes,
                    now,
                );
                if capture.dropped_frames > 0 {
                    Some("实时 PCM 队列发生丢帧".to_string())
                } else if encoder.state == RealtimeEncoderState::Faulted {
                    Some(
                        encoder
                            .last_error
                            .unwrap_or_else(|| "持久编码线程失败".to_string()),
                    )
                } else if output.callback_error || output.provider_failures > 0 {
                    Some("HDMI 码流写入回调失败".to_string())
                } else if output_stalled {
                    Some("HDMI 输出回调停止超过 500 ms".to_string())
                } else if (pause_ratio_exceeded || continuous_underrun)
                    && now.duration_since(input_progress_at) > STREAM_UNDERRUN_LIMIT
                {
                    Some("音频采集已中断。请将播放器和系统输出设为同一台独立的 48 kHz 立体声设备，再启动上混。".into())
                } else if pause_ratio_exceeded {
                    Some("最近 2 秒 HDMI 补空超过 20%。请检查播放连续性和编码负载。".into())
                } else if continuous_underrun {
                    Some("HDMI 连续缺少码流超过 100 ms。请检查播放连续性和编码负载。".into())
                } else {
                    None
                }
            };
            if let Some(error) = fault {
                {
                    let mut guard = state
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    if guard
                        .session
                        .as_ref()
                        .is_some_and(|session| session.id == session_id)
                    {
                        guard.phase = EncodedStreamingPhase::RecoveringUnderrun;
                    }
                }
                recover_streaming_fault(&state, &recovery_path, &session_id, error);
                return;
            }
        })
        .ok();
}

#[cfg(any(target_os = "macos", target_os = "windows", test))]
fn update_underrun_window(
    pause_started: &mut Option<Instant>,
    last_audio_bytes: &mut u64,
    last_pause_bytes: &mut u64,
    audio_bytes: u64,
    pause_bytes: u64,
    now: Instant,
) -> bool {
    if audio_bytes > *last_audio_bytes {
        *pause_started = None;
    } else if pause_bytes > *last_pause_bytes {
        let started = pause_started.get_or_insert(now);
        if now.duration_since(*started) > STREAM_UNDERRUN_LIMIT {
            *last_audio_bytes = audio_bytes;
            *last_pause_bytes = pause_bytes;
            return true;
        }
    }
    *last_audio_bytes = audio_bytes;
    *last_pause_bytes = pause_bytes;
    false
}

#[cfg(any(target_os = "macos", target_os = "windows", test))]
#[derive(Clone, Copy)]
struct EncodedOutputSample {
    observed_at: Instant,
    audio_bytes: u64,
    pause_bytes: u64,
}

#[cfg(any(target_os = "macos", target_os = "windows", test))]
#[derive(Default)]
struct EncodedOutputHealth {
    samples: VecDeque<EncodedOutputSample>,
}

#[cfg(any(target_os = "macos", target_os = "windows", test))]
impl EncodedOutputHealth {
    fn observe(&mut self, now: Instant, audio_bytes: u64, pause_bytes: u64) -> bool {
        self.samples.push_back(EncodedOutputSample {
            observed_at: now,
            audio_bytes,
            pause_bytes,
        });
        while self.samples.len() >= 2
            && self.samples[1].observed_at + STREAM_PAUSE_RATIO_WINDOW <= now
        {
            self.samples.pop_front();
        }
        let Some(oldest) = self.samples.front() else {
            return false;
        };
        if now.duration_since(oldest.observed_at) < STREAM_PAUSE_RATIO_WINDOW {
            return false;
        }
        let audio_delta = audio_bytes.saturating_sub(oldest.audio_bytes);
        let pause_delta = pause_bytes.saturating_sub(oldest.pause_bytes);
        let total_delta = audio_delta.saturating_add(pause_delta);
        total_delta > 0 && pause_delta.saturating_mul(5) > total_delta
    }
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn recover_streaming_fault(
    state: &Arc<Mutex<EncodedStreamingControllerState>>,
    recovery_path: &Path,
    session_id: &str,
    error: String,
) {
    let session = {
        let mut state = state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let Some(session) = state.session.as_ref() else {
            return;
        };
        if session.id != session_id {
            return;
        }
        state.phase = EncodedStreamingPhase::RestoringPcm;
        state.session.take()
    };
    let cleanup_error =
        session.and_then(|session| stop_streaming_session(session, recovery_path).err());
    let mut state = state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    state.phase = EncodedStreamingPhase::Faulted;
    state.last_error = Some(match cleanup_error {
        Some(cleanup) => format!("{error}; 恢复失败: {cleanup}"),
        None => error,
    });
}

#[cfg(target_os = "macos")]
fn stop_streaming_session(
    mut session: EncodedStreamingSession,
    recovery_path: &Path,
) -> Result<(), String> {
    let mut errors = Vec::new();
    let mut restored = false;
    if let Some(output) = session.output.take() {
        match output.stop() {
            Ok(report) if report.format_restored && report.hog_released => restored = true,
            Ok(_) => errors.push("encoded IOProc 未确认 PCM/hog 恢复".to_string()),
            Err(error) => errors.push(error),
        }
    }
    if !restored {
        match macos::restore_format(&session.device_name, &session.original_format) {
            Ok(()) => restored = true,
            Err(error) => errors.push(error),
        }
    }
    drop(session.capture.take());
    if let Some(encoder) = session.encoder.take() {
        encoder.stop();
    }
    if restored {
        if let Err(error) = std::fs::remove_file(recovery_path) {
            if error.kind() != std::io::ErrorKind::NotFound {
                errors.push(format!("无法清除 encoded recovery 记录: {error}"));
            }
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("; "))
    }
}

#[cfg(target_os = "windows")]
fn stop_streaming_session(
    mut session: EncodedStreamingSession,
    _recovery_path: &Path,
) -> Result<(), String> {
    let mut errors = Vec::new();
    if let Some(output) = session.output.take() {
        match output.stop() {
            Ok(report) if report.format_restored && report.hog_released => {}
            Ok(_) => errors.push("Windows HDMI 独占输出未确认释放".to_string()),
            Err(error) => errors.push(error),
        }
    }
    drop(session.capture.take());
    if let Some(encoder) = session.encoder.take() {
        encoder.stop();
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("; "))
    }
}

pub(crate) fn probe_encoded_audio_capabilities(
    output_device_id: Option<&str>,
) -> Result<EncodedAudioCapabilities, String> {
    #[cfg(target_os = "macos")]
    {
        macos::probe(output_device_id)
    }
    #[cfg(target_os = "windows")]
    {
        windows::probe(output_device_id)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = output_device_id;
        Ok(EncodedAudioCapabilities {
            platform: std::env::consts::OS.to_string(),
            probe_supported: false,
            device_id: None,
            device_name: String::new(),
            stream_count: 0,
            total_format_count: 0,
            truncated: false,
            formats: Vec::new(),
            has_encoded_physical_format: false,
            supports_ac3_transport: false,
            supports_eac3_transport: false,
            supports_dts_transport: false,
            dts_receiver_test_required: false,
            safe_to_stream: false,
            message: "encoded physical format 探测目前只在 Windows 与 macOS 上实现".to_string(),
        })
    }
}

fn write_json_atomic<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("无法创建 encoded output 状态目录: {error}"))?;
    }
    let temporary = path.with_extension("json.tmp");
    let contents = serde_json::to_vec_pretty(value)
        .map_err(|error| format!("无法序列化 encoded output 状态: {error}"))?;
    std::fs::write(&temporary, contents)
        .map_err(|error| format!("无法写入 encoded output 临时状态: {error}"))?;
    std::fs::rename(&temporary, path)
        .map_err(|error| format!("无法提交 encoded output 状态: {error}"))
}

fn unix_time_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn build_armed_test_fixture(
    codec: EncodedAudioCodec,
    sweep_50: bool,
    tone: Option<(usize, u32, u32, i32)>,
) -> Result<encoded_audio_core::EncodedCarrierFixture, String> {
    if let Some((channel, duration, frequency, level)) = tone {
        return encoded_audio_core::build_isolated_tone_fixture(channel, duration, frequency, level)
            .map_err(|error| error.to_string());
    }
    if sweep_50 {
        let sweep = dsp_core::generate_log_sweep(dsp_core::SweepConfig {
            start_hz: 40.0,
            end_hz: 12_000.0,
            amplitude: 0.02,
            ..Default::default()
        })
        .map_err(|e| e.to_string())?;
        return encoded_audio_core::build_five_speaker_sweep(&sweep)
            .map_err(|error| error.to_string());
    }
    build_receiver_test_fixture(codec)
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn build_receiver_test_fixture(
    codec: EncodedAudioCodec,
) -> Result<encoded_audio_core::EncodedCarrierFixture, String> {
    let silence_ms = std::env::var("SOUNDMIXER_TEST_SILENCE_MS")
        .ok()
        .map(|value| {
            value
                .parse::<u32>()
                .map_err(|_| "SOUNDMIXER_TEST_SILENCE_MS 必须是毫秒整数".to_string())
        })
        .transpose()?;
    let selected_channels = std::env::var("SOUNDMIXER_TEST_CHANNELS")
        .ok()
        .map(|value| parse_test_channels(&value))
        .transpose()?;
    let live_tone_ms = std::env::var("SOUNDMIXER_TEST_TONE_MS")
        .ok()
        .map(|value| {
            value
                .parse::<usize>()
                .map_err(|_| "SOUNDMIXER_TEST_TONE_MS 必须是毫秒整数".to_string())
        })
        .transpose()?;
    let live_amplitude = std::env::var("SOUNDMIXER_TEST_AMPLITUDE")
        .ok()
        .map(|value| {
            value
                .parse::<f64>()
                .map_err(|_| "SOUNDMIXER_TEST_AMPLITUDE 必须是数值".to_string())
        })
        .transpose()?;
    let fixture = if let Some(duration_ms) = silence_ms {
        build_silence_carrier_fixture(codec, duration_ms)
    } else if let Some(channels) = selected_channels {
        if let Some(tone_ms) = live_tone_ms {
            if let Some(amplitude) = live_amplitude {
                build_scaled_channel_sequence_carrier_fixture(
                    codec, &channels, tone_ms, 0, amplitude,
                )
            } else {
                build_timed_channel_sequence_carrier_fixture(codec, &channels, tone_ms, 0)
            }
        } else {
            build_selected_channel_sequence_carrier_fixture(codec, &channels)
        }
    } else {
        build_channel_sequence_carrier_fixture(codec)
    };
    fixture.map_err(|error| error.to_string())
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn parse_test_channels(value: &str) -> Result<Vec<usize>, String> {
    let mut channels = Vec::new();
    for part in value.split(',') {
        let channel = part
            .trim()
            .parse::<usize>()
            .map_err(|_| "SOUNDMIXER_TEST_CHANNELS 必须是逗号分隔的 0–5 声道编号".to_string())?;
        if channel >= 6 || channels.contains(&channel) {
            return Err("SOUNDMIXER_TEST_CHANNELS 包含无效或重复声道".to_string());
        }
        channels.push(channel);
    }
    if channels.is_empty() {
        return Err("SOUNDMIXER_TEST_CHANNELS 不能为空".to_string());
    }
    Ok(channels)
}

#[cfg(test)]
mod streaming_controller_tests {
    use super::*;

    #[test]
    fn underrun_window_requires_continuous_pause_and_resets_on_audio_bits_ut() {
        let base = Instant::now();
        let mut pause_started = None;
        let mut last_audio = 0;
        let mut last_pause = 0;
        assert!(!update_underrun_window(
            &mut pause_started,
            &mut last_audio,
            &mut last_pause,
            0,
            12,
            base,
        ));
        assert!(!update_underrun_window(
            &mut pause_started,
            &mut last_audio,
            &mut last_pause,
            0,
            24,
            base + Duration::from_millis(99),
        ));
        assert!(update_underrun_window(
            &mut pause_started,
            &mut last_audio,
            &mut last_pause,
            0,
            36,
            base + Duration::from_millis(101),
        ));
        assert!(!update_underrun_window(
            &mut pause_started,
            &mut last_audio,
            &mut last_pause,
            6_144,
            36,
            base + Duration::from_millis(120),
        ));
        assert!(pause_started.is_none());
    }

    #[test]
    fn output_health_detects_recent_pause_bursts_and_forgets_stale_surplus_bits_ut() {
        let base = Instant::now();
        let mut health = EncodedOutputHealth::default();
        assert!(!health.observe(base, 0, 0));
        assert!(!health.observe(base + Duration::from_millis(500), 96_000, 0));
        assert!(!health.observe(base + Duration::from_millis(1_000), 192_000, 0));
        assert!(!health.observe(base + Duration::from_millis(1_500), 240_000, 48_000));
        assert!(health.observe(base + Duration::from_millis(2_000), 288_000, 96_000));

        let mut audio = 288_000;
        let mut healthy = false;
        for elapsed_ms in (2_250..=4_250).step_by(250) {
            audio += 48_000;
            healthy = health.observe(base + Duration::from_millis(elapsed_ms), audio, 96_000);
        }
        assert!(!healthy);
    }

    #[test]
    fn output_health_requires_a_full_window_and_strictly_more_than_twenty_percent_bits_ut() {
        let base = Instant::now();
        let mut short_window = EncodedOutputHealth::default();
        assert!(!short_window.observe(base, 0, 0));
        assert!(!short_window.observe(base + Duration::from_millis(1_999), 0, 100_000));

        let mut health = EncodedOutputHealth::default();
        assert!(!health.observe(base, 0, 0));
        assert!(!health.observe(base + Duration::from_millis(1_000), 96_000, 0));
        assert!(!health.observe(base + Duration::from_millis(2_000), 153_600, 38_400));
        assert!(health.observe(base + Duration::from_millis(2_020), 153_600, 38_401));
    }
}

#[cfg(test)]
mod receiver_tone_tests {
    use super::*;

    #[test]
    fn single_tone_parameters_match_isolated_ac3_contract_ut() {
        for channel in [0, 1, 2, 4, 5] {
            assert!(validate_encoded_single_tone_parameters(channel, 2, 1_000, -48).is_ok());
        }
        for channel in [3, 6, usize::MAX] {
            assert!(validate_encoded_single_tone_parameters(channel, 2, 1_000, -48).is_err());
        }
        for duration in [0, 11] {
            assert!(validate_encoded_single_tone_parameters(0, duration, 1_000, -48).is_err());
        }
        for frequency in [199, 2_001] {
            assert!(validate_encoded_single_tone_parameters(0, 2, frequency, -48).is_err());
        }
        for level in [-61, -29] {
            assert!(validate_encoded_single_tone_parameters(0, 2, 1_000, level).is_err());
        }
    }

    #[test]
    fn single_tone_rejects_unconfirmed_invalid_or_concurrent_requests_without_audio_ut() {
        let state_dir =
            std::env::temp_dir().join(format!("soundmixer-tone-unit-{}", uuid::Uuid::new_v4()));
        let controller = EncodedReceiverTestController::new(&state_dir);

        let unconfirmed = controller
            .play_with_tone("unused".into(), false, Some((0, 2, 1_000, -48)))
            .unwrap_err();
        assert!(unconfirmed.contains("请先确认功放音量"));

        let invalid = controller
            .play_with_tone("unused".into(), true, Some((3, 2, 1_000, -48)))
            .unwrap_err();
        assert!(invalid.contains("禁止使用 3"));

        controller.lock_state().running = true;
        let concurrent = controller
            .play_with_tone("unused".into(), true, Some((0, 2, 1_000, -48)))
            .unwrap_err();
        assert!(concurrent.contains("已有功放锁定测试正在运行"));

        let state = controller.lock_state();
        assert!(state.running);
        assert!(state.armed.is_none());
        assert!(state.pending_observation.is_none());
    }
}

#[cfg(all(test, target_os = "macos"))]
mod live_receiver_tests {
    use super::*;
    use crate::audio_output::list_output_devices;
    use crate::macos_process_tap::MacProcessTapBackend;
    use crate::system_eq::{EqProfile, EqRealtimeDiagnostics, SystemEqBackend};
    use std::f32::consts::TAU;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::thread;
    use std::time::Instant;

    #[test]
    #[ignore = "requires a connected receiver, lowered volume, and explicit environment confirmation"]
    fn exclusive_hdmi_receiver_lock_live_test() {
        assert_eq!(
            std::env::var("SOUNDMIXER_LIVE_ENCODED_OUTPUT").as_deref(),
            Ok("I_HAVE_LOWERED_THE_AVR_VOLUME"),
            "refusing live encoded output without the exact safety confirmation"
        );
        let device = std::env::var("SOUNDMIXER_TEST_OUTPUT_DEVICE")
            .expect("SOUNDMIXER_TEST_OUTPUT_DEVICE is required");
        let codec = match std::env::var("SOUNDMIXER_TEST_CODEC")
            .unwrap_or_else(|_| "ac3".to_string())
            .as_str()
        {
            "ac3" => EncodedAudioCodec::Ac3,
            "eac3" => EncodedAudioCodec::Eac3,
            "dts-core" => EncodedAudioCodec::DtsCore,
            value => panic!("unsupported SOUNDMIXER_TEST_CODEC: {value}"),
        };
        let state_dir =
            std::env::temp_dir().join(format!("soundmixer-live-{}", uuid::Uuid::new_v4()));
        let controller = EncodedReceiverTestController::new(&state_dir);
        let arm = controller
            .arm_with_mode(
                device,
                codec,
                std::env::var("SOUNDMIXER_TEST_SWEEP_50").as_deref() == Ok("1"),
            )
            .unwrap();
        let report = controller.play(arm.token, true).unwrap();
        eprintln!("{report:#?}");
        assert!(report.format_restored);
        assert!(report.hog_released);
        assert_eq!(report.bytes_written as usize, report.carrier_bytes);
        let _ = std::fs::remove_dir_all(state_dir);
    }

    #[derive(Debug)]
    struct TimedTapSnapshot {
        elapsed_ms: u128,
        diagnostics: EqRealtimeDiagnostics,
    }

    #[test]
    #[ignore = "requires system audio recording permission, default HDMI output, and explicit live confirmation"]
    fn process_tap_and_hdmi_hog_mode_coexistence_live_test() {
        assert_eq!(
            std::env::var("SOUNDMIXER_LIVE_ENCODED_OUTPUT").as_deref(),
            Ok("I_HAVE_LOWERED_THE_AVR_VOLUME"),
            "refusing encoded output without the exact safety confirmation"
        );
        assert_eq!(
            std::env::var("SOUNDMIXER_LIVE_TAP_HOG").as_deref(),
            Ok("I_ACCEPT_TAP_HOG_TEST"),
            "refusing Process Tap + hog mode test without explicit confirmation"
        );
        let device = std::env::var("SOUNDMIXER_TEST_OUTPUT_DEVICE")
            .expect("SOUNDMIXER_TEST_OUTPUT_DEVICE is required");
        let selected = list_output_devices()
            .unwrap()
            .into_iter()
            .find(|candidate| candidate.id == device)
            .expect("requested output device is unavailable");
        assert!(
            selected.is_default,
            "afplay source requires the requested HDMI device to be the default output"
        );
        assert_eq!(
            selected.channels, 2,
            "coexistence baseline currently requires stereo PCM"
        );

        let state_dir =
            std::env::temp_dir().join(format!("soundmixer-coexist-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&state_dir).unwrap();
        let tone_path = state_dir.join("continuous-source.wav");
        write_continuous_tone(&tone_path, 20);
        let backend = Arc::new(MacProcessTapBackend::new(state_dir.clone()));
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime
            .block_on(backend.apply(&EqProfile {
                name: "Tap hog coexistence".to_string(),
                output_device_id: Some(device.clone()),
                preamp_db: -24.0,
                peq_channels: vec![Vec::new(); 2],
                fir_channels: Vec::new(),
                channel_names: vec!["L".to_string(), "R".to_string()],
                level_trim_channels_db: vec![0.0; 2],
                delay_channels_ms: vec![0.0; 2],
                upmix_config: None,
            }))
            .unwrap();
        let mut source = std::process::Command::new("/usr/bin/afplay")
            .args(["-v", "0.15"])
            .arg(&tone_path)
            .spawn()
            .unwrap();

        let test_result = (|| -> Result<(), String> {
            let ready_deadline = Instant::now() + Duration::from_secs(6);
            let ready = loop {
                let snapshot = backend.realtime_diagnostics(Some(&device));
                if snapshot.is_some_and(|value| value.non_silent_callback_count >= 5) {
                    break snapshot.unwrap();
                }
                if Instant::now() >= ready_deadline {
                    let diagnostics = backend.realtime_diagnostics(Some(&device));
                    let status = runtime.block_on(backend.status(Some(&device)));
                    let source_status = source
                        .try_wait()
                        .map_err(|error| format!("无法读取 afplay 状态: {error}"))?;
                    return Err(format!(
                        "Process Tap 未在 6 秒内收到连续非静音 PCM；\
                         diagnostics={diagnostics:?}；\
                         backend={}；afplay={source_status:?}",
                        status.message
                    ));
                }
                thread::sleep(Duration::from_millis(50));
            };
            if ready.input_peak <= 1e-6 {
                return Err("Process Tap 输入峰值仍为静音".to_string());
            }

            std::env::set_var("SOUNDMIXER_TEST_SILENCE_MS", "3000");
            let controller = EncodedReceiverTestController::new(&state_dir);
            let arm = controller.arm(device.clone(), EncodedAudioCodec::Ac3)?;
            let monitoring = Arc::new(AtomicBool::new(true));
            let snapshots = Arc::new(std::sync::Mutex::new(Vec::<TimedTapSnapshot>::new()));
            let monitor_started = Instant::now();
            let monitor_backend = backend.clone();
            let monitor_device = device.clone();
            let monitor_running = monitoring.clone();
            let monitor_snapshots = snapshots.clone();
            let monitor = thread::spawn(move || {
                while monitor_running.load(Ordering::Acquire) {
                    if let Some(diagnostics) =
                        monitor_backend.realtime_diagnostics(Some(&monitor_device))
                    {
                        monitor_snapshots.lock().unwrap().push(TimedTapSnapshot {
                            elapsed_ms: monitor_started.elapsed().as_millis(),
                            diagnostics,
                        });
                    }
                    thread::sleep(Duration::from_millis(50));
                }
            });
            let playback_started_ms = monitor_started.elapsed().as_millis();
            let playback = controller.play(arm.token, true);
            let playback_finished_ms = monitor_started.elapsed().as_millis();
            monitoring.store(false, Ordering::Release);
            monitor.join().unwrap();
            std::env::remove_var("SOUNDMIXER_TEST_SILENCE_MS");
            let playback = playback?;
            thread::sleep(Duration::from_millis(400));
            let resumed = backend
                .realtime_diagnostics(Some(&device))
                .ok_or_else(|| "Process Tap 在独占测试后不再运行".to_string())?;
            let samples = snapshots.lock().unwrap();
            let during = samples
                .iter()
                .filter(|sample| {
                    sample.elapsed_ms >= playback_started_ms
                        && sample.elapsed_ms <= playback_finished_ms
                })
                .collect::<Vec<_>>();
            if during.len() < 10 {
                return Err("共存测试诊断采样不足".to_string());
            }
            let first = during.first().unwrap().diagnostics;
            let last = during.last().unwrap().diagnostics;
            let max_stall_ms = maximum_callback_stall_ms(&during);
            eprintln!(
                "Tap/hog coexistence: ready={ready:?}, playback={playback:?}, \
                 callback_delta={}, non_silent_delta={}, max_stall_ms={max_stall_ms}, \
                 resumed={resumed:?}",
                last.callback_count.saturating_sub(first.callback_count),
                last.non_silent_callback_count
                    .saturating_sub(first.non_silent_callback_count),
            );
            if last.callback_count <= first.callback_count {
                return Err("HDMI 独占期间 Process Tap callback 完全停止".to_string());
            }
            if last.non_silent_callback_count <= first.non_silent_callback_count {
                return Err("HDMI 独占期间 Process Tap 未继续收到非静音 PCM".to_string());
            }
            if max_stall_ms > 500 {
                return Err(format!(
                    "HDMI 独占期间 Process Tap callback 最长停顿 {max_stall_ms} ms"
                ));
            }
            if resumed.callback_count <= last.callback_count {
                return Err("退出 HDMI 独占后 Process Tap 未恢复 callback".to_string());
            }
            if !playback.format_restored || !playback.hog_released {
                return Err("encoded output 未恢复 PCM 或 hog mode".to_string());
            }
            Ok(())
        })();

        let _ = source.kill();
        let _ = source.wait();
        runtime.block_on(backend.prepare_measurement()).unwrap();
        let _ = std::fs::remove_dir_all(&state_dir);
        test_result.unwrap();
    }

    fn write_continuous_tone(path: &Path, duration_seconds: u32) {
        let specification = hound::WavSpec {
            channels: 2,
            sample_rate: 48_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(path, specification).unwrap();
        let frames = specification.sample_rate * duration_seconds;
        for frame in 0..frames {
            let phase = TAU * 440.0 * frame as f32 / specification.sample_rate as f32;
            let sample = (phase.sin() * i16::MAX as f32 * 0.08) as i16;
            writer.write_sample(sample).unwrap();
            writer.write_sample(sample).unwrap();
        }
        writer.finalize().unwrap();
    }

    fn maximum_callback_stall_ms(samples: &[&TimedTapSnapshot]) -> u128 {
        let mut last_count = samples[0].diagnostics.callback_count;
        let mut last_change_ms = samples[0].elapsed_ms;
        let mut maximum = 0;
        for sample in samples.iter().skip(1) {
            if sample.diagnostics.callback_count != last_count {
                maximum = maximum.max(sample.elapsed_ms.saturating_sub(last_change_ms));
                last_change_ms = sample.elapsed_ms;
                last_count = sample.diagnostics.callback_count;
            }
        }
        maximum.max(
            samples
                .last()
                .unwrap()
                .elapsed_ms
                .saturating_sub(last_change_ms),
        )
    }
}
