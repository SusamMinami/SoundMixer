#![allow(deprecated)]

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use vst::host::{Host, HostBuffer, PluginLoader};
use vst::plugin::Plugin;

struct TestHost;
impl Host for TestHost {}

fn main() {
    let plugin_path = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("target")
                .join("release")
                .join("tuning_expert_upmix.dll")
        });
    let host = Arc::new(Mutex::new(TestHost));
    let mut loader =
        PluginLoader::load(&plugin_path, host).expect("failed to load upmix VST2 library");
    let mut instance = loader.instance().expect("failed to create VST2 instance");
    let info = instance.get_info();
    assert!(info.inputs == 4 || info.inputs == 6, "{}", info.inputs);
    assert_eq!(info.outputs, info.inputs);
    assert_eq!(info.initial_delay, 2048);
    let channels = info.inputs as usize;
    instance.init();
    instance.set_sample_rate(48_000.0);
    instance.set_block_size(256);
    let parameters = instance.get_parameter_object();
    assert_eq!(parameters.get_parameter_name(0), "Mode");
    parameters.set_parameter(0, 0.0);
    parameters.set_parameter(1, 1.0);
    instance.resume();

    let mut host_buffer = HostBuffer::<f32>::new(channels, channels);
    let mut front_or_center_energy = 0.0_f64;
    let mut surround_energy = 0.0_f64;
    for block in 0..40 {
        let mut inputs = vec![vec![0.0_f32; 256]; channels];
        let (left_channels, remaining) = inputs.split_at_mut(1);
        let left_channel = &mut left_channels[0];
        let right_channel = &mut remaining[0];
        for (index, (left, right)) in left_channel.iter_mut().zip(right_channel).enumerate() {
            let frame = block * 256 + index;
            let sample = (std::f32::consts::TAU * 440.0 * frame as f32 / 48_000.0).sin() * 0.2;
            *left = sample;
            *right = sample;
        }
        let mut outputs = vec![vec![0.0_f32; 256]; channels];
        let mut buffer = host_buffer.bind(&inputs, &mut outputs);
        instance.process(&mut buffer);
        if block >= 16 {
            let front_or_center_channels = if channels == 4 { 0..2 } else { 2..3 };
            front_or_center_energy += front_or_center_channels
                .flat_map(|channel| outputs[channel].iter())
                .map(|sample| (*sample as f64).powi(2))
                .sum::<f64>();
            let surround_channels = if channels == 4 { 2..4 } else { 4..6 };
            surround_energy += surround_channels
                .flat_map(|channel| outputs[channel].iter())
                .map(|sample| (*sample as f64).powi(2))
                .sum::<f64>();
        }
    }
    assert!(front_or_center_energy > 0.1, "{front_or_center_energy}");
    assert!(
        surround_energy < front_or_center_energy * 0.001,
        "{surround_energy} / {front_or_center_energy}"
    );

    let mut ambient_surround_energy = 0.0_f64;
    for block in 0..40 {
        let mut inputs = vec![vec![0.0_f32; 256]; channels];
        let (left_channels, remaining) = inputs.split_at_mut(1);
        let left_channel = &mut left_channels[0];
        let right_channel = &mut remaining[0];
        for (index, (left, right)) in left_channel.iter_mut().zip(right_channel).enumerate() {
            let frame = block * 256 + index;
            let sample = (std::f32::consts::TAU * 220.0 * frame as f32 / 48_000.0).sin() * 0.2;
            *left = sample;
            *right = -sample;
        }
        let mut outputs = vec![vec![0.0_f32; 256]; channels];
        let mut buffer = host_buffer.bind(&inputs, &mut outputs);
        instance.process(&mut buffer);
        if block >= 16 {
            let surround_channels = if channels == 4 { 2..4 } else { 4..6 };
            ambient_surround_energy += surround_channels
                .flat_map(|channel| outputs[channel].iter())
                .map(|sample| (*sample as f64).powi(2))
                .sum::<f64>();
        }
    }
    assert!(ambient_surround_energy > 0.1, "{ambient_surround_energy}");

    let mut native_auxiliary_energy = 0.0_f64;
    let mut native_front_energy = 0.0_f64;
    for block in 0..24 {
        let mut inputs = vec![vec![0.0_f32; 256]; channels];
        for (index, sample) in inputs[2].iter_mut().enumerate() {
            let frame = block * 256 + index;
            *sample = (std::f32::consts::TAU * 330.0 * frame as f32 / 48_000.0).sin() * 0.15;
        }
        let mut outputs = vec![vec![0.0_f32; 256]; channels];
        let mut buffer = host_buffer.bind(&inputs, &mut outputs);
        instance.process(&mut buffer);
        if block >= 12 {
            native_auxiliary_energy += outputs[2]
                .iter()
                .map(|sample| (*sample as f64).powi(2))
                .sum::<f64>();
            native_front_energy += outputs[0]
                .iter()
                .chain(&outputs[1])
                .map(|sample| (*sample as f64).powi(2))
                .sum::<f64>();
        }
    }
    assert!(native_auxiliary_energy > 0.1, "{native_auxiliary_energy}");
    assert!(
        native_front_energy < native_auxiliary_energy * 1e-6,
        "{native_front_energy} / {native_auxiliary_energy}"
    );
    instance.suspend();
    println!(
        "VST2 {channels}x{channels} smoke passed: front/center={front_or_center_energy:.6}, ambient surround={ambient_surround_energy:.6}, native auxiliary={native_auxiliary_energy:.6}"
    );
}
