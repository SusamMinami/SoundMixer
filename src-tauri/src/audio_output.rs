use crate::diagnostic_log::{self, Details, Operation};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SizedSample, I24};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc, Mutex,
};
use std::time::{Duration, Instant};

#[cfg(target_os = "windows")]
use winreg::{
    enums::{HKEY_LOCAL_MACHINE, KEY_READ},
    RegKey,
};

#[derive(Debug, Clone, serde::Serialize)]
pub struct AudioOutputDevice {
    pub id: String,
    pub name: String,
    pub is_default: bool,
    pub sample_rate: u32,
    pub channels: u16,
    pub endpoint_id: Option<String>,
    pub apo_enabled: Option<bool>,
    pub is_hdmi: bool,
    /// True when the Windows endpoint is exposed by a USB audio device.
    pub is_usb: bool,
    pub speaker_mask: Option<u32>,
    pub speaker_positions: Vec<String>,
}

#[cfg(target_os = "windows")]
#[derive(Debug, Clone)]
struct WindowsOutputEndpoint {
    id: String,
    cpal_name: String,
    apo_enabled: bool,
    is_hdmi: bool,
    is_usb: bool,
    speaker_mask: Option<u32>,
}

#[cfg(target_os = "macos")]
fn macos_output_is_hdmi(name: &str) -> bool {
    unsafe extern "C" {
        fn sm_output_is_hdmi(name: *const std::ffi::c_char) -> bool;
    }
    // Core Audio resolves the name synchronously and does not retain it.
    std::ffi::CString::new(name).is_ok_and(|name| unsafe { sm_output_is_hdmi(name.as_ptr()) })
}

pub fn list_output_devices() -> Result<Vec<AudioOutputDevice>, String> {
    let host = cpal::default_host();
    let default_name = host
        .default_output_device()
        .and_then(|device| device.name().ok());
    #[cfg(target_os = "windows")]
    let endpoints = windows_output_endpoints();
    // On macOS CPAL's output_devices and default_output_config both
    // instantiate AudioUnits. A stalled device can block the entire UI.
    #[cfg(target_os = "macos")]
    let candidates = host.devices();
    #[cfg(not(target_os = "macos"))]
    let candidates = host.output_devices();
    let devices: Vec<AudioOutputDevice> = candidates
        .map_err(|error| format!("无法枚举输出设备: {error}"))?
        .filter_map(|device| {
            let name = device.name().ok()?;
            #[cfg(target_os = "macos")]
            let (sample_rate, channels) = crate::macos_process_tap::output_format(&name)?;
            #[cfg(not(target_os = "macos"))]
            let (sample_rate, channels) = {
                let config = device.default_output_config().ok()?;
                (config.sample_rate().0, config.channels())
            };
            #[cfg(target_os = "windows")]
            let endpoint = endpoints
                .iter()
                .find(|endpoint| endpoint.cpal_name.eq_ignore_ascii_case(&name));
            Some(AudioOutputDevice {
                #[cfg(target_os = "windows")]
                id: endpoint
                    .map(|endpoint| endpoint.id.clone())
                    .unwrap_or_else(|| name.clone()),
                #[cfg(not(target_os = "windows"))]
                id: name.clone(),
                is_default: default_name.as_deref() == Some(name.as_str()),
                #[cfg(target_os = "macos")]
                is_hdmi: macos_output_is_hdmi(&name),
                name,
                sample_rate,
                channels,
                #[cfg(target_os = "windows")]
                endpoint_id: endpoint.map(|endpoint| endpoint.id.clone()),
                #[cfg(not(target_os = "windows"))]
                endpoint_id: None,
                #[cfg(target_os = "windows")]
                apo_enabled: endpoint.map(|endpoint| endpoint.apo_enabled),
                #[cfg(not(target_os = "windows"))]
                apo_enabled: None,
                #[cfg(target_os = "windows")]
                is_hdmi: endpoint.map(|endpoint| endpoint.is_hdmi).unwrap_or(false),
                #[cfg(not(any(target_os = "windows", target_os = "macos")))]
                is_hdmi: false,
                #[cfg(target_os = "windows")]
                is_usb: endpoint.map(|endpoint| endpoint.is_usb).unwrap_or(false),
                #[cfg(not(target_os = "windows"))]
                is_usb: false,
                #[cfg(target_os = "windows")]
                speaker_mask: endpoint.and_then(|endpoint| endpoint.speaker_mask),
                #[cfg(not(target_os = "windows"))]
                speaker_mask: None,
                #[cfg(target_os = "windows")]
                speaker_positions: endpoint
                    .and_then(|endpoint| endpoint.speaker_mask)
                    .map(speaker_positions)
                    .unwrap_or_default(),
                #[cfg(not(target_os = "windows"))]
                speaker_positions: Vec::new(),
            })
        })
        .collect();
    for device in &devices {
        diagnostic_log::record(
            "output_device",
            "enumerated",
            Details {
                selected_device: diagnostic_log::device_alias(Some(&device.id)),
                actual_device: diagnostic_log::device_alias(Some(&device.name)),
                output_channels: Some(usize::from(device.channels)),
                output_sample_rate: Some(device.sample_rate),
                host: Some(host.id().name()),
                is_default: Some(device.is_default),
                is_hdmi: Some(device.is_hdmi),
                is_usb: Some(device.is_usb),
                apo_enabled: device.apo_enabled,
                speaker_mask: device.speaker_mask,
                ..Details::default()
            },
        );
    }
    Ok(devices)
}

