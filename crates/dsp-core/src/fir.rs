use num_complex::Complex64;
use rustfft::FftPlanner;
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct FirConfig {
    pub sample_rate: u32,
    pub filter_length_ms: f32,
    pub pre_delay_ms: f32,
    pub max_group_delay_correction_ms: f32,
    pub regularization: f32,
    pub schroeder_frequency_hz: f32,
}

impl Default for FirConfig {
    fn default() -> Self {
        Self {
            sample_rate: 48_000,
            filter_length_ms: 120.0,
            pre_delay_ms: 15.0,
            max_group_delay_correction_ms: 12.0,
            regularization: 0.01,
            schroeder_frequency_hz: 300.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MixedPhaseFir {
    pub taps: Vec<f32>,
    pub sample_rate: u32,
    pub pre_delay_ms: f32,
    pub frequencies_hz: Vec<f32>,
    pub magnitude_correction_db: Vec<f32>,
    pub group_delay_correction_ms: Vec<f32>,
}

#[derive(Debug, Error)]
pub enum FirError {
    #[error("impulse response must not be empty")]
    EmptyImpulseResponse,
    #[error("invalid FIR length or sample rate")]
    InvalidConfig,
    #[error("target frequency and magnitude arrays must have equal lengths")]
    InvalidTarget,
}

pub fn design_mixed_phase_fir(
    impulse_response: &[f32],
    target_frequencies_hz: &[f32],
    target_magnitude_db: &[f32],
    config: FirConfig,
) -> Result<MixedPhaseFir, FirError> {
    if impulse_response.is_empty() {
        return Err(FirError::EmptyImpulseResponse);
    }
    let target_len =
        (config.sample_rate as f32 * config.filter_length_ms / 1000.0).round() as usize;
    let pre_delay_samples =
        (config.pre_delay_ms * config.sample_rate as f32 / 1000.0).round() as usize;
    if config.sample_rate == 0
        || target_len < 32
        || config.pre_delay_ms < 0.0
        || pre_delay_samples >= target_len
    {
        return Err(FirError::InvalidConfig);
    }
    if target_frequencies_hz.len() != target_magnitude_db.len() {
        return Err(FirError::InvalidTarget);
    }

    let mut analysis_impulse = vec![0.0_f32; target_len];
    let analysis_len = impulse_response.len().min(target_len);
    analysis_impulse[..analysis_len].copy_from_slice(&impulse_response[..analysis_len]);
    let fft_len = target_len.saturating_mul(2).next_power_of_two().max(8192);
    let response = forward_real(&analysis_impulse, fft_len);
    let positive_len = fft_len / 2 + 1;
    let frequencies_hz: Vec<f32> = (0..positive_len)
        .map(|bin| bin as f32 * config.sample_rate as f32 / fft_len as f32)
        .collect();
    let measured_magnitude_db: Vec<f64> = response[..positive_len]
        .iter()
        .map(|value| 20.0 * (value.norm() + 1e-12).log10())
        .collect();
    let measured_magnitude_db =
        smooth_log_frequency(&frequencies_hz, &measured_magnitude_db, 1.0 / 12.0);
    let measured_phase = unwrap_phase(
        &response[..positive_len]
            .iter()
            .map(|value| value.arg())
            .collect::<Vec<_>>(),
    );

    let target: Vec<f64> = frequencies_hz
        .iter()
        .map(|frequency| {
            if target_frequencies_hz.is_empty() {
                0.0
            } else {
                interpolate(target_frequencies_hz, target_magnitude_db, *frequency) as f64
            }
        })
        .collect();
    let mut magnitude_correction_db: Vec<f64> = target
        .iter()
        .zip(&measured_magnitude_db)
        .zip(&frequencies_hz)
        .map(|((target, measured), frequency)| {
            let correction = target - measured;
            let weighted = correction
                * transition_weight(
                    *frequency,
                    config.schroeder_frequency_hz,
                    config.schroeder_frequency_hz * 2.0,
                    0.4,
                );
            weighted.clamp(-12.0, 6.0)
        })
        .collect();
    magnitude_correction_db[0] = 0.0;

    let mut measured_group_delay_ms = vec![0.0; positive_len];
    for index in 1..positive_len - 1 {
        let phase_delta = measured_phase[index + 1] - measured_phase[index - 1];
        let frequency_delta = frequencies_hz[index + 1] as f64 - frequencies_hz[index - 1] as f64;
        measured_group_delay_ms[index] =
            -phase_delta / (std::f64::consts::TAU * frequency_delta) * 1000.0;
    }
    measured_group_delay_ms[0] = measured_group_delay_ms[1];
    measured_group_delay_ms[positive_len - 1] = measured_group_delay_ms[positive_len - 2];
    measured_group_delay_ms =
        smooth_log_frequency(&frequencies_hz, &measured_group_delay_ms, 1.0 / 6.0);
    let mut low_frequency_delay: Vec<f64> = frequencies_hz
        .iter()
        .zip(&measured_group_delay_ms)
        .filter(|(frequency, _)| **frequency >= 20.0 && **frequency < 200.0)
        .map(|(_, delay)| *delay)
        .collect();
    let reference_delay = median(&mut low_frequency_delay).unwrap_or(0.0);
    let mut group_delay_correction_ms: Vec<f64> = measured_group_delay_ms
        .iter()
        .zip(&frequencies_hz)
        .map(|(delay, frequency)| {
            let correction = (reference_delay - delay).clamp(
                -(config.max_group_delay_correction_ms as f64),
                config.max_group_delay_correction_ms as f64 / 2.0,
            );
            correction
                * transition_weight(
                    *frequency,
                    config.schroeder_frequency_hz,
                    config.schroeder_frequency_hz * 2.0,
                    0.5,
                )
        })
        .collect();
    group_delay_correction_ms[0] = 0.0;

    let mut correction_phase = vec![0.0_f64; positive_len];
    for index in 1..positive_len {
        let frequency_delta = frequencies_hz[index] as f64 - frequencies_hz[index - 1] as f64;
        correction_phase[index] = correction_phase[index - 1]
            - group_delay_correction_ms[index - 1] / 1000.0
                * std::f64::consts::TAU
                * frequency_delta;
    }

    let maximum_power = response[..positive_len]
        .iter()
        .map(|value| value.norm_sqr())
        .fold(0.0_f64, f64::max);
    let mut correction_magnitude: Vec<f64> = response[..positive_len]
        .iter()
        .zip(&magnitude_correction_db)
        .zip(&frequencies_hz)
        .map(|((measured, correction_db), frequency)| {
            let requested = 10.0_f64.powf(*correction_db / 20.0);
            let frequency_weight =
                1.0 + (*frequency as f64 / (config.sample_rate as f64 / 4.0)).powi(2);
            let regularization = config.regularization as f64 * maximum_power * frequency_weight;
            requested * measured.norm_sqr() / (measured.norm_sqr() + regularization)
        })
        .collect();
    correction_magnitude[0] = 1.0;

    let mut correction_response = vec![Complex64::new(0.0, 0.0); fft_len];
    for index in 0..positive_len {
        let value = if index == 0 || index == fft_len / 2 {
            Complex64::new(
                correction_magnitude[index] * correction_phase[index].cos(),
                0.0,
            )
        } else {
            Complex64::from_polar(correction_magnitude[index], correction_phase[index])
        };
        correction_response[index] = value;
        if index > 0 && index < fft_len / 2 {
            correction_response[fft_len - index] = value.conj();
        }
    }
    let circular_taps = inverse_complex(&correction_response);
    let mut taps = vec![0.0_f64; target_len];
    for (index, tap) in taps.iter_mut().enumerate() {
        let circular_index =
            (index as isize - pre_delay_samples as isize).rem_euclid(fft_len as isize) as usize;
        *tap = circular_taps[circular_index].re;
    }
    apply_edge_window(&mut taps);

    let normalization_response = forward_real_f64(&taps, fft_len);
    let midband: Vec<f64> = frequencies_hz
        .iter()
        .enumerate()
        .filter(|(_, frequency)| **frequency >= 200.0 && **frequency <= 1000.0)
        .map(|(index, _)| normalization_response[index].norm())
        .filter(|gain| *gain > 1e-9)
        .collect();
    let midband_gain = if midband.is_empty() {
        1.0
    } else {
        midband.iter().sum::<f64>() / midband.len() as f64
    };
    for tap in &mut taps {
        *tap /= midband_gain;
    }

    Ok(MixedPhaseFir {
        taps: taps.into_iter().map(|value| value as f32).collect(),
        sample_rate: config.sample_rate,
        pre_delay_ms: config.pre_delay_ms,
        frequencies_hz,
        magnitude_correction_db: magnitude_correction_db
            .drain(..)
            .map(|value| value as f32)
            .collect(),
        group_delay_correction_ms: group_delay_correction_ms
            .drain(..)
            .map(|value| value as f32)
            .collect(),
    })
}

pub fn fir_peak_gain_db(fir: &MixedPhaseFir) -> f32 {
    if fir.taps.is_empty() {
        return 0.0;
    }
    let fft_len = fir
        .taps
        .len()
        .saturating_mul(2)
        .next_power_of_two()
        .max(8192);
    let response = forward_real(&fir.taps, fft_len);
    let nyquist_bin = fft_len / 2;
    let maximum = response[..=nyquist_bin]
        .iter()
        .map(|value| value.norm())
        .fold(0.0_f64, f64::max);
    (20.0 * maximum.max(1e-12).log10()) as f32
}

pub fn fir_magnitude_response_db(fir: &MixedPhaseFir, frequencies_hz: &[f32]) -> Vec<f32> {
    if fir.taps.is_empty() || fir.sample_rate == 0 {
        return vec![0.0; frequencies_hz.len()];
    }
    let fft_len = fir
        .taps
        .len()
        .saturating_mul(2)
        .next_power_of_two()
        .max(8192);
    let response = forward_real(&fir.taps, fft_len);
    let nyquist_bin = fft_len / 2;
    frequencies_hz
        .iter()
        .map(|frequency| {
            let bin = (*frequency as f64 * fft_len as f64 / fir.sample_rate as f64)
                .clamp(0.0, nyquist_bin as f64);
            let lower = bin.floor() as usize;
            let upper = (lower + 1).min(nyquist_bin);
            let fraction = bin - lower as f64;
            let magnitude =
                response[lower].norm() * (1.0 - fraction) + response[upper].norm() * fraction;
            (20.0 * magnitude.max(1e-12).log10()) as f32
        })
        .collect()
}

fn transition_weight(
    frequency_hz: f32,
    start_hz: f32,
    end_hz: f32,
    high_frequency_weight: f64,
) -> f64 {
    if end_hz <= start_hz {
        return if frequency_hz > start_hz {
            high_frequency_weight
        } else {
            1.0
        };
    }
    let position = ((frequency_hz - start_hz) / (end_hz - start_hz)).clamp(0.0, 1.0);
    let smoothstep = position * position * (3.0 - 2.0 * position);
    1.0 + (high_frequency_weight - 1.0) * smoothstep as f64
}

fn smooth_log_frequency(frequencies: &[f32], values: &[f64], octaves: f64) -> Vec<f64> {
    frequencies
        .iter()
        .enumerate()
        .map(|(index, frequency)| {
            if *frequency < 20.0 {
                return values[index];
            }
            let ratio = 2.0_f64.powf(octaves / 2.0) as f32;
            let low = *frequency / ratio;
            let high = *frequency * ratio;
            let start = frequencies.partition_point(|value| *value < low);
            let end = frequencies.partition_point(|value| *value <= high);
            values[start..end].iter().sum::<f64>() / (end - start).max(1) as f64
        })
        .collect()
}

fn unwrap_phase(phase: &[f64]) -> Vec<f64> {
    let mut result = phase.to_vec();
    let mut offset = 0.0;
    for index in 1..result.len() {
        let delta = phase[index] - phase[index - 1];
        if delta > std::f64::consts::PI {
            offset -= std::f64::consts::TAU;
        } else if delta < -std::f64::consts::PI {
            offset += std::f64::consts::TAU;
        }
        result[index] += offset;
    }
    result
}

fn interpolate(x: &[f32], y: &[f32], point: f32) -> f32 {
    if point <= x[0] {
        return y[0];
    }
    if point >= x[x.len() - 1] {
        return y[y.len() - 1];
    }
    let upper = x.partition_point(|value| *value < point);
    let lower = upper - 1;
    let ratio = (point - x[lower]) / (x[upper] - x[lower]);
    y[lower] + (y[upper] - y[lower]) * ratio
}

fn median(values: &mut [f64]) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    values.sort_by(|left, right| left.partial_cmp(right).unwrap_or(std::cmp::Ordering::Equal));
    let middle = values.len() / 2;
    Some(if values.len() % 2 == 0 {
        (values[middle - 1] + values[middle]) / 2.0
    } else {
        values[middle]
    })
}

fn apply_edge_window(taps: &mut [f64]) {
    let fade_len = (taps.len() / 20).max(1);
    for index in 0..fade_len {
        let gain = index as f64 / fade_len as f64;
        taps[index] *= gain;
        let end = taps.len() - 1 - index;
        taps[end] *= gain;
    }
}

#[cfg(test)]
fn fft_convolve(left: &[f64], right: &[f64]) -> Vec<f64> {
    let output_len = left.len() + right.len() - 1;
    let fft_len = output_len.next_power_of_two();
    let left_fft = forward_real_f64(left, fft_len);
    let right_fft = forward_real_f64(right, fft_len);
    let product: Vec<_> = left_fft
        .iter()
        .zip(&right_fft)
        .map(|(left, right)| left * right)
        .collect();
    inverse_complex(&product)
        .into_iter()
        .take(output_len)
        .map(|value| value.re)
        .collect()
}

fn forward_real(input: &[f32], len: usize) -> Vec<Complex64> {
    let converted: Vec<f64> = input.iter().map(|value| *value as f64).collect();
    forward_real_f64(&converted, len)
}

fn forward_real_f64(input: &[f64], len: usize) -> Vec<Complex64> {
    let mut buffer = vec![Complex64::new(0.0, 0.0); len];
    for (target, source) in buffer.iter_mut().zip(input) {
        target.re = *source;
    }
    FftPlanner::new().plan_fft_forward(len).process(&mut buffer);
    buffer
}

fn inverse_complex(input: &[Complex64]) -> Vec<Complex64> {
    let mut buffer = input.to_vec();
    let len = buffer.len();
    FftPlanner::new().plan_fft_inverse(len).process(&mut buffer);
    for value in &mut buffer {
        *value /= len as f64;
    }
    buffer
}

#[cfg(test)]
mod tests {
    use super::*;

    fn short_config() -> FirConfig {
        FirConfig {
            sample_rate: 8_000,
            filter_length_ms: 64.0,
            pre_delay_ms: 8.0,
            ..FirConfig::default()
        }
    }

    #[test]
    fn test_design_mixed_phase_fir_default_target_is_finite_bits_ut() {
        let mut impulse = vec![0.0; 1024];
        impulse[0] = 1.0;
        let correction = design_mixed_phase_fir(&impulse, &[], &[], short_config()).unwrap();

        assert_eq!(correction.taps.len(), 512);
        assert!(correction.taps.iter().all(|value| value.is_finite()));
        assert!(correction.taps.iter().any(|value| value.abs() > 1e-6));
    }

    #[test]
    fn test_mixed_phase_fir_reduces_magnitude_and_group_delay_error_bits_ut() {
        let sample_rate = 8_000;
        let coefficient = 0.82_f64;
        let mut allpass_section = vec![0.0; 1024];
        allpass_section[0] = coefficient;
        for (index, value) in allpass_section[1..].iter_mut().enumerate() {
            *value = (1.0 - coefficient.powi(2)) * (-coefficient).powi(index as i32);
        }
        let mut allpass = vec![1.0];
        for _ in 0..8 {
            allpass = fft_convolve(&allpass, &allpass_section);
            allpass.truncate(4096);
        }
        let mut room = fft_convolve(&[1.0, -0.55], &allpass);
        room.truncate(4096);
        let room_f32: Vec<f32> = room.iter().map(|value| *value as f32).collect();
        let correction = design_mixed_phase_fir(
            &room_f32,
            &[0.0, sample_rate as f32 / 2.0],
            &[0.0, 0.0],
            FirConfig {
                sample_rate,
                filter_length_ms: 150.0,
                pre_delay_ms: 20.0,
                ..FirConfig::default()
            },
        )
        .unwrap();
        let correction_f64: Vec<f64> = correction.taps.iter().map(|value| *value as f64).collect();
        let corrected = fft_convolve(&room, &correction_f64);

        let fft_len = 16384;
        let original_response = forward_real_f64(&room, fft_len);
        let corrected_response = forward_real_f64(&corrected, fft_len);
        let start_bin = (80.0 * fft_len as f64 / sample_rate as f64).ceil() as usize;
        let end_bin = (3000.0 * fft_len as f64 / sample_rate as f64).floor() as usize;
        let original_magnitude: Vec<f64> = original_response[start_bin..=end_bin]
            .iter()
            .map(|value| 20.0 * (value.norm() + 1e-10).log10())
            .collect();
        let corrected_magnitude: Vec<f64> = corrected_response[start_bin..=end_bin]
            .iter()
            .map(|value| 20.0 * (value.norm() + 1e-10).log10())
            .collect();
        let original_group_delay = group_delay_seconds(&original_response, sample_rate, fft_len);
        let corrected_group_delay = group_delay_seconds(&corrected_response, sample_rate, fft_len);

        assert!(
            standard_deviation(&corrected_magnitude)
                < standard_deviation(&original_magnitude) * 0.8
        );
        assert!(
            standard_deviation(&corrected_group_delay[start_bin..=end_bin])
                < standard_deviation(&original_group_delay[start_bin..=end_bin]) * 0.9
        );
    }

    fn group_delay_seconds(response: &[Complex64], sample_rate: u32, fft_len: usize) -> Vec<f64> {
        let phase = unwrap_phase(
            &response[..=fft_len / 2]
                .iter()
                .map(|value| value.arg())
                .collect::<Vec<_>>(),
        );
        let frequency_step = sample_rate as f64 / fft_len as f64;
        let mut group_delay = vec![0.0; phase.len()];
        for index in 1..phase.len() - 1 {
            group_delay[index] = -(phase[index + 1] - phase[index - 1])
                / (std::f64::consts::TAU * frequency_step * 2.0);
        }
        group_delay[0] = group_delay[1];
        let last = group_delay.len() - 1;
        group_delay[last] = group_delay[last - 1];
        group_delay
    }

    fn standard_deviation(values: &[f64]) -> f64 {
        let mean = values.iter().sum::<f64>() / values.len() as f64;
        (values
            .iter()
            .map(|value| (value - mean).powi(2))
            .sum::<f64>()
            / values.len() as f64)
            .sqrt()
    }
}
