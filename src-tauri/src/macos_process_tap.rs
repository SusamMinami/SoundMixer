use crate::calibration::CalibrationResult;
use crate::system_eq::{EqBackendStatus, EqProfile, EqRealtimeDiagnostics, SystemEqBackend};
use async_trait::async_trait;
use dsp_core::{
    BiquadFilter, FilterType, MixedPhaseFir, NeuralHfStream, StereoUpmixer, UpmixConfig,
};
use encoded_audio_core::feedback::{PlaybackFeedback, ToneMixer};
use encoded_audio_core::realtime::{PcmQueueWrite, RealtimePcmQueueWriter};
use rustfft::num_complex::Complex32;
use rustfft::{Fft, FftPlanner};
use serde::Serialize;
use std::collections::VecDeque;
use std::ffi::{c_char, c_void, CStr, CString};
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

const ERROR_BUFFER_SIZE: usize = 512;
const FIR_BLOCK_SIZE: usize = 256;
const MAXIMUM_REALTIME_FRAMES: usize = 8192;
const RENDERED_UPMIX_CHANNELS: usize = 6;
const AUXILIARY_ACTIVITY_POWER: f64 = 1e-10;
const CENTER_DOWNMIX: f32 = std::f32::consts::FRAC_1_SQRT_2;
const UPMIX_FADE_IN_SECONDS: usize = 6;
const NON_SILENT_THRESHOLD: f32 = 1e-6;

type NativeProcessCallback = unsafe extern "C" fn(*mut c_void, *const f32, *mut f32, u32, u32);

#[repr(C)]
#[derive(Clone, Copy)]
struct NativeDeviceInfo {
    sample_rate: f64,
    channels: u32,
    device_id: u32,
    name: [c_char; 256],
}

unsafe extern "C" {
    fn sm_process_tap_available() -> bool;
    fn sm_process_tap_probe(
        device_name: *const c_char,
        info: *mut NativeDeviceInfo,
        error: *mut c_char,
        error_size: usize,
    ) -> bool;
    fn sm_process_tap_start(
        device_name: *const c_char,
        processor_context: *mut c_void,
        callback: NativeProcessCallback,
        replay_pcm_output: u32,
        error: *mut c_char,
        error_size: usize,
    ) -> *mut c_void;
    fn sm_process_tap_stop(handle: *mut c_void);
    fn sm_process_tap_callback_count(handle: *mut c_void) -> u64;
    fn sm_process_tap_debug_summary(
        handle: *mut c_void,
        summary: *mut c_char,
        summary_size: usize,
    ) -> bool;
}

pub(crate) struct MacProcessTapBackend {
    state_dir: std::path::PathBuf,
    state: Mutex<BackendState>,
}

struct BackendState {
    engine: Option<MacProcessTapEngine>,
    last_error: Option<String>,
}

struct MacProcessTapEngine {
    handle: NonNull<c_void>,
    processor: Box<RealtimeProcessor>,
    output_device_id: Option<String>,
    output_device_name: String,
    sample_rate: u32,
    channels: usize,
    playback_feedback: Arc<PlaybackFeedback>,
}

#[allow(dead_code)]
pub(crate) struct MacEncodedCaptureEngine {
    handle: NonNull<c_void>,
    processor: Box<EncodedCaptureProcessor>,
    output_device_id: Option<String>,
    output_device_name: String,
    sample_rate: u32,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Serialize)]
pub(crate) struct EncodedCaptureDiagnostics {
    pub callback_count: u64,
    pub non_silent_callback_count: u64,
    pub input_peak: f32,
    pub queued_callbacks: u64,
    pub dropped_callbacks: u64,
    pub queued_frames: u64,
    pub dropped_frames: u64,
    pub silence_bypass: bool,
}

unsafe impl Send for MacProcessTapEngine {}
unsafe impl Send for MacEncodedCaptureEngine {}

impl Drop for MacProcessTapEngine {
    fn drop(&mut self) {
        unsafe {
            sm_process_tap_stop(self.handle.as_ptr());
        }
    }
}

impl Drop for MacEncodedCaptureEngine {
    fn drop(&mut self) {
        unsafe {
            sm_process_tap_stop(self.handle.as_ptr());
        }
    }
}

#[derive(Serialize)]
struct PersistedBackendState<'a> {
    profile_name: &'a str,
    output_device_name: &'a str,
    sample_rate: u32,
    channels: usize,
    upmix_enabled: bool,
    enabled: bool,
}

impl MacProcessTapBackend {
    pub(crate) fn new(state_dir: std::path::PathBuf) -> Self {
        Self {
            state_dir,
            state: Mutex::new(BackendState {
                engine: None,
                last_error: None,
            }),
        }
    }

    fn lock_state(&self) -> std::sync::MutexGuard<'_, BackendState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn state_path(&self) -> std::path::PathBuf {
        self.state_dir.join("active-macos-process-tap.json")
    }

    fn persist_state(&self, profile_name: &str, engine: &MacProcessTapEngine) {
        let _ = std::fs::create_dir_all(&self.state_dir);
        let state = PersistedBackendState {
            profile_name,
            output_device_name: &engine.output_device_name,
            sample_rate: engine.sample_rate,
            channels: engine.channels,
            upmix_enabled: engine.processor.upmix.is_some(),
            enabled: engine.processor.enabled.load(Ordering::Acquire),
        };
        if let Ok(contents) = serde_json::to_vec_pretty(&state) {
            let _ = std::fs::write(self.state_path(), contents);
        }
    }

    async fn apply_profile(
        &self,
        profile: &EqProfile,
        enable_upmix_fade_in: bool,
    ) -> Result<(), String> {
        if !unsafe { sm_process_tap_available() } {
            return Err("Core Audio Process Tap 需要 macOS 14.2 或更高版本".to_string());
        }
        let device = probe_device(profile.output_device_id.as_deref())?;
        let profile_channels = profile
            .peq_channels
            .len()
            .max(profile.fir_channels.len())
            .max(profile.level_trim_channels_db.len())
            .max(profile.delay_channels_ms.len());
        if profile_channels == 0 {
            return Err("校正方案没有可应用的声道".to_string());
        }
        if profile.upmix_config.is_some() && !matches!(profile_channels, 4 | 6) {
            return Err("macOS 立体声上混需要四声道或六声道校正方案".to_string());
        }
        if profile_channels != device.channels {
            return Err(format!(
                "方案是 {profile_channels} 声道，但所选 Core Audio 输出当前为 {} 声道",
                device.channels
            ));
        }
        let playback_feedback = Arc::new(PlaybackFeedback::for_pcm(device.channels));
        let mut processor = RealtimeProcessor::new_with_upmix_fade_in(
            profile,
            device.sample_rate,
            device.channels,
            enable_upmix_fade_in,
        )?;
        if processor.upmix.is_some() {
            processor.feedback = Some(Arc::clone(&playback_feedback));
        }
        let processor = Box::new(processor);
        let previous_engine = {
            let mut state = self.lock_state();
            state.engine.take()
        };
        drop(previous_engine);
        let engine = match MacProcessTapEngine::start(
            profile.output_device_id.clone(),
            device,
            processor,
            playback_feedback,
        ) {
            Ok(engine) => engine,
            Err(error) => {
                self.lock_state().last_error = Some(error.clone());
                return Err(error);
            }
        };
        let mut state = self.lock_state();
        state.engine = Some(engine);
        state.last_error = None;
        if let Some(engine) = state.engine.as_ref() {
            self.persist_state(&profile.name, engine);
        }
        Ok(())
    }
}

#[async_trait]
impl SystemEqBackend for MacProcessTapBackend {
    fn realtime_diagnostics(
        &self,
        output_device_id: Option<&str>,
    ) -> Option<EqRealtimeDiagnostics> {
        let state = self.lock_state();
        let engine = state.engine.as_ref().filter(|engine| {
            output_device_id.is_none() || engine.output_device_id.as_deref() == output_device_id
        })?;
        Some(EqRealtimeDiagnostics {
            callback_count: unsafe { sm_process_tap_callback_count(engine.handle.as_ptr()) },
            non_silent_callback_count: engine
                .processor
                .non_silent_callback_count
                .load(Ordering::Relaxed),
            input_peak: f32::from_bits(engine.processor.input_peak_bits.load(Ordering::Relaxed)),
        })
    }

