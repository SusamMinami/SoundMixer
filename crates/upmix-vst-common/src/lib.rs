#![allow(deprecated)]

use dsp_core::{NeuralHfStream, StereoUpmixer, UpmixConfig, UpmixMode};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use vst::prelude::*;

const RENDERED_CHANNELS: usize = 6;
const LATENCY_SAMPLES: usize = 2048;
const AUXILIARY_ACTIVITY_POWER: f64 = 1e-10;
const CENTER_DOWNMIX: f32 = std::f32::consts::FRAC_1_SQRT_2;
const HF_MODEL_FILE: &str = "north-star-hf-44k.onnx";

/// Directory of the loaded VST DLL (the model is shipped next to the DLL).
#[cfg(target_os = "windows")]
fn plugin_directory() -> Option<PathBuf> {
    use std::ffi::c_void;

    #[link(name = "kernel32")]
    extern "system" {
        fn GetModuleHandleExW(flags: u32, name: *const u16, module: *mut *mut c_void) -> i32;
        fn GetModuleFileNameW(module: *mut c_void, buffer: *mut u16, size: u32) -> u32;
    }
    const FROM_ADDRESS: u32 = 0x0000_0004;
    const UNCHANGED_REFCOUNT: u32 = 0x0000_0002;
    let address = plugin_directory as *const () as *const u16;
    let mut module: *mut c_void = std::ptr::null_mut();
    let ok = unsafe {
        GetModuleHandleExW(
            FROM_ADDRESS | UNCHANGED_REFCOUNT,
            address,
            &mut module as *mut *mut c_void,
        )
    };
    if ok == 0 {
        return None;
    }
    let mut buffer = [0u16; 1024];
    let len = unsafe { GetModuleFileNameW(module, buffer.as_mut_ptr(), buffer.len() as u32) };
    if len == 0 {
        return None;
    }
    let path = String::from_utf16_lossy(&buffer[..len as usize]);
    PathBuf::from(path).parent().map(|dir| dir.to_path_buf())
}

/// Resolves the neural model file: explicit environment override first, then
/// the directory of this plugin DLL.
fn model_path_for_plugin() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("TUNING_EXPERT_HF_MODEL") {
        let path = PathBuf::from(path);
        if path.is_file() {
            return Some(path);
        }
    }
    #[cfg(target_os = "windows")]
    {
        if let Some(directory) = plugin_directory() {
            let path = directory.join(HF_MODEL_FILE);
            if path.is_file() {
                return Some(path);
            }
        }
    }
    None
}

struct UpmixParameters {
    mode: AtomicFloat,
    center: AtomicFloat,
    surround: AtomicFloat,
    ambience: AtomicFloat,
    lfe: AtomicFloat,
    hf: AtomicFloat,
}

