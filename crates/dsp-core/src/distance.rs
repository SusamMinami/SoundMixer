use num_complex::Complex64;
use rustfft::FftPlanner;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{generate_log_sweep, SweepConfig, SAFE_MEASUREMENT_PEAK};

const REPEATS: usize = 3;
const LEAD_SECONDS: f32 = 0.45;
const SLOT_SECONDS: f32 = 0.34;
const TRAIL_SECONDS: f32 = 0.5;
const PROBE_SECONDS: f32 = 0.09;
const MAXIMUM_CLOCK_DRIFT_PPM: f32 = 10_000.0;
const MAXIMUM_REPEATABILITY_MS: f32 = 0.75;
const SPEED_OF_SOUND_METERS_PER_SECOND: f32 = 343.0;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DistanceProbeEvent {
    pub channel_index: usize,
    pub scheduled_frame: usize,
    pub round: usize,
    pub is_anchor: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DistanceTestPlan {
    pub sample_rate: u32,
    pub channel_count: usize,
    pub measured_channels: Vec<usize>,
    pub reference_channel: usize,
    pub repeats: usize,
    pub total_frames: usize,
    pub events: Vec<DistanceProbeEvent>,
}

impl DistanceTestPlan {
    pub fn new(sample_rate: u32, channel_count: usize) -> Result<Self, DistanceError> {
        Self::new_for_channels(sample_rate, channel_count, (0..channel_count).collect())
    }

    pub fn new_for_channels(
        sample_rate: u32,
        channel_count: usize,
        measured_channels: Vec<usize>,
    ) -> Result<Self, DistanceError> {
        if !(8_000..=192_000).contains(&sample_rate)
            || !(2..=8).contains(&channel_count)
            || measured_channels.len() < 2
            || !measured_channels.contains(&0)
            || measured_channels
                .iter()
                .any(|channel| *channel >= channel_count)
        {
            return Err(DistanceError::InvalidConfig);
        }
        let mut unique_channels = measured_channels.clone();
        unique_channels.sort_unstable();
        unique_channels.dedup();
        if unique_channels.len() != measured_channels.len() {
            return Err(DistanceError::InvalidConfig);
        }
        let mut events = Vec::with_capacity(REPEATS * (measured_channels.len() + 2));
        let mut scheduled_frame = seconds_to_frames(LEAD_SECONDS, sample_rate);
        let slot_frames = seconds_to_frames(SLOT_SECONDS, sample_rate);
        for round in 0..REPEATS {
            events.push(DistanceProbeEvent {
                channel_index: 0,
                scheduled_frame,
                round,
                is_anchor: true,
            });
            scheduled_frame += slot_frames;
            for channel_index in measured_channels.iter().copied() {
                events.push(DistanceProbeEvent {
                    channel_index,
                    scheduled_frame,
                    round,
                    is_anchor: false,
                });
                scheduled_frame += slot_frames;
            }
            events.push(DistanceProbeEvent {
                channel_index: 0,
                scheduled_frame,
                round,
                is_anchor: true,
            });
            scheduled_frame += slot_frames;
        }
        let total_frames =
            scheduled_frame + seconds_to_frames(PROBE_SECONDS + TRAIL_SECONDS, sample_rate);
        Ok(Self {
            sample_rate,
            channel_count,
            measured_channels,
            reference_channel: 0,
            repeats: REPEATS,
            total_frames,
            events,
        })
    }

    pub fn duration_seconds(&self) -> f32 {
        self.total_frames as f32 / self.sample_rate as f32
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DistanceChannelAnalysis {
    pub channel_index: usize,
    pub arrival_offset_ms: f32,
    pub relative_distance_m: f32,
    pub compensation_delay_ms: f32,
    pub repeatability_ms: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DistanceAnalysis {
    pub clock_drift_ppm: f32,
    pub reference_channel: usize,
    pub channels: Vec<DistanceChannelAnalysis>,
}

#[derive(Debug, Error)]
pub enum DistanceError {
    #[error("distance test requires 2 to 8 channels and a valid sample rate")]
    InvalidConfig,
    #[error("distance recording is too short")]
    RecordingTooShort,
    #[error("distance probe was not detected reliably")]
    ProbeNotDetected,
    #[error("recording clock drift exceeds the supported range")]
    ExcessiveClockDrift,
    #[error("distance measurements are not repeatable enough")]
    UnstableMeasurement,
}

pub fn render_distance_test(plan: &DistanceTestPlan) -> Result<Vec<f32>, DistanceError> {
    if plan.events.is_empty()
        || plan.channel_count < 2
        || plan.measured_channels.len() < 2
        || plan.sample_rate == 0
    {
        return Err(DistanceError::InvalidConfig);
    }
    let probe = distance_probe(plan.sample_rate)?;
    let mut output = vec![0.0_f32; plan.total_frames * plan.channel_count];
    for event in &plan.events {
        if event.channel_index >= plan.channel_count {
            return Err(DistanceError::InvalidConfig);
        }
        for (offset, sample) in probe.iter().enumerate() {
            let frame = event.scheduled_frame + offset;
            if frame >= plan.total_frames {
                break;
            }
            output[frame * plan.channel_count + event.channel_index] += *sample;
        }
    }
    Ok(output)
}

pub fn analyze_distance_recording(
    recording: &[f32],
    recording_sample_rate: u32,
    plan: &DistanceTestPlan,
) -> Result<DistanceAnalysis, DistanceError> {
    if !(8_000..=192_000).contains(&recording_sample_rate)
        || recording.len() < recording_sample_rate as usize * 2
        || plan.events.is_empty()
    {
        return Err(DistanceError::RecordingTooShort);
    }
    let probe = distance_probe(recording_sample_rate)?;
    let correlation = matched_filter(recording, &probe);
    let first_event = &plan.events[0];
    let first_search_end = ((first_event.scheduled_frame as f64 / plan.sample_rate as f64 + 1.5)
        * recording_sample_rate as f64)
        .round() as usize;
    let first_sample = locate_direct_peak(
        &correlation,
        0,
        first_search_end.min(recording.len()),
        recording_sample_rate,
    )
    .ok_or(DistanceError::ProbeNotDetected)?;
    let first_time = first_event.scheduled_frame as f64 / plan.sample_rate as f64;

    let mut anchor_points = Vec::new();
    for event in plan.events.iter().filter(|event| event.is_anchor) {
        let event_time = event.scheduled_frame as f64 / plan.sample_rate as f64;
        let predicted =
            first_sample as f64 + (event_time - first_time) * recording_sample_rate as f64;
        let detected =
            locate_around_prediction(&correlation, predicted, recording_sample_rate, 0.12)
                .ok_or(DistanceError::ProbeNotDetected)?;
        anchor_points.push((event_time, detected as f64));
    }
    let (intercept, slope) = fit_affine(&anchor_points).ok_or(DistanceError::ProbeNotDetected)?;
    let clock_drift_ppm = ((slope / recording_sample_rate as f64 - 1.0) * 1_000_000.0) as f32;
    if !clock_drift_ppm.is_finite() || clock_drift_ppm.abs() > MAXIMUM_CLOCK_DRIFT_PPM {
        return Err(DistanceError::ExcessiveClockDrift);
    }

    let mut observations = vec![Vec::<f32>::new(); plan.channel_count];
    for event in plan.events.iter().filter(|event| !event.is_anchor) {
        let event_time = event.scheduled_frame as f64 / plan.sample_rate as f64;
        let predicted = intercept + slope * event_time;
        let detected =
            locate_around_prediction(&correlation, predicted, recording_sample_rate, 0.06)
                .ok_or(DistanceError::ProbeNotDetected)?;
        let arrival_offset_ms = ((detected as f64 - predicted) / slope * 1_000.0) as f32;
        observations[event.channel_index].push(arrival_offset_ms);
    }
    if plan
        .measured_channels
        .iter()
        .any(|channel| observations[*channel].len() != plan.repeats)
    {
        return Err(DistanceError::ProbeNotDetected);
    }

    let medians: Vec<(usize, f32)> = plan
        .measured_channels
        .iter()
        .copied()
        .map(|channel| {
            let values = &mut observations[channel];
            values.sort_by(|left, right| left.total_cmp(right));
            (channel, values[values.len() / 2])
        })
        .collect();
    let reference = medians
        .iter()
        .find(|(channel, _)| *channel == plan.reference_channel)
        .map(|(_, value)| *value)
        .ok_or(DistanceError::InvalidConfig)?;
    let arrival_offsets: Vec<(usize, f32)> = medians
        .iter()
        .map(|(channel, value)| (*channel, *value - reference))
        .collect();
    let latest_arrival = arrival_offsets
        .iter()
        .map(|(_, value)| *value)
        .fold(f32::NEG_INFINITY, f32::max);
    let mut channels = Vec::with_capacity(plan.measured_channels.len());
    for (channel_index, arrival_offset_ms) in arrival_offsets {
        let values = &observations[channel_index];
        let repeatability_ms = values.last().unwrap_or(&0.0) - values.first().unwrap_or(&0.0);
        if repeatability_ms > MAXIMUM_REPEATABILITY_MS {
            return Err(DistanceError::UnstableMeasurement);
        }
        channels.push(DistanceChannelAnalysis {
            channel_index,
            arrival_offset_ms,
            relative_distance_m: arrival_offset_ms / 1_000.0 * SPEED_OF_SOUND_METERS_PER_SECOND,
            compensation_delay_ms: (latest_arrival - arrival_offset_ms).max(0.0),
            repeatability_ms,
        });
    }
    Ok(DistanceAnalysis {
        clock_drift_ppm,
        reference_channel: plan.reference_channel,
        channels,
    })
}

fn distance_probe(sample_rate: u32) -> Result<Vec<f32>, DistanceError> {
    generate_log_sweep(SweepConfig {
        sample_rate,
        duration_seconds: PROBE_SECONDS,
        start_hz: 500.0,
        end_hz: (8_000.0_f32).min(sample_rate as f32 * 0.42),
        amplitude: SAFE_MEASUREMENT_PEAK,
    })
    .map_err(|_| DistanceError::InvalidConfig)
}

fn matched_filter(recording: &[f32], probe: &[f32]) -> Vec<f64> {
    let len = (recording.len() + probe.len()).next_power_of_two();
    let mut recording_fft = forward_real(recording, len);
    let probe_fft = forward_real(probe, len);
    for (recorded, reference) in recording_fft.iter_mut().zip(probe_fft) {
        *recorded *= reference.conj();
    }
    let mut planner = FftPlanner::new();
    planner.plan_fft_inverse(len).process(&mut recording_fft);
    recording_fft
        .into_iter()
        .map(|value| value.re / len as f64)
        .collect()
}

fn forward_real(input: &[f32], len: usize) -> Vec<Complex64> {
    let mut buffer = vec![Complex64::new(0.0, 0.0); len];
    for (target, source) in buffer.iter_mut().zip(input) {
        target.re = *source as f64;
    }
    FftPlanner::new().plan_fft_forward(len).process(&mut buffer);
    buffer
}

fn locate_around_prediction(
    correlation: &[f64],
    prediction: f64,
    sample_rate: u32,
    radius_seconds: f64,
) -> Option<usize> {
    let radius = (sample_rate as f64 * radius_seconds).round() as usize;
    let center = prediction.round().max(0.0) as usize;
    locate_direct_peak(
        correlation,
        center.saturating_sub(radius),
        center.saturating_add(radius).min(correlation.len()),
        sample_rate,
    )
}

fn locate_direct_peak(
    correlation: &[f64],
    start: usize,
    end: usize,
    sample_rate: u32,
) -> Option<usize> {
    if start >= end || end > correlation.len() {
        return None;
    }
    let strongest = (start..end).max_by(|left, right| {
        correlation[*left]
            .abs()
            .total_cmp(&correlation[*right].abs())
    })?;
    let maximum = correlation[strongest].abs();
    if maximum < 1e-6 {
        return None;
    }
    let threshold = maximum * 0.22;
    let _ = sample_rate;
    (start..=strongest)
        .find(|index| {
            let value = correlation[*index].abs();
            let previous = correlation[index.saturating_sub(1)].abs();
            let next = correlation[(*index + 1).min(end - 1)].abs();
            value >= threshold && value >= previous && value >= next
        })
        .or(Some(strongest))
}

fn fit_affine(points: &[(f64, f64)]) -> Option<(f64, f64)> {
    if points.len() < 2 {
        return None;
    }
    let mean_x = points.iter().map(|point| point.0).sum::<f64>() / points.len() as f64;
    let mean_y = points.iter().map(|point| point.1).sum::<f64>() / points.len() as f64;
    let variance = points
        .iter()
        .map(|point| (point.0 - mean_x).powi(2))
        .sum::<f64>();
    if variance <= f64::EPSILON {
        return None;
    }
    let covariance = points
        .iter()
        .map(|point| (point.0 - mean_x) * (point.1 - mean_y))
        .sum::<f64>();
    let slope = covariance / variance;
    Some((mean_y - slope * mean_x, slope))
}

fn seconds_to_frames(seconds: f32, sample_rate: u32) -> usize {
    (seconds * sample_rate as f32).round() as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anchored_distance_analysis_removes_clock_offset_and_drift_bits_ut() {
        let plan = DistanceTestPlan::new(48_000, 4).unwrap();
        let recording_sample_rate = 48_000;
        let probe = distance_probe(recording_sample_rate).unwrap();
        let clock_drift = 800.0_f64 / 1_000_000.0;
        let slope = recording_sample_rate as f64 * (1.0 + clock_drift);
        let offset = recording_sample_rate as f64 * 0.27;
        let delays_ms = [5.0_f64, 8.0, 6.5, 10.0];
        let recording_len = (offset
            + slope * plan.duration_seconds() as f64
            + recording_sample_rate as f64) as usize;
        let mut recording = vec![0.0_f32; recording_len];
        for event in &plan.events {
            let event_time = event.scheduled_frame as f64 / plan.sample_rate as f64;
            let start = (offset
                + slope * event_time
                + recording_sample_rate as f64 * delays_ms[event.channel_index] / 1_000.0)
                .round() as usize;
            for (index, sample) in probe.iter().enumerate() {
                recording[start + index] += *sample;
                let reflection = start + index + (recording_sample_rate as usize * 7 / 1_000);
                if reflection < recording.len() {
                    recording[reflection] += *sample * 0.12;
                }
            }
        }

        let result = analyze_distance_recording(&recording, recording_sample_rate, &plan).unwrap();

        assert!((result.clock_drift_ppm - 800.0).abs() < 20.0);
        assert!(result.channels[0].arrival_offset_ms.abs() < 0.05);
        assert!((result.channels[1].arrival_offset_ms - 3.0).abs() < 0.08);
        assert!((result.channels[2].arrival_offset_ms - 1.5).abs() < 0.08);
        assert!((result.channels[0].compensation_delay_ms - 5.0).abs() < 0.08);
        assert!(result.channels[3].compensation_delay_ms < 0.05);
        assert!(result
            .channels
            .iter()
            .all(|channel| channel.repeatability_ms < 0.05));
    }

    #[test]
    fn distance_render_routes_every_event_to_one_channel_bits_ut() {
        let plan = DistanceTestPlan::new(48_000, 6).unwrap();
        let rendered = render_distance_test(&plan).unwrap();

        assert_eq!(rendered.len(), plan.total_frames * plan.channel_count);
        assert!(
            rendered.iter().copied().map(f32::abs).fold(0.0, f32::max)
                <= SAFE_MEASUREMENT_PEAK + 0.001
        );
        for event in &plan.events {
            let frame = event.scheduled_frame + 500;
            let active = rendered[frame * plan.channel_count..(frame + 1) * plan.channel_count]
                .iter()
                .filter(|sample| sample.abs() > 1e-6)
                .count();
            assert_eq!(active, 1);
        }
    }
}