pub fn output_device_name(device_id: &str) -> Option<String> {
    #[cfg(target_os = "windows")]
    {
        windows_output_endpoints()
            .into_iter()
            .find(|endpoint| endpoint.id.eq_ignore_ascii_case(device_id))
            .map(|endpoint| endpoint.cpal_name)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = device_id;
        None
    }
}

#[cfg(target_os = "windows")]
pub fn output_device_channel_count(device_id: &str) -> Option<usize> {
    list_output_devices()
        .ok()?
        .into_iter()
        .find(|device| device.id.eq_ignore_ascii_case(device_id))
        .map(|device| device.channels as usize)
}

#[cfg(target_os = "windows")]
pub fn equalizer_apo_enabled(device_id: &str) -> Option<bool> {
    windows_output_endpoints()
        .into_iter()
        .find(|endpoint| endpoint.id.eq_ignore_ascii_case(device_id))
        .map(|endpoint| endpoint.apo_enabled)
}

pub fn play_mono_sweep(
    samples: Vec<f32>,
    source_sample_rate: u32,
    channel: usize,
    expected_channels: usize,
    device_id: Option<&str>,
) -> Result<(), String> {
    play_signal(
        samples,
        source_sample_rate,
        OutputRouting::Channel {
            selected: channel,
            expected: expected_channels,
        },
        device_id,
    )
}

pub fn play_stereo_sweep(
    samples: Vec<f32>,
    source_sample_rate: u32,
    device_id: Option<&str>,
) -> Result<(), String> {
    play_signal(
        samples,
        source_sample_rate,
        OutputRouting::StereoPair,
        device_id,
    )
}

pub fn play_calibration_noise(device_id: Option<&str>) -> Result<(), String> {
    const SAMPLE_RATE: u32 = 48_000;
    play_signal(
        generate_level_calibration_noise(SAMPLE_RATE, 3.0)?,
        SAMPLE_RATE,
        OutputRouting::StereoPair,
        device_id,
    )
}

const LEVEL_CALIBRATION_TARGET_RMS_DBFS: f32 = -18.0;
const LEVEL_CALIBRATION_PEAK_LIMIT_DBFS: f32 = -6.0;

