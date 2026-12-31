use super::{EncodedAudioCapabilities, EncodedPhysicalFormat, PhysicalFormatKind};
use crate::audio_output::{list_output_devices, output_device_name};
use crate::system_eq::EqProfile;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample, SizedSample, I24};
use dsp_core::{NeuralHfStream, StereoUpmixer};
use encoded_audio_core::realtime::{
    Iec61937BurstQueueReader, PcmQueueWrite, RealtimePcmQueueWriter,
};
use encoded_audio_core::EncodedAudioCodec;
use serde::Serialize;
use std::ffi::{c_char, c_void, CStr, CString};
use std::ptr::NonNull;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;

const ERROR_BUFFER_SIZE: usize = 512;
const ENCODED_SAMPLE_RATE: u32 = 48_000;
const ENCODED_CHANNELS: usize = 6;
const MAXIMUM_CAPTURE_FRAMES: usize = 8_192;

#[derive(Debug, Clone, Serialize)]
pub(super) struct CaptureDiagnostics {
    pub callback_count: u64,
    pub non_silent_callback_count: u64,
    pub input_peak: f32,
    pub queued_callbacks: u64,
    pub dropped_callbacks: u64,
    pub queued_frames: u64,
    pub dropped_frames: u64,
}

#[derive(Default)]
struct CaptureCounters {
    callback_count: AtomicU64,
    non_silent_callback_count: AtomicU64,
    input_peak_bits: AtomicU32,
    queued_callbacks: AtomicU64,
    dropped_callbacks: AtomicU64,
    queued_frames: AtomicU64,
    dropped_frames: AtomicU64,
}

pub(super) struct WindowsEncodedCaptureEngine {
    _stream: cpal::Stream,
    counters: Arc<CaptureCounters>,
    source_device_id: String,
    source_device_name: String,
}

unsafe impl Send for WindowsEncodedCaptureEngine {}

impl WindowsEncodedCaptureEngine {
    pub(super) fn start(
        source_device_id: &str,
        profile: &EqProfile,
        pcm_writer: RealtimePcmQueueWriter,
    ) -> Result<Self, String> {
        let source_device_name =
            output_device_name(source_device_id).unwrap_or_else(|| source_device_id.to_string());
        let host = cpal::default_host();
        let device = host
            .output_devices()
            .map_err(|error| format!("无法枚举 Windows loopback 源: {error}"))?
            .find(|device| {
                device
                    .name()
                    .map(|name| name.eq_ignore_ascii_case(&source_device_name))
                    .unwrap_or(false)
            })
            .ok_or_else(|| format!("找不到 Windows loopback 源: {source_device_name}"))?;
        let supported = device
            .default_output_config()
            .map_err(|error| format!("无法读取 loopback 源格式: {error}"))?;
        if supported.sample_rate().0 != ENCODED_SAMPLE_RATE {
            return Err(format!(
                "Windows HDMI 源码输入当前要求 48 kHz；所选立体声源为 {} Hz",
                supported.sample_rate().0
            ));
        }
        if supported.channels() < 2 {
            return Err("Windows HDMI 源码输入至少需要双声道 loopback 源".to_string());
        }
        let channels = supported.channels() as usize;
        let config = supported.config();
        let counters = Arc::new(CaptureCounters::default());
        let processor = WindowsEncodedProcessor::new(profile, pcm_writer, Arc::clone(&counters))?;
        let stream = match supported.sample_format() {
            cpal::SampleFormat::I8 => {
                build_capture_stream::<i8>(&device, &config, channels, processor)?
            }
            cpal::SampleFormat::F32 => {
                build_capture_stream::<f32>(&device, &config, channels, processor)?
            }
            cpal::SampleFormat::F64 => {
                build_capture_stream::<f64>(&device, &config, channels, processor)?
            }
            cpal::SampleFormat::I16 => {
                build_capture_stream::<i16>(&device, &config, channels, processor)?
            }
            cpal::SampleFormat::I24 => {
                build_capture_stream::<I24>(&device, &config, channels, processor)?
            }
            cpal::SampleFormat::I32 => {
                build_capture_stream::<i32>(&device, &config, channels, processor)?
            }
            cpal::SampleFormat::I64 => {
                build_capture_stream::<i64>(&device, &config, channels, processor)?
            }
            cpal::SampleFormat::U8 => {
                build_capture_stream::<u8>(&device, &config, channels, processor)?
            }
            cpal::SampleFormat::U16 => {
                build_capture_stream::<u16>(&device, &config, channels, processor)?
            }
            cpal::SampleFormat::U32 => {
                build_capture_stream::<u32>(&device, &config, channels, processor)?
            }
            cpal::SampleFormat::U64 => {
                build_capture_stream::<u64>(&device, &config, channels, processor)?
            }
            format => return Err(format!("暂不支持 loopback 采样格式: {format:?}")),
        };
        stream
            .play()
            .map_err(|error| format!("无法启动 Windows loopback 采集: {error}"))?;
        Ok(Self {
            _stream: stream,
            counters,
            source_device_id: source_device_id.to_string(),
            source_device_name,
        })
    }