    async fn status(&self, output_device_id: Option<&str>) -> EqBackendStatus {
        let available = unsafe { sm_process_tap_available() };
        let state = self.lock_state();
        let matching_engine = state.engine.as_ref().filter(|engine| {
            output_device_id.is_none() || engine.output_device_id.as_deref() == output_device_id
        });
        let configured = matching_engine.is_some();
        let enabled = matching_engine
            .map(|engine| engine.processor.enabled.load(Ordering::Acquire))
            .unwrap_or(false);
        let callback_count = matching_engine
            .map(|engine| unsafe { sm_process_tap_callback_count(engine.handle.as_ptr()) })
            .unwrap_or(0);
        let input_peak = matching_engine
            .map(|engine| f32::from_bits(engine.processor.input_peak_bits.load(Ordering::Relaxed)))
            .unwrap_or(0.0);
        let upmix_enabled = matching_engine
            .map(|engine| engine.processor.upmix.is_some())
            .unwrap_or(false);
        let debug_summary = matching_engine.and_then(process_tap_debug_summary);
        let probed = probe_device(output_device_id).ok();
        let selected_device_name = matching_engine
            .map(|engine| engine.output_device_name.clone())
            .or_else(|| probed.as_ref().map(|info| info.name.clone()));
        let message = if !available {
            "Core Audio Process Tap 需要 macOS 14.2 或更高版本".to_string()
        } else if let Some(error) = state.last_error.as_deref() {
            error.to_string()
        } else if configured && callback_count > 0 && input_peak <= NON_SILENT_THRESHOLD {
            let detail = debug_summary
                .map(|summary| format!("（{summary}）"))
                .unwrap_or_default();
            format!(
                "Core Audio IOProc 已运行，但尚未收到非静音系统音频；请检查系统音频录制权限{detail}"
            )
        } else if configured && callback_count > 0 {
            if enabled {
                if upmix_enabled {
                    "Core Audio Process Tap 正在实时应用系统校正与立体声上混".to_string()
                } else {
                    "Core Audio Process Tap 正在实时应用系统校正".to_string()
                }
            } else {
                "Core Audio Process Tap 正在运行，当前为响度匹配旁路".to_string()
            }
        } else if configured {
            "Core Audio Process Tap 已启动，正在等待系统音频".to_string()
        } else {
            "Core Audio Process Tap 可用；首次应用时 macOS 会请求系统音频录制权限".to_string()
        };
        EqBackendStatus {
            backend: "core-audio-process-tap".to_string(),
            installed: available,
            configured,
            enabled,
            upmix_enabled: enabled && upmix_enabled,
            selected_device_id: output_device_id.map(str::to_string),
            selected_device_name,
            device_apo_enabled: None,
            root_include_registered: false,
            message,
        }
    }

    async fn apply(&self, profile: &EqProfile) -> Result<(), String> {
        self.apply_profile(profile, false).await
    }

    async fn apply_upmix(&self, profile: &EqProfile) -> Result<(), String> {
        self.apply_profile(profile, true).await
    }

    async fn upmix_feedback(&self, device_id: &str) -> Option<Arc<PlaybackFeedback>> {
        let state = self.lock_state();
        let engine = state.engine.as_ref()?;
        if engine.output_device_id.as_deref() != Some(device_id)
            || !engine.processor.enabled.load(Ordering::Acquire)
            || engine.processor.upmix.is_none()
        {
            return None;
        }
        Some(Arc::clone(&engine.playback_feedback))
    }

    async fn set_enabled(&self, enabled: bool) -> Result<(), String> {
        let state = self.lock_state();
        let engine = state
            .engine
            .as_ref()
            .ok_or_else(|| "没有正在运行的 macOS 系统校正，请先应用方案".to_string())?;
        engine.processor.enabled.store(enabled, Ordering::Release);
        let profile_name = std::fs::read_to_string(self.state_path())
            .ok()
            .and_then(|contents| serde_json::from_str::<serde_json::Value>(&contents).ok())
            .and_then(|value| value["profile_name"].as_str().map(str::to_string))
            .unwrap_or_else(|| "当前方案".to_string());
        self.persist_state(&profile_name, engine);
        Ok(())
    }

    async fn prepare_measurement(&self) -> Result<(), String> {
        let previous_engine = {
            let mut state = self.lock_state();
            state.engine.take()
        };
        drop(previous_engine);
        let _ = std::fs::remove_file(self.state_path());
        Ok(())
    }
}

impl MacProcessTapEngine {
    fn start(
        output_device_id: Option<String>,
        device: DeviceInfo,
        mut processor: Box<RealtimeProcessor>,
        playback_feedback: Arc<PlaybackFeedback>,
    ) -> Result<Self, String> {
        let device_name = optional_c_string(output_device_id.as_deref())?;
        let mut error = [0_i8; ERROR_BUFFER_SIZE];
        let processor_context = (&mut *processor as *mut RealtimeProcessor).cast::<c_void>();
        let handle = unsafe {
            sm_process_tap_start(
                device_name
                    .as_ref()
                    .map_or(std::ptr::null(), |name| name.as_ptr()),
                processor_context,
                process_audio_callback,
                1,
                error.as_mut_ptr(),
                error.len(),
            )
        };
        let handle = NonNull::new(handle).ok_or_else(|| native_error(&error))?;
        Ok(Self {
            handle,
            processor,
            output_device_id,
            output_device_name: device.name,
            sample_rate: device.sample_rate,
            channels: device.channels,
            playback_feedback,
        })
    }
}

#[allow(dead_code)]
impl MacEncodedCaptureEngine {
    pub(crate) fn start(
        profile: &EqProfile,
        pcm_writer: RealtimePcmQueueWriter,
    ) -> Result<Self, String> {
        if !unsafe { sm_process_tap_available() } {
            return Err("Core Audio Process Tap 需要 macOS 14.2 或更高版本".to_string());
        }
        let device = probe_device(profile.output_device_id.as_deref())?;
        if device.sample_rate != 48_000 || device.channels != 2 {
            return Err(format!(
                "encoded capture 当前要求 48 kHz 双声道 PCM Tap，设备实际为 {} Hz / {} 声道",
                device.sample_rate, device.channels
            ));
        }
        let mut processor = Box::new(EncodedCaptureProcessor::new(
            profile,
            device.sample_rate,
            pcm_writer,
        )?);
        let device_name = optional_c_string(profile.output_device_id.as_deref())?;
        let mut error = [0_i8; ERROR_BUFFER_SIZE];
        let processor_context = (&mut *processor as *mut EncodedCaptureProcessor).cast::<c_void>();
        let handle = unsafe {
            sm_process_tap_start(
                device_name
                    .as_ref()
                    .map_or(std::ptr::null(), |name| name.as_ptr()),
                processor_context,
                encoded_capture_audio_callback,
                0,
                error.as_mut_ptr(),
                error.len(),
            )
        };
        let handle = NonNull::new(handle).ok_or_else(|| native_error(&error))?;
        Ok(Self {
            handle,
            processor,
            output_device_id: profile.output_device_id.clone(),
            output_device_name: device.name,
            sample_rate: device.sample_rate,
        })
    }

    pub(crate) fn diagnostics(&self) -> EncodedCaptureDiagnostics {
        EncodedCaptureDiagnostics {
            callback_count: unsafe { sm_process_tap_callback_count(self.handle.as_ptr()) },
            non_silent_callback_count: self
                .processor
                .dsp
                .non_silent_callback_count
                .load(Ordering::Relaxed),
            input_peak: f32::from_bits(self.processor.dsp.input_peak_bits.load(Ordering::Relaxed)),
            queued_callbacks: self.processor.queued_callbacks.load(Ordering::Relaxed),
            dropped_callbacks: self.processor.dropped_callbacks.load(Ordering::Relaxed),
            queued_frames: self.processor.queued_frames.load(Ordering::Relaxed),
            dropped_frames: self.processor.dropped_frames.load(Ordering::Relaxed),
            silence_bypass: self
                .processor
                .silence_bypass
                .load(Ordering::Relaxed),
        }
    }

    pub(crate) fn output_device_id(&self) -> Option<&str> {
        self.output_device_id.as_deref()
    }

    pub(crate) fn output_device_name(&self) -> &str {
        &self.output_device_name
    }

    pub(crate) fn sample_rate(&self) -> u32 {
        self.sample_rate
    }
}

fn process_tap_debug_summary(engine: &MacProcessTapEngine) -> Option<String> {
    let mut summary = [0_i8; 512];
    let success = unsafe {
        sm_process_tap_debug_summary(engine.handle.as_ptr(), summary.as_mut_ptr(), summary.len())
    };
    if !success {
        return None;
    }
    Some(
        unsafe { CStr::from_ptr(summary.as_ptr()) }
            .to_string_lossy()
            .into_owned(),
    )
}

#[derive(Debug)]
struct DeviceInfo {
    sample_rate: u32,
    channels: usize,
    name: String,
}

/// Read output properties without creating a tap or starting an I/O client.
pub(crate) fn output_format(name: &str) -> Option<(u32, u16)> {
    let device = probe_device(Some(name)).ok()?;
    Some((device.sample_rate, device.channels.try_into().ok()?))
}

fn probe_device(output_device_id: Option<&str>) -> Result<DeviceInfo, String> {
    let device_name = optional_c_string(output_device_id)?;
    let mut native = NativeDeviceInfo {
        sample_rate: 0.0,
        channels: 0,
        device_id: 0,
        name: [0; 256],
    };
    let mut error = [0_i8; ERROR_BUFFER_SIZE];
    let success = unsafe {
        sm_process_tap_probe(
            device_name
                .as_ref()
                .map_or(std::ptr::null(), |name| name.as_ptr()),
            &mut native,
            error.as_mut_ptr(),
            error.len(),
        )
    };
    if !success {
        return Err(native_error(&error));
    }
    if native.channels == 0
        || native.channels > 32
        || !native.sample_rate.is_finite()
        || native.sample_rate < 8_000.0
        || native.sample_rate > 384_000.0
    {
        return Err("Core Audio 输出设备返回了无效格式".to_string());
    }
    let name = unsafe { CStr::from_ptr(native.name.as_ptr()) }
        .to_string_lossy()
        .into_owned();
    Ok(DeviceInfo {
        sample_rate: native.sample_rate.round() as u32,
        channels: native.channels as usize,
        name,
    })
}

fn optional_c_string(value: Option<&str>) -> Result<Option<CString>, String> {
    value
        .map(|value| {
            CString::new(value).map_err(|_| "Core Audio 输出设备名称包含无效字符".to_string())
        })
        .transpose()
}