fn generate_level_calibration_noise(
    sample_rate: u32,
    duration_seconds: f32,
) -> Result<Vec<f32>, String> {
    let mut samples = dsp_core::generate_pink_noise(sample_rate, duration_seconds)
        .map_err(|error| error.to_string())?;
    let rms = (samples.iter().map(|sample| sample * sample).sum::<f32>()
        / samples.len().max(1) as f32)
        .sqrt();
    let peak = samples.iter().copied().map(f32::abs).fold(0.0, f32::max);
    if rms <= 1e-8 || peak <= 1e-8 {
        return Err("无法生成有效的音量校准粉红噪声".to_string());
    }
    let target_rms = 10.0_f32.powf(LEVEL_CALIBRATION_TARGET_RMS_DBFS / 20.0);
    let peak_limit = 10.0_f32.powf(LEVEL_CALIBRATION_PEAK_LIMIT_DBFS / 20.0);
    let gain = (target_rms / rms).min(peak_limit / peak);
    samples.iter_mut().for_each(|sample| *sample *= gain);
    Ok(samples)
}

pub fn play_channel_verification_tone(
    channel: usize,
    expected_channels: usize,
    device_id: Option<&str>,
) -> Result<(), String> {
    const SAMPLE_RATE: u32 = 48_000;
    play_signal(
        generate_channel_verification_tone(SAMPLE_RATE),
        SAMPLE_RATE,
        OutputRouting::Channel {
            selected: channel,
            expected: expected_channels,
        },
        device_id,
    )
}

pub fn play_room_scan_noise(
    duration_seconds: f32,
    channel: usize,
    expected_channels: usize,
    device_id: Option<&str>,
) -> Result<(), String> {
    const SAMPLE_RATE: u32 = 48_000;
    if !(8.0..=30.0).contains(&duration_seconds) {
        return Err("全屋扫描噪声时长必须在 8 至 30 秒之间".to_string());
    }
    play_signal(
        dsp_core::generate_pink_noise(SAMPLE_RATE, duration_seconds)
            .map_err(|error| error.to_string())?,
        SAMPLE_RATE,
        OutputRouting::Channel {
            selected: channel,
            expected: expected_channels,
        },
        device_id,
    )
}

pub fn play_distance_test(
    plan: &dsp_core::DistanceTestPlan,
    device_id: Option<&str>,
) -> Result<(), String> {
    play_signal(
        dsp_core::render_distance_test(plan).map_err(|error| error.to_string())?,
        plan.sample_rate,
        OutputRouting::Interleaved(plan.channel_count),
        device_id,
    )
}

#[derive(Clone, Copy)]
enum OutputRouting {
    Channel { selected: usize, expected: usize },
    StereoPair,
    Interleaved(usize),
}

impl OutputRouting {
    fn source_channels(self) -> usize {
        match self {
            Self::Channel { .. } | Self::StereoPair => 1,
            Self::Interleaved(channels) => channels,
        }
    }
}