    pub(super) fn diagnostics(&self) -> CaptureDiagnostics {
        CaptureDiagnostics {
            callback_count: self.counters.callback_count.load(Ordering::Relaxed),
            non_silent_callback_count: self
                .counters
                .non_silent_callback_count
                .load(Ordering::Relaxed),
            input_peak: f32::from_bits(self.counters.input_peak_bits.load(Ordering::Relaxed)),
            queued_callbacks: self.counters.queued_callbacks.load(Ordering::Relaxed),
            dropped_callbacks: self.counters.dropped_callbacks.load(Ordering::Relaxed),
            queued_frames: self.counters.queued_frames.load(Ordering::Relaxed),
            dropped_frames: self.counters.dropped_frames.load(Ordering::Relaxed),
        }
    }

    #[allow(dead_code)]
    pub(super) fn source_device_id(&self) -> &str {
        &self.source_device_id
    }

    #[allow(dead_code)]
    pub(super) fn source_device_name(&self) -> &str {
        &self.source_device_name
    }
}

fn build_capture_stream<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    source_channels: usize,
    mut processor: WindowsEncodedProcessor,
) -> Result<cpal::Stream, String>
where
    T: SizedSample + Copy,
    f32: FromSample<T>,
{
    let error_counters = Arc::clone(&processor.counters);
    let mut stereo = Vec::with_capacity(MAXIMUM_CAPTURE_FRAMES * 2);
    device
        .build_input_stream(
            config,
            move |input: &[T], _| {
                let frames = input.len() / source_channels;
                processor
                    .counters
                    .callback_count
                    .fetch_add(1, Ordering::Relaxed);
                if frames == 0
                    || frames > MAXIMUM_CAPTURE_FRAMES
                    || !input.len().is_multiple_of(source_channels)
                {
                    processor.drop_frames(frames);
                    return;
                }
                stereo.clear();
                for frame in input.chunks_exact(source_channels) {
                    stereo.push(f32::from_sample(frame[0]));
                    stereo.push(f32::from_sample(frame[1]));
                }
                processor.process_stereo(&stereo);
            },
            move |_error| {
                error_counters
                    .dropped_callbacks
                    .fetch_add(1, Ordering::Relaxed);
                error_counters
                    .dropped_frames
                    .fetch_add(1, Ordering::Relaxed);
            },
            None,
        )
        .map_err(|error| format!("无法创建 Windows WASAPI loopback 流: {error}"))
}

struct WindowsEncodedProcessor {
    upmixer: StereoUpmixer,
    pcm_writer: RealtimePcmQueueWriter,
    rendered: Vec<f32>,
    stereo_input: Vec<f32>,
    hf_stream: Option<NeuralHfStream>,
    channel_gains: [f32; ENCODED_CHANNELS],
    counters: Arc<CaptureCounters>,
}

impl WindowsEncodedProcessor {
    fn new(
        profile: &EqProfile,
        pcm_writer: RealtimePcmQueueWriter,
        counters: Arc<CaptureCounters>,
    ) -> Result<Self, String> {
        Self::new_with_model_path(profile, pcm_writer, counters, dsp_core::default_model_path())
    }