fn native_error(buffer: &[c_char]) -> String {
    let message = unsafe { CStr::from_ptr(buffer.as_ptr()) }
        .to_string_lossy()
        .trim()
        .to_string();
    if message.is_empty() {
        "Core Audio Process Tap 启动失败".to_string()
    } else if message.contains("permission") || message.contains("'perm'") {
        "macOS 未授予系统音频录制权限，请在“隐私与安全性 > 屏幕与系统音频录制”中允许调音专家"
            .to_string()
    } else {
        format!("Core Audio Process Tap: {message}")
    }
}

unsafe extern "C" fn process_audio_callback(
    context: *mut c_void,
    input: *const f32,
    output: *mut f32,
    frames: u32,
    channels: u32,
) {
    if context.is_null() || input.is_null() || output.is_null() {
        return;
    }
    let sample_count = frames as usize * channels as usize;
    let input = unsafe { std::slice::from_raw_parts(input, sample_count) };
    let output = unsafe { std::slice::from_raw_parts_mut(output, sample_count) };
    let processor = unsafe { &mut *context.cast::<RealtimeProcessor>() };
    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        processor.process_interleaved(input, output, channels as usize);
    }))
    .is_err()
    {
        output.copy_from_slice(input);
    }
}

unsafe extern "C" fn encoded_capture_audio_callback(
    context: *mut c_void,
    input: *const f32,
    output: *mut f32,
    frames: u32,
    channels: u32,
) {
    if context.is_null() || input.is_null() || output.is_null() {
        return;
    }
    let sample_count = frames as usize * channels as usize;
    let input = unsafe { std::slice::from_raw_parts(input, sample_count) };
    let output = unsafe { std::slice::from_raw_parts_mut(output, sample_count) };
    output.fill(0.0);
    let processor = unsafe { &mut *context.cast::<EncodedCaptureProcessor>() };
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        processor.process_stereo_interleaved(input, channels as usize);
    }));
}

pub(crate) fn render_verification_channel(
    correction: &CalibrationResult,
    output_channel: usize,
    samples: &[f32],
    sample_rate: u32,
) -> Result<Vec<f32>, String> {
    if sample_rate == 0 || samples.is_empty() || samples.iter().any(|sample| !sample.is_finite()) {
        return Err("校正后复测信号无效".to_string());
    }
    let selected_index = correction
        .channel_results
        .iter()
        .position(|channel| channel.output_channel == output_channel)
        .ok_or_else(|| format!("校正方案缺少第 {} 输出声道", output_channel + 1))?;
    let channel_count = correction.channel_results.len();
    if channel_count == 0 {
        return Err("校正方案没有可复测的声道".to_string());
    }
    if !correction.preamp_db.is_finite() || !(-60.0..=0.0).contains(&correction.preamp_db) {
        return Err("校正方案包含无效预衰减".to_string());
    }
    if correction
        .level_trim_channels_db
        .iter()
        .any(|trim| !trim.is_finite() || !(-12.0..=0.0).contains(trim))
    {
        return Err("校正方案包含无效逐声道电平配平".to_string());
    }

    let maximum_fir_length = correction
        .fir_channels
        .iter()
        .map(|fir| resample_fir_taps(fir, sample_rate).len())
        .max()
        .unwrap_or(0);
    let maximum_delay = correction
        .delay_channels_ms
        .iter()
        .copied()
        .map(|delay| (delay.max(0.0) * sample_rate as f32 / 1000.0).round() as usize)
        .max()
        .unwrap_or(0);
    let flush_samples = (sample_rate as f32 * 0.2).round() as usize
        + maximum_fir_length
        + maximum_delay
        + usize::from(maximum_fir_length > 0) * FIR_BLOCK_SIZE;
    let preamp_gain = 10.0_f32.powf(correction.preamp_db / 20.0);
    let mut selected_output = Vec::new();
    let mut maximum_peak = 0.0_f32;

    for channel_index in 0..channel_count {
        let filters = correction
            .peq_channels
            .get(channel_index)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let fir = correction.fir_channels.get(channel_index);
        let delay_ms = correction
            .delay_channels_ms
            .get(channel_index)
            .copied()
            .unwrap_or(0.0);
        let trim_gain = 10.0_f32.powf(
            correction
                .level_trim_channels_db
                .get(channel_index)
                .copied()
                .unwrap_or(0.0)
                / 20.0,
        );
        let mut processor = ChannelProcessor::new(filters, fir, delay_ms, sample_rate)?;
        let mut output = Vec::with_capacity(samples.len() + flush_samples);
        for sample in samples.iter().copied().chain(vec![0.0; flush_samples]) {
            let corrected = processor.process(sample * preamp_gain * trim_gain);
            maximum_peak = maximum_peak.max(corrected.abs());
            output.push(corrected);
        }
        if channel_index == selected_index {
            selected_output = output;
        }
    }

    if selected_output.is_empty() || maximum_peak <= 1e-8 {
        return Err("校正后复测信号没有有效输出".to_string());
    }
    let maximum_gain = 10.0_f32.powf(12.0 / 20.0);
    let safe_gain = (dsp_core::SAFE_MEASUREMENT_PEAK / maximum_peak).min(maximum_gain);
    selected_output.iter_mut().for_each(|sample| {
        *sample = (*sample * safe_gain).clamp(
            -dsp_core::SAFE_MEASUREMENT_PEAK,
            dsp_core::SAFE_MEASUREMENT_PEAK,
        );
    });
    Ok(selected_output)
}

struct EncodedCaptureProcessor {
    dsp: RealtimeProcessor,
    pcm_writer: RealtimePcmQueueWriter,
    expanded_input: Vec<f32>,
    processed_output: Vec<f32>,
    silent_frames: usize,
    silence_drain_frames: usize,
    silence_bypass: AtomicBool,
    queued_callbacks: AtomicU64,
    dropped_callbacks: AtomicU64,
    queued_frames: AtomicU64,
    dropped_frames: AtomicU64,
}

impl EncodedCaptureProcessor {
    fn new(
        profile: &EqProfile,
        sample_rate: u32,
        pcm_writer: RealtimePcmQueueWriter,
    ) -> Result<Self, String> {
        let profile_channels = profile
            .peq_channels
            .len()
            .max(profile.fir_channels.len())
            .max(profile.level_trim_channels_db.len())
            .max(profile.delay_channels_ms.len());
        if profile_channels != RENDERED_UPMIX_CHANNELS {
            return Err("encoded capture 校正方案必须包含六个逻辑声道".to_string());
        }
        if profile.upmix_config.is_none() {
            return Err("encoded capture 需要明确的 2.0 -> 5.1 上混配置".to_string());
        }
        if sample_rate != 48_000 {
            return Err("HDMI 压缩源码 capture 当前固定为 48 kHz".to_string());
        }
        let silence_drain_frames =
            Self::calculate_silence_drain_frames(profile, sample_rate);
        Ok(Self {
            dsp: RealtimeProcessor::new(profile, sample_rate, RENDERED_UPMIX_CHANNELS)?,
            pcm_writer,
            expanded_input: vec![0.0; MAXIMUM_REALTIME_FRAMES * RENDERED_UPMIX_CHANNELS],
            processed_output: vec![0.0; MAXIMUM_REALTIME_FRAMES * RENDERED_UPMIX_CHANNELS],
            silent_frames: 0,
            silence_drain_frames,
            silence_bypass: AtomicBool::new(false),
            queued_callbacks: AtomicU64::new(0),
            dropped_callbacks: AtomicU64::new(0),
            queued_frames: AtomicU64::new(0),
            dropped_frames: AtomicU64::new(0),
        })
    }

    fn calculate_silence_drain_frames(profile: &EqProfile, sample_rate: u32) -> usize {
        let minimum_drain_frames = sample_rate as usize * 2;
        let maximum_fir_length = profile
            .fir_channels
            .iter()
            .filter(|fir| !fir.taps.is_empty())
            .map(|fir| resample_fir_taps(fir, sample_rate).len())
            .max()
            .unwrap_or(0);
        let extra_fir_drain_frames = if maximum_fir_length == 0 {
            0
        } else {
            let maximum_delay_frames = profile
                .delay_channels_ms
                .iter()
                .copied()
                .filter(|delay| delay.is_finite())
                .map(|delay| (delay.max(0.0) * sample_rate as f32 / 1000.0).round() as usize)
                .max()
                .unwrap_or(0);
            let upmix_drain_frames = profile
                .upmix_config
                .map(|config| config.fft_size.saturating_mul(2))
                .unwrap_or(0);
            maximum_fir_length
                .saturating_add(FIR_BLOCK_SIZE)
                .saturating_add(maximum_delay_frames)
                .saturating_add(upmix_drain_frames)
        };
        minimum_drain_frames.saturating_add(extra_fir_drain_frames)
    }

