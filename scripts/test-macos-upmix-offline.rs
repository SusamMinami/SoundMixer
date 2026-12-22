use dsp_core::{StereoUpmixer, UpmixConfig, UpmixMode};

const SAMPLE_RATE: u32 = 48_000;
const FRAMES_PER_SEGMENT: usize = 48_000;
const SEGMENT_COUNT: usize = 3;
const FADE_FRAMES: usize = 480;
const CHUNK_FRAMES: usize = 512;

fn fade_gain(index: usize, frames: usize) -> f64 {
    if index < FADE_FRAMES {
        let phase = std::f64::consts::PI * index as f64 / FADE_FRAMES as f64;
        0.5 - 0.5 * phase.cos()
    } else if index + FADE_FRAMES > frames {
        let remaining = frames - 1 - index;
        let phase = std::f64::consts::PI * remaining as f64 / FADE_FRAMES as f64;
        0.5 - 0.5 * phase.cos()
    } else {
        1.0
    }
}

fn build_stereo_input() -> Vec<f32> {
    let total_frames = FRAMES_PER_SEGMENT * SEGMENT_COUNT;
    let mut input = Vec::with_capacity(total_frames * 2);
    for segment in 0..SEGMENT_COUNT {
        for index in 0..FRAMES_PER_SEGMENT {
            let time = index as f64 / SAMPLE_RATE as f64;
            let fade = fade_gain(index, FRAMES_PER_SEGMENT);
            let (left, right) = match segment {
                0 => {
                    // In-phase stereo: center extraction target.
                    let value = 0.25 * (std::f64::consts::TAU * 440.0 * time).sin();
                    (value, value)
                }
                1 => {
                    // Anti-phase stereo: surround extraction target.
                    let value = 0.25 * (std::f64::consts::TAU * 440.0 * time).sin();
                    (value, -value)
                }
                _ => {
                    // Different left/right content: verify discrete routing.
                    let left = 0.25 * (std::f64::consts::TAU * 440.0 * time).sin();
                    let right = 0.25 * (std::f64::consts::TAU * 1_000.0 * time).sin();
                    (left, right)
                }
            };
            input.push((left * fade) as f32);
            input.push((right * fade) as f32);
        }
    }
    input
}

fn main() {
    let output_path = std::env::args().nth(1).expect("usage: helper <out-f32le>");
    let config = UpmixConfig::preset(UpmixMode::Music, SAMPLE_RATE);
    assert_eq!(config.sample_rate, 48_000);
    assert!(!config.lfe_enabled, "music preset must start with LFE disabled");

    let input = build_stereo_input();
    let input_frames = input.len() / 2;
    let mut upmixer = StereoUpmixer::new(config).expect("create StereoUpmixer");
    upmixer.reserve_input_frames(input_frames + config.fft_size);

    let mut rendered = Vec::with_capacity((input_frames + config.fft_size * 2) * 6);
    for chunk in input.chunks(CHUNK_FRAMES * 2) {
        upmixer
            .process_interleaved_into(chunk, &mut rendered)
            .expect("process stereo chunk");
    }
    rendered.extend(upmixer.flush());
    rendered.truncate(input_frames * 6);

    assert_eq!(rendered.len(), input_frames * 6);
    assert!(rendered.iter().all(|sample| sample.is_finite()));

    let lfe_peak = rendered
        .chunks_exact(6)
        .map(|frame| frame[3].abs())
        .fold(0.0_f32, f32::max);
    assert_eq!(lfe_peak, 0.0, "LFE slot must stay silent when LFE is off");

    // StereoUpmixer slot order is FL, FR, FC, LFE, SL, SR. Drop silent LFE for 5.0.
    let mut five_channel = Vec::with_capacity(input_frames * 5);
    for frame in rendered.chunks_exact(6) {
        five_channel.extend([frame[0], frame[1], frame[2], frame[4], frame[5]]);
    }

    let bytes: Vec<u8> = five_channel
        .iter()
        .flat_map(|sample| sample.to_le_bytes())
        .collect();
    std::fs::write(&output_path, bytes).expect("write 5ch f32le output");
    println!(
        "native upmix: music preset 48kHz LFE=off, frames={}, lfe_peak={}",
        input_frames, lfe_peak
    );
}