    fn new_with_model_path(
        profile: &EqProfile,
        pcm_writer: RealtimePcmQueueWriter,
        counters: Arc<CaptureCounters>,
        model_path: Option<std::path::PathBuf>,
    ) -> Result<Self, String> {
        let profile_channels = profile
            .peq_channels
            .len()
            .max(profile.fir_channels.len())
            .max(profile.level_trim_channels_db.len())
            .max(profile.delay_channels_ms.len());
        if profile_channels != ENCODED_CHANNELS {
            return Err("Windows HDMI 源码方案必须包含六个逻辑声道".to_string());
        }
        if profile
            .peq_channels
            .iter()
            .any(|filters| !filters.is_empty())
            || profile.fir_channels.iter().any(|fir| !fir.taps.is_empty())
            || profile
                .delay_channels_ms
                .iter()
                .any(|delay| delay.abs() > 0.001)
        {
            return Err(
                "Windows HDMI 源码首版仅支持纯上混；带 PEQ/FIR/Delay 的房间方案请使用多声道 PCM"
                    .to_string(),
            );
        }
        if !profile.preamp_db.is_finite() || !(-60.0..=0.0).contains(&profile.preamp_db) {
            return Err("Windows HDMI 源码预衰减必须在 -60 至 0 dB 之间".to_string());
        }
        if profile
            .level_trim_channels_db
            .iter()
            .any(|trim| !trim.is_finite() || !(-12.0..=0.0).contains(trim))
        {
            return Err("Windows HDMI 源码逐声道配平必须在 -12 至 0 dB 之间".to_string());
        }
        let mut upmix_config = profile
            .upmix_config
            .ok_or_else(|| "Windows HDMI 源码需要明确的 2.0 → 5.1 上混参数".to_string())?;
        upmix_config.sample_rate = ENCODED_SAMPLE_RATE;
        let hf_stream = if upmix_config.effective_hf_restore_enabled() {
            model_path.and_then(|path| {
                NeuralHfStream::new(upmix_config.sample_rate, &path, 2).ok()
            })
        } else {
            None
        };
        if hf_stream.is_some() {
            // The neural stream applies the restoration; keep the harmonic
            // exciter off inside the stereo upmixer.
            upmix_config.hf_restore_enabled = false;
        }
        let mut upmixer = StereoUpmixer::new(upmix_config).map_err(|error| error.to_string())?;
        upmixer.reserve_input_frames(MAXIMUM_CAPTURE_FRAMES + upmix_config.fft_size);
        let preamp_gain = 10.0_f32.powf(profile.preamp_db / 20.0);
        let channel_gains = std::array::from_fn(|channel| {
            preamp_gain
                * 10.0_f32.powf(
                    profile
                        .level_trim_channels_db
                        .get(channel)
                        .copied()
                        .unwrap_or(0.0)
                        / 20.0,
                )
        });
        Ok(Self {
            upmixer,
            pcm_writer,
            rendered: Vec::with_capacity(
                (MAXIMUM_CAPTURE_FRAMES + upmix_config.fft_size) * ENCODED_CHANNELS,
            ),
            stereo_input: Vec::with_capacity(MAXIMUM_CAPTURE_FRAMES * 2),
            hf_stream,
            channel_gains,
            counters,
        })
    }

