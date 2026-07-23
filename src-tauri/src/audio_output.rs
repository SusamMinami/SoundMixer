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
}

#[cfg(target_os = "windows")]
#[derive(Debug, Clone)]
struct WindowsOutputEndpoint {
    id: String,
    cpal_name: String,
    apo_enabled: bool,
}

pub fn list_output_devices() -> Result<Vec<AudioOutputDevice>, String> {
    let host = cpal::default_host();
    let default_name = host
        .default_output_device()
        .and_then(|device| device.name().ok());
    #[cfg(target_os = "windows")]
    let endpoints = windows_output_endpoints();
    let devices = host
        .output_devices()
        .map_err(|error| format!("无法枚举输出设备: {error}"))?
        .filter_map(|device| {
            let name = device.name().ok()?;
            let config = device.default_output_config().ok()?;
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
                name,
                sample_rate: config.sample_rate().0,
                channels: config.channels(),
                #[cfg(target_os = "windows")]
                endpoint_id: endpoint.map(|endpoint| endpoint.id.clone()),
                #[cfg(not(target_os = "windows"))]
                endpoint_id: None,
                #[cfg(target_os = "windows")]
                apo_enabled: endpoint.map(|endpoint| endpoint.apo_enabled),
                #[cfg(not(target_os = "windows"))]
                apo_enabled: None,
            })
        })
        .collect();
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

pub fn equalizer_apo_enabled(device_id: &str) -> Option<bool> {
    #[cfg(target_os = "windows")]
    {
        windows_output_endpoints()
            .into_iter()
            .find(|endpoint| endpoint.id.eq_ignore_ascii_case(device_id))
            .map(|endpoint| endpoint.apo_enabled)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = device_id;
        None
    }
}

pub fn play_mono_sweep(
    samples: Vec<f32>,
    source_sample_rate: u32,
    channel: usize,
    device_id: Option<&str>,
) -> Result<(), String> {
    let host = cpal::default_host();
    let device = if let Some(device_id) = device_id {
        let resolved_name = output_device_name(device_id).unwrap_or_else(|| device_id.to_string());
        host.output_devices()
            .map_err(|error| format!("无法枚举输出设备: {error}"))?
            .find(|device| {
                device
                    .name()
                    .map(|name| name.eq_ignore_ascii_case(&resolved_name))
                    .unwrap_or(false)
            })
            .ok_or_else(|| format!("找不到所选输出设备: {resolved_name}"))?
    } else {
        host.default_output_device()
            .ok_or_else(|| "没有可用的默认音频输出设备".to_string())?
    };
    let supported = device
        .default_output_config()
        .map_err(|error| format!("无法读取输出格式: {error}"))?;
    let output_sample_rate = supported.sample_rate().0;
    let resampled = if output_sample_rate == source_sample_rate {
        samples
    } else {
        resample_linear(&samples, source_sample_rate, output_sample_rate)
    };
    let stream_config = supported.config();
    let channels = stream_config.channels as usize;
    let selected_channel = channel.min(channels.saturating_sub(1));
    let progress = Arc::new(AtomicUsize::new(0));
    let samples = Arc::new(resampled);
    let stream_error = Arc::new(Mutex::new(None));

    let stream = match supported.sample_format() {
        cpal::SampleFormat::I8 => build_stream::<i8>(
            &device,
            &stream_config,
            samples.clone(),
            progress.clone(),
            stream_error.clone(),
            channels,
            selected_channel,
        ),
        cpal::SampleFormat::F32 => build_stream::<f32>(
            &device,
            &stream_config,
            samples.clone(),
            progress.clone(),
            stream_error.clone(),
            channels,
            selected_channel,
        ),
        cpal::SampleFormat::F64 => build_stream::<f64>(
            &device,
            &stream_config,
            samples.clone(),
            progress.clone(),
            stream_error.clone(),
            channels,
            selected_channel,
        ),
        cpal::SampleFormat::I16 => build_stream::<i16>(
            &device,
            &stream_config,
            samples.clone(),
            progress.clone(),
            stream_error.clone(),
            channels,
            selected_channel,
        ),
        cpal::SampleFormat::I24 => build_stream::<I24>(
            &device,
            &stream_config,
            samples.clone(),
            progress.clone(),
            stream_error.clone(),
            channels,
            selected_channel,
        ),
        cpal::SampleFormat::I32 => build_stream::<i32>(
            &device,
            &stream_config,
            samples.clone(),
            progress.clone(),
            stream_error.clone(),
            channels,
            selected_channel,
        ),
        cpal::SampleFormat::I64 => build_stream::<i64>(
            &device,
            &stream_config,
            samples.clone(),
            progress.clone(),
            stream_error.clone(),
            channels,
            selected_channel,
        ),
        cpal::SampleFormat::U8 => build_stream::<u8>(
            &device,
            &stream_config,
            samples.clone(),
            progress.clone(),
            stream_error.clone(),
            channels,
            selected_channel,
        ),
        cpal::SampleFormat::U16 => build_stream::<u16>(
            &device,
            &stream_config,
            samples.clone(),
            progress.clone(),
            stream_error.clone(),
            channels,
            selected_channel,
        ),
        cpal::SampleFormat::U32 => build_stream::<u32>(
            &device,
            &stream_config,
            samples.clone(),
            progress.clone(),
            stream_error.clone(),
            channels,
            selected_channel,
        ),
        cpal::SampleFormat::U64 => build_stream::<u64>(
            &device,
            &stream_config,
            samples.clone(),
            progress.clone(),
            stream_error.clone(),
            channels,
            selected_channel,
        ),
        format => return Err(format!("暂不支持输出采样格式: {format:?}")),
    }?;

    stream
        .play()
        .map_err(|error| format!("无法开始播放扫频: {error}"))?;
    let started_at = Instant::now();
    let timeout = Duration::from_secs_f64(samples.len() as f64 / output_sample_rate as f64 + 3.0);
    while progress.load(Ordering::Acquire) < samples.len() {
        if let Some(error) = stream_error
            .lock()
            .ok()
            .and_then(|guard| guard.as_ref().cloned())
        {
            return Err(error);
        }
        if started_at.elapsed() > timeout {
            return Err("扫频播放超时，请检查所选输出设备是否仍然连接".to_string());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    std::thread::sleep(Duration::from_millis(150));
    drop(stream);
    Ok(())
}

fn build_stream<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    samples: Arc<Vec<f32>>,
    progress: Arc<AtomicUsize>,
    stream_error: Arc<Mutex<Option<String>>>,
    channels: usize,
    selected_channel: usize,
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
                    let sample = samples.get(index).copied().unwrap_or(0.0);
                    for (channel_index, output_sample) in frame.iter_mut().enumerate() {
                        let value = if channel_index == selected_channel {
                            sample
                        } else {
                            0.0
                        };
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
    const DEVICE_STATE_ACTIVE: u32 = 1;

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
            let cpal_name = format!("{endpoint_name} ({interface_name})");
            let apo_enabled = apo_devices
                .as_ref()
                .and_then(|devices| devices.open_subkey_with_flags(&id, KEY_READ).ok())
                .is_some();
            Some(WindowsOutputEndpoint {
                id,
                cpal_name,
                apo_enabled,
            })
        })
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
