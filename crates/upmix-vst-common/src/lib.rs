#![allow(deprecated)]

use dsp_core::{StereoUpmixer, UpmixConfig, UpmixMode};
use std::collections::VecDeque;
use std::sync::Arc;
use vst::prelude::*;

const RENDERED_CHANNELS: usize = 6;
const LATENCY_SAMPLES: usize = 2048;
const AUXILIARY_ACTIVITY_POWER: f64 = 1e-10;
const CENTER_DOWNMIX: f32 = std::f32::consts::FRAC_1_SQRT_2;

struct UpmixParameters {
    mode: AtomicFloat,
    center: AtomicFloat,
    surround: AtomicFloat,
    ambience: AtomicFloat,
    lfe: AtomicFloat,
}

impl Default for UpmixParameters {
    fn default() -> Self {
        Self {
            mode: AtomicFloat::new(0.0),
            center: AtomicFloat::new(2.0 / 3.0),
            surround: AtomicFloat::new(6.0 / 11.0),
            ambience: AtomicFloat::new(0.525),
            lfe: AtomicFloat::new(0.0),
        }
    }
}

impl UpmixParameters {
    fn config(&self, sample_rate: u32) -> UpmixConfig {
        let mode = match self.mode.get() {
            value if value < 1.0 / 3.0 => UpmixMode::Music,
            value if value < 2.0 / 3.0 => UpmixMode::Cinema,
            _ => UpmixMode::Ambient,
        };
        let mut config = UpmixConfig::preset(mode, sample_rate);
        config.fft_size = LATENCY_SAMPLES;
        config.center_gain_db = self.center.get().clamp(0.0, 1.0) * 9.0 - 9.0;
        config.surround_gain_db = self.surround.get().clamp(0.0, 1.0) * 11.0 - 12.0;
        config.ambience = self.ambience.get().clamp(0.0, 1.0) * 0.8 + 0.2;
        config.lfe_enabled = self.lfe.get() >= 0.5;
        config.output_gain_db = 0.0;
        config
    }
}

impl PluginParameters for UpmixParameters {
    fn get_parameter(&self, index: i32) -> f32 {
        match index {
            0 => self.mode.get(),
            1 => self.center.get(),
            2 => self.surround.get(),
            3 => self.ambience.get(),
            4 => self.lfe.get(),
            _ => 0.0,
        }
    }

    fn set_parameter(&self, index: i32, value: f32) {
        let value = value.clamp(0.0, 1.0);
        match index {
            0 => self.mode.set(value),
            1 => self.center.set(value),
            2 => self.surround.set(value),
            3 => self.ambience.set(value),
            4 => self.lfe.set(value),
            _ => {}
        }
    }

    fn get_parameter_name(&self, index: i32) -> String {
        match index {
            0 => "Mode",
            1 => "Center",
            2 => "Surround",
            3 => "Ambience",
            4 => "LFE",
            _ => "",
        }
        .to_string()
    }

    fn get_parameter_text(&self, index: i32) -> String {
        match index {
            0 => match self.mode.get() {
                value if value < 1.0 / 3.0 => "Music".to_string(),
                value if value < 2.0 / 3.0 => "Cinema".to_string(),
                _ => "Ambient".to_string(),
            },
            1 => format!("{:.1} dB", self.center.get() * 9.0 - 9.0),
            2 => format!("{:.1} dB", self.surround.get() * 11.0 - 12.0),
            3 => format!("{:.0}%", (self.ambience.get() * 0.8 + 0.2) * 100.0),
            4 => {
                if self.lfe.get() >= 0.5 {
                    "On".to_string()
                } else {
                    "Off".to_string()
                }
            }
            _ => String::new(),
        }
    }
}

pub struct TuningExpertUpmix<const CHANNELS: usize, const QUAD: bool> {
    parameters: Arc<UpmixParameters>,
    sample_rate: u32,
    upmixer: StereoUpmixer,
    upmix_queue: VecDeque<f32>,
    bypass_queue: VecDeque<f32>,
    multichannel_hold_samples: usize,
    stereo_scratch: Vec<f32>,
    rendered_scratch: Vec<f32>,
}

impl<const CHANNELS: usize, const QUAD: bool> TuningExpertUpmix<CHANNELS, QUAD> {
    fn rebuild(&mut self) {
        self.upmixer = StereoUpmixer::new(self.parameters.config(self.sample_rate))
            .expect("validated VST upmix configuration");
        self.upmix_queue.clear();
        self.bypass_queue.clear();
        self.upmix_queue.resize(LATENCY_SAMPLES * CHANNELS, 0.0);
        self.bypass_queue.resize(LATENCY_SAMPLES * CHANNELS, 0.0);
        self.multichannel_hold_samples = 0;
    }