    #[allow(clippy::manual_is_multiple_of)] // Keep the Rust 1.80 MSRV.
    fn process_stereo_interleaved(&mut self, input: &[f32], input_channels: usize) {
        if input_channels != 2 || input.is_empty() || input.len() % input_channels != 0 {
            self.dropped_callbacks.fetch_add(1, Ordering::Relaxed);
            return;
        }
        let frames = input.len() / input_channels;
        if frames > MAXIMUM_REALTIME_FRAMES {
            self.dropped_callbacks.fetch_add(1, Ordering::Relaxed);
            self.dropped_frames
                .fetch_add(frames as u64, Ordering::Relaxed);
            return;
        }
        let sample_count = frames * RENDERED_UPMIX_CHANNELS;
        let input_is_silent = input.iter().all(|sample| *sample == 0.0);
        let silence_bypass = if input_is_silent {
            self.silent_frames = self.silent_frames.saturating_add(frames);
            self.silent_frames >= self.silence_drain_frames
        } else {
            self.silent_frames = 0;
            false
        };
        self.silence_bypass
            .store(silence_bypass, Ordering::Relaxed);

        if silence_bypass {
            self.processed_output[..sample_count].fill(0.0);
        } else {
            let expanded = &mut self.expanded_input[..sample_count];
            for (stereo, surround) in input
                .chunks_exact(input_channels)
                .zip(expanded.chunks_exact_mut(RENDERED_UPMIX_CHANNELS))
            {
                surround.copy_from_slice(&[
                    finite_or_zero(stereo[0]),
                    finite_or_zero(stereo[1]),
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                ]);
            }
            let processed = &mut self.processed_output[..sample_count];
            self.dsp
                .process_interleaved(expanded, processed, RENDERED_UPMIX_CHANNELS);
        }
        match self
            .pcm_writer
            .push_interleaved_f32(&self.processed_output[..sample_count])
        {
            PcmQueueWrite::Queued { frames } => {
                self.queued_callbacks.fetch_add(1, Ordering::Relaxed);
                self.queued_frames
                    .fetch_add(frames as u64, Ordering::Relaxed);
            }
            PcmQueueWrite::DroppedFull { frames } | PcmQueueWrite::RejectedStopped { frames } => {
                self.dropped_callbacks.fetch_add(1, Ordering::Relaxed);
                self.dropped_frames
                    .fetch_add(frames as u64, Ordering::Relaxed);
            }
            PcmQueueWrite::InvalidLayout => {
                self.dropped_callbacks.fetch_add(1, Ordering::Relaxed);
                self.dropped_frames
                    .fetch_add(frames as u64, Ordering::Relaxed);
            }
        }
    }
}

struct RealtimeProcessor {
    enabled: AtomicBool,
    input_peak_bits: AtomicU32,
    non_silent_callback_count: AtomicU64,
    preamp_gain: f32,
    level_trim_gains: Vec<f32>,
    channels: Vec<ChannelProcessor>,
    upmix: Option<RealtimeUpmixRouter>,
    routed_scratch: Vec<f32>,
    upmix_fade_in: Option<UpmixFadeIn>,
    sample_rate: u32,
    feedback: Option<Arc<PlaybackFeedback>>,
    mixer: ToneMixer,
}

impl RealtimeProcessor {
    fn new(profile: &EqProfile, sample_rate: u32, channel_count: usize) -> Result<Self, String> {
        Self::new_with_upmix_fade_in(profile, sample_rate, channel_count, false)
    }

    fn new_with_upmix_fade_in(
        profile: &EqProfile,
        sample_rate: u32,
        channel_count: usize,
        enable_upmix_fade_in: bool,
    ) -> Result<Self, String> {
        if !profile.preamp_db.is_finite() || !(-60.0..=0.0).contains(&profile.preamp_db) {
            return Err("macOS 实时校正预衰减必须在 -60 至 0 dB 之间".to_string());
        }
        if profile
            .level_trim_channels_db
            .iter()
            .any(|trim| !trim.is_finite() || !(-12.0..=0.0).contains(trim))
        {
            return Err("macOS 逐声道电平配平必须在 -12 至 0 dB 之间".to_string());
        }
        if profile
            .delay_channels_ms
            .iter()
            .any(|delay| !delay.is_finite() || !(0.0..=100.0).contains(delay))
        {
            return Err("逐声道延迟必须在 0 至 100 ms 之间".to_string());
        }
        let mut channels = Vec::with_capacity(channel_count);
        for channel in 0..channel_count {
            let filters = profile
                .peq_channels
                .get(channel)
                .map(Vec::as_slice)
                .unwrap_or_default();
            let fir = profile.fir_channels.get(channel);
            let delay_ms = profile
                .delay_channels_ms
                .get(channel)
                .copied()
                .unwrap_or(0.0);
            channels.push(ChannelProcessor::new(filters, fir, delay_ms, sample_rate)?);
        }
        let upmix = profile
            .upmix_config
            .map(|mut config| {
                config.sample_rate = sample_rate;
                RealtimeUpmixRouter::new(config, channel_count)
            })
            .transpose()?;
        Ok(Self {
            enabled: AtomicBool::new(true),
            input_peak_bits: AtomicU32::new(0.0_f32.to_bits()),
            non_silent_callback_count: AtomicU64::new(0),
            preamp_gain: 10.0_f32.powf(profile.preamp_db / 20.0),
            level_trim_gains: (0..channel_count)
                .map(|channel| {
                    10.0_f32.powf(
                        profile
                            .level_trim_channels_db
                            .get(channel)
                            .copied()
                            .unwrap_or(0.0)
                            / 20.0,
                    )
                })
                .collect(),
            channels,
            upmix,
            routed_scratch: vec![0.0; MAXIMUM_REALTIME_FRAMES * channel_count],
            upmix_fade_in: enable_upmix_fade_in.then(|| UpmixFadeIn::new(sample_rate)),
            sample_rate,
            feedback: None,
            mixer: ToneMixer::default(),
        })
    }

    fn process_interleaved(&mut self, input: &[f32], output: &mut [f32], channel_count: usize) {
        if channel_count != self.channels.len()
            || input.len() != output.len()
            || input.len() > self.routed_scratch.len()
        {
            output.copy_from_slice(input);
            return;
        }
        let enabled = self.enabled.load(Ordering::Acquire);
        let mut input_peak = 0.0_f32;
        for sample in input.iter().copied().filter(|sample| sample.is_finite()) {
            input_peak = input_peak.max(sample.abs());
        }
        let routed = &mut self.routed_scratch[..input.len()];
        let routed_ok = if let Some(upmix) = self.upmix.as_mut() {
            upmix.process_interleaved(input, routed)
        } else {
            routed.copy_from_slice(input);
            true
        };
        if !routed_ok {
            routed.copy_from_slice(input);
        }
        for ((input_frame, routed_frame), output_frame) in input
            .chunks_exact(channel_count)
            .zip(routed.chunks_exact(channel_count))
            .zip(output.chunks_exact_mut(channel_count))
        {
            let fade_gain = self
                .upmix_fade_in
                .as_mut()
                .map_or(1.0, |fade_in| fade_in.gain_for_frame(input_frame));
            for channel in 0..channel_count {
                let dry = if input_frame[channel].is_finite() {
                    input_frame[channel] * self.preamp_gain
                } else {
                    0.0
                };
                let wet = if routed_frame[channel].is_finite() {
                    routed_frame[channel] * self.preamp_gain * self.level_trim_gains[channel]
                } else {
                    0.0
                };
                let corrected = self.channels[channel].process(wet);
                output_frame[channel] =
                    (if enabled { corrected } else { dry }.clamp(-1.0, 1.0)) * fade_gain;
            }
        }
        if enabled && self.upmix.is_some() {
            if let Some(feedback) = self.feedback.as_ref() {
                self.mixer
                    .process(feedback, output, channel_count, self.sample_rate);
            }
        }
        self.input_peak_bits
            .fetch_max(input_peak.to_bits(), Ordering::Relaxed);
        if input_peak > NON_SILENT_THRESHOLD {
            self.non_silent_callback_count
                .fetch_add(1, Ordering::Relaxed);
        }
    }
}

struct UpmixFadeIn {
    total_frames: usize,
    elapsed_frames: usize,
    started: bool,
}

impl UpmixFadeIn {
    fn new(sample_rate: u32) -> Self {
        Self {
            total_frames: (sample_rate as usize * UPMIX_FADE_IN_SECONDS).max(1),
            elapsed_frames: 0,
            started: false,
        }
    }

    fn gain_for_frame(&mut self, input_frame: &[f32]) -> f32 {
        if !self.started {
            let is_non_silent = input_frame
                .iter()
                .copied()
                .any(|sample| sample.is_finite() && sample.abs() > NON_SILENT_THRESHOLD);
            if !is_non_silent {
                return 0.0;
            }
            self.started = true;
        }
        if self.elapsed_frames >= self.total_frames {
            return 1.0;
        }
        let progress = self.elapsed_frames as f64 / self.total_frames as f64;
        self.elapsed_frames += 1;
        let gain = progress * progress * (3.0 - 2.0 * progress);
        gain as f32
    }
}

struct RealtimeUpmixRouter {
    upmixer: StereoUpmixer,
    channel_count: usize,
    sample_rate: usize,
    upmix_queue: VecDeque<f32>,
    bypass_queue: VecDeque<f32>,
    multichannel_hold_frames: usize,
    stereo_scratch: Vec<f32>,
    enhanced_scratch: Vec<f32>,
    rendered_scratch: Vec<f32>,
    hf_stream: Option<NeuralHfStream>,
}

