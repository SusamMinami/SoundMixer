use num_complex::Complex64;
use rustfft::FftPlanner;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Shared digital peak for calibration signals, about -14 dBFS.
///
/// This is deliberately below the recording-side clipping guard while leaving
/// more usable SNR than the previous -20 dBFS reference. It is not an SPL
/// calibration and must still be checked against the ambient-noise baseline.
pub const SAFE_MEASUREMENT_PEAK: f32 = 0.2;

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
            amplitude: SAFE_MEASUREMENT_PEAK,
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
    /// Linear reconstruction residual, not a laboratory THD measurement.
    #[serde(default)]
    pub residual_db: Option<f32>,
}

#[derive(Debug, Error)]
pub enum MeasurementError {
    #[error("sample rate and sweep duration must be positive")]
    InvalidConfig,
    #[error("sweep end frequency must be below Nyquist")]
    FrequencyAboveNyquist,
    #[error("recording is shorter than the sweep")]
    RecordingTooShort,
    #[error("moving microphone recording must contain at least eight seconds")]
    MovingRecordingTooShort,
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
    let residual_db = estimate_reconstruction_residual_db(segment, &sweep, &impulse_response);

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
        residual_db,
    })
}

pub fn analyze_recording_with_noise(
    recording: &[f32],
    ambient_noise: &[f32],
    config: SweepConfig,
) -> Result<MeasurementResult, MeasurementError> {
    let denoised = suppress_stationary_noise(recording, ambient_noise, config.sample_rate);
    analyze_recording(&denoised, config)
}

pub fn generate_pink_noise(
    sample_rate: u32,
    duration_seconds: f32,
) -> Result<Vec<f32>, MeasurementError> {
    if sample_rate == 0 || duration_seconds <= 0.0 {
        return Err(MeasurementError::InvalidConfig);
    }
    let sample_count = (sample_rate as f32 * duration_seconds).round() as usize;
    let mut state = 0x7f4a_7c15_u32;
    let mut filters = [0.0_f32; 7];
    let mut samples = Vec::with_capacity(sample_count);
    for _ in 0..sample_count {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        let white = state as f32 / u32::MAX as f32 * 2.0 - 1.0;
        filters[0] = 0.99886 * filters[0] + white * 0.0555179;
        filters[1] = 0.99332 * filters[1] + white * 0.0750759;
        filters[2] = 0.96900 * filters[2] + white * 0.153_852;
        filters[3] = 0.86650 * filters[3] + white * 0.3104856;
        filters[4] = 0.55000 * filters[4] + white * 0.5329522;
        filters[5] = -0.7616 * filters[5] - white * 0.0168980;
        let pink = filters[..6].iter().sum::<f32>() + filters[6] + white * 0.5362;
        filters[6] = white * 0.115926;
        samples.push(pink);
    }
    let peak = samples.iter().copied().map(f32::abs).fold(0.0, f32::max);
    let gain = SAFE_MEASUREMENT_PEAK / peak.max(1e-6);
    let fade_samples = (sample_rate as f32 * 0.05).round() as usize;
    let last = samples.len().saturating_sub(1);
    for (index, sample) in samples.iter_mut().enumerate() {
        let fade_in = index.min(fade_samples) as f32 / fade_samples.max(1) as f32;
        let fade_out =
            last.saturating_sub(index).min(fade_samples) as f32 / fade_samples.max(1) as f32;
        *sample *= gain * fade_in.min(fade_out);
    }
    Ok(samples)
}