impl Default for UpmixParameters {
    fn default() -> Self {
        Self {
            mode: AtomicFloat::new(0.0),
            center: AtomicFloat::new(2.0 / 3.0),
            surround: AtomicFloat::new(6.0 / 11.0),
            ambience: AtomicFloat::new(0.525),
            lfe: AtomicFloat::new(0.0),
            hf: AtomicFloat::new(0.0),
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
        config.hf_restore_enabled = self.hf.get() >= 0.5;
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
            5 => self.hf.get(),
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
            5 => self.hf.set(value),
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
            5 => "HF",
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
            5 => {
                // This parameter is the saved preference; Cinema always
                // displays Off even if Music/Ambient was previously On.
                if self.config(48_000).effective_hf_restore_enabled() {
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
    enhanced_scratch: Vec<f32>,
    hf_stream: Option<NeuralHfStream>,
    neural_delay: usize,
}

impl<const CHANNELS: usize, const QUAD: bool> TuningExpertUpmix<CHANNELS, QUAD> {
    fn rebuild(&mut self) {
        let mut config = self.parameters.config(self.sample_rate);
        self.hf_stream = None;
        self.neural_delay = 0;
        if config.effective_hf_restore_enabled() {
            // Prefer the neural model shipped next to the DLL; when it is
            // missing or fails to load, keep the built-in harmonic exciter.
            if let Some(path) = model_path_for_plugin() {
                if let Ok(stream) = NeuralHfStream::new(self.sample_rate, &path, 2) {
                    self.neural_delay = stream.delay_frames();
                    self.hf_stream = Some(stream);
                    config.hf_restore_enabled = false;
                }
            }
        }
        self.upmixer = StereoUpmixer::new(config)
            .expect("validated VST upmix configuration");
        self.upmix_queue.clear();
        self.bypass_queue.clear();
        self.upmix_queue.resize(LATENCY_SAMPLES * CHANNELS, 0.0);
        self.bypass_queue
            .resize((LATENCY_SAMPLES + self.neural_delay) * CHANNELS, 0.0);
        self.multichannel_hold_samples = 0;
    }

    /// Parameter writes can arrive during processing. Apply inexpensive
    /// controls at the next callback, but never rebuild FFT plans or start
    /// a different latency epoch there. When Cinema or HF-off is selected,
    /// retire the model and retain its aligned dry stream until normal
    /// resume/rebuild. Re-enabling HF requires that normal lifecycle.
    fn apply_runtime_parameters(&mut self) {
        let mut config = self.parameters.config(self.sample_rate);
        if let Some(stream) = self.hf_stream.as_ref() {
            if !config.effective_hf_restore_enabled() {
                stream.disable_repair();
            }
            // The reserved neural stream owns restoration/delay; do not
            // additionally enable a harmonic exciter inside the upmixer.
            config.hf_restore_enabled = false;
        }
        let updated = self.upmixer.update_realtime_controls(config);
        debug_assert!(updated);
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
            enhanced_scratch: Vec::new(),
            hf_stream: None,
            neural_delay: 0,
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
            parameters: 6,
            initial_delay: (LATENCY_SAMPLES + self.neural_delay) as i32,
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
        self.enhanced_scratch.reserve(frames * 2);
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

        self.apply_runtime_parameters();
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
        let upmixed = {
            let Self {
                hf_stream,
                enhanced_scratch,
                stereo_scratch,
                upmixer,
                rendered_scratch,
                ..
            } = self;
            let use_neural = hf_stream.is_some();
            if use_neural {
                enhanced_scratch.clear();
                enhanced_scratch.extend_from_slice(stereo_scratch);
                if let Some(stream) = hf_stream.as_mut() {
                    let _ = stream.push(stereo_scratch);
                    // The stream fills corresponding fixed-delay dry
                    // samples during loading, failure, policy disable and
                    // worker underrun; never substitute undelayed input.
                    let _ = stream.pull_into(enhanced_scratch);
                    if stream.has_failed() {
                        let _ = stream.take_error();
                    }
                }
            }
            let source: &[f32] = if use_neural {
                enhanced_scratch.as_slice()
            } else {
                stereo_scratch.as_slice()
            };
            rendered_scratch.clear();
            upmixer
                .process_interleaved_into(source, rendered_scratch)
                .is_ok()
        };
        // Keep the reserved delay until normal resume/rebuild. Dropping the
        // stream here would de-align the VST wet/bypass queues and host PDC.
        if upmixed {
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

#[cfg(test)]
mod tests {
    use super::*;
    use vst::host::HostBuffer;
    static MODEL_PATH_TEST_MUTEX: std::sync::Mutex<()> = std::sync::Mutex::new(());

    struct ModelPathGuard(Option<std::ffi::OsString>);
    impl ModelPathGuard {
        fn set() -> Self {
            let old = std::env::var_os("TUNING_EXPERT_HF_MODEL");
            let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../models/north-star-hf-44k.onnx");
            assert!(path.is_file());
            std::env::set_var("TUNING_EXPERT_HF_MODEL", path);
            Self(old)
        }
    }
    impl Drop for ModelPathGuard {
        fn drop(&mut self) {
            if let Some(old) = &self.0 {
                std::env::set_var("TUNING_EXPERT_HF_MODEL", old);
            } else {
                std::env::remove_var("TUNING_EXPERT_HF_MODEL");
            }
        }
    }

    fn callback<const CHANNELS:usize,const QUAD:bool>(
        plugin:&mut TuningExpertUpmix<CHANNELS,QUAD>, frames:usize,
        multichannel:bool, impulse:Option<usize>,
    )->Vec<Vec<f32>>{
        let mut inputs=vec![vec![0.0f32;frames];CHANNELS];
        if let Some(i)=impulse {
            inputs[0][i]=0.5;
            inputs[1][i]=0.5;
            if multichannel {inputs[2][i]=0.5;}
        }
        let mut outputs=vec![vec![0.0f32;frames];CHANNELS];
        let mut buffer=HostBuffer::<f32>::new(CHANNELS,CHANNELS);
        plugin.process(&mut buffer.bind(&inputs,&mut outputs));
        outputs
    }

    fn scene_matrix<const CHANNELS:usize,const QUAD:bool>() {
        let mut plugin=TuningExpertUpmix::<CHANNELS,QUAD>::new(HostCallback::default());
        plugin.set_block_size(512);
        for (mode_value,mode) in [(0.0,UpmixMode::Music),(0.5,UpmixMode::Cinema),(1.0,UpmixMode::Ambient)] {
            for pref in [0.0,1.0] {
                plugin.parameters.set_parameter(0,mode_value);
                plugin.parameters.set_parameter(5,pref);
                plugin.resume();
                let allowed=pref==1.0&&mode!=UpmixMode::Cinema;
                assert_eq!(plugin.upmixer.config().mode,mode);
                assert_eq!(plugin.hf_stream.is_some(),allowed);
                assert_eq!(plugin.neural_delay>0,allowed);
                assert_eq!(plugin.parameters.get_parameter(5),pref);
                assert_eq!(plugin.parameters.get_parameter_text(5),if allowed{"On"}else{"Off"});
                let latency=plugin.get_info().initial_delay as usize;
                assert_eq!(latency,LATENCY_SAMPLES+plugin.neural_delay);
                // Both stereo upmix and native multichannel bypass use the
                // same advertised delay; prove with host-buffer callbacks.
                let mut wet=Vec::new();
                let mut dry=Vec::new();
                for multichannel in [false,true] {
                    plugin.resume();
                    let mut samples=Vec::new();
                    let impulse_at=1024usize;
                    for offset in (0..8192usize).step_by(512) {
                        let at=if offset<=impulse_at&&impulse_at<offset+512{Some(impulse_at-offset)}else{None};
                        let out=callback(&mut plugin,512,multichannel,at);
                        let channel=if multichannel {2} else if QUAD {0} else {2};
                        samples.extend_from_slice(&out[channel]);
                    }
                    let peak=samples.iter().enumerate().max_by(|(_,a),(_,b)|a.abs().total_cmp(&b.abs())).unwrap().0;
                    assert!(peak.abs_diff(impulse_at+latency)<=2,"mode={mode:?} stereo/bypass={multichannel} peak={peak} expected={}",impulse_at+latency);
                    if multichannel {dry=samples;}else{wet=samples;}
                }
                assert!(wet.iter().any(|v|v.abs()>1e-4)&&dry.iter().any(|v|v.abs()>1e-4));
            }
        }
    }

    #[test]
    fn vst_scene_policy_and_callback_latency_matrix() {
        let _serial_guard=MODEL_PATH_TEST_MUTEX.lock().unwrap();
        let _model_guard=ModelPathGuard::set();
        scene_matrix::<6,false>();
        scene_matrix::<4,true>();
    }

    #[test]
    fn vst_live_cinema_change_does_not_rebuild_or_shift_delay() {
        let _serial_guard=MODEL_PATH_TEST_MUTEX.lock().unwrap();
        let _model_guard=ModelPathGuard::set();
        let mut plugin=TuningExpertUpmix::<6,false>::new(HostCallback::default());
        plugin.parameters.set_parameter(5,1.0);
        plugin.resume();
        let delay=plugin.neural_delay;
        assert!(delay>0);
        let latency=plugin.get_info().initial_delay;
        plugin.parameters.set_parameter(0,1.0); // Ambient still permits HF.
        let _=callback(&mut plugin,512,false,None);
        assert_eq!(plugin.upmixer.config().mode,UpmixMode::Ambient);
        assert_eq!(plugin.get_info().initial_delay,latency);
        plugin.parameters.set_parameter(0,0.5); // Cinema stops restoration.
        let _=callback(&mut plugin,512,false,None);
        assert_eq!(plugin.upmixer.config().mode,UpmixMode::Cinema);
        assert_eq!(plugin.get_info().initial_delay,latency);
        assert!(plugin.hf_stream.is_some()); // retained aligned dry epoch
        assert!(!plugin.hf_stream.as_ref().unwrap().is_neural_active());
        // External live return cannot silently add/drop latency or restart an
        // expensive model. Normal resume rebuilds and applies saved preference.
        plugin.parameters.set_parameter(0,0.0);
        let _=callback(&mut plugin,512,false,None);
        assert_eq!(plugin.parameters.get_parameter(5),1.0);
        assert_eq!(plugin.get_info().initial_delay,latency);
        plugin.parameters.set_parameter(0,0.5);
        plugin.resume();
        assert!(plugin.hf_stream.is_none());
        assert_eq!(plugin.get_info().initial_delay,LATENCY_SAMPLES as i32);
        plugin.parameters.set_parameter(0,1.0);
        plugin.resume();
        assert!(plugin.hf_stream.is_some());
        assert_eq!(plugin.get_info().initial_delay,latency);
    }
}