impl RealtimeUpmixRouter {
    fn new(mut config: UpmixConfig, channel_count: usize) -> Result<Self, String> {
        if !matches!(channel_count, 4 | 6) {
            return Err("macOS 立体声上混只支持 4.0 或 5.1 输出".to_string());
        }
        validate_upmix_config(config)?;
        let latency_frames = config.fft_size;
        let hf_stream = if config.effective_hf_restore_enabled() {
            dsp_core::default_model_path().and_then(|path| {
                NeuralHfStream::new(config.sample_rate, &path, 2).ok()
            })
        } else {
            None
        };
        let neural_delay = hf_stream
            .as_ref()
            .map(NeuralHfStream::delay_frames)
            .unwrap_or(0);
        if hf_stream.is_some() {
            // The neural stream performs the restoration; the upmixer keeps
            // its harmonic exciter off.
            config.hf_restore_enabled = false;
        }
        let queue_capacity =
            (latency_frames + neural_delay + MAXIMUM_REALTIME_FRAMES * 2) * channel_count;
        let mut upmixer = StereoUpmixer::new(config).map_err(|error| error.to_string())?;
        upmixer.reserve_input_frames(MAXIMUM_REALTIME_FRAMES + config.fft_size);
        let mut upmix_queue = VecDeque::with_capacity(queue_capacity);
        let mut bypass_queue = VecDeque::with_capacity(queue_capacity);
        upmix_queue.resize(latency_frames * channel_count, 0.0);
        bypass_queue.resize((latency_frames + neural_delay) * channel_count, 0.0);
        Ok(Self {
            upmixer,
            channel_count,
            sample_rate: config.sample_rate as usize,
            upmix_queue,
            bypass_queue,
            multichannel_hold_frames: 0,
            stereo_scratch: Vec::with_capacity(MAXIMUM_REALTIME_FRAMES * 2),
            enhanced_scratch: Vec::with_capacity(MAXIMUM_REALTIME_FRAMES * 2),
            rendered_scratch: Vec::with_capacity(
                (MAXIMUM_REALTIME_FRAMES + config.fft_size) * RENDERED_UPMIX_CHANNELS,
            ),
            hf_stream,
        })
    }

    // Rust 1.80 does not provide usize::is_multiple_of.
    #[allow(clippy::manual_is_multiple_of)]
    fn process_interleaved(&mut self, input: &[f32], output: &mut [f32]) -> bool {
        if input.len() != output.len() || input.len() % self.channel_count != 0 {
            return false;
        }
        let frames = input.len() / self.channel_count;
        let auxiliary_power = input
            .chunks_exact(self.channel_count)
            .flat_map(|frame| frame[2..].iter().copied())
            .filter(|sample| sample.is_finite())
            .map(|sample| (sample as f64).powi(2))
            .sum::<f64>()
            / (frames * (self.channel_count - 2)).max(1) as f64;
        if auxiliary_power > AUXILIARY_ACTIVITY_POWER {
            self.multichannel_hold_frames = self.sample_rate * 2;
        } else {
            self.multichannel_hold_frames = self.multichannel_hold_frames.saturating_sub(frames);
        }

        self.stereo_scratch.clear();
        for frame in input.chunks_exact(self.channel_count) {
            self.stereo_scratch
                .extend([finite_or_zero(frame[0]), finite_or_zero(frame[1])]);
            self.bypass_queue
                .extend(frame.iter().copied().map(finite_or_zero));
        }
        self.rendered_scratch.clear();
        let upmixed = if let Some(stream) = self.hf_stream.as_mut() {
            let _ = stream.push(&self.stereo_scratch);
            self.enhanced_scratch.clear();
            self.enhanced_scratch.extend_from_slice(&self.stereo_scratch);
            stream.pull_into(&mut self.enhanced_scratch);
            if stream.has_failed() {
                let _ = stream.take_error();
            }
            let result = self
                .upmixer
                .process_interleaved_into(&self.enhanced_scratch, &mut self.rendered_scratch)
                .is_ok();
            if stream.has_failed() {
                self.hf_stream = None;
            }
            result
        } else {
            self.upmixer
                .process_interleaved_into(&self.stereo_scratch, &mut self.rendered_scratch)
                .is_ok()
        };
        if !upmixed {
            return false;
        }
        self.queue_rendered();

        let bypass = self.multichannel_hold_frames > 0;
        for sample in output {
            let dry = self.bypass_queue.pop_front().unwrap_or(0.0);
            let wet = self.upmix_queue.pop_front().unwrap_or(0.0);
            *sample = if bypass { dry } else { wet };
        }
        true
    }

    fn queue_rendered(&mut self) {
        if self.channel_count == 4 {
            for frame in self.rendered_scratch.chunks_exact(RENDERED_UPMIX_CHANNELS) {
                self.upmix_queue.extend([
                    frame[0] + CENTER_DOWNMIX * frame[2],
                    frame[1] + CENTER_DOWNMIX * frame[2],
                    frame[4],
                    frame[5],
                ]);
            }
        } else {
            self.upmix_queue.extend(&self.rendered_scratch);
        }
    }
}

fn finite_or_zero(sample: f32) -> f32 {
    if sample.is_finite() {
        sample
    } else {
        0.0
    }
}

fn validate_upmix_config(config: UpmixConfig) -> Result<(), String> {
    if config.sample_rate == 0
        || !config.center_gain_db.is_finite()
        || !(-9.0..=0.0).contains(&config.center_gain_db)
        || !config.surround_gain_db.is_finite()
        || !(-12.0..=-1.0).contains(&config.surround_gain_db)
        || !config.center_focus.is_finite()
        || !(0.0..=1.0).contains(&config.center_focus)
        || !config.ambience.is_finite()
        || !(0.0..=1.0).contains(&config.ambience)
        || !config.lfe_gain_db.is_finite()
        || !(-24.0..=0.0).contains(&config.lfe_gain_db)
        || !config.lfe_cutoff_hz.is_finite()
        || !(20.0..=200.0).contains(&config.lfe_cutoff_hz)
        || !config.output_gain_db.is_finite()
        || !(-24.0..=0.0).contains(&config.output_gain_db)
    {
        return Err("macOS 上混参数超出安全范围".to_string());
    }
    Ok(())
}

struct ChannelProcessor {
    filters: Vec<BiquadState>,
    fir: Option<PartitionedConvolver>,
    delay: DelayLine,
}

impl ChannelProcessor {
    fn new(
        filters: &[BiquadFilter],
        fir: Option<&MixedPhaseFir>,
        delay_ms: f32,
        sample_rate: u32,
    ) -> Result<Self, String> {
        let filters = filters
            .iter()
            .map(|filter| BiquadState::new(filter, sample_rate))
            .collect::<Result<Vec<_>, _>>()?;
        let fir = fir
            .filter(|fir| !fir.taps.is_empty())
            .map(|fir| {
                let taps = resample_fir_taps(fir, sample_rate);
                PartitionedConvolver::new(&taps, FIR_BLOCK_SIZE)
            })
            .transpose()?;
        let delay_samples = (delay_ms * sample_rate as f32 / 1000.0).round().max(0.0) as usize;
        Ok(Self {
            filters,
            fir,
            delay: DelayLine::new(delay_samples),
        })
    }

    fn process(&mut self, mut sample: f32) -> f32 {
        for filter in &mut self.filters {
            sample = filter.process(sample);
        }
        if let Some(fir) = &mut self.fir {
            sample = fir.process(sample);
        }
        self.delay.process(sample)
    }
}

struct BiquadState {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

impl BiquadState {
    fn new(filter: &BiquadFilter, sample_rate: u32) -> Result<Self, String> {
        if sample_rate == 0
            || !filter.frequency_hz.is_finite()
            || !filter.gain_db.is_finite()
            || !filter.q.is_finite()
            || filter.frequency_hz <= 0.0
            || filter.frequency_hz >= sample_rate as f32 * 0.49
            || !(-24.0..=12.0).contains(&filter.gain_db)
            || !(0.1..=20.0).contains(&filter.q)
        {
            return Err("macOS 实时校正包含无效 Biquad 参数".to_string());
        }
        let amplitude = 10.0_f32.powf(filter.gain_db / 40.0);
        let omega = std::f32::consts::TAU * filter.frequency_hz / sample_rate as f32;
        let sin = omega.sin();
        let cos = omega.cos();
        let alpha = sin / (2.0 * filter.q);
        let (b0, b1, b2, a0, a1, a2) = match filter.filter_type {
            FilterType::Peak => (
                1.0 + alpha * amplitude,
                -2.0 * cos,
                1.0 - alpha * amplitude,
                1.0 + alpha / amplitude,
                -2.0 * cos,
                1.0 - alpha / amplitude,
            ),
            FilterType::LowShelf => {
                let root = amplitude.sqrt();
                let beta = 2.0 * root * alpha;
                (
                    amplitude * ((amplitude + 1.0) - (amplitude - 1.0) * cos + beta),
                    2.0 * amplitude * ((amplitude - 1.0) - (amplitude + 1.0) * cos),
                    amplitude * ((amplitude + 1.0) - (amplitude - 1.0) * cos - beta),
                    (amplitude + 1.0) + (amplitude - 1.0) * cos + beta,
                    -2.0 * ((amplitude - 1.0) + (amplitude + 1.0) * cos),
                    (amplitude + 1.0) + (amplitude - 1.0) * cos - beta,
                )
            }
            FilterType::HighShelf => {
                let root = amplitude.sqrt();
                let beta = 2.0 * root * alpha;
                (
                    amplitude * ((amplitude + 1.0) + (amplitude - 1.0) * cos + beta),
                    -2.0 * amplitude * ((amplitude - 1.0) + (amplitude + 1.0) * cos),
                    amplitude * ((amplitude + 1.0) + (amplitude - 1.0) * cos - beta),
                    (amplitude + 1.0) - (amplitude - 1.0) * cos + beta,
                    2.0 * ((amplitude - 1.0) - (amplitude + 1.0) * cos),
                    (amplitude + 1.0) - (amplitude - 1.0) * cos - beta,
                )
            }
        };
        Ok(Self {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: a1 / a0,
            a2: a2 / a0,
            z1: 0.0,
            z2: 0.0,
        })
    }

