use dsp_core::{
    analyze_recording, analyze_recording_with_noise, calculate_preamp, design_mixed_phase_fir,
    design_parametric_eq_in_band, fir_magnitude_response_db, fir_peak_gain_db, generate_log_sweep,
    peq_magnitude_response_db, target_curve, BiquadFilter, FirConfig, MeasurementResult,
    MixedPhaseFir, SweepConfig, TargetCurve,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use uuid::Uuid;

use crate::microphone::MicrophoneCalibrationProfile;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CalibrationRequest {
    pub target_curve: TargetCurve,
    pub bass_adjust_db: f32,
    pub treble_adjust_db: f32,
    pub use_mixed_phase: bool,
    pub fir_length_ms: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ChannelLayout {
    Stereo,
    Surround51,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MeasurementChannel {
    pub id: String,
    pub label: String,
    pub output_channel: usize,
    pub apo_channel: String,
    pub is_lfe: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NoiseProfileSummary {
    pub sample_rate: u32,
    pub duration_seconds: f32,
    pub rms_dbfs: f32,
    pub peak_dbfs: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChannelCalibrationResult {
    pub id: String,
    pub label: String,
    pub output_channel: usize,
    pub is_lfe: bool,
    pub measured_magnitude_db: Vec<f32>,
    pub target_magnitude_db: Vec<f32>,
    pub predicted_magnitude_db: Vec<f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CalibrationResult {
    pub session_id: String,
    pub frequencies_hz: Vec<f32>,
    pub measured_magnitude_db: Vec<f32>,
    pub target_magnitude_db: Vec<f32>,
    pub predicted_magnitude_db: Vec<f32>,
    pub channel_results: Vec<ChannelCalibrationResult>,
    pub peq_channels: Vec<Vec<BiquadFilter>>,
    pub preamp_db: f32,
    pub fir_channels: Vec<MixedPhaseFir>,
    pub noise_profile: Option<NoiseProfileSummary>,
}

pub struct CalibrationSession {
    pub id: String,
    pub sweep: SweepConfig,
    pub channels: Vec<MeasurementChannel>,
    pub measurements: BTreeMap<u32, MeasurementResult>,
    ambient_noise: Option<Vec<f32>>,
    noise_profile: Option<NoiseProfileSummary>,
    microphone_calibration: Option<MicrophoneCalibrationProfile>,
}

impl CalibrationSession {
    pub fn new(layout: ChannelLayout) -> Result<(Self, Vec<f32>), String> {
        let sweep = SweepConfig::default();
        let samples = generate_log_sweep(sweep).map_err(|error| error.to_string())?;
        Ok((
            Self {
                id: Uuid::new_v4().to_string(),
                sweep,
                channels: channels_for_layout(layout),
                measurements: BTreeMap::new(),
                ambient_noise: None,
                noise_profile: None,
                microphone_calibration: None,
            },
            samples,
        ))
    }

    pub fn set_microphone_calibration(
        &mut self,
        microphone_calibration: Option<MicrophoneCalibrationProfile>,
    ) {
        self.microphone_calibration = microphone_calibration;
    }

    pub fn set_ambient_recording(
        &mut self,
        sample_rate: u32,
        samples: Vec<f32>,
    ) -> Result<NoiseProfileSummary, String> {
        validate_recording(sample_rate, &samples, 10)?;
        if samples.len() < sample_rate as usize * 2 {
            return Err("环境声至少需要连续录制 2 秒".to_string());
        }
        let normalized = if sample_rate == self.sweep.sample_rate {
            samples
        } else {
            resample_linear(&samples, sample_rate, self.sweep.sample_rate)
        };
        let rms = (normalized.iter().map(|sample| sample * sample).sum::<f32>()
            / normalized.len().max(1) as f32)
            .sqrt();
        let peak = normalized
            .iter()
            .copied()
            .map(f32::abs)
            .fold(0.0_f32, f32::max);
        let summary = NoiseProfileSummary {
            sample_rate: self.sweep.sample_rate,
            duration_seconds: normalized.len() as f32 / self.sweep.sample_rate as f32,
            rms_dbfs: amplitude_to_db(rms),
            peak_dbfs: amplitude_to_db(peak),
        };
        self.ambient_noise = Some(normalized);
        self.noise_profile = Some(summary.clone());
        Ok(summary)
    }

    pub fn add_recording(
        &mut self,
        point: u32,
        sample_rate: u32,
        samples: Vec<f32>,
    ) -> Result<MeasurementResult, String> {
        validate_recording(sample_rate, &samples, 15)?;
        let normalized = if sample_rate == self.sweep.sample_rate {
            samples
        } else {
            resample_linear(&samples, sample_rate, self.sweep.sample_rate)
        };
        let mut measurement = if let Some(ambient_noise) = self.ambient_noise.as_deref() {
            analyze_recording_with_noise(&normalized, ambient_noise, self.sweep)
        } else {
            analyze_recording(&normalized, self.sweep)
        }
        .map_err(|error| error.to_string())?;
        apply_microphone_calibration(&mut measurement, self.microphone_calibration.as_ref());
        self.measurements.insert(point, measurement.clone());
        Ok(measurement)
    }

    pub fn generate_correction(
        &self,
        request: CalibrationRequest,
    ) -> Result<CalibrationResult, String> {
        let channel_count = self.channels.len();
        let required_measurements = 5 * channel_count as u32;
        let missing: Vec<u32> = (1..=required_measurements)
            .filter(|key| !self.measurements.contains_key(key))
            .collect();
        if !missing.is_empty() {
            return Err(format!(
                "请先完成五个位置的全部 {} 声道测量，缺少记录: {missing:?}",
                channel_count
            ));
        }
        let mut designed_channels = Vec::with_capacity(channel_count);
        for (channel_index, channel) in self.channels.iter().enumerate() {
            let keys: Vec<u32> = (0..5)
                .map(|point| point * channel_count as u32 + channel_index as u32 + 1)
                .collect();
            let primary = self
                .measurements
                .get(&keys[0])
                .ok_or_else(|| format!("缺少 {} 主听音位记录", channel.label))?;
            let frequencies = primary.frequencies_hz.clone();
            let measured = average_measurements(keys.iter().filter_map(|key| {
                self.measurements
                    .get(key)
                    .map(|measurement| measurement.magnitude_db.as_slice())
            }))
            .ok_or_else(|| format!("无法平均 {} 测量数据", channel.label))?;
            let target = channel_target_curve(channel, &frequencies, &request);
            let (reference_min, reference_max, correction_max) = if channel.is_lfe {
                (40.0, 100.0, 160.0)
            } else {
                (200.0, 1_000.0, 20_000.0)
            };
            let filters = if request.use_mixed_phase {
                Vec::new()
            } else {
                design_parametric_eq_in_band(
                    &frequencies,
                    &measured,
                    &frequencies,
                    &target,
                    self.sweep.sample_rate,
                    if channel.is_lfe { 8 } else { 16 },
                    reference_min,
                    reference_max,
                    20.0,
                    correction_max,
                )
            };
            let spatial_correction = relative_correction_db(
                &frequencies,
                &measured,
                &target,
                reference_min,
                reference_max,
                correction_max,
            );
            let fir = if request.use_mixed_phase {
                let primary_target: Vec<f32> = primary
                    .magnitude_db
                    .iter()
                    .zip(&spatial_correction)
                    .map(|(magnitude, correction)| magnitude + correction)
                    .collect();
                Some(
                    design_mixed_phase_fir(
                        &primary.impulse_response,
                        &frequencies,
                        &primary_target,
                        FirConfig {
                            sample_rate: self.sweep.sample_rate,
                            filter_length_ms: request.fir_length_ms.clamp(64.0, 150.0),
                            pre_delay_ms: 15.0,
                            ..FirConfig::default()
                        },
                    )
                    .map_err(|error| error.to_string())?,
                )
            } else {
                None
            };
            let correction_response = if let Some(fir) = fir.as_ref() {
                fir_magnitude_response_db(fir, &frequencies)
            } else {
                peq_magnitude_response_db(&filters, &frequencies, self.sweep.sample_rate)
            };
            let predicted = measured
                .iter()
                .zip(correction_response)
                .map(|(magnitude, correction)| magnitude + correction)
                .collect();
            designed_channels.push(DesignedChannel {
                curve: ChannelCalibrationResult {
                    id: channel.id.clone(),
                    label: channel.label.clone(),
                    output_channel: channel.output_channel,
                    is_lfe: channel.is_lfe,
                    measured_magnitude_db: measured,
                    target_magnitude_db: target,
                    predicted_magnitude_db: predicted,
                },
                filters,
                fir,
            });
        }

        let fir_channels: Vec<MixedPhaseFir> = designed_channels
            .iter()
            .filter_map(|channel| channel.fir.clone())
            .collect();
        let peq_channels: Vec<Vec<BiquadFilter>> = designed_channels
            .iter()
            .map(|channel| channel.filters.clone())
            .collect();
        let fir_peak_db = fir_channels
            .iter()
            .map(fir_peak_gain_db)
            .fold(0.0_f32, f32::max)
            .max(0.0);
        let preamp_db = if request.use_mixed_phase {
            (-fir_peak_db - 1.0).clamp(-6.0, -3.0)
        } else {
            peq_channels
                .iter()
                .map(|filters| calculate_preamp(filters, self.sweep.sample_rate))
                .fold(0.0_f32, f32::min)
                .clamp(-6.0, -3.0)
        };
        let displayed_channels: Vec<&ChannelCalibrationResult> = designed_channels
            .iter()
            .map(|channel| &channel.curve)
            .filter(|channel| !channel.is_lfe)
            .collect();
        let displayed_channels = if displayed_channels.is_empty() {
            designed_channels
                .iter()
                .map(|channel| &channel.curve)
                .collect()
        } else {
            displayed_channels
        };
        let frequencies = self
            .measurements
            .values()
            .next()
            .map(|measurement| measurement.frequencies_hz.clone())
            .ok_or_else(|| "还没有有效测量数据".to_string())?;
        let measured = average_measurements(
            displayed_channels
                .iter()
                .map(|channel| channel.measured_magnitude_db.as_slice()),
        )
        .ok_or_else(|| "无法生成汇总测量曲线".to_string())?;
        let target = average_measurements(
            displayed_channels
                .iter()
                .map(|channel| channel.target_magnitude_db.as_slice()),
        )
        .ok_or_else(|| "无法生成汇总目标曲线".to_string())?;
        let predicted = average_measurements(
            displayed_channels
                .iter()
                .map(|channel| channel.predicted_magnitude_db.as_slice()),
        )
        .ok_or_else(|| "无法生成汇总预测曲线".to_string())?;
        Ok(CalibrationResult {
            session_id: self.id.clone(),
            frequencies_hz: frequencies,
            measured_magnitude_db: measured,
            target_magnitude_db: target,
            predicted_magnitude_db: predicted,
            channel_results: designed_channels
                .iter()
                .map(|channel| channel.curve.clone())
                .collect(),
            peq_channels,
            preamp_db,
            fir_channels,
            noise_profile: self.noise_profile.clone(),
        })
    }
}

struct DesignedChannel {
    curve: ChannelCalibrationResult,
    filters: Vec<BiquadFilter>,
    fir: Option<MixedPhaseFir>,
}

fn apply_microphone_calibration(
    measurement: &mut MeasurementResult,
    calibration: Option<&MicrophoneCalibrationProfile>,
) {
    let Some(calibration) = calibration else {
        return;
    };
    for (frequency, magnitude) in measurement
        .frequencies_hz
        .iter()
        .zip(&mut measurement.magnitude_db)
    {
        *magnitude += calibration.correction_db(*frequency);
    }
}

fn channels_for_layout(layout: ChannelLayout) -> Vec<MeasurementChannel> {
    let channel =
        |id: &str, label: &str, output_channel: usize, apo_channel: &str, is_lfe: bool| {
            MeasurementChannel {
                id: id.to_string(),
                label: label.to_string(),
                output_channel,
                apo_channel: apo_channel.to_string(),
                is_lfe,
            }
        };
    match layout {
        ChannelLayout::Stereo => vec![
            channel("front-left", "左前置音箱", 0, "L", false),
            channel("front-right", "右前置音箱", 1, "R", false),
        ],
        ChannelLayout::Surround51 => vec![
            channel("front-left", "左前置音箱", 0, "L", false),
            channel("front-right", "右前置音箱", 1, "R", false),
            channel("center", "中置音箱", 2, "C", false),
            channel("subwoofer", "低频效果声道", 3, "LFE", true),
            channel("surround-left", "左环绕音箱", 4, "SL", false),
            channel("surround-right", "右环绕音箱", 5, "SR", false),
        ],
    }
}

fn channel_target_curve(
    channel: &MeasurementChannel,
    frequencies: &[f32],
    request: &CalibrationRequest,
) -> Vec<f32> {
    let mut target = target_curve(
        request.target_curve,
        frequencies,
        request.bass_adjust_db,
        request.treble_adjust_db,
    );
    if channel.is_lfe {
        for (frequency, value) in frequencies.iter().zip(&mut target) {
            if *frequency > 120.0 {
                *value = -24.0 * (*frequency / 120.0).log2().clamp(0.0, 1.0);
            }
        }
    }
    target
}

fn validate_recording(
    sample_rate: u32,
    samples: &[f32],
    maximum_seconds: usize,
) -> Result<(), String> {
    if !(8_000..=192_000).contains(&sample_rate) {
        return Err("录音采样率必须在 8 kHz 至 192 kHz 之间".to_string());
    }
    if samples.len() > sample_rate as usize * maximum_seconds {
        return Err(format!("单次录音超过 {maximum_seconds} 秒限制"));
    }
    if samples.iter().any(|sample| !sample.is_finite()) {
        return Err("录音包含无效采样值".to_string());
    }
    Ok(())
}

fn amplitude_to_db(amplitude: f32) -> f32 {
    20.0 * amplitude.max(1e-8).log10()
}

fn relative_correction_db(
    frequencies: &[f32],
    measured: &[f32],
    target: &[f32],
    reference_min_hz: f32,
    reference_max_hz: f32,
    correction_max_hz: f32,
) -> Vec<f32> {
    let reference_values: Vec<f32> = frequencies
        .iter()
        .zip(measured)
        .zip(target)
        .filter(|((frequency, _), _)| {
            **frequency >= reference_min_hz && **frequency <= reference_max_hz
        })
        .map(|((_, measured), target)| target - measured)
        .collect();
    let reference = if reference_values.is_empty() {
        0.0
    } else {
        reference_values.iter().sum::<f32>() / reference_values.len() as f32
    };
    frequencies
        .iter()
        .zip(measured)
        .zip(target)
        .map(|((frequency, measured), target)| {
            if *frequency <= correction_max_hz {
                target - measured - reference
            } else {
                0.0
            }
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
            channels: channels_for_layout(ChannelLayout::Stereo),
            measurements,
            ambient_noise: None,
            noise_profile: None,
            microphone_calibration: None,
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

        assert!(result.peq_channels.iter().all(Vec::is_empty));
        assert_eq!(result.fir_channels.len(), 2);
        assert_eq!(result.channel_results.len(), 2);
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
        assert!(result
            .peq_channels
            .iter()
            .all(|filters| !filters.is_empty()));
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

    #[test]
    fn surround_layout_generates_six_channel_specific_corrections_bits_ut() {
        let mut session = test_session();
        session.channels = channels_for_layout(ChannelLayout::Surround51);
        let template = session.measurements.get(&1).unwrap().clone();
        session.measurements = (1..=30).map(|key| (key, template.clone())).collect();

        let result = session
            .generate_correction(CalibrationRequest {
                target_curve: TargetCurve::Flat,
                bass_adjust_db: 0.0,
                treble_adjust_db: 0.0,
                use_mixed_phase: false,
                fir_length_ms: 120.0,
            })
            .unwrap();

        assert_eq!(result.channel_results.len(), 6);
        assert_eq!(result.peq_channels.len(), 6);
        assert_eq!(result.channel_results[3].id, "subwoofer");
        assert!(result.peq_channels[3]
            .iter()
            .all(|filter| filter.frequency_hz <= 160.0));
    }

    #[test]
    fn ambient_recording_requires_two_seconds_and_persists_summary_bits_ut() {
        let mut session = test_session();
        let short_error = session
            .set_ambient_recording(8_000, vec![0.0; 8_000])
            .unwrap_err();
        assert!(short_error.contains("2 秒"));

        let mut ambient = vec![0.01; 16_000];
        ambient[0] = 0.1;
        let summary = session.set_ambient_recording(8_000, ambient).unwrap();
        assert_eq!(summary.duration_seconds, 2.0);
        assert!(summary.rms_dbfs < -30.0);
        assert!((summary.peak_dbfs + 20.0).abs() < 0.1);
    }

    #[test]
    fn microphone_calibration_is_added_to_measured_response_bits_ut() {
        let calibration = crate::microphone::parse_calibration_file(
            "constant.cal".to_string(),
            "20 2.0\n20000 2.0".to_string(),
        )
        .unwrap();
        let mut measurement = MeasurementResult {
            sample_rate: 48_000,
            sweep_offset_samples: 0,
            impulse_response: vec![1.0],
            frequencies_hz: vec![20.0, 1_000.0, 20_000.0],
            magnitude_db: vec![-4.0, 0.0, 3.0],
        };

        apply_microphone_calibration(&mut measurement, Some(&calibration));

        assert_eq!(measurement.magnitude_db, vec![-2.0, 2.0, 5.0]);
    }
}
