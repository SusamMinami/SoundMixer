use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SizedSample};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};
use std::time::Duration;

#[derive(Debug, Clone, serde::Serialize)]
pub struct AudioOutputDevice {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

pub fn list_output_devices() -> Result<Vec<AudioOutputDevice>, String> {
    let host = cpal::default_host();
    let default_name = host
        .default_output_device()
        .and_then(|device| device.name().ok());
    let devices = host
        .output_devices()
        .map_err(|error| format!("无法枚举输出设备: {error}"))?
        .filter_map(|device| device.name().ok())
        .map(|name| AudioOutputDevice {
            id: name.clone(),
            is_default: default_name.as_deref() == Some(name.as_str()),
            name,
        })
        .collect();
    Ok(devices)
}

pub fn play_mono_sweep(
    samples: Vec<f32>,
    source_sample_rate: u32,
    channel: usize,
    device_id: Option<&str>,
) -> Result<(), String> {
    let host = cpal::default_host();
    let device = if let Some(device_id) = device_id {
        host.output_devices()
            .map_err(|error| format!("无法枚举输出设备: {error}"))?
            .find(|device| device.name().ok().as_deref() == Some(device_id))
            .ok_or_else(|| format!("找不到所选输出设备: {device_id}"))?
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

    let stream = match supported.sample_format() {
        cpal::SampleFormat::F32 => build_stream::<f32>(
            &device,
            &stream_config,
            samples.clone(),
            progress.clone(),
            channels,
            selected_channel,
        ),
        cpal::SampleFormat::I16 => build_stream::<i16>(
            &device,
            &stream_config,
            samples.clone(),
            progress.clone(),
            channels,
            selected_channel,
        ),
        cpal::SampleFormat::U16 => build_stream::<u16>(
            &device,
            &stream_config,
            samples.clone(),
            progress.clone(),
            channels,
            selected_channel,
        ),
        format => return Err(format!("暂不支持输出采样格式: {format:?}")),
    }?;

    stream
        .play()
        .map_err(|error| format!("无法开始播放扫频: {error}"))?;
    while progress.load(Ordering::Acquire) < samples.len() {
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
            |error| eprintln!("音频输出流错误: {error}"),
            None,
        )
        .map_err(|error| format!("无法创建音频输出流: {error}"))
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