    fn process(&mut self, sample: f32) -> f32 {
        let output = self.b0 * sample + self.z1;
        self.z1 = self.b1 * sample - self.a1 * output + self.z2;
        self.z2 = self.b2 * sample - self.a2 * output;
        output
    }
}

struct DelayLine {
    samples: Vec<f32>,
    index: usize,
}

impl DelayLine {
    fn new(delay_samples: usize) -> Self {
        Self {
            samples: vec![0.0; delay_samples],
            index: 0,
        }
    }

    fn process(&mut self, sample: f32) -> f32 {
        if self.samples.is_empty() {
            return sample;
        }
        let output = self.samples[self.index];
        self.samples[self.index] = sample;
        self.index = (self.index + 1) % self.samples.len();
        output
    }
}

struct PartitionedConvolver {
    block_size: usize,
    fft_size: usize,
    forward: Arc<dyn Fft<f32>>,
    inverse: Arc<dyn Fft<f32>>,
    filter_partitions: Vec<Vec<Complex32>>,
    input_history: Vec<Vec<Complex32>>,
    history_index: usize,
    input_block: Vec<f32>,
    input_index: usize,
    output_block: Vec<f32>,
    output_index: usize,
    overlap: Vec<f32>,
    accumulator: Vec<Complex32>,
    scratch: Vec<Complex32>,
}

impl PartitionedConvolver {
    fn new(taps: &[f32], block_size: usize) -> Result<Self, String> {
        if taps.is_empty() || block_size == 0 || !block_size.is_power_of_two() {
            return Err("macOS FIR 分区参数无效".to_string());
        }
        if taps.iter().any(|tap| !tap.is_finite()) {
            return Err("macOS FIR 包含非有限值".to_string());
        }
        let fft_size = block_size * 2;
        let partition_count = taps.len().div_ceil(block_size);
        let mut planner = FftPlanner::<f32>::new();
        let forward = planner.plan_fft_forward(fft_size);
        let inverse = planner.plan_fft_inverse(fft_size);
        let scratch_len = forward
            .get_inplace_scratch_len()
            .max(inverse.get_inplace_scratch_len());
        let mut scratch = vec![Complex32::ZERO; scratch_len];
        let mut filter_partitions = Vec::with_capacity(partition_count);
        for partition in 0..partition_count {
            let mut spectrum = vec![Complex32::ZERO; fft_size];
            let start = partition * block_size;
            let end = (start + block_size).min(taps.len());
            for (target, tap) in spectrum.iter_mut().zip(&taps[start..end]) {
                target.re = *tap;
            }
            forward.process_with_scratch(&mut spectrum, &mut scratch);
            filter_partitions.push(spectrum);
        }
        Ok(Self {
            block_size,
            fft_size,
            forward,
            inverse,
            filter_partitions,
            input_history: vec![vec![Complex32::ZERO; fft_size]; partition_count],
            history_index: 0,
            input_block: vec![0.0; block_size],
            input_index: 0,
            output_block: vec![0.0; block_size],
            output_index: 0,
            overlap: vec![0.0; block_size],
            accumulator: vec![Complex32::ZERO; fft_size],
            scratch,
        })
    }

    fn process(&mut self, sample: f32) -> f32 {
        let output = self.output_block[self.output_index];
        self.output_index += 1;
        self.input_block[self.input_index] = sample;
        self.input_index += 1;
        if self.input_index == self.block_size {
            self.process_block();
        }
        output
    }