    fn process_stereo(&mut self, input: &[f32]) {
        let frames = input.len() / 2;
        let input_peak = input
            .iter()
            .copied()
            .filter(|sample| sample.is_finite())
            .map(f32::abs)
            .fold(0.0_f32, f32::max);
        self.counters
            .input_peak_bits
            .fetch_max(input_peak.to_bits(), Ordering::Relaxed);
        if input_peak > 1e-6 {
            self.counters
                .non_silent_callback_count
                .fetch_add(1, Ordering::Relaxed);
        }
        let upmixed = if let Some(stream) = self.hf_stream.as_mut() {
            let _ = stream.push(input);
            self.stereo_input.clear();
            self.stereo_input.extend_from_slice(input);
            stream.pull_into(&mut self.stereo_input);
            if stream.has_failed() {
                let _ = stream.take_error();
            }
            self.rendered.clear();
            let result = self
                .upmixer
                .process_interleaved_into(&self.stereo_input, &mut self.rendered)
                .is_ok();
            if stream.has_failed() {
                self.hf_stream = None;
            }
            result
        } else {
            self.rendered.clear();
            self.upmixer
                .process_interleaved_into(input, &mut self.rendered)
                .is_ok()
        };
        if !upmixed {
            self.drop_frames(frames);
            return;
        }
        if self.rendered.is_empty() {
            return;
        }
        for frame in self.rendered.chunks_exact_mut(ENCODED_CHANNELS) {
            for (sample, gain) in frame.iter_mut().zip(self.channel_gains) {
                *sample = if sample.is_finite() {
                    (*sample * gain).clamp(-1.0, 1.0)
                } else {
                    0.0
                };
            }
        }
        match self.pcm_writer.push_interleaved_f32(&self.rendered) {
            PcmQueueWrite::Queued { frames } => {
                self.counters
                    .queued_callbacks
                    .fetch_add(1, Ordering::Relaxed);
                self.counters
                    .queued_frames
                    .fetch_add(frames as u64, Ordering::Relaxed);
            }
            PcmQueueWrite::DroppedFull { frames } | PcmQueueWrite::RejectedStopped { frames } => {
                self.drop_frames(frames)
            }
            PcmQueueWrite::InvalidLayout => {
                self.drop_frames(self.rendered.len() / ENCODED_CHANNELS)
            }
        }
    }

    fn drop_frames(&self, frames: usize) {
        self.counters
            .dropped_callbacks
            .fetch_add(1, Ordering::Relaxed);
        self.counters
            .dropped_frames
            .fetch_add(frames as u64, Ordering::Relaxed);
    }
}

pub(super) struct EncodedOutputStream {
    handle: Option<NonNull<c_void>>,
    _reader: Box<Iec61937BurstQueueReader>,
}

unsafe impl Send for EncodedOutputStream {}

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

pub(super) struct PlaybackOutcome {
    pub callbacks: u64,
    pub bytes_written: u64,
    pub actual_duration_ms: u32,
    pub format_restored: bool,
    pub hog_released: bool,
}

#[repr(C)]
struct NativeProbeReport {
    supports_ac3: u32,
    supports_eac3: u32,
    supports_dts: u32,
    device_name: [c_char; 256],
}

impl NativeProbeReport {
    fn zero() -> Self {
        Self {
            supports_ac3: 0,
            supports_eac3: 0,
            supports_dts: 0,
            device_name: [0; 256],
        }
    }
}

#[repr(C)]
struct NativePlaybackReport {
    callbacks: u64,
    bytes_written: u64,
    actual_duration_ms: u32,
    started: u32,
    format_restored: u32,
    hog_released: u32,
}

impl NativePlaybackReport {
    fn zero() -> Self {
        Self {
            callbacks: 0,
            bytes_written: 0,
            actual_duration_ms: 0,
            started: 0,
            format_restored: 0,
            hog_released: 0,
        }
    }
}

#[repr(C)]
struct NativeStreamReport {
    callbacks: u64,
    bytes_written: u64,
    provider_failures: u64,
    callback_error: u32,
    started: u32,
    format_restored: u32,
    hog_released: u32,
}