pub fn analyze_moving_microphone(
    recording: &[f32],
    sample_rate: u32,
) -> Result<MeasurementResult, MeasurementError> {
    if sample_rate == 0 {
        return Err(MeasurementError::InvalidConfig);
    }
    if recording.len() < sample_rate as usize * 8 {
        return Err(MeasurementError::MovingRecordingTooShort);
    }
    let reference = generate_pink_noise(sample_rate, recording.len() as f32 / sample_rate as f32)?;
    let frame_size = (sample_rate as usize / 12)
        .next_power_of_two()
        .clamp(2048, 8192);
    let measured_power = welch_power_spectrum(recording, frame_size);
    let reference_power = welch_power_spectrum(&reference, frame_size);
    let maximum_frequency = (sample_rate as f32 / 2.0).min(20_000.0);
    let point_count = 384;
    let frequencies_hz: Vec<f32> = (0..point_count)
        .map(|index| {
            let ratio = index as f32 / (point_count - 1) as f32;
            20.0 * (maximum_frequency / 20.0).powf(ratio)
        })
        .collect();
    let magnitude_db = frequencies_hz
        .iter()
        .map(|frequency| {
            let bin = (*frequency as f64 * frame_size as f64 / sample_rate as f64)
                .clamp(0.0, (frame_size / 2) as f64);
            let lower = bin.floor() as usize;
            let upper = (lower + 1).min(frame_size / 2);
            let fraction = bin - lower as f64;
            let measured =
                measured_power[lower] * (1.0 - fraction) + measured_power[upper] * fraction;
            let expected =
                reference_power[lower] * (1.0 - fraction) + reference_power[upper] * fraction;
            (10.0 * (measured.max(1e-18) / expected.max(1e-18)).log10()) as f32
        })
        .collect();
    Ok(MeasurementResult {
        sample_rate,
        sweep_offset_samples: 0,
        impulse_response: Vec::new(),
        frequencies_hz,
        magnitude_db,
        residual_db: None,
    })
}

pub fn analyze_moving_microphone_with_noise(
    recording: &[f32],
    ambient_noise: &[f32],
    sample_rate: u32,
) -> Result<MeasurementResult, MeasurementError> {
    let denoised = suppress_stationary_noise(recording, ambient_noise, sample_rate);
    analyze_moving_microphone(&denoised, sample_rate)
}

fn welch_power_spectrum(signal: &[f32], frame_size: usize) -> Vec<f64> {
    let hop = frame_size / 2;
    let window: Vec<f64> = (0..frame_size)
        .map(|index| 0.5 - 0.5 * (std::f64::consts::TAU * index as f64 / frame_size as f64).cos())
        .collect();
    let starts: Vec<usize> = if signal.len() >= frame_size {
        (0..=signal.len() - frame_size).step_by(hop).collect()
    } else {
        Vec::new()
    };
    let mut power = vec![0.0_f64; frame_size / 2 + 1];
    if starts.is_empty() {
        return power;
    }
    let mut planner = FftPlanner::new();
    let forward = planner.plan_fft_forward(frame_size);
    for start in &starts {
        let mean = signal[*start..*start + frame_size]
            .iter()
            .map(|sample| *sample as f64)
            .sum::<f64>()
            / frame_size as f64;
        let mut frame: Vec<Complex64> = (0..frame_size)
            .map(|index| Complex64::new((signal[start + index] as f64 - mean) * window[index], 0.0))
            .collect();
        forward.process(&mut frame);
        for (target, value) in power.iter_mut().zip(frame) {
            *target += value.norm_sqr() / starts.len() as f64;
        }
    }
    power
}