    fn process_block(&mut self) {
        let input_spectrum = &mut self.input_history[self.history_index];
        input_spectrum.fill(Complex32::ZERO);
        for (target, sample) in input_spectrum.iter_mut().zip(&self.input_block) {
            target.re = *sample;
        }
        self.forward
            .process_with_scratch(input_spectrum, &mut self.scratch);
        self.accumulator.fill(Complex32::ZERO);
        let partition_count = self.filter_partitions.len();
        for partition in 0..partition_count {
            let history = (self.history_index + partition_count - partition) % partition_count;
            for index in 0..self.fft_size {
                self.accumulator[index] +=
                    self.input_history[history][index] * self.filter_partitions[partition][index];
            }
        }
        self.inverse
            .process_with_scratch(&mut self.accumulator, &mut self.scratch);
        let scale = 1.0 / self.fft_size as f32;
        for index in 0..self.block_size {
            self.output_block[index] = self.accumulator[index].re * scale + self.overlap[index];
            self.overlap[index] = self.accumulator[index + self.block_size].re * scale;
        }
        self.history_index = (self.history_index + 1) % partition_count;
        self.input_block.fill(0.0);
        self.input_index = 0;
        self.output_index = 0;
    }
}

fn resample_fir_taps(fir: &MixedPhaseFir, target_sample_rate: u32) -> Vec<f32> {
    if fir.sample_rate == 0 || fir.sample_rate == target_sample_rate || fir.taps.len() < 2 {
        return fir.taps.clone();
    }
    let output_len = (fir.taps.len() as f64 * target_sample_rate as f64 / fir.sample_rate as f64)
        .round()
        .max(1.0) as usize;
    (0..output_len)
        .map(|index| {
            let position = index as f64 * fir.sample_rate as f64 / target_sample_rate as f64;
            let lower = position.floor() as usize;
            let upper = (lower + 1).min(fir.taps.len() - 1);
            let fraction = (position - lower as f64) as f32;
            fir.taps[lower] * (1.0 - fraction) + fir.taps[upper] * fraction
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use encoded_audio_core::realtime::{spawn_realtime_encoder, RealtimeEncoderConfig};
    use encoded_audio_core::{
        validate_iec61937_burst, EncodeError, EncodedAudioCodec, EncodedFrameInfo,
        EncoderPcmFormat, SurroundEncoder, ENCODED_CHANNELS,
    };
    use std::thread;
    use std::time::{Duration, Instant};

    struct TestAc3Encoder;

    impl SurroundEncoder for TestAc3Encoder {
        fn codec(&self) -> EncodedAudioCodec {
            EncodedAudioCodec::Ac3
        }

        fn input_format(&self) -> EncoderPcmFormat {
            EncoderPcmFormat::default()
        }

        fn frame_samples(&self) -> usize {
            EncodedAudioCodec::Ac3.frame_samples()
        }

        fn encode(
            &mut self,
            pcm: &[i32],
            encoded: &mut Vec<u8>,
        ) -> Result<EncodedFrameInfo, EncodeError> {
            assert_eq!(
                pcm.len(),
                EncodedAudioCodec::Ac3.frame_samples() * ENCODED_CHANNELS
            );
            encoded.clear();
            encoded.resize(2_560, 0);
            encoded[0..2].copy_from_slice(&[0x0b, 0x77]);
            encoded[4] = 36;
            encoded[5] = 8 << 3;
            Ok(EncodedFrameInfo {
                frame_count: 1,
                frame_sizes: vec![encoded.len()],
                samples_per_frame: EncodedAudioCodec::Ac3.frame_samples(),
            })
        }
    }
    #[test]
    fn partitioned_convolver_reproduces_fir_after_one_block_latency_bits_ut() {
        let taps = [0.5_f32, 0.25, -0.125];
        let mut convolver = PartitionedConvolver::new(&taps, 8).unwrap();
        let mut output = Vec::new();
        for index in 0..24 {
            output.push(convolver.process(if index == 0 { 1.0 } else { 0.0 }));
        }
        assert!(output[..8].iter().all(|sample| sample.abs() < 1e-6));
        for (actual, expected) in output[8..11].iter().zip(taps) {
            assert!((actual - expected).abs() < 1e-5);
        }
    }

    #[test]
    fn realtime_bypass_keeps_preamp_and_correction_state_bits_ut() {
        let profile = EqProfile {
            name: "test".to_string(),
            output_device_id: None,
            preamp_db: -6.0,
            peq_channels: vec![Vec::new(), Vec::new()],
            fir_channels: Vec::new(),
            channel_names: vec!["L".to_string(), "R".to_string()],
            level_trim_channels_db: vec![0.0, 0.0],
            delay_channels_ms: vec![0.0, 0.0],
            upmix_config: None,
        };
        let mut processor = RealtimeProcessor::new(&profile, 48_000, 2).unwrap();
        processor.enabled.store(false, Ordering::Release);
        let mut output = [0.0; 4];
        processor.process_interleaved(&[1.0, -1.0, 0.5, -0.5], &mut output, 2);
        let expected = 10.0_f32.powf(-6.0 / 20.0);
        assert!((output[0] - expected).abs() < 1e-6);
        assert!((output[1] + expected).abs() < 1e-6);
    }

    #[test]
    fn realtime_level_trim_only_attenuates_louder_wet_channel_bits_ut() {
        let profile = EqProfile {
            name: "level trim".to_string(),
            output_device_id: None,
            preamp_db: 0.0,
            peq_channels: vec![Vec::new(), Vec::new()],
            fir_channels: Vec::new(),
            channel_names: vec!["L".to_string(), "R".to_string()],
            level_trim_channels_db: vec![-6.0, 0.0],
            delay_channels_ms: vec![0.0, 0.0],
            upmix_config: None,
        };
        let mut processor = RealtimeProcessor::new(&profile, 48_000, 2).unwrap();
        let mut output = [0.0; 2];
        processor.process_interleaved(&[1.0, 1.0], &mut output, 2);

        let expected_left = 10.0_f32.powf(-6.0 / 20.0);
        assert!((output[0] - expected_left).abs() < 1e-6);
        assert!((output[1] - 1.0).abs() < 1e-6);
    }

    fn upmix_profile(channel_count: usize, fft_size: usize) -> EqProfile {
        let upmix = UpmixConfig {
            fft_size,
            output_gain_db: -6.0,
            ..UpmixConfig::default()
        };
        EqProfile {
            name: "macOS upmix".to_string(),
            output_device_id: None,
            preamp_db: 0.0,
            peq_channels: vec![Vec::new(); channel_count],
            fir_channels: Vec::new(),
            channel_names: (1..=channel_count).map(|index| index.to_string()).collect(),
            level_trim_channels_db: vec![0.0; channel_count],
            delay_channels_ms: vec![0.0; channel_count],
            upmix_config: Some(upmix),
        }
    }

    #[test]
    fn macos_pcm_upmix_fade_in_is_smoothstep_synchronized_from_first_non_silent_bits_ut() {
        let sample_rate = 8_000;
        let channel_count = 6;
        let leading_quiet_frames = 37;
        let fade_frames = sample_rate as usize * UPMIX_FADE_IN_SECONDS;
        let total_frames = leading_quiet_frames + fade_frames + 5;
        let block_frames = 512;
        let profile = upmix_profile(channel_count, 256);
        let mut faded =
            RealtimeProcessor::new_with_upmix_fade_in(&profile, sample_rate, channel_count, true)
                .unwrap();
        let mut unfaded = RealtimeProcessor::new(&profile, sample_rate, channel_count).unwrap();

        assert_eq!(UpmixFadeIn::new(48_000).total_frames, 288_000);
        let mut saw_ramped_output = false;
        let mut verified_midpoint = false;
        let mut verified_full_gain = false;
        let mut block_start = 0;
        while block_start < total_frames {
            let frames = (total_frames - block_start).min(block_frames);
            let mut input = vec![0.0_f32; frames * channel_count];
            for offset in 0..frames {
                let global_frame = block_start + offset;
                let frame = &mut input[offset * channel_count..(offset + 1) * channel_count];
                if global_frame < leading_quiet_frames {
                    frame[0] = 5.0e-7;
                    frame[1] = -5.0e-7;
                } else {
                    let active_frame = global_frame - leading_quiet_frames;
                    let sample = (std::f32::consts::TAU * 440.0 * (active_frame + 1) as f32
                        / sample_rate as f32)
                        .sin()
                        * 0.2;
                    frame[0] = sample;
                    frame[1] = sample;
                }
            }
            let mut faded_output = vec![0.0_f32; input.len()];
            let mut unfaded_output = vec![0.0_f32; input.len()];
            faded.process_interleaved(&input, &mut faded_output, channel_count);
            unfaded.process_interleaved(&input, &mut unfaded_output, channel_count);

            for offset in 0..frames {
                let global_frame = block_start + offset;
                let expected_gain = if global_frame < leading_quiet_frames {
                    0.0
                } else {
                    let elapsed = global_frame - leading_quiet_frames;
                    let progress = (elapsed as f64 / fade_frames as f64).min(1.0);
                    (progress * progress * (3.0 - 2.0 * progress)) as f32
                };
                let faded_frame =
                    &faded_output[offset * channel_count..(offset + 1) * channel_count];
                let unfaded_frame =
                    &unfaded_output[offset * channel_count..(offset + 1) * channel_count];
                if expected_gain == 0.0 {
                    assert!(faded_frame.iter().all(|sample| sample.abs() < 1.0e-8));
                }
                let maximum_unfaded = unfaded_frame
                    .iter()
                    .copied()
                    .map(f32::abs)
                    .fold(0.0, f32::max);
                if maximum_unfaded > 1.0e-4 {
                    saw_ramped_output = true;
                    for channel in 0..channel_count {
                        let expected = unfaded_frame[channel] * expected_gain;
                        assert!(
                            (faded_frame[channel] - expected).abs() < 3.0e-6,
                            "frame {global_frame} channel {channel}: faded {} expected {expected}",
                            faded_frame[channel]
                        );
                    }
                }
                if global_frame == leading_quiet_frames + fade_frames / 2 {
                    for channel in 0..channel_count {
                        if unfaded_frame[channel].abs() > 1.0e-4 {
                            let gain = faded_frame[channel] / unfaded_frame[channel];
                            assert!((gain - 0.5).abs() < 2.0e-5);
                            verified_midpoint = true;
                        }
                    }
                }
                if global_frame == leading_quiet_frames + fade_frames {
                    for channel in 0..channel_count {
                        if unfaded_frame[channel].abs() > 1.0e-4 {
                            assert!((faded_frame[channel] - unfaded_frame[channel]).abs() < 1.0e-6);
                            verified_full_gain = true;
                        }
                    }
                }
            }
            block_start += frames;
        }

        assert!(saw_ramped_output);
        assert!(verified_midpoint);
        assert!(verified_full_gain);
    }

    #[test]
    fn macos_default_realtime_processor_keeps_ordinary_eq_unfaded_bits_ut() {
        let profile = EqProfile {
            name: "ordinary EQ".to_string(),
            output_device_id: None,
            preamp_db: 0.0,
            peq_channels: vec![Vec::new(); 6],
            fir_channels: Vec::new(),
            channel_names: (1..=6).map(|index| index.to_string()).collect(),
            level_trim_channels_db: vec![0.0; 6],
            delay_channels_ms: vec![0.0; 6],
            upmix_config: None,
        };
        let input = [0.5, -0.5, 0.25, -0.25, 0.125, -0.125];
        let mut output = [0.0_f32; 6];
        let mut processor = RealtimeProcessor::new(&profile, 48_000, 6).unwrap();

        processor.process_interleaved(&input, &mut output, 6);

        assert!(processor.upmix_fade_in.is_none());
        assert_eq!(output, input);
    }

    #[test]
    fn encoded_capture_routes_stereo_dsp_into_encoder_thread_bits_ut() {
        let codec = EncodedAudioCodec::Ac3;
        let config = RealtimeEncoderConfig {
            pcm_capacity_frames: codec.frame_samples() * 8,
            burst_capacity: 8,
            idle_poll_micros: 100,
        };
        let (writer, mut reader, worker) =
            spawn_realtime_encoder(Box::new(TestAc3Encoder), config).unwrap();
        let mut processor =
            EncodedCaptureProcessor::new(&upmix_profile(ENCODED_CHANNELS, 256), 48_000, writer)
                .unwrap();
        assert!(processor.dsp.upmix_fade_in.is_none());

        let callback_frames = 512;
        for callback in 0..8 {
            let mut stereo = vec![0.0_f32; callback_frames * 2];
            for (offset, frame) in stereo.chunks_exact_mut(2).enumerate() {
                let sample_index = callback * callback_frames + offset;
                let sample =
                    (std::f32::consts::TAU * 440.0 * sample_index as f32 / 48_000.0).sin() * 0.2;
                frame.copy_from_slice(&[sample, sample]);
            }
            processor.process_stereo_interleaved(&stereo, 2);
        }
        let deadline = Instant::now() + Duration::from_secs(1);
        while worker.diagnostics().encoded_frames < 2 && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(1));
        }
        assert!(worker.diagnostics().encoded_frames >= 2);
        assert_eq!(processor.queued_callbacks.load(Ordering::Relaxed), 8);
        assert_eq!(processor.dropped_callbacks.load(Ordering::Relaxed), 0);

        let mut carrier = vec![0_u8; codec.frame_samples() * 4];
        let report = reader.fill_carrier(&mut carrier).unwrap();
        assert_eq!(report.audio_bytes, carrier.len());
        assert_eq!(report.pause_bytes, 0);
        validate_iec61937_burst(codec, &carrier).unwrap();
        worker.stop();
    }

    #[test]
    fn encoded_capture_silence_drain_covers_minimum_and_fir_tail_bits_ut() {
        let mut profile = upmix_profile(ENCODED_CHANNELS, 256);
        assert_eq!(
            EncodedCaptureProcessor::calculate_silence_drain_frames(&profile, 48_000),
            96_000
        );

        let fir = MixedPhaseFir {
            taps: vec![0.0; 60_000],
            sample_rate: 24_000,
            pre_delay_ms: 0.0,
            frequencies_hz: Vec::new(),
            magnitude_correction_db: Vec::new(),
            group_delay_correction_ms: Vec::new(),
        };
        profile.fir_channels = vec![fir; ENCODED_CHANNELS];
        let drain_frames =
            EncodedCaptureProcessor::calculate_silence_drain_frames(&profile, 48_000);
        assert!(drain_frames >= 96_000 + 120_000 + FIR_BLOCK_SIZE);
        assert!(drain_frames >= 96_000);
    }

    #[test]
    fn encoded_capture_silence_bypass_skips_dsp_and_recovers_immediately_bits_ut() {
        let codec = EncodedAudioCodec::Ac3;
        let callback_frames = 512;
        let pcm_capacity_frames = codec.frame_samples() * 8;
        let config = RealtimeEncoderConfig {
            pcm_capacity_frames,
            burst_capacity: 256,
            idle_poll_micros: 100,
        };
        let (writer, _reader, worker) =
            spawn_realtime_encoder(Box::new(TestAc3Encoder), config).unwrap();
        let mut processor =
            EncodedCaptureProcessor::new(&upmix_profile(ENCODED_CHANNELS, 256), 48_000, writer)
                .unwrap();
        assert!(!processor.silence_bypass.load(Ordering::Relaxed));
        assert_eq!(processor.silent_frames, 0);
        assert!(processor.processed_output.iter().all(|sample| *sample == 0.0));

        let stereo_silence = vec![0.0_f32; callback_frames * 2];
        let callbacks_before_drain = processor.silence_drain_frames / callback_frames;
        for _ in 0..callbacks_before_drain {
            processor.process_stereo_interleaved(&stereo_silence, 2);
            assert!(!processor.silence_bypass.load(Ordering::Relaxed));
        }

        let deadline = Instant::now() + Duration::from_secs(1);
        while Instant::now() < deadline {
            let diagnostics = worker.diagnostics();
            let occupied = diagnostics
                .pcm_frames_queued
                .saturating_sub(diagnostics.pcm_frames_consumed);
            if occupied <= (pcm_capacity_frames - callback_frames) as u64 {
                break;
            }
            thread::sleep(Duration::from_millis(1));
        }

        let sample_count = callback_frames * RENDERED_UPMIX_CHANNELS;
        processor.processed_output[..sample_count].fill(0.75);
        processor
            .dsp
            .upmix
            .as_mut()
            .unwrap()
            .multichannel_hold_frames = 777;
        let queued_before = processor.queued_frames.load(Ordering::Relaxed);
        processor.process_stereo_interleaved(&stereo_silence, 2);

        assert!(processor.silence_bypass.load(Ordering::Relaxed));
        assert_eq!(
            processor
                .dsp
                .upmix
                .as_ref()
                .unwrap()
                .multichannel_hold_frames,
            777
        );
        assert!(processor.processed_output[..sample_count]
            .iter()
            .all(|sample| *sample == 0.0));
        assert_eq!(
            processor.queued_frames.load(Ordering::Relaxed),
            queued_before + callback_frames as u64
        );

        processor
            .dsp
            .upmix
            .as_mut()
            .unwrap()
            .multichannel_hold_frames = 0;
        let deadline = Instant::now() + Duration::from_secs(1);
        while Instant::now() < deadline {
            let diagnostics = worker.diagnostics();
            let occupied = diagnostics
                .pcm_frames_queued
                .saturating_sub(diagnostics.pcm_frames_consumed);
            if occupied <= (pcm_capacity_frames - callback_frames) as u64 {
                break;
            }
            thread::sleep(Duration::from_millis(1));
        }

        let stereo_sound = vec![0.1_f32; callback_frames * 2];
        processor.process_stereo_interleaved(&stereo_sound, 2);
        assert!(!processor.silence_bypass.load(Ordering::Relaxed));
        assert_eq!(processor.silent_frames, 0);
        assert_eq!(
            processor
                .dsp
                .non_silent_callback_count
                .load(Ordering::Relaxed),
            1
        );
        assert!(processor.processed_output[..sample_count]
            .iter()
            .any(|sample| sample.abs() > 1e-6));

        processor.process_stereo_interleaved(&stereo_silence, 2);
        assert!(!processor.silence_bypass.load(Ordering::Relaxed));
        assert_eq!(processor.silent_frames, callback_frames);
        worker.stop();
    }

    fn channel_rms(samples: &[f32], channel_count: usize, channel: usize, skip: usize) -> f32 {
        let (power, count) = samples
            .chunks_exact(channel_count)
            .skip(skip)
            .map(|frame| frame[channel])
            .fold((0.0_f32, 0_usize), |(power, count), sample| {
                (power + sample * sample, count + 1)
            });
        (power / count.max(1) as f32).sqrt()
    }

    #[test]
    fn macos_realtime_upmix_routes_centered_stereo_to_center_bits_ut() {
        let channel_count = 6;
        let frames = 4_096;
        let mut input = vec![0.0_f32; frames * channel_count];
        for (index, frame) in input.chunks_exact_mut(channel_count).enumerate() {
            let sample = (std::f32::consts::TAU * 440.0 * index as f32 / 48_000.0).sin() * 0.2;
            frame[0] = sample;
            frame[1] = sample;
        }
        let mut processor =
            RealtimeProcessor::new(&upmix_profile(channel_count, 256), 48_000, channel_count)
                .unwrap();
        let mut output = vec![0.0; input.len()];
        processor.process_interleaved(&input, &mut output, channel_count);

        let center = channel_rms(&output, channel_count, 2, 512);
        let surround = channel_rms(&output, channel_count, 4, 512).max(channel_rms(
            &output,
            channel_count,
            5,
            512,
        ));
        assert!(center > 0.005, "center RMS {center}");
        assert!(
            center > surround * 10.0,
            "center {center}, surround {surround}"
        );
    }

    #[test]
    fn macos_realtime_upmix_routes_antiphase_stereo_to_quad_surround_bits_ut() {
        let channel_count = 4;
        let frames = 4_096;
        let mut input = vec![0.0_f32; frames * channel_count];
        for (index, frame) in input.chunks_exact_mut(channel_count).enumerate() {
            let sample = (std::f32::consts::TAU * 440.0 * index as f32 / 48_000.0).sin() * 0.2;
            frame[0] = sample;
            frame[1] = -sample;
        }
        let mut processor =
            RealtimeProcessor::new(&upmix_profile(channel_count, 256), 48_000, channel_count)
                .unwrap();
        let mut output = vec![0.0; input.len()];
        processor.process_interleaved(&input, &mut output, channel_count);

        let surround = channel_rms(&output, channel_count, 2, 512).max(channel_rms(
            &output,
            channel_count,
            3,
            512,
        ));
        assert!(surround > 0.005, "quad surround RMS {surround}");
    }

    #[test]
    fn macos_realtime_upmix_bypasses_existing_multichannel_content_bits_ut() {
        let channel_count = 6;
        let frames = 1_024;
        let mut input = vec![0.0_f32; frames * channel_count];
        for frame in input.chunks_exact_mut(channel_count) {
            frame.copy_from_slice(&[0.1, -0.1, 0.2, 0.05, 0.15, -0.15]);
        }
        let mut processor =
            RealtimeProcessor::new(&upmix_profile(channel_count, 256), 48_000, channel_count)
                .unwrap();
        let mut output = vec![0.0; input.len()];
        processor.process_interleaved(&input, &mut output, channel_count);

        assert!(output[..256 * channel_count]
            .iter()
            .all(|sample| sample.abs() < 1e-7));
        let delayed = &output[300 * channel_count..301 * channel_count];
        for (actual, expected) in delayed.iter().zip([0.1, -0.1, 0.2, 0.05, 0.15, -0.15]) {
            assert!((actual - expected).abs() < 1e-6);
        }
    }

    #[test]
    fn verification_renderer_applies_selected_channel_peq_bits_ut() {
        use crate::calibration::{ChannelCalibrationResult, ListeningMode};

        let sample_rate = 48_000;
        let samples = (0..sample_rate)
            .map(|index| {
                let time = index as f32 / sample_rate as f32;
                0.03 * (std::f32::consts::TAU * 1_000.0 * time).sin()
                    + 0.03 * (std::f32::consts::TAU * 4_000.0 * time).sin()
            })
            .collect::<Vec<_>>();
        let filters = vec![BiquadFilter {
            filter_type: FilterType::Peak,
            frequency_hz: 1_000.0,
            gain_db: 6.0,
            q: 1.2,
        }];
        let channel_result = ChannelCalibrationResult {
            id: "front-left".to_string(),
            label: "左前置音箱".to_string(),
            output_channel: 0,
            is_lfe: false,
            measured_magnitude_db: vec![0.0; 2],
            target_magnitude_db: vec![0.0; 2],
            predicted_magnitude_db: vec![0.0; 2],
            residual_db: None,
        };
        let correction = CalibrationResult {
            session_id: "test".to_string(),
            listening_mode: ListeningMode::FixedPosition,
            frequencies_hz: vec![1_000.0, 4_000.0],
            measured_magnitude_db: vec![0.0; 2],
            target_magnitude_db: vec![0.0; 2],
            predicted_magnitude_db: vec![0.0; 2],
            channel_results: vec![channel_result],
            peq_channels: vec![filters.clone()],
            preamp_db: -6.0,
            fir_channels: Vec::new(),
            noise_profile: None,
            level_trim_channels_db: vec![0.0],
            delay_channels_ms: vec![0.0],
            distance_compensation: None,
        };

        let rendered = render_verification_channel(&correction, 0, &samples, sample_rate).unwrap();
        let component = |frequency: f32| {
            let values = &rendered[4_800..43_200];
            let (sin_sum, cos_sum) = values.iter().enumerate().fold(
                (0.0, 0.0),
                |(sin_sum, cos_sum), (index, sample)| {
                    let phase = std::f32::consts::TAU * frequency * (index + 4_800) as f32
                        / sample_rate as f32;
                    (
                        sin_sum + sample * phase.sin(),
                        cos_sum + sample * phase.cos(),
                    )
                },
            );
            (sin_sum * sin_sum + cos_sum * cos_sum).sqrt()
        };
        let actual_difference_db = 20.0 * (component(1_000.0) / component(4_000.0)).log10();
        let expected_response =
            dsp_core::peq_magnitude_response_db(&filters, &[1_000.0, 4_000.0], sample_rate);
        let expected_difference_db = expected_response[0] - expected_response[1];
        let peak = rendered.iter().copied().map(f32::abs).fold(0.0, f32::max);

        assert!((actual_difference_db - expected_difference_db).abs() < 0.2);
        assert!(peak <= dsp_core::SAFE_MEASUREMENT_PEAK + 1e-6);
        assert!(rendered.len() > samples.len());
    }

    #[test]
    fn native_bridge_probes_current_core_audio_output_bits_ut() {
        let device = probe_device(None).expect("default Core Audio output should be available");
        assert!(device.sample_rate >= 8_000);
        assert!(device.channels >= 1);
        assert!(!device.name.is_empty());
    }
}
