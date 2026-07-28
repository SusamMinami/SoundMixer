use dsp_core::{
    analyze_distance_recording, analyze_moving_microphone, analyze_moving_microphone_with_noise,
    analyze_recording, analyze_recording_with_noise, calculate_preamp, design_mixed_phase_fir,
    design_parametric_eq_in_band, fir_magnitude_response_db, fir_peak_gain_db, generate_log_sweep,
    peq_magnitude_response_db, target_curve, BiquadFilter, DistanceError, DistanceTestPlan,
    FirConfig, MeasurementResult, MixedPhaseFir, SweepConfig, TargetCurve,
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
pub enum ChannelLayout {
    #[serde(rename = "stereo")]
    Stereo,
    #[serde(rename = "surround-4.0")]
    Surround40,
    #[serde(rename = "surround-5.1")]
    Surround51,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ListeningMode {
    FixedPosition,
    WholeRoom,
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
    #[serde(default)]
    pub residual_db: Option<f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DistanceChannelCompensation {
    pub id: String,
    pub label: String,
    pub output_channel: usize,
    pub arrival_offset_ms: f32,
    pub relative_distance_m: f32,
    pub compensation_delay_ms: f32,
    pub repeatability_ms: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DistanceCompensationResult {
    pub clock_drift_ppm: f32,
    pub reference_channel: usize,
    pub channels: Vec<DistanceChannelCompensation>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubwooferIntegrationResult {
    pub recommended_crossover_hz: f32,
    pub recommended_phase_deg: u16,
    pub phase_advantage_db: f32,
    pub level_adjustment_db: f32,
    pub crossover_integration_db: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VerificationChannelResult {
    pub id: String,
    pub label: String,
    pub output_channel: usize,
    pub is_lfe: bool,
    pub frequencies_hz: Vec<f32>,
    pub before_magnitude_db: Vec<f32>,
    pub verified_magnitude_db: Vec<f32>,
    pub target_magnitude_db: Vec<f32>,
    pub before_error_db: f32,
    pub verified_error_db: f32,
    pub improvement_db: f32,
    #[serde(default)]
    pub before_reference_level_db: f32,
    #[serde(default)]
    pub verified_reference_level_db: f32,
    #[serde(default)]
    pub low_mid_before_error_db: Option<f32>,
    #[serde(default)]
    pub low_mid_verified_error_db: Option<f32>,
    #[serde(default)]
    pub midrange_before_error_db: Option<f32>,
    #[serde(default)]
    pub midrange_verified_error_db: Option<f32>,
    #[serde(default)]
    pub before_residual_db: Option<f32>,
    #[serde(default)]
    pub verified_residual_db: Option<f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CalibrationResult {
    pub session_id: String,
    pub listening_mode: ListeningMode,
    pub frequencies_hz: Vec<f32>,
    pub measured_magnitude_db: Vec<f32>,
    pub target_magnitude_db: Vec<f32>,
    pub predicted_magnitude_db: Vec<f32>,
    pub channel_results: Vec<ChannelCalibrationResult>,
    pub peq_channels: Vec<Vec<BiquadFilter>>,
    pub preamp_db: f32,
    pub fir_channels: Vec<MixedPhaseFir>,
    pub noise_profile: Option<NoiseProfileSummary>,
    #[serde(default)]
    pub delay_channels_ms: Vec<f32>,
    #[serde(default)]
    pub distance_compensation: Option<DistanceCompensationResult>,
}

pub struct CalibrationSession {
    pub id: String,
    pub sweep: SweepConfig,
    pub channels: Vec<MeasurementChannel>,
    pub listening_mode: ListeningMode,
    pub measurements: BTreeMap<u32, MeasurementResult>,
    ambient_noise: Option<Vec<f32>>,
    noise_profile: Option<NoiseProfileSummary>,
    microphone_calibration: Option<MicrophoneCalibrationProfile>,
    distance_plan: Option<DistanceTestPlan>,
    distance_compensation: Option<DistanceCompensationResult>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CalibrationSessionState {
    pub id: String,
    pub sweep: SweepConfig,
    pub channels: Vec<MeasurementChannel>,
    pub listening_mode: ListeningMode,
    pub ambient_noise: Option<Vec<f32>>,
    pub noise_profile: Option<NoiseProfileSummary>,
    pub microphone_calibration: Option<MicrophoneCalibrationProfile>,
    pub distance_plan: Option<DistanceTestPlan>,
    pub distance_compensation: Option<DistanceCompensationResult>,
}

impl CalibrationSession {
    pub fn new(
        layout: ChannelLayout,
        listening_mode: ListeningMode,
    ) -> Result<(Self, Vec<f32>), String> {
        let sweep = SweepConfig::default();
        let samples = generate_log_sweep(sweep).map_err(|error| error.to_string())?;
        Ok((
            Self {
                id: Uuid::new_v4().to_string(),
                sweep,
                channels: channels_for_layout(layout),
                listening_mode,
                measurements: BTreeMap::new(),
                ambient_noise: None,
                noise_profile: None,
                microphone_calibration: None,
                distance_plan: None,
                distance_compensation: None,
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

    pub fn persistent_state(&self) -> CalibrationSessionState {
        CalibrationSessionState {
            id: self.id.clone(),
            sweep: self.sweep,
            channels: self.channels.clone(),
            listening_mode: self.listening_mode,
            ambient_noise: self.ambient_noise.clone(),
            noise_profile: self.noise_profile.clone(),
            microphone_calibration: self.microphone_calibration.clone(),
            distance_plan: self.distance_plan.clone(),
            distance_compensation: self.distance_compensation.clone(),
        }
    }

    pub fn restore(
        state: CalibrationSessionState,
        measurements: BTreeMap<u32, MeasurementResult>,
    ) -> Self {
        Self {
            id: state.id,
            sweep: state.sweep,
            channels: state.channels,
            listening_mode: state.listening_mode,
            measurements,
            ambient_noise: state.ambient_noise,
            noise_profile: state.noise_profile,
            microphone_calibration: state.microphone_calibration,
            distance_plan: state.distance_plan,
            distance_compensation: state.distance_compensation,
        }
    }

    pub fn remove_measurement(&mut self, key: u32) {
        self.measurements.remove(&key);
    }

    pub fn clear_measurements(&mut self) {
        self.measurements.clear();
    }

    pub fn noise_profile(&self) -> Option<NoiseProfileSummary> {
        self.noise_profile.clone()
    }

    pub fn distance_compensation(&self) -> Option<DistanceCompensationResult> {
        self.distance_compensation.clone()
    }

    pub fn prepare_distance_test(&mut self) -> Result<DistanceTestPlan, String> {
        if self.listening_mode != ListeningMode::FixedPosition {
            return Err("全屋背景音乐模式不使用单点距离补偿".to_string());
        }
        let measured_channels = self
            .channels
            .iter()
            .enumerate()
            .filter(|(_, channel)| !channel.is_lfe)
            .map(|(index, _)| index)
            .collect();
        let plan = DistanceTestPlan::new_for_channels(
            self.sweep.sample_rate,
            self.channels.len(),
            measured_channels,
        )
        .map_err(distance_error_message)?;
        self.distance_plan = Some(plan.clone());
        Ok(plan)
    }

    pub fn distance_test_plan(&self) -> Result<DistanceTestPlan, String> {
        self.distance_plan
            .clone()
            .ok_or_else(|| "请先准备距离测试".to_string())
    }

    pub fn add_distance_recording(
        &mut self,
        sample_rate: u32,
        samples: Vec<f32>,
    ) -> Result<DistanceCompensationResult, String> {
        if self.listening_mode != ListeningMode::FixedPosition {
            return Err("全屋背景音乐模式不使用单点距离补偿".to_string());
        }
        validate_recording(sample_rate, &samples, 20)?;
        let plan = self.distance_test_plan()?;
        let analysis = analyze_distance_recording(&samples, sample_rate, &plan)
            .map_err(distance_error_message)?;
        let channels = analysis
            .channels
            .into_iter()
            .map(|result| {
                let channel = self
                    .channels
                    .get(result.channel_index)
                    .ok_or_else(|| "距离测试声道索引无效".to_string())?;
                Ok(DistanceChannelCompensation {
                    id: channel.id.clone(),
                    label: channel.label.clone(),
                    output_channel: channel.output_channel,
                    arrival_offset_ms: result.arrival_offset_ms,
                    relative_distance_m: result.relative_distance_m,
                    compensation_delay_ms: result.compensation_delay_ms,
                    repeatability_ms: result.repeatability_ms,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        let result = DistanceCompensationResult {
            clock_drift_ppm: analysis.clock_drift_ppm,
            reference_channel: analysis.reference_channel,
            channels,
        };
        self.distance_compensation = Some(result.clone());
        Ok(result)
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
        let measurement = self.analyze_auxiliary_recording(sample_rate, samples)?;
        self.measurements.insert(point, measurement.clone());
        Ok(measurement)
    }

    pub fn analyze_auxiliary_recording(
        &self,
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
        Ok(measurement)
    }

    pub fn analyze_verification_recording(
        &self,
        correction: &CalibrationResult,
        channel_index: usize,
        sample_rate: u32,
        samples: Vec<f32>,
    ) -> Result<VerificationChannelResult, String> {
        let verification = if self.listening_mode == ListeningMode::WholeRoom {
            self.analyze_room_scan_recording(sample_rate, samples)?
        } else {
            self.analyze_auxiliary_recording(sample_rate, samples)?
        };
        self.build_verification_result(correction, channel_index, &verification)
    }

    fn build_verification_result(
        &self,
        correction: &CalibrationResult,
        channel_index: usize,
        verification: &MeasurementResult,
    ) -> Result<VerificationChannelResult, String> {
        let channel = self
            .channels
            .get(channel_index)
            .ok_or_else(|| "校正验证声道索引无效".to_string())?;
        let baseline_key = channel_index as u32 + 1;
        let baseline = self
            .measurements
            .get(&baseline_key)
            .ok_or_else(|| format!("缺少 {} 主听音位原始记录", channel.label))?;
        let corrected = correction
            .channel_results
            .iter()
            .find(|result| result.output_channel == channel.output_channel)
            .ok_or_else(|| format!("缺少 {} 校正目标", channel.label))?;
        if baseline.frequencies_hz != verification.frequencies_hz
            || baseline.magnitude_db.len() != corrected.target_magnitude_db.len()
        {
            return Err("校正验证频率网格不一致".to_string());
        }
        let (reference_min, reference_max, maximum_hz) = if channel.is_lfe {
            (40.0, 100.0, 160.0)
        } else {
            (200.0, 1_000.0, 12_000.0)
        };
        let before_reference_level = response_reference_level(
            &baseline.frequencies_hz,
            &baseline.magnitude_db,
            reference_min,
            reference_max,
        );
        let verified_reference_level = response_reference_level(
            &verification.frequencies_hz,
            &verification.magnitude_db,
            reference_min,
            reference_max,
        );
        let before = normalize_response(
            &baseline.frequencies_hz,
            &baseline.magnitude_db,
            reference_min,
            reference_max,
        );
        let verified = normalize_response(
            &verification.frequencies_hz,
            &verification.magnitude_db,
            reference_min,
            reference_max,
        );
        let before_error = response_rms_error(
            &baseline.frequencies_hz,
            &before,
            &corrected.target_magnitude_db,
            maximum_hz,
        );
        let verified_error = response_rms_error(
            &verification.frequencies_hz,
            &verified,
            &corrected.target_magnitude_db,
            maximum_hz,
        );
        let band_error = |values: &[f32], minimum_hz: f32, maximum_hz: f32| {
            response_rms_error_in_band(
                &verification.frequencies_hz,
                values,
                &corrected.target_magnitude_db,
                minimum_hz,
                maximum_hz,
            )
        };
        let (low_mid_before_error, low_mid_verified_error) = if channel.is_lfe {
            (None, None)
        } else {
            (
                Some(band_error(&before, 100.0, 300.0)),
                Some(band_error(&verified, 100.0, 300.0)),
            )
        };
        let (midrange_before_error, midrange_verified_error) = if channel.is_lfe {
            (None, None)
        } else {
            (
                Some(band_error(&before, 300.0, 2_000.0)),
                Some(band_error(&verified, 300.0, 2_000.0)),
            )
        };
        Ok(VerificationChannelResult {
            id: channel.id.clone(),
            label: channel.label.clone(),
            output_channel: channel.output_channel,
            is_lfe: channel.is_lfe,
            frequencies_hz: verification.frequencies_hz.clone(),
            before_magnitude_db: before,
            verified_magnitude_db: verified,
            target_magnitude_db: corrected.target_magnitude_db.clone(),
            before_error_db: before_error,
            verified_error_db: verified_error,
            improvement_db: before_error - verified_error,
            before_reference_level_db: before_reference_level,
            verified_reference_level_db: verified_reference_level,
            low_mid_before_error_db: low_mid_before_error,
            low_mid_verified_error_db: low_mid_verified_error,
            midrange_before_error_db: midrange_before_error,
            midrange_verified_error_db: midrange_verified_error,
            before_residual_db: baseline.residual_db,
            verified_residual_db: verification.residual_db,
        })
    }

    pub fn add_room_scan_recording(
        &mut self,
        channel_index: usize,
        sample_rate: u32,
        samples: Vec<f32>,
    ) -> Result<MeasurementResult, String> {
        if self.listening_mode != ListeningMode::WholeRoom {
            return Err("当前会话不是全屋覆盖测量".to_string());
        }
        if channel_index >= self.channels.len() {
            return Err("全屋扫描声道索引无效".to_string());
        }
        let measurement = self.analyze_room_scan_recording(sample_rate, samples)?;
        self.measurements
            .insert(channel_index as u32 + 1, measurement.clone());
        Ok(measurement)
    }

    fn analyze_room_scan_recording(
        &self,
        sample_rate: u32,
        samples: Vec<f32>,
    ) -> Result<MeasurementResult, String> {
        validate_recording(sample_rate, &samples, 35)?;
        if samples.len() < sample_rate as usize * 8 {
            return Err("全屋扫描至少需要连续录制 8 秒".to_string());
        }
        let normalized = if sample_rate == self.sweep.sample_rate {
            samples
        } else {
            resample_linear(&samples, sample_rate, self.sweep.sample_rate)
        };
        let mut measurement = if let Some(ambient_noise) = self.ambient_noise.as_deref() {
            analyze_moving_microphone_with_noise(&normalized, ambient_noise, self.sweep.sample_rate)
        } else {
            analyze_moving_microphone(&normalized, self.sweep.sample_rate)
        }
        .map_err(|error| error.to_string())?;
        apply_microphone_calibration(&mut measurement, self.microphone_calibration.as_ref());
        Ok(measurement)
    }

    pub fn generate_correction(
        &self,
        request: CalibrationRequest,
    ) -> Result<CalibrationResult, String> {
        if self.listening_mode == ListeningMode::WholeRoom && request.use_mixed_phase {
            return Err("全屋移动测量没有固定相位参考，只支持低延迟 PEQ".to_string());
        }
        let channel_count = self.channels.len();
        let position_count = if self.listening_mode == ListeningMode::FixedPosition {
            5
        } else {
            1
        };
        let required_measurements = position_count * channel_count as u32;
        let missing: Vec<u32> = (1..=required_measurements)
            .filter(|key| !self.measurements.contains_key(key))
            .collect();
        if !missing.is_empty() {
            return Err(format!(
                "请先完成{}的全部 {} 声道测量，缺少记录: {missing:?}",
                if self.listening_mode == ListeningMode::FixedPosition {
                    "五个位置"
                } else {
                    "全屋扫描"
                },
                channel_count,
            ));
        }
        let mut designed_channels = Vec::with_capacity(channel_count);
        for (channel_index, channel) in self.channels.iter().enumerate() {
            let keys: Vec<u32> = (0..position_count)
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
                    residual_db: average_optional_residual(keys.iter().filter_map(|key| {
                        self.measurements
                            .get(key)
                            .and_then(|measurement| measurement.residual_db)
                    })),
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
            listening_mode: self.listening_mode,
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
            delay_channels_ms: self.distance_compensation.as_ref().map_or_else(
                || vec![0.0; channel_count],
                |result| {
                    let mut delays = vec![0.0; channel_count];
                    for channel in &result.channels {
                        if let Some(delay) = delays.get_mut(channel.output_channel) {
                            *delay = channel.compensation_delay_ms;
                        }
                    }
                    delays
                },
            ),
            distance_compensation: self.distance_compensation.clone(),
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

pub fn estimate_subwoofer_crossover(baseline: &MeasurementResult) -> Result<f32, String> {
    let normalized = normalized_measurement(baseline)?;
    let candidates: Vec<(f32, f32)> = baseline
        .frequencies_hz
        .iter()
        .copied()
        .zip(normalized)
        .filter(|(frequency, _)| (40.0..=180.0).contains(frequency))
        .collect();
    let (frequency, _) = candidates
        .into_iter()
        .min_by(|left, right| {
            (left.1 + 6.0)
                .abs()
                .partial_cmp(&(right.1 + 6.0).abs())
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .ok_or_else(|| "主音箱测量缺少 40–180 Hz 的有效频点".to_string())?;
    Ok(((frequency / 5.0).round() * 5.0).clamp(50.0, 150.0))
}

pub fn analyze_subwoofer_integration(
    baseline: &MeasurementResult,
    phase_zero: &MeasurementResult,
    phase_inverted: &MeasurementResult,
) -> Result<SubwooferIntegrationResult, String> {
    validate_matching_measurements(baseline, phase_zero)?;
    validate_matching_measurements(baseline, phase_inverted)?;

    let crossover = estimate_subwoofer_crossover(baseline)?;
    let baseline_curve = normalized_measurement(baseline)?;
    let phase_zero_curve = normalized_measurement(phase_zero)?;
    let phase_inverted_curve = normalized_measurement(phase_inverted)?;
    let band_min = (crossover / 1.45).max(35.0);
    let band_max = (crossover * 1.45).min(200.0);
    let zero_score = integration_score(
        &baseline.frequencies_hz,
        &phase_zero_curve,
        band_min,
        band_max,
    )?;
    let inverted_score = integration_score(
        &baseline.frequencies_hz,
        &phase_inverted_curve,
        band_min,
        band_max,
    )?;
    let (recommended_phase_deg, selected_curve, selected_score) = if zero_score >= inverted_score {
        (0, &phase_zero_curve, zero_score)
    } else {
        (180, &phase_inverted_curve, inverted_score)
    };
    let baseline_score = band_average(
        &baseline.frequencies_hz,
        &baseline_curve,
        band_min,
        band_max,
    )?;
    let low_band_max = (crossover * 0.75).clamp(50.0, 110.0);
    let low_level = band_average(&baseline.frequencies_hz, selected_curve, 30.0, low_band_max)?;
    let raw_level_adjustment = 3.0 - low_level;
    let level_adjustment_db = if raw_level_adjustment.abs() < 1.0 {
        0.0
    } else {
        raw_level_adjustment.clamp(-6.0, 6.0)
    };

    Ok(SubwooferIntegrationResult {
        recommended_crossover_hz: crossover,
        recommended_phase_deg,
        phase_advantage_db: (zero_score - inverted_score).abs(),
        level_adjustment_db,
        crossover_integration_db: selected_score - baseline_score,
    })
}

fn normalized_measurement(measurement: &MeasurementResult) -> Result<Vec<f32>, String> {
    if measurement.frequencies_hz.len() != measurement.magnitude_db.len()
        || measurement.frequencies_hz.len() < 16
        || measurement
            .frequencies_hz
            .iter()
            .any(|value| !value.is_finite() || *value <= 0.0)
        || measurement
            .magnitude_db
            .iter()
            .any(|value| !value.is_finite())
    {
        return Err("低音炮测试频响数据无效".to_string());
    }
    let reference = band_average(
        &measurement.frequencies_hz,
        &measurement.magnitude_db,
        250.0,
        1_000.0,
    )?;
    Ok(measurement
        .magnitude_db
        .iter()
        .map(|value| value - reference)
        .collect())
}

fn validate_matching_measurements(
    reference: &MeasurementResult,
    candidate: &MeasurementResult,
) -> Result<(), String> {
    if reference.frequencies_hz.len() != candidate.frequencies_hz.len()
        || reference
            .frequencies_hz
            .iter()
            .zip(&candidate.frequencies_hz)
            .any(|(left, right)| (left - right).abs() > left.max(*right) * 0.001)
    {
        return Err("三次低音炮测试的频率网格不一致，请重新测试".to_string());
    }
    Ok(())
}

fn integration_score(
    frequencies: &[f32],
    magnitudes: &[f32],
    minimum_hz: f32,
    maximum_hz: f32,
) -> Result<f32, String> {
    let values: Vec<f32> = frequencies
        .iter()
        .zip(magnitudes)
        .filter(|(frequency, _)| **frequency >= minimum_hz && **frequency <= maximum_hz)
        .map(|(_, magnitude)| *magnitude)
        .collect();
    if values.len() < 4 {
        return Err("低音炮分频附近的有效频点不足".to_string());
    }
    let average = values.iter().sum::<f32>() / values.len() as f32;
    let deviation = (values
        .iter()
        .map(|value| (value - average).powi(2))
        .sum::<f32>()
        / values.len() as f32)
        .sqrt();
    Ok(average - deviation * 0.35)
}

fn band_average(
    frequencies: &[f32],
    magnitudes: &[f32],
    minimum_hz: f32,
    maximum_hz: f32,
) -> Result<f32, String> {
    let values: Vec<f32> = frequencies
        .iter()
        .zip(magnitudes)
        .filter(|(frequency, magnitude)| {
            **frequency >= minimum_hz && **frequency <= maximum_hz && magnitude.is_finite()
        })
        .map(|(_, magnitude)| *magnitude)
        .collect();
    if values.len() < 4 {
        return Err(format!(
            "测量缺少 {minimum_hz:.0}–{maximum_hz:.0} Hz 的有效频点"
        ));
    }
    Ok(values.iter().sum::<f32>() / values.len() as f32)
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
        ChannelLayout::Surround40 => vec![
            channel("front-left", "左前置音箱", 0, "1", false),
            channel("front-right", "右前置音箱", 1, "2", false),
            channel("surround-left", "左后环绕音箱", 2, "3", false),
            channel("surround-right", "右后环绕音箱", 3, "4", false),
        ],
        ChannelLayout::Surround51 => vec![
            channel("front-left", "左前置音箱", 0, "1", false),
            channel("front-right", "右前置音箱", 1, "2", false),
            channel("center", "中置音箱", 2, "3", false),
            channel("subwoofer", "低频效果声道", 3, "4", true),
            channel("surround-left", "左环绕音箱", 4, "5", false),
            channel("surround-right", "右环绕音箱", 5, "6", false),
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

fn distance_error_message(error: DistanceError) -> String {
    match error {
        DistanceError::InvalidConfig => "距离测试声道或采样率配置无效".to_string(),
        DistanceError::RecordingTooShort => "距离测试录音过短，请保持连接后重试".to_string(),
        DistanceError::ProbeNotDetected => {
            "无法稳定识别距离探测音，请提高信噪比并保持手机静止".to_string()
        }
        DistanceError::ExcessiveClockDrift => {
            "手机录音时钟漂移超出安全范围，无法可靠换算距离".to_string()
        }
        DistanceError::UnstableMeasurement => {
            "三轮距离结果差异过大，请减少移动和环境噪声后重试".to_string()
        }
    }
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

fn normalize_response(
    frequencies: &[f32],
    values: &[f32],
    reference_min_hz: f32,
    reference_max_hz: f32,
) -> Vec<f32> {
    let reference =
        response_reference_level(frequencies, values, reference_min_hz, reference_max_hz);
    values.iter().map(|value| value - reference).collect()
}

fn response_reference_level(
    frequencies: &[f32],
    values: &[f32],
    reference_min_hz: f32,
    reference_max_hz: f32,
) -> f32 {
    let reference_values: Vec<f32> = frequencies
        .iter()
        .zip(values)
        .filter(|(frequency, value)| {
            **frequency >= reference_min_hz && **frequency <= reference_max_hz && value.is_finite()
        })
        .map(|(_, value)| *value)
        .collect();
    if reference_values.is_empty() {
        0.0
    } else {
        reference_values.iter().sum::<f32>() / reference_values.len() as f32
    }
}

fn response_rms_error(frequencies: &[f32], values: &[f32], target: &[f32], maximum_hz: f32) -> f32 {
    response_rms_error_in_band(frequencies, values, target, 40.0, maximum_hz)
}

fn response_rms_error_in_band(
    frequencies: &[f32],
    values: &[f32],
    target: &[f32],
    minimum_hz: f32,
    maximum_hz: f32,
) -> f32 {
    let errors: Vec<f32> = frequencies
        .iter()
        .zip(values)
        .zip(target)
        .filter(|((frequency, value), target)| {
            **frequency >= minimum_hz
                && **frequency <= maximum_hz
                && value.is_finite()
                && target.is_finite()
        })
        .map(|((_, value), target)| value - target)
        .collect();
    if errors.is_empty() {
        return 0.0;
    }
    (errors.iter().map(|error| error * error).sum::<f32>() / errors.len() as f32).sqrt()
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

fn average_optional_residual(values: impl Iterator<Item = f32>) -> Option<f32> {
    let values: Vec<f32> = values.filter(|value| value.is_finite()).collect();
    if values.is_empty() {
        None
    } else {
        Some(values.iter().sum::<f32>() / values.len() as f32)
    }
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
            residual_db: None,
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
            listening_mode: ListeningMode::FixedPosition,
            measurements,
            ambient_noise: None,
            noise_profile: None,
            microphone_calibration: None,
            distance_plan: None,
            distance_compensation: None,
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
    fn whole_room_mode_uses_one_spatial_average_per_channel_and_rejects_fir_bits_ut() {
        let mut session = test_session();
        session.listening_mode = ListeningMode::WholeRoom;
        session.measurements.retain(|key, _| *key <= 2);
        for measurement in session.measurements.values_mut() {
            measurement.impulse_response.clear();
        }
        let request = CalibrationRequest {
            target_curve: TargetCurve::Flat,
            bass_adjust_db: 0.0,
            treble_adjust_db: 0.0,
            use_mixed_phase: false,
            fir_length_ms: 120.0,
        };
        let result = session.generate_correction(request.clone()).unwrap();

        assert_eq!(result.listening_mode, ListeningMode::WholeRoom);
        assert_eq!(result.peq_channels.len(), 2);
        assert!(result.fir_channels.is_empty());

        let error = session
            .generate_correction(CalibrationRequest {
                use_mixed_phase: true,
                ..request
            })
            .unwrap_err();
        assert!(error.contains("只支持低延迟 PEQ"));
    }

    #[test]
    fn distance_compensation_is_fixed_position_only_and_flows_into_correction_bits_ut() {
        let mut session = test_session();
        session.distance_compensation = Some(DistanceCompensationResult {
            clock_drift_ppm: 120.0,
            reference_channel: 0,
            channels: vec![
                DistanceChannelCompensation {
                    id: "front-left".to_string(),
                    label: "左前置".to_string(),
                    output_channel: 0,
                    arrival_offset_ms: 0.0,
                    relative_distance_m: 0.0,
                    compensation_delay_ms: 1.5,
                    repeatability_ms: 0.1,
                },
                DistanceChannelCompensation {
                    id: "front-right".to_string(),
                    label: "右前置".to_string(),
                    output_channel: 1,
                    arrival_offset_ms: 1.5,
                    relative_distance_m: 0.5145,
                    compensation_delay_ms: 0.0,
                    repeatability_ms: 0.1,
                },
            ],
        });

        let result = session
            .generate_correction(CalibrationRequest {
                target_curve: TargetCurve::Flat,
                bass_adjust_db: 0.0,
                treble_adjust_db: 0.0,
                use_mixed_phase: false,
                fir_length_ms: 120.0,
            })
            .unwrap();

        assert_eq!(result.delay_channels_ms, vec![1.5, 0.0]);
        assert_eq!(result.distance_compensation.unwrap().clock_drift_ppm, 120.0);

        session.listening_mode = ListeningMode::WholeRoom;
        assert!(session
            .prepare_distance_test()
            .unwrap_err()
            .contains("全屋"));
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
    fn subwoofer_integration_recommends_crossover_phase_and_level_bits_ut() {
        let frequencies = vec![
            20.0, 30.0, 40.0, 45.0, 50.0, 60.0, 70.0, 80.0, 90.0, 100.0, 120.0, 150.0, 180.0,
            250.0, 350.0, 500.0, 700.0, 1_000.0, 1_500.0, 2_000.0, 5_000.0,
        ];
        let measurement = |magnitude_db: Vec<f32>| MeasurementResult {
            sample_rate: 48_000,
            sweep_offset_samples: 0,
            impulse_response: Vec::new(),
            frequencies_hz: frequencies.clone(),
            magnitude_db,
            residual_db: None,
        };
        let baseline = measurement(vec![
            -14.0, -12.0, -10.0, -9.5, -9.0, -8.0, -6.0, -4.0, -3.0, -2.0, -1.0, 0.0, 0.0, 0.0,
            0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
        ]);
        let phase_zero = measurement(vec![
            -3.0, 3.0, 3.0, 3.0, 3.0, 3.0, 2.5, 2.5, 2.0, 1.5, 1.0, 0.5, 0.0, 0.0, 0.0, 0.0, 0.0,
            0.0, 0.0, 0.0, 0.0,
        ]);
        let phase_inverted = measurement(vec![
            -4.0, 2.0, 1.0, 0.0, -1.0, -5.0, -9.0, -7.0, -4.0, -1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
            0.0, 0.0, 0.0, 0.0, 0.0,
        ]);

        let result =
            analyze_subwoofer_integration(&baseline, &phase_zero, &phase_inverted).unwrap();

        assert_eq!(result.recommended_crossover_hz, 70.0);
        assert_eq!(result.recommended_phase_deg, 0);
        assert!(result.phase_advantage_db > 3.0);
        assert_eq!(result.level_adjustment_db, 0.0);
        assert!(result.crossover_integration_db > 4.0);
    }

    #[test]
    fn auxiliary_recording_does_not_replace_formal_measurements_bits_ut() {
        let session = test_session();
        let original_measurements = session.measurements.len();
        let sweep = generate_log_sweep(session.sweep).unwrap();
        let mut recording = vec![0.0; 800];
        recording.extend(sweep);
        recording.extend(vec![0.0; 4_800]);

        let result = session
            .analyze_auxiliary_recording(session.sweep.sample_rate, recording)
            .unwrap();

        assert_eq!(session.measurements.len(), original_measurements);
        assert_eq!(result.frequencies_hz.len(), 384);
    }

    #[test]
    fn surround_layout_generates_six_channel_specific_corrections_bits_ut() {
        let mut session = test_session();
        session.channels = channels_for_layout(ChannelLayout::Surround51);
        let template = session.measurements.get(&1).unwrap().clone();
        session.measurements = (1..=30).map(|key| (key, template.clone())).collect();
        let distance_plan = session.prepare_distance_test().unwrap();
        session.distance_compensation = Some(DistanceCompensationResult {
            clock_drift_ppm: 80.0,
            reference_channel: 0,
            channels: [0_usize, 1, 2, 4, 5]
                .into_iter()
                .enumerate()
                .map(|(index, output_channel)| DistanceChannelCompensation {
                    id: session.channels[output_channel].id.clone(),
                    label: session.channels[output_channel].label.clone(),
                    output_channel,
                    arrival_offset_ms: index as f32,
                    relative_distance_m: index as f32 * 0.343,
                    compensation_delay_ms: (4 - index) as f32,
                    repeatability_ms: 0.1,
                })
                .collect(),
        });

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
        assert_eq!(distance_plan.measured_channels, vec![0, 1, 2, 4, 5]);
        assert_eq!(result.delay_channels_ms, vec![4.0, 3.0, 2.0, 0.0, 1.0, 0.0]);
        assert_eq!(
            session
                .channels
                .iter()
                .map(|channel| channel.apo_channel.as_str())
                .collect::<Vec<_>>(),
            ["1", "2", "3", "4", "5", "6"]
        );
        assert!(result.peq_channels[3]
            .iter()
            .all(|filter| filter.frequency_hz <= 160.0));
    }

    #[test]
    fn quad_layout_generates_four_channel_specific_corrections_bits_ut() {
        let mut session = test_session();
        session.channels = channels_for_layout(ChannelLayout::Surround40);
        let template = session.measurements.get(&1).unwrap().clone();
        session.measurements = (1..=20).map(|key| (key, template.clone())).collect();

        let result = session
            .generate_correction(CalibrationRequest {
                target_curve: TargetCurve::Flat,
                bass_adjust_db: 0.0,
                treble_adjust_db: 0.0,
                use_mixed_phase: false,
                fir_length_ms: 120.0,
            })
            .unwrap();

        assert_eq!(result.channel_results.len(), 4);
        assert_eq!(result.peq_channels.len(), 4);
        assert_eq!(result.channel_results[2].id, "surround-left");
        assert_eq!(
            session
                .channels
                .iter()
                .map(|channel| channel.apo_channel.as_str())
                .collect::<Vec<_>>(),
            ["1", "2", "3", "4"]
        );
    }

    #[test]
    fn channel_layout_json_contract_matches_frontend_values_bits_ut() {
        assert_eq!(
            serde_json::from_str::<ChannelLayout>("\"surround-4.0\"").unwrap(),
            ChannelLayout::Surround40
        );
        assert_eq!(
            serde_json::from_str::<ChannelLayout>("\"surround-5.1\"").unwrap(),
            ChannelLayout::Surround51
        );
        assert_eq!(
            serde_json::to_string(&ChannelLayout::Surround40).unwrap(),
            "\"surround-4.0\""
        );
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
            residual_db: None,
        };

        apply_microphone_calibration(&mut measurement, Some(&calibration));

        assert_eq!(measurement.magnitude_db, vec![-2.0, 2.0, 5.0]);
    }

    #[test]
    fn verification_compares_real_recording_with_main_position_baseline_bits_ut() {
        let session = test_session();
        let correction = session
            .generate_correction(CalibrationRequest {
                target_curve: TargetCurve::Flat,
                bass_adjust_db: 0.0,
                treble_adjust_db: 0.0,
                use_mixed_phase: false,
                fir_length_ms: 120.0,
            })
            .unwrap();
        let baseline = session.measurements.get(&1).unwrap();
        let verification = MeasurementResult {
            sample_rate: baseline.sample_rate,
            sweep_offset_samples: 0,
            impulse_response: vec![1.0],
            frequencies_hz: baseline.frequencies_hz.clone(),
            magnitude_db: vec![0.0; baseline.frequencies_hz.len()],
            residual_db: None,
        };

        let result = session
            .build_verification_result(&correction, 0, &verification)
            .unwrap();

        assert!(result.before_error_db > result.verified_error_db);
        assert!(result.improvement_db > 0.0);
        assert_eq!(result.label, "左前置音箱");
        assert!(result.before_reference_level_db < 0.0);
        assert_eq!(result.verified_reference_level_db, 0.0);
        assert!(result.low_mid_before_error_db.is_some());
        assert!(result.low_mid_verified_error_db.is_some());
        assert!(result.midrange_before_error_db.is_some());
        assert!(result.midrange_verified_error_db.is_some());
    }
}
