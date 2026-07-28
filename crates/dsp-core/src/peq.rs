use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FilterType {
    Peak,
    LowShelf,
    HighShelf,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BiquadFilter {
    pub filter_type: FilterType,
    pub frequency_hz: f32,
    pub gain_db: f32,
    pub q: f32,
}

pub fn design_parametric_eq(
    measured_frequencies: &[f32],
    measured_magnitude_db: &[f32],
    target_frequencies: &[f32],
    target_magnitude_db: &[f32],
    sample_rate: u32,
    max_filters: usize,
) -> Vec<BiquadFilter> {
    design_parametric_eq_in_band(
        measured_frequencies,
        measured_magnitude_db,
        target_frequencies,
        target_magnitude_db,
        sample_rate,
        max_filters,
        200.0,
        1_000.0,
        20.0,
        20_000.0,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn design_parametric_eq_in_band(
    measured_frequencies: &[f32],
    measured_magnitude_db: &[f32],
    target_frequencies: &[f32],
    target_magnitude_db: &[f32],
    sample_rate: u32,
    max_filters: usize,
    reference_min_hz: f32,
    reference_max_hz: f32,
    correction_min_hz: f32,
    correction_max_hz: f32,
) -> Vec<BiquadFilter> {
    if measured_frequencies.len() < 2
        || measured_frequencies.len() != measured_magnitude_db.len()
        || target_frequencies.len() < 2
        || target_frequencies.len() != target_magnitude_db.len()
    {
        return Vec::new();
    }

    const FILTER_FREQUENCIES: [f32; 31] = [
        20.0, 25.0, 31.5, 40.0, 50.0, 63.0, 80.0, 100.0, 125.0, 160.0, 200.0, 250.0, 315.0, 400.0,
        500.0, 630.0, 800.0, 1000.0, 1250.0, 1600.0, 2000.0, 2500.0, 3150.0, 4000.0, 5000.0,
        6300.0, 8000.0, 10_000.0, 12_500.0, 16_000.0, 20_000.0,
    ];

    let reference_errors: Vec<f32> = measured_frequencies
        .iter()
        .zip(measured_magnitude_db)
        .filter(|(frequency, _)| **frequency >= reference_min_hz && **frequency <= reference_max_hz)
        .map(|(frequency, measured)| {
            interpolate(target_frequencies, target_magnitude_db, *frequency) - measured
        })
        .collect();
    let reference = if reference_errors.is_empty() {
        0.0
    } else {
        reference_errors.iter().sum::<f32>() / reference_errors.len() as f32
    };

    let mut candidate_frequencies: Vec<_> = FILTER_FREQUENCIES
        .into_iter()
        .filter(|frequency| *frequency < sample_rate as f32 * 0.47)
        .filter(|frequency| *frequency >= correction_min_hz && *frequency <= correction_max_hz)
        .collect();
    let mut filters = Vec::new();
    let mut current_error = correction_rms_error(
        &filters,
        measured_frequencies,
        measured_magnitude_db,
        target_frequencies,
        target_magnitude_db,
        sample_rate,
        reference,
        correction_min_hz,
        correction_max_hz,
    );

    while filters.len() < max_filters && !candidate_frequencies.is_empty() {
        let current_response =
            peq_magnitude_response_db(&filters, &candidate_frequencies, sample_rate);
        let mut best: Option<(usize, BiquadFilter, f32)> = None;
        for (index, frequency) in candidate_frequencies.iter().copied().enumerate() {
            let measured = interpolate(measured_frequencies, measured_magnitude_db, frequency);
            let target = interpolate(target_frequencies, target_magnitude_db, frequency);
            let raw_gain = target - measured - reference - current_response[index];
            let (gain, threshold, q) = if frequency < 300.0 {
                (
                    raw_gain.clamp(-12.0, 6.0),
                    0.75,
                    1.0 + raw_gain.abs() / 24.0,
                )
            } else if frequency < 2000.0 {
                (raw_gain.clamp(-7.2, 3.6), 1.5, 1.2)
            } else {
                (raw_gain.clamp(-4.8, 2.4), 2.0, 1.0)
            };
            if gain.abs() < threshold {
                continue;
            }
            let candidate = BiquadFilter {
                filter_type: FilterType::Peak,
                frequency_hz: frequency,
                gain_db: (gain * 10.0).round() / 10.0,
                q: (q * 100.0).round() / 100.0,
            };
            let mut trial = filters.clone();
            trial.push(candidate.clone());
            let error = correction_rms_error(
                &trial,
                measured_frequencies,
                measured_magnitude_db,
                target_frequencies,
                target_magnitude_db,
                sample_rate,
                reference,
                correction_min_hz,
                correction_max_hz,
            );
            let best_error = best
                .as_ref()
                .map(|(_, _, best_error)| *best_error)
                .unwrap_or(f32::INFINITY);
            if error + 0.01 < current_error && error < best_error {
                best = Some((index, candidate, error));
            }
        }
        let Some((index, candidate, error)) = best else {
            break;
        };
        filters.push(candidate);
        candidate_frequencies.remove(index);
        current_error = error;
    }

    filters.sort_by(|left, right| {
        left.frequency_hz
            .partial_cmp(&right.frequency_hz)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    filters
}

#[allow(clippy::too_many_arguments)]
fn correction_rms_error(
    filters: &[BiquadFilter],
    measured_frequencies: &[f32],
    measured_magnitude_db: &[f32],
    target_frequencies: &[f32],
    target_magnitude_db: &[f32],
    sample_rate: u32,
    reference: f32,
    correction_min_hz: f32,
    correction_max_hz: f32,
) -> f32 {
    let response = peq_magnitude_response_db(filters, measured_frequencies, sample_rate);
    let errors: Vec<f32> = measured_frequencies
        .iter()
        .zip(measured_magnitude_db)
        .zip(response)
        .filter(|((frequency, _), _)| {
            **frequency >= correction_min_hz && **frequency <= correction_max_hz
        })
        .map(|((frequency, measured), correction)| {
            let target = interpolate(target_frequencies, target_magnitude_db, *frequency);
            target - measured - reference - correction
        })
        .collect();
    if errors.is_empty() {
        return 0.0;
    }
    (errors.iter().map(|error| error * error).sum::<f32>() / errors.len() as f32).sqrt()
}

pub fn calculate_preamp(filters: &[BiquadFilter], sample_rate: u32) -> f32 {
    let maximum_gain_db = (0..4096)
        .map(|index| {
            let ratio = index as f64 / 4095.0;
            let frequency = 20.0_f64 * (sample_rate as f64 * 0.48 / 20.0).powf(ratio);
            filters
                .iter()
                .map(|filter| filter_response(filter, frequency, sample_rate))
                .product::<f64>()
        })
        .fold(1.0_f64, f64::max)
        .log10()
        * 20.0;
    (-(maximum_gain_db as f32 + 1.0) * 10.0).round() / 10.0
}

pub fn peq_magnitude_response_db(
    filters: &[BiquadFilter],
    frequencies_hz: &[f32],
    sample_rate: u32,
) -> Vec<f32> {
    if sample_rate == 0 {
        return vec![0.0; frequencies_hz.len()];
    }
    frequencies_hz
        .iter()
        .map(|frequency| {
            let magnitude = filters
                .iter()
                .map(|filter| filter_response(filter, *frequency as f64, sample_rate))
                .product::<f64>();
            (20.0 * magnitude.max(1e-12).log10()) as f32
        })
        .collect()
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

fn filter_response(filter: &BiquadFilter, frequency: f64, sample_rate: u32) -> f64 {
    let amplitude = 10.0_f64.powf(filter.gain_db as f64 / 40.0);
    let omega = std::f64::consts::TAU * filter.frequency_hz as f64 / sample_rate as f64;
    let alpha = omega.sin() / (2.0 * filter.q as f64);
    let (b0, b1, b2, a0, a1, a2) = match filter.filter_type {
        FilterType::Peak => (
            1.0 + alpha * amplitude,
            -2.0 * omega.cos(),
            1.0 - alpha * amplitude,
            1.0 + alpha / amplitude,
            -2.0 * omega.cos(),
            1.0 - alpha / amplitude,
        ),
        FilterType::LowShelf | FilterType::HighShelf => {
            return 1.0;
        }
    };
    let evaluation_omega = std::f64::consts::TAU * frequency / sample_rate as f64;
    let z1 = num_complex::Complex64::from_polar(1.0, -evaluation_omega);
    let z2 = z1 * z1;
    let numerator = b0 + b1 * z1 + b2 * z2;
    let denominator = a0 + a1 * z1 + a2 * z2;
    (numerator / denominator).norm()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_design_parametric_eq_respects_boost_limit_bits_ut() {
        let frequencies = vec![20.0, 100.0, 1000.0, 10_000.0, 20_000.0];
        let measured = vec![-20.0, -20.0, 0.0, 0.0, 0.0];
        let target = vec![0.0; frequencies.len()];
        let filters =
            design_parametric_eq(&frequencies, &measured, &frequencies, &target, 48_000, 16);

        assert!(filters.iter().all(|filter| filter.gain_db <= 6.0));
        assert!(calculate_preamp(&filters, 48_000) <= -1.0);
    }

    #[test]
    fn iterative_peq_does_not_stack_broad_midbass_cuts_bits_ut() {
        let frequencies: Vec<f32> = (0..384)
            .map(|index| 20.0 * (20_000.0_f32 / 20.0).powf(index as f32 / 383.0))
            .collect();
        let measured: Vec<f32> = frequencies
            .iter()
            .map(|frequency| {
                let distance = (*frequency / 170.0).log2() / 0.72;
                9.0 * (-0.5 * distance * distance).exp()
            })
            .collect();
        let target = vec![0.0; frequencies.len()];
        let filters = design_parametric_eq_in_band(
            &frequencies,
            &measured,
            &frequencies,
            &target,
            48_000,
            16,
            300.0,
            1_000.0,
            20.0,
            20_000.0,
        );
        let correction = peq_magnitude_response_db(&filters, &frequencies, 48_000);
        let reference_values: Vec<f32> = frequencies
            .iter()
            .zip(&measured)
            .filter(|(frequency, _)| **frequency >= 300.0 && **frequency <= 1_000.0)
            .map(|(_, value)| *value)
            .collect();
        let reference = reference_values.iter().sum::<f32>() / reference_values.len() as f32;
        let before: Vec<f32> = measured.iter().map(|value| value - reference).collect();
        let after: Vec<f32> = measured
            .iter()
            .zip(correction)
            .map(|(value, correction)| value + correction - reference)
            .collect();
        let band_indices: Vec<usize> = frequencies
            .iter()
            .enumerate()
            .filter(|(_, frequency)| **frequency >= 80.0 && **frequency <= 2_000.0)
            .map(|(index, _)| index)
            .collect();
        let rms = |values: &[f32]| {
            (band_indices
                .iter()
                .map(|index| values[*index] * values[*index])
                .sum::<f32>()
                / band_indices.len() as f32)
                .sqrt()
        };
        let minimum_after = band_indices
            .iter()
            .map(|index| after[*index])
            .fold(f32::INFINITY, f32::min);

        assert!(rms(&after) < rms(&before));
        assert!(minimum_after > -4.0, "{minimum_after} dB");
    }
}
