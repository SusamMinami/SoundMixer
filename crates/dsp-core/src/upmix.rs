use num_complex::Complex64;
use rustfft::{Fft, FftPlanner};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use thiserror::Error;

use crate::hf_restore::{HfRestoreConfig, HfRestoreDsp, HfRestoreStrength};

const OUTPUT_CHANNELS: usize = 6;
const DOWNMIX_COEFFICIENT: f64 = std::f64::consts::FRAC_1_SQRT_2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum UpmixMode {
    Music,
    Cinema,
    Ambient,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct UpmixConfig {
    pub sample_rate: u32,
    pub fft_size: usize,
    pub mode: UpmixMode,
    pub center_gain_db: f32,
    pub surround_gain_db: f32,
    pub center_focus: f32,
    pub ambience: f32,
    pub lfe_enabled: bool,
    pub lfe_gain_db: f32,
    pub lfe_cutoff_hz: f32,
    pub output_gain_db: f32,
    /// Optional adaptive high-frequency restoration (HF Restore) applied to the
    /// stereo input before upmixing. Off by default; old configs deserialize as false.
    #[serde(default)]
    pub hf_restore_enabled: bool,
}

impl UpmixConfig {
    /// Stored HF preference is independent from the active route. Music
    /// and Ambient may restore; Cinema always bypasses restoration.
    pub fn effective_hf_restore_enabled(&self) -> bool {
        matches!(self.mode, UpmixMode::Music | UpmixMode::Ambient) && self.hf_restore_enabled
    }

    pub fn preset(mode: UpmixMode, sample_rate: u32) -> Self {
        let (center_gain_db, surround_gain_db, center_focus, ambience, output_gain_db) = match mode
        {
            UpmixMode::Music => (-3.0, -6.0, 0.72, 0.62, -4.0),
            UpmixMode::Cinema => (0.0, -5.0, 0.90, 0.55, -5.0),
            UpmixMode::Ambient => (-6.0, -3.0, 0.45, 0.82, -5.0),
        };
        Self {
            sample_rate,
            fft_size: 2048,
            mode,
            center_gain_db,
            surround_gain_db,
            center_focus,
            ambience,
            lfe_enabled: false,
            lfe_gain_db: -10.0,
            lfe_cutoff_hz: 100.0,
            output_gain_db,
            hf_restore_enabled: false,
        }
    }
}

impl Default for UpmixConfig {
    fn default() -> Self {
        Self::preset(UpmixMode::Music, 48_000)
    }
}

#[derive(Debug, Error)]
pub enum UpmixError {
    #[error("sample rate must be positive")]
    InvalidSampleRate,
    #[error("FFT size must be a power of two between 256 and 8192")]
    InvalidFftSize,
    #[error("stereo input must contain interleaved left/right sample pairs")]
    InvalidInput,
}

pub struct StereoUpmixer {
    config: UpmixConfig,
    hop_size: usize,
    window: Vec<f64>,
    forward: Arc<dyn Fft<f64>>,
    inverse: Arc<dyn Fft<f64>>,
    input_left: Vec<f64>,
    input_right: Vec<f64>,
    overlap: [Vec<f64>; OUTPUT_CHANNELS],
    center_steering: Vec<f64>,
    ambient_steering: Vec<f64>,
    left_spectrum: Vec<Complex64>,
    right_spectrum: Vec<Complex64>,
    output_spectra: [Vec<Complex64>; OUTPUT_CHANNELS],
    hf_restore: Option<HfRestoreDsp>,
    hf_scratch: Vec<f32>,
}

impl StereoUpmixer {
    pub fn new(config: UpmixConfig) -> Result<Self, UpmixError> {
        if config.sample_rate == 0 {
            return Err(UpmixError::InvalidSampleRate);
        }
        if !config.fft_size.is_power_of_two() || !(256..=8192).contains(&config.fft_size) {
            return Err(UpmixError::InvalidFftSize);
        }
        let hop_size = config.fft_size / 2;
        let window = (0..config.fft_size)
            .map(|index| {
                let phase = std::f64::consts::TAU * index as f64 / config.fft_size as f64;
                (0.5 - 0.5 * phase.cos()).sqrt()
            })
            .collect();
        let mut planner = FftPlanner::new();
        let forward = planner.plan_fft_forward(config.fft_size);
        let inverse = planner.plan_fft_inverse(config.fft_size);
        let overlap = std::array::from_fn(|_| vec![0.0; config.fft_size]);
        let hf_restore = if config.effective_hf_restore_enabled() {
            let mut dsp = HfRestoreDsp::new(config.sample_rate);
            dsp.set_source_is_lossy(true);
            dsp.set_config(HfRestoreConfig {
                enabled: true,
                strength: HfRestoreStrength::Standard,
                auto_lossy_only: false,
                upsample_2x: false,
            });
            dsp.reset();
            Some(dsp)
        } else {
            None
        };
        Ok(Self {
            config,
            hop_size,
            window,
            forward,
            inverse,
            input_left: Vec::with_capacity(config.fft_size * 2),
            input_right: Vec::with_capacity(config.fft_size * 2),
            overlap,
            center_steering: vec![0.0; config.fft_size / 2 + 1],
            ambient_steering: vec![0.0; config.fft_size / 2 + 1],
            left_spectrum: vec![Complex64::new(0.0, 0.0); config.fft_size],
            right_spectrum: vec![Complex64::new(0.0, 0.0); config.fft_size],
            output_spectra: std::array::from_fn(|_| {
                vec![Complex64::new(0.0, 0.0); config.fft_size]
            }),
            hf_restore,
            hf_scratch: Vec::new(),
        })
    }

    pub fn config(&self) -> UpmixConfig {
        self.config
    }

    /// Update scene controls without rebuilding FFT plans, allocating a
    /// harmonic exciter, or changing the existing latency geometry. A newly
    /// enabled exciter that was not prepared at construction requires a
    /// normal stream restart.
    pub fn update_realtime_controls(&mut self, config: UpmixConfig) -> bool {
        if config.sample_rate != self.config.sample_rate || config.fft_size != self.config.fft_size {
            return false;
        }
        let previously_enabled = self.config.effective_hf_restore_enabled();
        let now_enabled = config.effective_hf_restore_enabled();
        if !previously_enabled && now_enabled {
            if let Some(hf) = self.hf_restore.as_mut() {
                hf.reset();
            }
        }
        self.config = config;
        true
    }

    pub fn latency_samples(&self) -> usize {
        self.config.fft_size - self.hop_size
    }

    pub fn reserve_input_frames(&mut self, frames: usize) {
        self.input_left.reserve(frames);
        self.input_right.reserve(frames);
    }

    pub fn process_interleaved(&mut self, input: &[f32]) -> Result<Vec<f32>, UpmixError> {
        let mut output = Vec::new();
        self.process_interleaved_into(input, &mut output)?;
        Ok(output)
    }

    pub fn process_interleaved_into(
        &mut self,
        input: &[f32],
        output: &mut Vec<f32>,
    ) -> Result<(), UpmixError> {
        if input.len() % 2 != 0 {
            return Err(UpmixError::InvalidInput);
        }
        let hf_allowed = self.config.effective_hf_restore_enabled();
        let restored: &[f32] = match self.hf_restore.as_mut() {
            Some(hf) if hf_allowed && hf.is_active() => {
                if self.hf_scratch.len() != input.len() {
                    self.hf_scratch.resize(input.len(), 0.0);
                }
                self.hf_scratch.copy_from_slice(input);
                hf.process_f32(&mut self.hf_scratch);
                &self.hf_scratch
            }
            _ => input,
        };
        self.input_left
            .extend(restored.chunks_exact(2).map(|frame| frame[0] as f64));
        self.input_right
            .extend(restored.chunks_exact(2).map(|frame| frame[1] as f64));

        while self.input_left.len() >= self.config.fft_size {
            self.process_frame(output);
            self.input_left.drain(..self.hop_size);
            self.input_right.drain(..self.hop_size);
        }
        Ok(())
    }

    pub fn flush(&mut self) -> Vec<f32> {
        if self.input_left.is_empty()
            && self
                .overlap
                .iter()
                .all(|channel| channel.iter().all(|sample| sample.abs() < 1e-15))
        {
            return Vec::new();
        }
        let remaining = self.input_left.len();
        self.input_left
            .resize(remaining + self.config.fft_size + self.hop_size, 0.0);
        self.input_right
            .resize(remaining + self.config.fft_size + self.hop_size, 0.0);
        let mut output = Vec::new();
        while self.input_left.len() >= self.config.fft_size {
            self.process_frame(&mut output);
            self.input_left.drain(..self.hop_size);
            self.input_right.drain(..self.hop_size);
        }
        self.input_left.clear();
        self.input_right.clear();
        for channel in &mut self.overlap {
            channel.fill(0.0);
        }
        output
    }

    fn process_frame(&mut self, output: &mut Vec<f32>) {
        let fft_size = self.config.fft_size;
        for index in 0..fft_size {
            self.left_spectrum[index] =
                Complex64::new(self.input_left[index] * self.window[index], 0.0);
            self.right_spectrum[index] =
                Complex64::new(self.input_right[index] * self.window[index], 0.0);
        }
        self.forward.process(&mut self.left_spectrum);
        self.forward.process(&mut self.right_spectrum);
        let center_gain = db_to_gain(self.config.center_gain_db);
        let surround_gain = db_to_gain(self.config.surround_gain_db);
        let lfe_gain = if self.config.lfe_enabled {
            db_to_gain(self.config.lfe_gain_db)
        } else {
            0.0
        };
        let output_gain = db_to_gain(self.config.output_gain_db);
        let center_focus = self.config.center_focus.clamp(0.0, 1.0) as f64;
        let ambience = self.config.ambience.clamp(0.0, 1.0) as f64;

        for bin in 0..=fft_size / 2 {
            let steering_bin = bin;
            let left_value = self.left_spectrum[bin];
            let right_value = self.right_spectrum[bin];
            let left_energy = left_value.norm_sqr();
            let right_energy = right_value.norm_sqr();
            let total_energy = left_energy + right_energy + 1e-18;
            let coherence =
                (2.0 * (left_value * right_value.conj()).re / total_energy).clamp(-1.0, 1.0);
            let balance = ((right_energy - left_energy) / total_energy).clamp(-1.0, 1.0);
            let centered = coherence.max(0.0) * (1.0 - balance.abs()).sqrt() * center_focus;
            let diffuse = ((1.0 - coherence.max(0.0)) * ambience).sqrt();
            let center_weight = smooth_steering(&mut self.center_steering[steering_bin], centered);
            let ambient_weight = smooth_steering(&mut self.ambient_steering[steering_bin], diffuse);

            let mid = (left_value + right_value) * 0.5;
            let side = (left_value - right_value) * 0.5;
            let center = mid * center_weight * center_gain;
            let left_pan = ((1.0 - balance) * 0.5).sqrt();
            let right_pan = ((1.0 + balance) * 0.5).sqrt();
            let surround_left = side * ambient_weight * surround_gain * left_pan;
            let surround_right = -side * ambient_weight * surround_gain * right_pan;
            let frequency = steering_bin as f64 * self.config.sample_rate as f64 / fft_size as f64;
            let lfe_weight =
                1.0 / (1.0 + (frequency / self.config.lfe_cutoff_hz.max(20.0) as f64).powi(8));
            let lfe = mid * lfe_gain * lfe_weight;

            let values = [
                (left_value - center * DOWNMIX_COEFFICIENT - surround_left * DOWNMIX_COEFFICIENT)
                    * output_gain,
                (right_value - center * DOWNMIX_COEFFICIENT - surround_right * DOWNMIX_COEFFICIENT)
                    * output_gain,
                center * output_gain,
                lfe * output_gain,
                surround_left * output_gain,
                surround_right * output_gain,
            ];
            for (channel, value) in self.output_spectra.iter_mut().zip(values) {
                channel[bin] = value;
                if bin > 0 && bin < fft_size / 2 {
                    channel[fft_size - bin] = value.conj();
                }
            }
        }

        for (channel_index, spectrum) in self.output_spectra.iter_mut().enumerate() {
            self.inverse.process(spectrum);
            for (index, sample) in spectrum.iter().enumerate() {
                self.overlap[channel_index][index] +=
                    sample.re / fft_size as f64 * self.window[index];
            }
        }
        for index in 0..self.hop_size {
            for channel in &self.overlap {
                output.push(channel[index] as f32);
            }
        }
        for channel in &mut self.overlap {
            channel.copy_within(self.hop_size..fft_size, 0);
            channel[fft_size - self.hop_size..].fill(0.0);
        }
    }
}

pub fn upmix_stereo(
    interleaved_stereo: &[f32],
    config: UpmixConfig,
) -> Result<Vec<f32>, UpmixError> {
    let input_frames = interleaved_stereo.len() / 2;
    let mut upmixer = StereoUpmixer::new(config)?;
    let mut output = upmixer.process_interleaved(interleaved_stereo)?;
    output.extend(upmixer.flush());
    output.truncate(input_frames * OUTPUT_CHANNELS);
    Ok(output)
}

fn smooth_steering(state: &mut f64, target: f64) -> f64 {
    let coefficient = if target > *state { 0.32 } else { 0.10 };
    *state += (target - *state) * coefficient;
    *state
}

fn db_to_gain(value: f32) -> f64 {
    10.0_f64.powf(value as f64 / 20.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stereo_sine(
        sample_rate: u32,
        seconds: f32,
        left_gain: f32,
        right_gain: f32,
        right_polarity: f32,
    ) -> Vec<f32> {
        let frames = (sample_rate as f32 * seconds) as usize;
        (0..frames)
            .flat_map(|index| {
                let sample = (std::f32::consts::TAU * 440.0 * index as f32 / sample_rate as f32)
                    .sin()
                    * 0.25;
                [sample * left_gain, sample * right_gain * right_polarity]
            })
            .collect()
    }

    fn channel_rms(output: &[f32], channel: usize, skip_frames: usize) -> f32 {
        let values = output
            .chunks_exact(OUTPUT_CHANNELS)
            .skip(skip_frames)
            .map(|frame| frame[channel]);
        let (power, count) = values.fold((0.0, 0_usize), |(power, count), value| {
            (power + value * value, count + 1)
        });
        (power / count.max(1) as f32).sqrt()
    }

    #[test]
    fn optional_lfe_routes_bass_only_to_fourth_slot() {
        let mut config = UpmixConfig::preset(UpmixMode::Cinema, 48_000);
        let bass: Vec<f32> = (0..24_000)
            .flat_map(|i| [(std::f32::consts::TAU * 60.0 * i as f32 / 48_000.0).sin() * 0.25; 2])
            .collect();
        let off = upmix_stereo(&bass, config).unwrap();
        assert_eq!(channel_rms(&off, 3, config.fft_size), 0.0);
        config.lfe_enabled = true;
        let on = upmix_stereo(&bass, config).unwrap();
        let rms = channel_rms(&on, 3, config.fft_size);
        assert!(rms > 0.01);
        let mid = upmix_stereo(&stereo_sine(48_000, 0.5, 1.0, 1.0, 1.0), config).unwrap();
        assert!(channel_rms(&mid, 3, config.fft_size) < rms * 0.02);
        for (i, (a, b)) in off.iter().zip(&on).enumerate() {
            if i % OUTPUT_CHANNELS != 3 {
                assert_eq!(a, b);
            }
        }
    }

    #[test]
    fn mono_center_is_anchored_without_surround_leakage_bits_ut() {
        let mut config = UpmixConfig::preset(UpmixMode::Cinema, 48_000);
        config.output_gain_db = -6.0;
        let output = upmix_stereo(&stereo_sine(48_000, 1.0, 1.0, 1.0, 1.0), config).unwrap();
        let center = channel_rms(&output, 2, config.fft_size);
        let surround =
            channel_rms(&output, 4, config.fft_size).max(channel_rms(&output, 5, config.fft_size));

        assert!(center > 0.05, "{center}");
        assert!(surround < center * 0.01, "{surround} / {center}");
    }

    #[test]
    fn anti_phase_content_is_kept_out_of_center_bits_ut() {
        let config = UpmixConfig::preset(UpmixMode::Music, 48_000);
        let output = upmix_stereo(&stereo_sine(48_000, 1.0, 1.0, 1.0, -1.0), config).unwrap();
        let center = channel_rms(&output, 2, config.fft_size);
        let surround =
            channel_rms(&output, 4, config.fft_size).max(channel_rms(&output, 5, config.fft_size));

        assert!(surround > 0.01, "{surround}");
        assert!(center < surround * 0.02, "{center} / {surround}");
    }

    #[test]
    fn itu_downmix_reconstructs_stereo_after_headroom_gain_bits_ut() {
        let config = UpmixConfig::preset(UpmixMode::Music, 48_000);
        let input = stereo_sine(48_000, 1.2, 1.0, 0.58, 1.0);
        let output = upmix_stereo(&input, config).unwrap();
        let expected_gain = db_to_gain(config.output_gain_db) as f32;
        let skip = config.fft_size;
        let mut error_power = 0.0_f64;
        let mut reference_power = 0.0_f64;
        let mut samples = 0_usize;
        for (index, frame) in output.chunks_exact(OUTPUT_CHANNELS).enumerate().skip(skip) {
            let reconstructed_left = frame[0] + (frame[2] + frame[4]) * DOWNMIX_COEFFICIENT as f32;
            let reconstructed_right = frame[1] + (frame[2] + frame[5]) * DOWNMIX_COEFFICIENT as f32;
            for (actual, expected) in [
                (reconstructed_left, input[index * 2] * expected_gain),
                (reconstructed_right, input[index * 2 + 1] * expected_gain),
            ] {
                error_power += (actual - expected).powi(2) as f64;
                reference_power += expected.powi(2) as f64;
                samples += 1;
            }
        }
        let relative_error = (error_power / reference_power.max(1e-18)).sqrt();
        assert!(samples > 10_000);
        assert!(relative_error < 2e-4, "{relative_error}");
    }

    #[test]
    fn streaming_chunks_produce_finite_six_channel_output_bits_ut() {
        let config = UpmixConfig::preset(UpmixMode::Ambient, 48_000);
        let input = stereo_sine(48_000, 0.8, 1.0, 0.8, 1.0);
        let mut upmixer = StereoUpmixer::new(config).unwrap();
        let mut output = Vec::new();
        for chunk in input.chunks(734) {
            output.extend(upmixer.process_interleaved(chunk).unwrap());
        }
        output.extend(upmixer.flush());

        assert_eq!(output.len() % OUTPUT_CHANNELS, 0);
        assert!(output.iter().all(|sample| sample.is_finite()));
        assert!(output.iter().any(|sample| sample.abs() > 1e-5));
    }

    #[test]
    fn hf_scene_policy_preserves_user_preference_and_cinema_is_bit_exact() {
        let input: Vec<f32> = (0..48_000usize).flat_map(|i| {
            let t = i as f32 / 48_000.0;
            let sample = (std::f32::consts::TAU * 1_000.0 * t).sin() * 0.15
                + (std::f32::consts::TAU * 7_000.0 * t).sin() * 0.2;
            [sample, sample]
        }).collect();
        for mode in [UpmixMode::Music, UpmixMode::Cinema, UpmixMode::Ambient] {
            let off = UpmixConfig::preset(mode, 48_000);
            let mut on = off;
            on.hf_restore_enabled = true;
            assert!(!off.effective_hf_restore_enabled());
            let enabled = mode != UpmixMode::Cinema;
            assert_eq!(on.effective_hf_restore_enabled(), enabled);
            assert_eq!(StereoUpmixer::new(on).unwrap().hf_restore.is_some(), enabled);
            let dry = upmix_stereo(&input, off).unwrap();
            let actual = upmix_stereo(&input, on).unwrap();
            if enabled {
                assert!(actual.iter().zip(&dry).any(|(a,b)| (a-b).abs() > 1e-6));
            } else {
                assert_eq!(actual, dry, "Cinema must not apply harmonic fallback");
                assert!(on.hf_restore_enabled, "stored preference remains on");
            }
        }
        let mut music = UpmixConfig::preset(UpmixMode::Music, 48_000);
        music.hf_restore_enabled = true;
        let mut up = StereoUpmixer::new(music).unwrap();
        up.process_interleaved(&input).unwrap();
        let old_hf_scratch = up.hf_scratch.clone();
        let mut cinema = music;
        cinema.mode = UpmixMode::Cinema;
        assert!(up.update_realtime_controls(cinema));
        up.process_interleaved(&input).unwrap();
        assert_eq!(up.hf_scratch, old_hf_scratch, "Cinema skipped harmonic process");
        assert_eq!(up.latency_samples(), 1024);
        let mut ambient = cinema;
        ambient.mode = UpmixMode::Ambient;
        assert!(up.update_realtime_controls(ambient));
        assert!(up.config().effective_hf_restore_enabled());
        let mut unsupported = ambient;
        unsupported.fft_size = 1024;
        assert!(!up.update_realtime_controls(unsupported));
        assert_eq!(up.config().fft_size, 2048);
    }

    #[test]
    fn hf_restore_switch_is_opt_in_and_adds_high_band_energy_bits_ut() {
        let sample_rate = 48_000;
        let input: Vec<f32> = (0..sample_rate as usize)
            .flat_map(|i| {
                let t = i as f32 / sample_rate as f32;
                let sample = (std::f32::consts::TAU * 1_000.0 * t).sin() * 0.15
                    + (std::f32::consts::TAU * 7_000.0 * t).sin() * 0.2;
                [sample, sample]
            })
            .collect();
        let config = UpmixConfig::preset(UpmixMode::Music, sample_rate);
        assert!(!config.hf_restore_enabled);
        let off = upmix_stereo(&input, config).unwrap();
        assert_eq!(
            off,
            upmix_stereo(&input, UpmixConfig::preset(UpmixMode::Music, sample_rate)).unwrap()
        );
        let mut with_hf = config;
        with_hf.hf_restore_enabled = true;
        let on = upmix_stereo(&input, with_hf).unwrap();

        fn band_energy(output: &[f32], sample_rate: u32, from_hz: f32, to_hz: f32) -> f64 {
            let skip_frames = 2048usize;
            let frames = output.len() / OUTPUT_CHANNELS;
            let mut power = 0.0;
            let mut hz = from_hz;
            while hz <= to_hz {
                let mut re = 0.0;
                let mut im = 0.0;
                for frame_index in skip_frames..frames {
                    let frame =
                        &output[frame_index * OUTPUT_CHANNELS..(frame_index + 1) * OUTPUT_CHANNELS];
                    let mixed: f32 = frame.iter().sum();
                    let phase =
                        std::f32::consts::TAU * hz * frame_index as f32 / sample_rate as f32;
                    re += (mixed * phase.cos()) as f64;
                    im -= (mixed * phase.sin()) as f64;
                }
                power += re * re + im * im;
                hz += 500.0;
            }
            power
        }
        let off_band = band_energy(&off, sample_rate, 12_000.0, 22_000.0);
        let on_band = band_energy(&on, sample_rate, 12_000.0, 22_000.0);
        assert!(on_band > off_band * 4.0, "{on_band} vs {off_band}");
    }
}