    fn queue_rendered(&mut self) {
        if QUAD {
            for frame in self.rendered_scratch.chunks_exact(RENDERED_CHANNELS) {
                self.upmix_queue
                    .push_back(frame[0] + CENTER_DOWNMIX * frame[2]);
                self.upmix_queue
                    .push_back(frame[1] + CENTER_DOWNMIX * frame[2]);
                self.upmix_queue.push_back(frame[4]);
                self.upmix_queue.push_back(frame[5]);
            }
        } else {
            self.upmix_queue.extend(&self.rendered_scratch);
        }
    }
}

impl<const CHANNELS: usize, const QUAD: bool> Plugin for TuningExpertUpmix<CHANNELS, QUAD> {
    fn new(_host: HostCallback) -> Self {
        debug_assert!(CHANNELS == 4 || CHANNELS == 6);
        debug_assert_eq!(QUAD, CHANNELS == 4);
        let parameters = Arc::new(UpmixParameters::default());
        let sample_rate = 48_000;
        let upmixer = StereoUpmixer::new(parameters.config(sample_rate))
            .expect("default VST upmix configuration");
        let mut plugin = Self {
            parameters,
            sample_rate,
            upmixer,
            upmix_queue: VecDeque::new(),
            bypass_queue: VecDeque::new(),
            multichannel_hold_samples: 0,
            stereo_scratch: Vec::new(),
            rendered_scratch: Vec::new(),
        };
        plugin.rebuild();
        plugin
    }

    fn get_info(&self) -> Info {
        Info {
            name: if QUAD {
                "Tuning Expert 4.0 Upmix".to_string()
            } else {
                "Tuning Expert 5.1 Upmix".to_string()
            },
            vendor: "Tuning Expert".to_string(),
            unique_id: if QUAD { 0x5455_5034 } else { 0x5455_5035 },
            version: 200,
            inputs: CHANNELS as i32,
            outputs: CHANNELS as i32,
            parameters: 5,
            initial_delay: LATENCY_SAMPLES as i32,
            category: Category::SurroundFx,
            ..Default::default()
        }
    }

    fn set_sample_rate(&mut self, rate: f32) {
        self.sample_rate = rate.round().clamp(8_000.0, 192_000.0) as u32;
        self.rebuild();
    }

    fn set_block_size(&mut self, size: i64) {
        let frames = size.max(0) as usize;
        self.stereo_scratch.reserve(frames * 2);
        self.rendered_scratch
            .reserve(frames * RENDERED_CHANNELS * 2);
        self.upmix_queue.reserve(frames * CHANNELS);
        self.bypass_queue.reserve(frames * CHANNELS);
    }

    fn resume(&mut self) {
        self.rebuild();
    }

    fn process(&mut self, buffer: &mut AudioBuffer<f32>) {
        let samples = buffer.samples();
        let (inputs, mut outputs) = buffer.split();
        if inputs.len() < CHANNELS || outputs.len() < CHANNELS {
            for channel in 0..outputs.len() {
                outputs.get_mut(channel).fill(0.0);
            }
            return;
        }

        let auxiliary_power = (2..CHANNELS)
            .flat_map(|channel| inputs.get(channel).iter().copied())
            .map(|sample| (sample as f64).powi(2))
            .sum::<f64>()
            / (samples * (CHANNELS - 2)).max(1) as f64;
        if auxiliary_power > AUXILIARY_ACTIVITY_POWER {
            self.multichannel_hold_samples = self.sample_rate as usize * 2;
        } else {
            self.multichannel_hold_samples = self.multichannel_hold_samples.saturating_sub(samples);
        }

        self.stereo_scratch.clear();
        for frame in 0..samples {
            self.stereo_scratch.push(inputs.get(0)[frame]);
            self.stereo_scratch.push(inputs.get(1)[frame]);
            for channel in 0..CHANNELS {
                self.bypass_queue.push_back(inputs.get(channel)[frame]);
            }
        }
        self.rendered_scratch.clear();
        if self
            .upmixer
            .process_interleaved_into(&self.stereo_scratch, &mut self.rendered_scratch)
            .is_ok()
        {
            self.queue_rendered();
        }

        let bypass = self.multichannel_hold_samples > 0;
        for frame in 0..samples {
            for channel in 0..CHANNELS {
                let dry = self.bypass_queue.pop_front().unwrap_or(0.0);
                let wet = self.upmix_queue.pop_front().unwrap_or(0.0);
                outputs.get_mut(channel)[frame] = if bypass { dry } else { wet };
            }
        }
    }

    fn get_parameter_object(&mut self) -> Arc<dyn PluginParameters> {
        Arc::clone(&self.parameters) as Arc<dyn PluginParameters>
    }
}

pub type Upmix51Plugin = TuningExpertUpmix<6, false>;
pub type Upmix40Plugin = TuningExpertUpmix<4, true>;