impl NativeStreamReport {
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

unsafe extern "C" {
    fn sm_windows_encoded_probe(
        endpoint_id: *const c_char,
        report: *mut NativeProbeReport,
        error: *mut c_char,
        error_size: usize,
    ) -> bool;
    fn sm_windows_encoded_play_fixture(
        endpoint_id: *const c_char,
        codec: u32,
        carrier: *const u8,
        carrier_size: usize,
        report: *mut NativePlaybackReport,
        error: *mut c_char,
        error_size: usize,
    ) -> bool;
    fn sm_windows_encoded_start_stream(
        endpoint_id: *const c_char,
        codec: u32,
        provider_context: *mut c_void,
        provider: unsafe extern "C" fn(*mut c_void, *mut u8, usize) -> bool,
        error: *mut c_char,
        error_size: usize,
    ) -> *mut c_void;
    fn sm_windows_encoded_stream_status(
        handle: *mut c_void,
        report: *mut NativeStreamReport,
    ) -> bool;
    fn sm_windows_encoded_stop_stream(
        handle: *mut c_void,
        report: *mut NativeStreamReport,
        error: *mut c_char,
        error_size: usize,
    ) -> bool;
}

impl EncodedOutputStream {
    pub(super) fn start(
        endpoint_id: &str,
        codec: EncodedAudioCodec,
        reader: Iec61937BurstQueueReader,
    ) -> Result<Self, String> {
        let endpoint_id = CString::new(endpoint_id)
            .map_err(|_| "Windows endpoint GUID 包含无效字符".to_string())?;
        let mut reader = Box::new(reader);
        let provider_context = (&mut *reader as *mut Iec61937BurstQueueReader).cast::<c_void>();
        let mut error = [0_i8; ERROR_BUFFER_SIZE];
        let handle = unsafe {
            sm_windows_encoded_start_stream(
                endpoint_id.as_ptr(),
                codec_id(codec),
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
            .ok_or_else(|| "Windows encoded stream 已停止".to_string())?;
        let mut report = NativeStreamReport::zero();
        if unsafe { sm_windows_encoded_stream_status(handle.as_ptr(), &mut report) } {
            Ok(convert_stream_report(&report))
        } else {
            Err("Windows encoded stream 状态不可用".to_string())
        }
    }

    pub(super) fn stop(mut self) -> Result<StreamOutcome, String> {
        self.stop_inner()
    }

    fn stop_inner(&mut self) -> Result<StreamOutcome, String> {
        let Some(handle) = self.handle.take() else {
            return Err("Windows encoded stream 已停止".to_string());
        };
        let mut report = NativeStreamReport::zero();
        let mut error = [0_i8; ERROR_BUFFER_SIZE];
        if unsafe {
            sm_windows_encoded_stop_stream(
                handle.as_ptr(),
                &mut report,
                error.as_mut_ptr(),
                error.len(),
            )
        } {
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

pub(super) fn probe(output_device_id: Option<&str>) -> Result<EncodedAudioCapabilities, String> {
    let output_device_id =
        output_device_id.ok_or_else(|| "请选择要探测的 Windows HDMI 输出".to_string())?;
    let output = list_output_devices()?
        .into_iter()
        .find(|output| output.id.eq_ignore_ascii_case(output_device_id))
        .ok_or_else(|| "找不到要探测的 Windows 输出端点".to_string())?;
    if !output.is_hdmi {
        return Err("压缩源码输出只对 Windows HDMI/DisplayPort 端点开放".to_string());
    }
    let endpoint_id = CString::new(output_device_id)
        .map_err(|_| "Windows endpoint GUID 包含无效字符".to_string())?;
    let mut native_report = NativeProbeReport::zero();
    let mut error = [0_i8; ERROR_BUFFER_SIZE];
    if !unsafe {
        sm_windows_encoded_probe(
            endpoint_id.as_ptr(),
            &mut native_report,
            error.as_mut_ptr(),
            error.len(),
        )
    } {
        return Err(native_error(&error));
    }
    let supports_ac3 = native_report.supports_ac3 != 0;
    let supports_eac3 = native_report.supports_eac3 != 0;
    let supports_dts = native_report.supports_dts != 0;
    let device_name = unsafe { CStr::from_ptr(native_report.device_name.as_ptr()) }
        .to_string_lossy()
        .into_owned();
    let mut formats = Vec::new();
    if supports_ac3 {
        formats.push(encoded_format(
            0x0092,
            "ac3-spdif",
            PhysicalFormatKind::Iec60958Ac3,
            ENCODED_SAMPLE_RATE,
        ));
    }
    if supports_eac3 {
        formats.push(encoded_format(
            0x000a,
            "eac3-spdif",
            PhysicalFormatKind::EnhancedAc3,
            192_000,
        ));
    }
    if supports_dts {
        formats.push(encoded_format(
            0x0008,
            "dts-spdif",
            PhysicalFormatKind::Dts,
            ENCODED_SAMPLE_RATE,
        ));
    }
    let mut supported_names = Vec::new();
    if supports_eac3 {
        supported_names.push("Dolby Digital Plus");
    }
    if supports_dts {
        supported_names.push("DTS Core");
    }
    if supports_ac3 {
        supported_names.push("AC-3");
    }
    let message = if supported_names.is_empty() {
        "所选 Windows 端点未公开 Dolby Digital Plus/AC-3/DTS IEC 61937 独占格式".to_string()
    } else {
        format!(
            "WASAPI 已确认 {} IEC 61937 独占格式；自动模式按 LPCM → Dolby Digital Plus → DTS Core → AC-3 选择",
            supported_names.join("、")
        )
    };
    Ok(EncodedAudioCapabilities {
        platform: "windows".to_string(),
        probe_supported: true,
        device_id: None,
        device_name,
        stream_count: 1,
        total_format_count: formats.len() as u32,
        truncated: false,
        has_encoded_physical_format: !formats.is_empty(),
        formats,
        supports_ac3_transport: supports_ac3,
        supports_eac3_transport: supports_eac3,
        supports_dts_transport: supports_dts,
        dts_receiver_test_required: supports_dts,
        safe_to_stream: supports_ac3 || supports_eac3 || supports_dts,
        message,
    })
}

pub(super) fn play_fixture(
    endpoint_id: &str,
    codec: EncodedAudioCodec,
    carrier: &[u8],
) -> Result<PlaybackOutcome, String> {
    let endpoint_id =
        CString::new(endpoint_id).map_err(|_| "Windows endpoint GUID 包含无效字符".to_string())?;
    let mut report = NativePlaybackReport::zero();
    let mut error = [0_i8; ERROR_BUFFER_SIZE];
    if !unsafe {
        sm_windows_encoded_play_fixture(
            endpoint_id.as_ptr(),
            codec_id(codec),
            carrier.as_ptr(),
            carrier.len(),
            &mut report,
            error.as_mut_ptr(),
            error.len(),
        )
    } {
        return Err(native_error(&error));
    }
    if report.started == 0 || report.bytes_written != carrier.len() as u64 {
        return Err("Windows HDMI encoded output 返回了不完整的播放报告".to_string());
    }
    Ok(PlaybackOutcome {
        callbacks: report.callbacks,
        bytes_written: report.bytes_written,
        actual_duration_ms: report.actual_duration_ms,
        format_restored: report.format_restored != 0,
        hog_released: report.hog_released != 0,
    })
}

fn encoded_format(
    format_id_raw: u32,
    format_id: &str,
    kind: PhysicalFormatKind,
    carrier_sample_rate: u32,
) -> EncodedPhysicalFormat {
    EncodedPhysicalFormat {
        stream_id: 0,
        format_id_raw,
        format_id: format_id.to_string(),
        format_id_hex: format!("0x{format_id_raw:08x}"),
        format_flags: 0,
        sample_rate_min: carrier_sample_rate as f64,
        sample_rate_max: carrier_sample_rate as f64,
        bytes_per_packet: 4,
        frames_per_packet: 1,
        bytes_per_frame: 4,
        channels_per_frame: 2,
        bits_per_channel: 16,
        is_current: false,
        kind,
    }
}

fn convert_stream_report(report: &NativeStreamReport) -> StreamOutcome {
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

fn codec_id(codec: EncodedAudioCodec) -> u32 {
    match codec {
        EncodedAudioCodec::Ac3 => 0,
        EncodedAudioCodec::Eac3 => 1,
        EncodedAudioCodec::DtsCore => 2,
    }
}

fn native_error(buffer: &[c_char]) -> String {
    let message = unsafe { CStr::from_ptr(buffer.as_ptr()) }
        .to_string_lossy()
        .trim()
        .to_string();
    if message.is_empty() {
        "Windows WASAPI encoded output 操作失败".to_string()
    } else {
        message
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Test-only sink: validates the real Windows encoded upmix processor
    // and PCM queue with synthetic samples. No WASAPI/HDMI device is opened.
    struct TestAc3Sink;
    impl encoded_audio_core::SurroundEncoder for TestAc3Sink {
        fn codec(&self) -> EncodedAudioCodec { EncodedAudioCodec::Ac3 }
        fn input_format(&self) -> encoded_audio_core::EncoderPcmFormat {
            encoded_audio_core::EncoderPcmFormat::default()
        }
        fn frame_samples(&self) -> usize { EncodedAudioCodec::Ac3.frame_samples() }
        fn encode(
            &mut self, _pcm: &[i32], encoded: &mut Vec<u8>,
        ) -> Result<encoded_audio_core::EncodedFrameInfo, encoded_audio_core::EncodeError> {
            encoded.clear();
            encoded.resize(2_560, 0);
            encoded[0..2].copy_from_slice(&[0x0b, 0x77]);
            encoded[4] = 36;
            encoded[5] = 8 << 3;
            Ok(encoded_audio_core::EncodedFrameInfo {
                frame_count: 1,
                frame_sizes: vec![encoded.len()],
                samples_per_frame: EncodedAudioCodec::Ac3.frame_samples(),
            })
        }
    }

    #[test]
    fn encoded_processor_hf_scene_policy_bits_ut() {
        use dsp_core::{UpmixConfig, UpmixMode};
        use encoded_audio_core::realtime::{spawn_realtime_encoder, RealtimeEncoderConfig};
        let path=std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../models/north-star-hf-44k.onnx");
        assert!(path.is_file());
        for mode in [UpmixMode::Music, UpmixMode::Cinema, UpmixMode::Ambient] {
            for pref in [false,true] {
                let mut config=UpmixConfig::preset(mode,48_000);
                config.hf_restore_enabled=pref;
                let profile=EqProfile{
                    name:"synthetic encoded test".into(),output_device_id:None,preamp_db:0.0,
                    peq_channels:vec![vec![];6],fir_channels:Vec::new(),
                    channel_names:(0..6).map(|i|i.to_string()).collect(),
                    level_trim_channels_db:vec![0.0;6],delay_channels_ms:vec![0.0;6],
                    upmix_config:Some(config),
                };
                let (writer,_reader,_worker)=spawn_realtime_encoder(
                    Box::new(TestAc3Sink),RealtimeEncoderConfig::for_codec(EncodedAudioCodec::Ac3),
                ).unwrap();
                let counters=Arc::new(CaptureCounters::default());
                let mut processor=WindowsEncodedProcessor::new_with_model_path(
                    &profile,writer,Arc::clone(&counters),Some(path.clone()),
                ).unwrap();
                let allowed=pref&&mode!=UpmixMode::Cinema;
                assert_eq!(processor.hf_stream.is_some(),allowed);
                assert!(!processor.upmixer.config().effective_hf_restore_enabled());
                assert_eq!(profile.upmix_config.unwrap().hf_restore_enabled,pref);
                let mut input=vec![0.0;4096*2];
                input[2000]=0.1; input[2001]=0.1;
                processor.process_stereo(&input);
                assert!(counters.queued_frames.load(Ordering::Relaxed)>0);
                assert_eq!(counters.dropped_frames.load(Ordering::Relaxed),0);
            }
        }
    }

    #[test]
    fn encoded_format_uses_stereo_48khz_carrier_bits_ut() {
        let format = encoded_format(0x0092, "ac3-spdif", PhysicalFormatKind::Iec60958Ac3, 48_000);
        assert_eq!(format.sample_rate_min, 48_000.0);
        assert_eq!(format.channels_per_frame, 2);
        assert_eq!(format.bytes_per_frame, 4);
    }

    #[test]
    fn eac3_format_uses_stereo_192khz_carrier_and_native_codec_id_bits_ut() {
        let format = encoded_format(
            0x0015,
            "eac3-iec61937",
            PhysicalFormatKind::EnhancedAc3,
            192_000,
        );
        assert_eq!(format.sample_rate_min, 192_000.0);
        assert_eq!(format.sample_rate_max, 192_000.0);
        assert_eq!(format.channels_per_frame, 2);
        assert_eq!(format.bytes_per_frame, 4);
        assert_eq!(codec_id(EncodedAudioCodec::Eac3), 1);
    }
}
