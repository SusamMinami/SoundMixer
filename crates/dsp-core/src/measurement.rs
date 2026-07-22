use num_complex::Complex64;
use rustfft::FftPlanner;
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct SweepConfig {
    pub sample_rate: u32,
    pub duration_seconds: f32,
    pub start_hz: f32,
    pub end_hz: f32,
    pub amplitude: f32,
}

impl Default for SweepConfig {
    fn default() -> Self {
        Self {
            sample_rate: 48_000,
            duration_seconds: 5.0,
            start_hz: 20.0,
            end_hz: 20_000.0,
            amplitude: 0.75,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MeasurementResult {
    pub sample_rate: u32,
    pub sweep_offset_samples: usize,
    pub impulse_response: Vec<f32>,
    pub frequencies_hz: Vec<f32>,
    pub magnitude_db: Vec<f32>,
}

#[derive(Debug, Error)]
pub enum MeasurementError {
    #[error("sample rate and sweep duration must be positive")]
    InvalidConfig,
    #[error("sweep end frequency must be below Nyquist")]
    FrequencyAboveNyquist,
    #[error("recording is shorter than the sweep")]
    RecordingTooShort,
}

pub fn generate_log_sweep(config: SweepConfig) -> Result<Vec<f32>, MeasurementError> {
    if config.sample_rate == 0 || config.duration_seconds <= 0.0 {
        return Err(MeasurementError::InvalidConfig);
    }
    if config.start_hz <= 0.0
        || config.end_hz <= config.start_hz
        || config.end_hz >= config.sample_rate as f32 / 2.0
    {
        return Err(MeasurementError::FrequencyAboveNyquist);
    }

    let sample_count = (config.sample_rate as f32 * config.duration_seconds).round() as usize;
    let duration = config.duration_seconds as f64;
    let start_omega = std::f64::consts::TAU * config.start_hz as f64;
    let end_omega = std::f64::consts::TAU * config.end_hz as f64;
    let log_ratio = (end_omega / start_omega).ln();
    let k = duration * start_omega / log_ratio;
    let l = duration / log_ratio;
    let fade_samples = (config.sample_rate as f32 * 0.01).round() as usize;

    Ok((0..sample_count)
        .map(|index| {
            let time = index as f64 / config.sample_rate as f64;
            let phase = k * ((time / l).exp() - 1.0);
            let fade_in = if fade_samples > 0 && index < fade_samples {
                index as f64 / fade_samples as f64
            } else {
                1.0
            };
            let remaining = sample_count.saturating_sub(index + 1);
            let fade_out = if fade_samples > 0 && remaining < fade_samples {
                remaining as f64 / fade_samples as f64
            } else {
                1.0
            };
            (phase.sin() * config.amplitude as f64 * fade_in.min(fade_out)) as f32
        })
        .collect())
}

pub fn analyze_recording(
    recording: &[f32],
    config: SweepConfig,
) -> Result<MeasurementResult, MeasurementError> {
    let sweep = generate_log_sweep(SweepConfig {
        amplitude: 1.0,
        ..config
    })?;
    if recording.len() < sweep.len() {
        return Err(MeasurementError::RecordingTooShort);
    }

    let correlation_len = (recording.len() + sweep.len()).next_power_of_two();
    let recording_fft = forward_real(recording, correlation_len);
    let sweep_fft = forward_real(&sweep, correlation_len);
    let correlation_spectrum: Vec<_> = recording_fft
        .iter()
        .zip(&sweep_fft)
        .map(|(recorded, reference)| recorded * reference.conj())
        .collect();
    let correlation = inverse_real(&correlation_spectrum);
    let max_offset = recording.len() - sweep.len();
    let sweep_offset_samples = correlation[..=max_offset]
        .iter()
        .enumerate()
        .max_by(|(_, left), (_, right)| {
            left.abs()
                .partial_cmp(&right.abs())
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .map(|(index, _)| index)
        .unwrap_or(0);

    let impulse_window_samples = (config.sample_rate as f32 * 0.5).round() as usize;
    let segment_end =
        (sweep_offset_samples + sweep.len() + impulse_window_samples).min(recording.len());
    let segment = &recording[sweep_offset_samples..segment_end];
    let deconvolution_len = (segment.len() + sweep.len() - 1).next_power_of_two();
    let segment_fft = forward_real(segment, deconvolution_len);
    let reference_fft = forward_real(&sweep, deconvolution_len);
    let maximum_reference_power = reference_fft
        .iter()
        .map(|value| value.norm_sqr())
        .fold(0.0_f64, f64::max);
    let regularization = maximum_reference_power * 1e-10;
    let transfer: Vec<_> = segment_fft
        .iter()
        .zip(&reference_fft)
        .map(|(measured, reference)| {
            measured * reference.conj() / (reference.norm_sqr() + regularization)
        })
        .collect();

    let mut impulse_response = inverse_real(&transfer);
    impulse_response.truncate(impulse_window_samples);

    let response_fft_len = impulse_response.len().next_power_of_two().max(32_768);
    let response = forward_real_f64(&impulse_response, response_fft_len);
    let maximum_frequency = (config.sample_rate as f32 / 2.0).min(20_000.0);
    let point_count = 384;
    let minimum_frequency = 20.0_f32.min(maximum_frequency);
    let frequencies_hz: Vec<f32> = (0..point_count)
        .map(|index| {
            let ratio = index as f32 / (point_count - 1) as f32;
            minimum_frequency * (maximum_frequency / minimum_frequency).powf(ratio)
        })
        .collect();
    let magnitude_db = frequencies_hz
        .iter()
        .map(|frequency| {
            let bin = (*frequency as f64 * response_fft_len as f64 / config.sample_rate as f64)
                .round() as usize;
            20.0 * (response[bin.min(response.len() - 1)].norm() + 1e-12).log10()
        })
        .map(|value| value as f32)
        .collect();

    Ok(MeasurementResult {
        sample_rate: config.sample_rate,
        sweep_offset_samples,
        impulse_response: impulse_response
            .into_iter()
            .map(|sample| sample as f32)
            .collect(),
        frequencies_hz,
        magnitude_db,
    })
}

fn forward_real(input: &[f32], len: usize) -> Vec<Complex64> {
    let values: Vec<f64> = input.iter().map(|sample| *sample as f64).collect();
    forward_real_f64(&values, len)
}

fn forward_real_f64(input: &[f64], len: usize) -> Vec<Complex64> {
    let mut buffer = vec![Complex64::new(0.0, 0.0); len];
    for (target, source) in buffer.iter_mut().zip(input) {
        target.re = *source;
    }
    FftPlanner::new().plan_fft_forward(len).process(&mut buffer);
    buffer
}

fn inverse_real(spectrum: &[Complex64]) -> Vec<f64> {
    let mut buffer = spectrum.to_vec();
    let len = buffer.len();
    FftPlanner::new().plan_fft_inverse(len).process(&mut buffer);
    buffer
        .into_iter()
        .map(|value| value.re / len as f64)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn short_config() -> SweepConfig {
        SweepConfig {
            sample_rate: 8_000,
            duration_seconds: 0.5,
            start_hz: 30.0,
            end_hz: 3_000.0,
            amplitude: 0.8,
        }
    }

    #[test]
    fn test_analyze_recording_identity_path_is_flat_bits_ut() {
        let config = short_config();
        let sweep = generate_log_sweep(config).unwrap();
        let mut recording = vec![0.0; 800];
        recording.extend(sweep);
        recording.extend(vec![0.0; 800]);

        let result = analyze_recording(&recording, config).unwrap();
        let passband: Vec<_> = result
            .frequencies_hz
            .iter()
            .zip(&result.magnitude_db)
            .filter(|(frequency, _)| **frequency >= 60.0 && **frequency <= 2_500.0)
            .map(|(_, magnitude)| *magnitude)
            .collect();
        let mean = passband.iter().sum::<f32>() / passband.len() as f32;
        let maximum_deviation = passband
            .iter()
            .map(|magnitude| (magnitude - mean).abs())
            .fold(0.0_f32, f32::max);

        assert!(maximum_deviation < 1.5, "{maximum_deviation} dB");
        assert!((result.sweep_offset_samples as isize - 800).abs() <= 1);
    }

    #[test]
    fn test_analyze_recording_keeps_post_sweep_reflection_bits_ut() {
        let config = short_config();
        let sweep = generate_log_sweep(config).unwrap();
        let reflection_delay = 400;
        let mut room_response = vec![0.0; reflection_delay + 1];
        room_response[0] = 1.0;
        room_response[reflection_delay] = 0.4;
        let rendered = fft_convolve(&sweep, &room_response);
        let mut recording = vec![0.0; 800];
        recording.extend(rendered);
        recording.extend(vec![0.0; 800]);

        let result = analyze_recording(&recording, config).unwrap();
        let direct = result.impulse_response[0].abs();
        let reflected = result.impulse_response[reflection_delay].abs();

        assert!(direct > 0.5);
        assert!((reflected / direct - 0.4).abs() < 0.05);
    }

    fn fft_convolve(left: &[f32], right: &[f32]) -> Vec<f32> {
        let output_len = left.len() + right.len() - 1;
        let fft_len = output_len.next_power_of_two();
        let left_fft = forward_real(left, fft_len);
        let right_fft = forward_real(right, fft_len);
        let product: Vec<_> = left_fft
            .iter()
            .zip(&right_fft)
            .map(|(left, right)| left * right)
            .collect();
        inverse_real(&product)
            .into_iter()
            .take(output_len)
            .map(|value| value as f32)
            .collect()
    }
}