fn suppress_stationary_noise(signal: &[f32], noise: &[f32], sample_rate: u32) -> Vec<f32> {
    if signal.is_empty() || noise.is_empty() || sample_rate == 0 {
        return signal.to_vec();
    }
    let frame_size = (sample_rate as usize / 40)
        .next_power_of_two()
        .clamp(256, 2_048);
    if noise.len() < frame_size {
        return signal.to_vec();
    }
    let hop = frame_size / 2;
    let window: Vec<f64> = (0..frame_size)
        .map(|index| {
            0.5 - 0.5 * (std::f64::consts::TAU * index as f64 / (frame_size - 1) as f64).cos()
        })
        .collect();
    let noise_starts: Vec<usize> = (0..=noise.len() - frame_size).step_by(hop).collect();
    let mut noise_power = vec![0.0_f64; frame_size];
    let mut planner = FftPlanner::new();
    let forward = planner.plan_fft_forward(frame_size);
    let inverse = planner.plan_fft_inverse(frame_size);

    for start in &noise_starts {
        let mut frame: Vec<Complex64> = (0..frame_size)
            .map(|index| Complex64::new(noise[start + index] as f64 * window[index], 0.0))
            .collect();
        forward.process(&mut frame);
        for (power, value) in noise_power.iter_mut().zip(frame) {
            *power += value.norm_sqr() / noise_starts.len() as f64;
        }
    }

    let padding = frame_size;
    let mut padded_signal = vec![0.0_f32; padding];
    padded_signal.extend_from_slice(signal);
    padded_signal.resize(padded_signal.len() + padding, 0.0);
    let mut output = vec![0.0_f64; padded_signal.len() + frame_size];
    let mut normalization = vec![0.0_f64; padded_signal.len() + frame_size];
    for start in (0..padded_signal.len()).step_by(hop) {
        let mut frame: Vec<Complex64> = (0..frame_size)
            .map(|index| {
                let sample = padded_signal.get(start + index).copied().unwrap_or(0.0);
                Complex64::new(sample as f64 * window[index], 0.0)
            })
            .collect();
        forward.process(&mut frame);
        let raw_gains: Vec<f64> = frame
            .iter()
            .zip(&noise_power)
            .map(|(value, noise)| {
                const MINIMUM_GAIN: f64 = 0.18;
                let observed = value.norm_sqr().max(1e-18);
                (1.0 - 1.15 * noise / observed)
                    .clamp(MINIMUM_GAIN * MINIMUM_GAIN, 1.0)
                    .sqrt()
            })
            .collect();
        for index in 0..frame_size {
            let previous = raw_gains[index.saturating_sub(1)];
            let current = raw_gains[index];
            let next = raw_gains[(index + 1).min(frame_size - 1)];
            frame[index] *= (previous + current * 2.0 + next) / 4.0;
        }
        inverse.process(&mut frame);
        for index in 0..frame_size {
            let target = start + index;
            let window_value = window[index];
            output[target] += frame[index].re / frame_size as f64 * window_value;
            normalization[target] += window_value * window_value;
        }
    }

    output
        .into_iter()
        .zip(normalization)
        .skip(padding)
        .take(signal.len())
        .map(|(sample, weight)| {
            if weight > 1e-9 {
                (sample / weight) as f32
            } else {
                0.0
            }
        })
        .collect()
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

fn estimate_reconstruction_residual_db(
    recording: &[f32],
    sweep: &[f32],
    impulse_response: &[f64],
) -> Option<f32> {
    if recording.is_empty() || sweep.is_empty() || impulse_response.is_empty() {
        return None;
    }
    let convolution_len = (sweep.len() + impulse_response.len() - 1).next_power_of_two();
    let sweep_values: Vec<f64> = sweep.iter().map(|sample| *sample as f64).collect();
    let sweep_spectrum = forward_real_f64(&sweep_values, convolution_len);
    let impulse_spectrum = forward_real_f64(impulse_response, convolution_len);
    let reconstructed = inverse_real(
        &sweep_spectrum
            .iter()
            .zip(impulse_spectrum)
            .map(|(sweep, impulse)| sweep * impulse)
            .collect::<Vec<_>>(),
    );
    let usable = recording.len().min(sweep.len()).min(reconstructed.len());
    let guard = (usable / 100).max(1);
    if usable <= guard * 2 {
        return None;
    }
    let (signal_power, residual_power) = recording[..usable]
        .iter()
        .zip(&reconstructed[..usable])
        .skip(guard)
        .take(usable - guard * 2)
        .fold(
            (0.0_f64, 0.0_f64),
            |(signal, residual), (measured, predicted)| {
                let measured = *measured as f64;
                let difference = measured - predicted;
                (
                    signal + measured * measured,
                    residual + difference * difference,
                )
            },
        );
    if signal_power <= 1e-18 {
        return None;
    }
    Some(
        (20.0 * (residual_power / signal_power).sqrt().max(1e-12).log10()).clamp(-120.0, 0.0)
            as f32,
    )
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
        assert!(result.residual_db.is_some());
        assert!(result.residual_db.unwrap() <= 0.0);
    }

    #[test]
    fn reconstruction_residual_detects_nonlinear_recording_bits_ut() {
        let config = short_config();
        let sweep = generate_log_sweep(config).unwrap();
        let mut clean = vec![0.0; 800];
        clean.extend_from_slice(&sweep);
        clean.extend(vec![0.0; 800]);
        let mut nonlinear = vec![0.0; 800];
        nonlinear.extend(sweep.iter().map(|sample| {
            let driven = *sample * 1.8;
            driven.tanh() / 1.8_f32.tanh()
        }));
        nonlinear.extend(vec![0.0; 800]);

        let clean_residual = analyze_recording(&clean, config)
            .unwrap()
            .residual_db
            .unwrap();
        let nonlinear_residual = analyze_recording(&nonlinear, config)
            .unwrap()
            .residual_db
            .unwrap();

        assert!(
            nonlinear_residual > clean_residual + 6.0,
            "clean {clean_residual} dB, nonlinear {nonlinear_residual} dB"
        );
    }

    #[test]
    fn default_sweep_and_spatial_pink_noise_share_safe_peak_bits_ut() {
        let sweep = generate_log_sweep(SweepConfig::default()).unwrap();
        let pink = generate_pink_noise(48_000, 3.0).unwrap();
        let sweep_peak = sweep.iter().copied().map(f32::abs).fold(0.0, f32::max);
        let pink_peak = pink.iter().copied().map(f32::abs).fold(0.0, f32::max);

        assert!((sweep_peak - SAFE_MEASUREMENT_PEAK).abs() < 0.001);
        assert!((pink_peak - SAFE_MEASUREMENT_PEAK).abs() < 0.001);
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

    #[test]
    fn test_stationary_noise_profile_reduces_noise_without_muting_sweep_bits_ut() {
        let config = short_config();
        let noise = deterministic_noise(8_000, 0.04);
        let reduced_noise = suppress_stationary_noise(&noise, &noise, config.sample_rate);
        let reduction_ratio = rms(&reduced_noise) / rms(&noise);
        assert!(reduction_ratio < 0.8, "{reduction_ratio}");

        let sweep = generate_log_sweep(config).unwrap();
        let mut recording = noise[..800].to_vec();
        recording.extend(
            sweep
                .iter()
                .enumerate()
                .map(|(index, sample)| sample + noise[800 + index]),
        );
        recording.extend_from_slice(&noise[4_800..5_600]);
        let result = analyze_recording_with_noise(&recording, &noise, config).unwrap();
        assert_eq!(result.frequencies_hz.len(), result.magnitude_db.len());
        assert!(result.magnitude_db.iter().all(|value| value.is_finite()));
    }

    #[test]
    fn moving_microphone_reference_is_flat_and_finite_bits_ut() {
        let sample_rate = 8_000;
        let pink = generate_pink_noise(sample_rate, 10.0).unwrap();
        let result = analyze_moving_microphone(&pink, sample_rate).unwrap();
        let passband: Vec<f32> = result
            .frequencies_hz
            .iter()
            .zip(&result.magnitude_db)
            .filter(|(frequency, _)| **frequency >= 40.0 && **frequency <= 3_000.0)
            .map(|(_, magnitude)| *magnitude)
            .collect();
        let maximum = passband.iter().copied().map(f32::abs).fold(0.0, f32::max);

        assert!(maximum < 0.01, "{maximum}");
        assert!(result.impulse_response.is_empty());
        assert!(result.magnitude_db.iter().all(|value| value.is_finite()));
    }

    fn deterministic_noise(length: usize, amplitude: f32) -> Vec<f32> {
        let mut state = 0x6d2b_79f5_u32;
        (0..length)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                (state as f32 / u32::MAX as f32 * 2.0 - 1.0) * amplitude
            })
            .collect()
    }

    fn rms(samples: &[f32]) -> f32 {
        (samples.iter().map(|sample| sample * sample).sum::<f32>() / samples.len().max(1) as f32)
            .sqrt()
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