fn play_signal(
    samples: Vec<f32>,
    source_sample_rate: u32,
    routing: OutputRouting,
    device_id: Option<&str>,
) -> Result<(), String> {
    let (route, channel, expected_channels) = match routing {
        OutputRouting::Channel { selected, expected } => {
            ("single_channel", Some(selected), Some(expected))
        }
        OutputRouting::StereoPair => ("stereo_pair", None, Some(2)),
        OutputRouting::Interleaved(channels) => ("interleaved", None, Some(channels)),
    };
    let mut operation = Operation::begin(
        "pcm_test_playback",
        Details {
            route: Some(route),
            channel,
            expected_channels,
            source_channels: Some(routing.source_channels()),
            source_sample_rate: Some(source_sample_rate),
            sample_count: Some(samples.len()),
            selected_device: diagnostic_log::device_alias(device_id),
            ..Details::default()
        },
    );
    operation.stage("resolve_device");
    let host = cpal::default_host();
    let device_id = device_id
        .filter(|id| !id.trim().is_empty())
        .ok_or_else(|| "请明确选择测试输出设备；不能使用系统默认设备代替。".to_string())?;
    let resolved_name = output_device_name(device_id).unwrap_or_else(|| device_id.to_string());
    let mut matching = host
        .output_devices()
        .map_err(|error| format!("无法枚举输出设备: {error}"))?
        .filter(|device| {
            device
                .name()
                .map(|name| name.eq_ignore_ascii_case(&resolved_name))
                .unwrap_or(false)
        });
    let device = matching
        .next()
        .ok_or_else(|| format!("找不到所选输出设备: {resolved_name}"))?;
    if matching.next().is_some() {
        return Err(format!(
            "存在多个同名输出设备，无法唯一定位测试端点: {resolved_name}"
        ));
    }
    operation.stage("read_output_format");
    let supported = device
        .default_output_config()
        .map_err(|error| format!("无法读取输出格式: {error}"))?;
    let output_sample_rate = supported.sample_rate().0;
    let stream_config = supported.config();
    let channels = stream_config.channels as usize;
    let sample_format = match supported.sample_format() {
        cpal::SampleFormat::I8 => "i8",
        cpal::SampleFormat::I16 => "i16",
        cpal::SampleFormat::I24 => "i24",
        cpal::SampleFormat::I32 => "i32",
        cpal::SampleFormat::I64 => "i64",
        cpal::SampleFormat::U8 => "u8",
        cpal::SampleFormat::U16 => "u16",
        cpal::SampleFormat::U32 => "u32",
        cpal::SampleFormat::U64 => "u64",
        cpal::SampleFormat::F32 => "f32",
        cpal::SampleFormat::F64 => "f64",
        _ => "unsupported",
    };
    operation.config(Details {
        output_channels: Some(channels),
        output_sample_rate: Some(output_sample_rate),
        actual_device: diagnostic_log::device_alias(device.name().ok().as_deref()),
        sample_format: Some(sample_format),
        host: Some(host.id().name()),
        ..Details::default()
    });
    operation.stage("validate_route");
    if let OutputRouting::Channel { selected, expected } = routing {
        crate::speaker_test_policy::validate_layout(selected, expected, channels)?;
    }
    let source_channels = routing.source_channels();
    if source_channels == 0 || !samples.len().is_multiple_of(source_channels) {
        return Err("测试信号的声道数据无效".to_string());
    }
    if matches!(routing, OutputRouting::Interleaved(_)) && source_channels != channels {
        return Err(format!(
            "距离测试需要 {source_channels} 声道输出，但设备当前为 {channels} 声道"
        ));
    }
    operation.stage("resample");
    let resampled = if output_sample_rate == source_sample_rate {
        samples
    } else if source_channels > 1 {
        resample_interleaved_linear(
            &samples,
            source_channels,
            source_sample_rate,
            output_sample_rate,
        )
    } else {
        resample_linear(&samples, source_sample_rate, output_sample_rate)
    };
    let total_frames = resampled.len() / source_channels;
    let progress = Arc::new(AtomicUsize::new(0));
    let samples = Arc::new(resampled);
    let stream_error = Arc::new(Mutex::new(None));

    operation.stage("create_stream");
    let stream = match supported.sample_format() {
        cpal::SampleFormat::I8 => build_stream::<i8>(
            &device,
            &stream_config,
            samples.clone(),
            progress.clone(),
            stream_error.clone(),
            channels,
            routing,
        ),
        cpal::SampleFormat::F32 => build_stream::<f32>(
            &device,
            &stream_config,
            samples.clone(),
            progress.clone(),
            stream_error.clone(),
            channels,
            routing,
        ),
        cpal::SampleFormat::F64 => build_stream::<f64>(
            &device,
            &stream_config,
            samples.clone(),
            progress.clone(),
            stream_error.clone(),
            channels,
            routing,
        ),
        cpal::SampleFormat::I16 => build_stream::<i16>(
            &device,
            &stream_config,
            samples.clone(),
            progress.clone(),
            stream_error.clone(),
            channels,
            routing,
        ),
        cpal::SampleFormat::I24 => build_stream::<I24>(
            &device,
            &stream_config,
            samples.clone(),
            progress.clone(),
            stream_error.clone(),
            channels,
            routing,
        ),
        cpal::SampleFormat::I32 => build_stream::<i32>(
            &device,
            &stream_config,
            samples.clone(),
            progress.clone(),
            stream_error.clone(),
            channels,
            routing,
        ),
        cpal::SampleFormat::I64 => build_stream::<i64>(
            &device,
            &stream_config,
            samples.clone(),
            progress.clone(),
            stream_error.clone(),
            channels,
            routing,
        ),
        cpal::SampleFormat::U8 => build_stream::<u8>(
            &device,
            &stream_config,
            samples.clone(),
            progress.clone(),
            stream_error.clone(),
            channels,
            routing,
        ),
        cpal::SampleFormat::U16 => build_stream::<u16>(
            &device,
            &stream_config,
            samples.clone(),
            progress.clone(),
            stream_error.clone(),
            channels,
            routing,
        ),
        cpal::SampleFormat::U32 => build_stream::<u32>(
            &device,
            &stream_config,
            samples.clone(),
            progress.clone(),
            stream_error.clone(),
            channels,
            routing,
        ),
        cpal::SampleFormat::U64 => build_stream::<u64>(
            &device,
            &stream_config,
            samples.clone(),
            progress.clone(),
            stream_error.clone(),
            channels,
            routing,
        ),
        format => return Err(format!("暂不支持输出采样格式: {format:?}")),
    }?;

    operation.stage("start_stream");
    stream
        .play()
        .map_err(|error| format!("无法开始播放测试信号: {error}"))?;
    let started_at = Instant::now();
    let timeout = Duration::from_secs_f64(total_frames as f64 / output_sample_rate as f64 + 3.0);
    operation.stage("playback");
    operation.running(total_frames);
    while progress.load(Ordering::Acquire) < total_frames {
        if let Some(error) = stream_error
            .lock()
            .ok()
            .and_then(|guard| guard.as_ref().cloned())
        {
            operation.stage("stream_callback_error");
            return Err(error);
        }
        if started_at.elapsed() > timeout {
            operation.stage("playback_timeout");
            return Err("测试信号播放超时，请检查所选输出设备是否仍然连接".to_string());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    std::thread::sleep(Duration::from_millis(150));
    drop(stream);
    operation.stage("playback_finished");
    operation.finish(true);
    Ok(())
}

fn sample_for_routing(
    samples: &[f32],
    frame: usize,
    channel: usize,
    routing: OutputRouting,
) -> f32 {
    match routing {
        OutputRouting::Channel { selected, .. } if channel == selected => {
            samples.get(frame).copied().unwrap_or(0.0)
        }
        OutputRouting::StereoPair if channel < 2 => samples.get(frame).copied().unwrap_or(0.0),
        OutputRouting::Interleaved(source_channels) => samples
            .get(frame * source_channels + channel)
            .copied()
            .unwrap_or(0.0),
        _ => 0.0,
    }
}

fn build_stream<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    samples: Arc<Vec<f32>>,
    progress: Arc<AtomicUsize>,
    stream_error: Arc<Mutex<Option<String>>>,
    channels: usize,
    routing: OutputRouting,
) -> Result<cpal::Stream, String>
where
    T: SizedSample + FromSample<f32>,
{
    device
        .build_output_stream(
            config,
            move |output: &mut [T], _| {
                for frame in output.chunks_mut(channels) {
                    let index = progress.fetch_add(1, Ordering::AcqRel);
                    for (channel_index, output_sample) in frame.iter_mut().enumerate() {
                        let value = sample_for_routing(&samples, index, channel_index, routing);
                        *output_sample = T::from_sample(value);
                    }
                }
            },
            move |error| {
                if let Ok(mut current) = stream_error.lock() {
                    if current.is_none() {
                        *current = Some(format!("音频输出设备在播放期间发生错误: {error}"));
                    }
                }
            },
            None,
        )
        .map_err(|error| format!("无法创建音频输出流: {error}"))
}

#[cfg(target_os = "windows")]
fn windows_output_endpoints() -> Vec<WindowsOutputEndpoint> {
    const RENDER_PATH: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\MMDevices\Audio\Render";
    const APO_PATH: &str = r"SOFTWARE\EqualizerAPO\Child APOs";
    const ENDPOINT_NAME: &str = "{a45c254e-df1c-4efd-8020-67d146a850e0},2";
    const INTERFACE_NAME: &str = "{b3f8fa53-0004-438e-9003-51a46e139bfc},6";
    const FORM_FACTOR: &str = "{1da5d803-d492-4edd-8c23-e0c0ffee7f0e},0";
    const DEVICE_STATE_ACTIVE: u32 = 1;
    const DIGITAL_AUDIO_DISPLAY_DEVICE: u32 = 9;

    let local_machine = RegKey::predef(HKEY_LOCAL_MACHINE);
    let Ok(render) = local_machine.open_subkey_with_flags(RENDER_PATH, KEY_READ) else {
        return Vec::new();
    };
    let apo_devices = local_machine
        .open_subkey_with_flags(APO_PATH, KEY_READ)
        .ok();

    render
        .enum_keys()
        .filter_map(Result::ok)
        .filter_map(|id| {
            let endpoint = render.open_subkey_with_flags(&id, KEY_READ).ok()?;
            let state: u32 = endpoint.get_value("DeviceState").ok()?;
            if state != DEVICE_STATE_ACTIVE {
                return None;
            }
            let properties = endpoint
                .open_subkey_with_flags("Properties", KEY_READ)
                .ok()?;
            let endpoint_name: String = properties.get_value(ENDPOINT_NAME).ok()?;
            let interface_name: String = properties.get_value(INTERFACE_NAME).ok()?;
            let endpoint_label = format!("{endpoint_name} {interface_name}").to_lowercase();
            let is_usb = endpoint_label.contains("usb");
            let cpal_name = format!("{endpoint_name} ({interface_name})");
            let apo_enabled = apo_devices
                .as_ref()
                .and_then(|devices| devices.open_subkey_with_flags(&id, KEY_READ).ok())
                .is_some();
            let form_factor: Option<u32> = properties.get_value(FORM_FACTOR).ok();
            Some(WindowsOutputEndpoint {
                id,
                cpal_name,
                apo_enabled,
                is_hdmi: form_factor == Some(DIGITAL_AUDIO_DISPLAY_DEVICE),
                is_usb,
                speaker_mask: read_speaker_mask(&properties),
            })
        })
        .collect()
}

#[cfg(target_os = "windows")]
fn read_speaker_mask(properties: &RegKey) -> Option<u32> {
    const PHYSICAL_SPEAKERS: &str = "{1da5d803-d492-4edd-8c23-e0c0ffee7f0e},3";
    const DEVICE_FORMAT: &str = "{f19f064d-082c-4e27-bc73-6882a1bb8e4c},0";

    properties
        .get_value(PHYSICAL_SPEAKERS)
        .ok()
        .filter(|mask: &u32| *mask != 0)
        .or_else(|| {
            let format = properties.get_raw_value(DEVICE_FORMAT).ok()?;
            wave_format_speaker_mask(&format.bytes)
        })
}

#[cfg(target_os = "windows")]
fn wave_format_speaker_mask(bytes: &[u8]) -> Option<u32> {
    const WAVE_FORMAT_EXTENSIBLE: [u8; 2] = [0xfe, 0xff];
    bytes
        .windows(2)
        .position(|pair| pair == WAVE_FORMAT_EXTENSIBLE)
        .and_then(|offset| {
            let format = bytes.get(offset..)?;
            if format.len() < 24 {
                return None;
            }
            let extension_size = u16::from_le_bytes([format[16], format[17]]);
            if extension_size < 22 {
                return None;
            }
            let mask = u32::from_le_bytes([format[20], format[21], format[22], format[23]]);
            (mask != 0).then_some(mask)
        })
}

#[cfg(target_os = "windows")]
fn speaker_positions(mask: u32) -> Vec<String> {
    [
        (0x1, "FL"),
        (0x2, "FR"),
        (0x4, "FC"),
        (0x8, "LFE"),
        (0x10, "BL"),
        (0x20, "BR"),
        (0x40, "FLC"),
        (0x80, "FRC"),
        (0x100, "BC"),
        (0x200, "SL"),
        (0x400, "SR"),
    ]
    .into_iter()
    .filter(|(bit, _)| mask & bit != 0)
    .map(|(_, label)| label.to_string())
    .collect()
}

fn resample_linear(samples: &[f32], source_rate: u32, target_rate: u32) -> Vec<f32> {
    if samples.is_empty() || source_rate == target_rate {
        return samples.to_vec();
    }
    let output_len =
        (samples.len() as f64 * target_rate as f64 / source_rate as f64).round() as usize;
    (0..output_len)
        .map(|index| {
            let source_position = index as f64 * source_rate as f64 / target_rate as f64;
            let lower = source_position.floor() as usize;
            let upper = (lower + 1).min(samples.len() - 1);
            let fraction = (source_position - lower as f64) as f32;
            samples[lower] * (1.0 - fraction) + samples[upper] * fraction
        })
        .collect()
}

fn generate_channel_verification_tone(sample_rate: u32) -> Vec<f32> {
    const FREQUENCY_HZ: f32 = 660.0;
    const PULSE_SECONDS: f32 = 0.18;
    const GAP_SECONDS: f32 = 0.12;
    const REPEATS: usize = 3;
    let pulse_frames = (sample_rate as f32 * PULSE_SECONDS).round() as usize;
    let gap_frames = (sample_rate as f32 * GAP_SECONDS).round() as usize;
    let fade_frames = (sample_rate as f32 * 0.012).round() as usize;
    let total_frames = REPEATS * pulse_frames + (REPEATS - 1) * gap_frames;
    let mut output = vec![0.0; total_frames];
    for repeat in 0..REPEATS {
        let start = repeat * (pulse_frames + gap_frames);
        for frame in 0..pulse_frames {
            let fade_in = frame.min(fade_frames) as f32 / fade_frames.max(1) as f32;
            let fade_out = pulse_frames.saturating_sub(frame + 1).min(fade_frames) as f32
                / fade_frames.max(1) as f32;
            let phase = std::f32::consts::TAU * FREQUENCY_HZ * frame as f32 / sample_rate as f32;
            output[start + frame] =
                phase.sin() * dsp_core::SAFE_MEASUREMENT_PEAK * fade_in.min(fade_out);
        }
    }
    output
}

fn resample_interleaved_linear(
    samples: &[f32],
    channels: usize,
    source_rate: u32,
    target_rate: u32,
) -> Vec<f32> {
    if samples.is_empty() || channels == 0 || !samples.len().is_multiple_of(channels) {
        return Vec::new();
    }
    if source_rate == target_rate {
        return samples.to_vec();
    }
    let input_frames = samples.len() / channels;
    let output_frames =
        (input_frames as f64 * target_rate as f64 / source_rate as f64).round() as usize;
    let mut output = Vec::with_capacity(output_frames * channels);
    for output_frame in 0..output_frames {
        let source_position = output_frame as f64 * source_rate as f64 / target_rate as f64;
        let lower = (source_position.floor() as usize).min(input_frames - 1);
        let upper = (lower + 1).min(input_frames - 1);
        let fraction = (source_position - lower as f64) as f32;
        for channel in 0..channels {
            let lower_sample = samples[lower * channels + channel];
            let upper_sample = samples[upper * channels + channel];
            output.push(lower_sample * (1.0 - fraction) + upper_sample * fraction);
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calibration_noise_matches_program_reference_and_fades_bits_ut() {
        let samples = generate_level_calibration_noise(48_000, 3.0).unwrap();
        let peak = samples.iter().copied().map(f32::abs).fold(0.0, f32::max);
        let rms = (samples.iter().map(|sample| sample * sample).sum::<f32>()
            / samples.len() as f32)
            .sqrt();
        let peak_dbfs = 20.0 * peak.log10();
        let rms_dbfs = 20.0 * rms.log10();

        assert_eq!(samples.len(), 144_000);
        assert_eq!(samples[0], 0.0);
        assert_eq!(*samples.last().unwrap(), 0.0);
        assert!(peak_dbfs <= LEVEL_CALIBRATION_PEAK_LIMIT_DBFS + 0.01);
        assert!((-19.0..=-18.0).contains(&rms_dbfs), "{rms_dbfs} dBFS");
        assert!(samples.iter().all(|sample| sample.is_finite()));
    }

    #[test]
    fn interleaved_resampling_preserves_channel_separation_bits_ut() {
        let samples = vec![1.0, 0.0, 0.0, 1.0];
        let resampled = resample_interleaved_linear(&samples, 2, 2, 4);

        assert_eq!(resampled.len(), 8);
        assert_eq!(&resampled[..2], &[1.0, 0.0]);
        assert_eq!(&resampled[6..], &[0.0, 1.0]);
        assert!(resampled
            .chunks_exact(2)
            .all(|frame| (frame[0] + frame[1] - 1.0).abs() < 1e-6));
    }

    #[test]
    fn discrete_routing_keeps_every_other_pcm_lane_silent_bits_ut() {
        let mono = [0.125, -0.25, 0.0];
        for channels in [2, 4, 5, 6] {
            for selected in 0..channels {
                for frame in 0..=mono.len() {
                    for channel in 0..channels {
                        assert_eq!(
                            sample_for_routing(
                                &mono,
                                frame,
                                channel,
                                OutputRouting::Channel {
                                    selected,
                                    expected: channels,
                                }
                            ),
                            if channel == selected {
                                mono.get(frame).copied().unwrap_or(0.0)
                            } else {
                                0.0
                            },
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn intentional_stereo_pair_and_interleaved_patterns_unchanged_bits_ut() {
        let mono = [0.125, -0.25];
        let stereo: Vec<_> = (0..4)
            .map(|c| sample_for_routing(&mono, 1, c, OutputRouting::StereoPair))
            .collect();
        assert_eq!(stereo, [-0.25, -0.25, 0.0, 0.0]);
        let interleaved: Vec<_> = (0..2)
            .map(|c| sample_for_routing(&mono, 0, c, OutputRouting::Interleaved(2)))
            .collect();
        assert_eq!(interleaved, mono);
    }

    #[test]
    fn channel_verification_tone_is_short_faded_and_safe_bits_ut() {
        let samples = generate_channel_verification_tone(48_000);
        let peak = samples.iter().copied().map(f32::abs).fold(0.0, f32::max);

        assert_eq!(samples[0], 0.0);
        assert_eq!(*samples.last().unwrap(), 0.0);
        assert!(samples.len() < 48_000);
        assert!(peak <= dsp_core::SAFE_MEASUREMENT_PEAK + 0.001);
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn wave_format_mask_preserves_windows_channel_order_bits_ut() {
        let mut serialized = vec![0x41, 0, 0, 0, 1, 0, 0, 0];
        serialized.extend_from_slice(&[
            0xfe, 0xff, 6, 0, 0x80, 0xbb, 0, 0, 0, 0xca, 8, 0, 18, 0, 24, 0, 22, 0, 24, 0, 0x3f, 0,
            0, 0,
        ]);

        assert_eq!(wave_format_speaker_mask(&serialized), Some(0x3f));
        assert_eq!(
            speaker_positions(0x3f),
            ["FL", "FR", "FC", "LFE", "BL", "BR"]
        );
    }
}
