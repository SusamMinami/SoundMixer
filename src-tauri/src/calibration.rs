use dsp_core::{
    analyze_recording, calculate_preamp, design_mixed_phase_fir, design_parametric_eq,
    fir_magnitude_response_db, fir_peak_gain_db, generate_log_sweep, peq_magnitude_response_db,
    target_curve, BiquadFilter, FirConfig, MeasurementResult, MixedPhaseFir, SweepConfig,
    TargetCurve,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CalibrationRequest {
    pub target_curve: TargetCurve,
    pub bass_adjust_db: f32,
    pub treble_adjust_db: f32,
    pub use_mixed_phase: bool,
    pub fir_length_ms: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CalibrationResult {
    pub session_id: String,
    pub frequencies_hz: Vec<f32>,
    pub measured_magnitude_db: Vec<f32>,
    pub target_magnitude_db: Vec<f32>,
    pub predicted_magnitude_db: Vec<f32>,
    pub filters: Vec<BiquadFilter>,
    pub preamp_db: f32,
    pub fir_channels: Vec<MixedPhaseFir>,
}

pub struct CalibrationSession {
    pub id: String,
    pub sweep: SweepConfig,
    pub measurements: BTreeMap<u32, MeasurementResult>,
}

impl CalibrationSession {
    pub fn new() -> Result<(Self, Vec<f32>), String> {
        let sweep = SweepConfig::default();
        let samples = generate_log_sweep(sweep).map_err(|error| error.to_string())?;
        Ok((
            Self {
                id: Uuid::new_v4().to_string(),
                sweep,
                measurements: BTreeMap::new(),
            },
            samples,
        ))
    }

    pub fn add_recording(
        &mut self,
        point: u32,
        sample_rate: u32,
        samples: Vec<f32>,
    ) -> Result<MeasurementResult, String> {
        if !(8_000..=192_000).contains(&sample_rate) {
            return Err("录音采样率必须在 8 kHz 至 192 kHz 之间".to_string());
        }
        let maximum_samples = sample_rate as usize * 15;
        if samples.len() > maximum_samples {
            return Err("单次录音超过 15 秒限制".to_string());
        }
        if samples.iter().any(|sample| !sample.is_finite()) {
            return Err("录音包含无效采样值".to_string());
        }
        let normalized = if sample_rate == self.sweep.sample_rate {
            samples
        } else {
            resample_linear(&samples, sample_rate, self.sweep.sample_rate)
        };
        let measurement =
            analyze_recording(&normalized, self.sweep).map_err(|error| error.to_string())?;
        self.measurements.insert(point, measurement.clone());
        Ok(measurement)
    }

    pub fn generate_correction(
        &self,
        request: CalibrationRequest,
    ) -> Result<CalibrationResult, String> {
        let missing: Vec<u32> = (1..=10)
            .filter(|key| !self.measurements.contains_key(key))
            .collect();
        if !missing.is_empty() {
            return Err(format!(
                "请先完成五个位置的左右声道测量，缺少记录: {missing:?}"
            ));
        }
        let primary = self
            .measurements
            .get(&1)
            .or_else(|| self.measurements.values().next())
            .ok_or_else(|| "还没有有效测量数据".to_string())?;
        let frequencies = primary.frequencies_hz.clone();
        let measured = average_measurements(
            self.measurements
                .values()
                .map(|measurement| measurement.magnitude_db.as_slice()),
        )
        .ok_or_else(|| "无法平均测量数据".to_string())?;
        let target = target_curve(
            request.target_curve,
            &frequencies,
            request.bass_adjust_db,
            request.treble_adjust_db,
        );
        let filters = if request.use_mixed_phase {
            Vec::new()
        } else {
            design_parametric_eq(
                &frequencies,
                &measured,
                &frequencies,
                &target,
                self.sweep.sample_rate,
                16,
            )
        };
        let spatial_correction = relative_correction_db(&frequencies, &measured, &target);
        let fir_channels = if request.use_mixed_phase {
            [1_u32, 2_u32]
                .iter()
                .map(|key| {
                    let measurement = self.measurements.get(key).unwrap_or(primary);
                    if measurement.magnitude_db.len() != spatial_correction.len() {
                        return Err("左右声道测量频率网格不一致".to_string());
                    }
                    let channel_target: Vec<f32> = measurement
                        .magnitude_db
                        .iter()
                        .zip(&spatial_correction)
                        .map(|(magnitude, correction)| magnitude + correction)
                        .collect();
                    design_mixed_phase_fir(
                        &measurement.impulse_response,
                        &frequencies,
                        &channel_target,
                        FirConfig {
                            sample_rate: self.sweep.sample_rate,
                            filter_length_ms: request.fir_length_ms.clamp(64.0, 150.0),
                            pre_delay_ms: 15.0,
                            ..FirConfig::default()
                        },
                    )
                    .map_err(|error| error.to_string())
                })
                .collect::<Result<Vec<_>, _>>()?
        } else {
            Vec::new()
        };
        let fir_peak_db = fir_channels
            .iter()
            .map(fir_peak_gain_db)
            .fold(0.0_f32, f32::max)
            .max(0.0);
        let preamp_db = if request.use_mixed_phase {
            (-fir_peak_db - 1.0).clamp(-6.0, -3.0)
        } else {
            calculate_preamp(&filters, self.sweep.sample_rate).clamp(-6.0, -3.0)
        };
        let correction_response = if request.use_mixed_phase {
            average_fir_response_db(&fir_channels, &frequencies)
        } else {
            peq_magnitude_response_db(&filters, &frequencies, self.sweep.sample_rate)
        };
        let predicted = measured
            .iter()
            .zip(correction_response)
            .map(|(magnitude, correction)| magnitude + correction)
            .collect();
        Ok(CalibrationResult {
            session_id: self.id.clone(),
            frequencies_hz: frequencies,
            measured_magnitude_db: measured,
            target_magnitude_db: target,
            predicted_magnitude_db: predicted,
            filters,
            preamp_db,
            fir_channels,
        })
    }
}

fn relative_correction_db(frequencies: &[f32], measured: &[f32], target: &[f32]) -> Vec<f32> {
    let reference_values: Vec<f32> = frequencies
        .iter()
        .zip(measured)
        .zip(target)
        .filter(|((frequency, _), _)| **frequency >= 200.0 && **frequency <= 1000.0)
        .map(|((_, measured), target)| target - measured)
        .collect();
    let reference = if reference_values.is_empty() {
        0.0
    } else {
        reference_values.iter().sum::<f32>() / reference_values.len() as f32
    };
    measured
        .iter()
        .zip(target)
        .map(|(measured, target)| target - measured - reference)
        .collect()
}

fn average_fir_response_db(firs: &[MixedPhaseFir], frequencies: &[f32]) -> Vec<f32> {
    if firs.is_empty() {
        return vec![0.0; frequencies.len()];
    }
    let responses: Vec<Vec<f32>> = firs
        .iter()
        .map(|fir| fir_magnitude_response_db(fir, frequencies))
        .collect();
    (0..frequencies.len())
        .map(|index| {
            let linear = responses
                .iter()
                .map(|response| 10.0_f32.powf(response[index] / 20.0))
                .sum::<f32>()
                / responses.len() as f32;
            20.0 * linear.max(1e-10).log10()
        })
        .collect()
}

fn average_measurements<'a>(measurements: impl Iterator<Item = &'a [f32]>) -> Option<Vec<f32>> {
    let values: Vec<&[f32]> = measurements.collect();
    let length = values.first()?.len();
    if values.iter().any(|value| value.len() != length) {
        return None;
    }
    Some(
        (0..length)
            .map(|index| {
                let linear = values
                    .iter()
                    .map(|measurement| 10.0_f32.powf(measurement[index] / 20.0))
                    .sum::<f32>()
                    / values.len() as f32;
                20.0 * linear.max(1e-10).log10()
            })
            .collect(),
    )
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

#[cfg(test)]
mod tests {
    use super::*;

    fn test_session() -> CalibrationSession {
        let frequencies = vec![20.0, 50.0, 100.0, 200.0, 500.0, 1000.0, 2000.0, 3000.0];
        let magnitude = vec![-8.0, -6.0, -3.0, -1.0, 0.0, 0.0, -1.0, -2.0];
        let mut impulse = vec![0.0; 1200];
        impulse[0] = 1.0;
        impulse[7] = 0.25;
        let measurement = MeasurementResult {
            sample_rate: 8_000,
            sweep_offset_samples: 0,
            impulse_response: impulse,
            frequencies_hz: frequencies,
            magnitude_db: magnitude,
        };
        let measurements = (1..=10).map(|key| (key, measurement.clone())).collect();
        CalibrationSession {
            id: "test-session".to_string(),
            sweep: SweepConfig {
                sample_rate: 8_000,
                duration_seconds: 0.5,
                start_hz: 30.0,
                end_hz: 3_000.0,
                amplitude: 0.8,
            },
            measurements,
        }
    }

    #[test]
    fn mixed_phase_mode_does_not_stack_full_peq_and_fir_bits_ut() {
        let result = test_session()
            .generate_correction(CalibrationRequest {
                target_curve: TargetCurve::Flat,
                bass_adjust_db: 0.0,
                treble_adjust_db: 0.0,
                use_mixed_phase: true,
                fir_length_ms: 120.0,
            })
            .unwrap();

        assert!(result.filters.is_empty());
        assert_eq!(result.fir_channels.len(), 2);
        assert!((-6.0..=-3.0).contains(&result.preamp_db));
        assert!(result
            .predicted_magnitude_db
            .iter()
            .all(|value| value.is_finite()));
    }

    #[test]
    fn low_latency_mode_only_returns_peq_bits_ut() {
        let result = test_session()
            .generate_correction(CalibrationRequest {
                target_curve: TargetCurve::Flat,
                bass_adjust_db: 0.0,
                treble_adjust_db: 0.0,
                use_mixed_phase: false,
                fir_length_ms: 120.0,
            })
            .unwrap();

        assert!(result.fir_channels.is_empty());
        assert!(!result.filters.is_empty());
        assert!((-6.0..=-3.0).contains(&result.preamp_db));
    }

    #[test]
    fn correction_requires_all_five_stereo_measurements_bits_ut() {
        let mut session = test_session();
        session.measurements.remove(&10);

        let error = session
            .generate_correction(CalibrationRequest {
                target_curve: TargetCurve::Flat,
                bass_adjust_db: 0.0,
                treble_adjust_db: 0.0,
                use_mixed_phase: false,
                fir_length_ms: 120.0,
            })
            .unwrap_err();

        assert!(error.contains("缺少记录"));
    }

    #[test]
    fn recording_rejects_invalid_sample_rate_and_non_finite_values_bits_ut() {
        let mut session = test_session();

        let sample_rate_error = session.add_recording(1, 0, vec![0.0; 100]).unwrap_err();
        assert!(sample_rate_error.contains("采样率"));

        let invalid_sample_error = session
            .add_recording(1, 8_000, vec![f32::NAN; 4_000])
            .unwrap_err();
        assert!(invalid_sample_error.contains("无效采样值"));
    }
}
