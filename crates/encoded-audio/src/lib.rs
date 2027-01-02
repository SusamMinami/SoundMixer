mod ffmpeg;
mod iec61937;
pub mod realtime;
pub mod feedback;

use serde::{Deserialize, Serialize};
use std::f64::consts::TAU;
use thiserror::Error;

pub use ffmpeg::{
    build_isolated_tone_fixture, probe_ffmpeg_encoders, FfmpegPersistentEncoder,
    FfmpegPrototypeAvailability,
};
pub use iec61937::{
    build_iec61937_pause_burst, build_iec61937_pause_burst_for_codec, inspect_encoded_frames,
    pack_iec61937_burst, validate_iec61937_burst, EncodedFrame, Iec61937Burst,
};

pub const ENCODED_SAMPLE_RATE: u32 = 48_000;
pub const ENCODED_CHANNELS: usize = 6;
const SELF_TEST_FRAME_COUNT: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EncodedAudioCodec {
    Ac3,
    Eac3,
    DtsCore,
}

impl EncodedAudioCodec {
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Ac3 => "AC-3",
            Self::Eac3 => "Dolby Digital Plus",
            Self::DtsCore => "DTS Core",
        }
    }

    pub fn ffmpeg_encoder(self) -> &'static str {
        match self {
            Self::Ac3 => "ac3",
            Self::Eac3 => "eac3",
            Self::DtsCore => "dca",
        }
    }

    pub fn ffmpeg_muxer(self) -> &'static str {
        match self {
            Self::Ac3 => "ac3",
            Self::Eac3 => "eac3",
            Self::DtsCore => "dts",
        }
    }

    pub fn nominal_bitrate(self) -> u32 {
        match self {
            Self::Ac3 => 640_000,
            Self::Eac3 => 1_024_000,
            Self::DtsCore => 1_411_200,
        }
    }

    pub fn frame_samples(self) -> usize {
        match self {
            Self::Ac3 => 1_536,
            Self::Eac3 => 1_536,
            Self::DtsCore => 512,
        }
    }

    pub fn carrier_sample_rate(self) -> u32 {
        match self {
            Self::Eac3 => 192_000,
            Self::Ac3 | Self::DtsCore => 48_000,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EncoderPcmFormat {
    pub sample_rate: u32,
    pub channels: usize,
    pub channel_layout: &'static str,
    pub sample_format: &'static str,
}

impl Default for EncoderPcmFormat {
    fn default() -> Self {
        Self {
            sample_rate: ENCODED_SAMPLE_RATE,
            channels: ENCODED_CHANNELS,
            channel_layout: "5.1(side)",
            sample_format: "s32le",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EncodedFrameInfo {
    pub frame_count: usize,
    pub frame_sizes: Vec<usize>,
    pub samples_per_frame: usize,
}

pub trait SurroundEncoder: Send {
    fn codec(&self) -> EncodedAudioCodec;
    fn input_format(&self) -> EncoderPcmFormat;
    fn frame_samples(&self) -> usize;
    fn encode(
        &mut self,
        pcm: &[i32],
        encoded: &mut Vec<u8>,
    ) -> Result<EncodedFrameInfo, EncodeError>;
}

pub trait StreamingSurroundEncoder: Send {
    fn codec(&self) -> EncodedAudioCodec;
    fn input_format(&self) -> EncoderPcmFormat;
    fn frame_samples(&self) -> usize;
    fn submit_pcm(&mut self, pcm: &[i32]) -> Result<(), EncodeError>;
    fn try_receive(
        &mut self,
        encoded: &mut Vec<u8>,
    ) -> Result<Option<EncodedFrameInfo>, EncodeError>;
}

#[derive(Debug, Error)]
pub enum EncodeError {
    #[error("{0}")]
    InvalidInput(String),
    #[error("{0}")]
    EncoderUnavailable(String),
    #[error("{0}")]
    ProcessFailed(String),
    #[error("{0}")]
    InvalidBitstream(String),
    #[error("{0}")]
    InvalidBurst(String),
}

#[derive(Debug, Clone, Serialize)]
pub struct EncodedAudioSelfTestResult {
    pub codec: EncodedAudioCodec,
    pub codec_name: String,
    pub encoder: String,
    pub sample_rate: u32,
    pub channels: usize,
    pub input_frames: usize,
    pub encoded_frames: usize,
    pub encoded_bytes: usize,
    pub average_bitrate_kbps: f64,
    pub samples_per_encoded_frame: usize,
    pub iec61937_data_type: u16,
    pub iec61937_burst_bytes: usize,
    pub iec61937_payload_bits: usize,
    pub round_trip_decode_passed: bool,
    pub prototype_only: bool,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct EncodedCarrierFixture {
    pub codec: EncodedAudioCodec,
    pub sample_rate: u32,
    pub period_samples: usize,
    pub burst_count: usize,
    pub encoded_bytes: usize,
    pub duration_ms: u32,
    pub carrier: Vec<u8>,
}

pub fn build_silence_carrier_fixture(
    codec: EncodedAudioCodec,
    requested_duration_ms: u32,
) -> Result<EncodedCarrierFixture, EncodeError> {
    if !(500..=5_000).contains(&requested_duration_ms) {
        return Err(EncodeError::InvalidInput(
            "接收器锁定测试时长必须在 500 至 5000 毫秒之间".to_string(),
        ));
    }
    let frame_samples = codec.frame_samples();
    let requested_samples = ENCODED_SAMPLE_RATE as usize * requested_duration_ms as usize / 1_000;
    let frame_count = requested_samples.div_ceil(frame_samples);
    let pcm = vec![0_i32; frame_count * frame_samples * ENCODED_CHANNELS];
    encode_pcm_carrier_fixture(codec, pcm)
}

// Encode the quiet lead and tail with the program. Never fade IEC 61937 bytes.
pub const LEAD_MS: usize = 2000;
pub const TAIL_MS: usize = 1000;

fn guarded_pcm(codec: EncodedAudioCodec, frames: usize) -> (Vec<i32>, usize) {
    let lead = LEAD_MS * 48;
    let total = lead + frames + TAIL_MS * 48;
    let aligned = total.div_ceil(codec.frame_samples()) * codec.frame_samples();
    (vec![0; aligned * ENCODED_CHANNELS], lead)
}

/// A single carrier lock for five 5-second sweeps, one second between speakers.
/// The fourth slot (LFE) remains silent throughout.
pub fn build_five_speaker_sweep(sweep: &[f32]) -> Result<EncodedCarrierFixture, EncodeError> {
    if sweep.len() != 240_000 || sweep.iter().any(|x| !x.is_finite() || x.abs() > 0.02) {
        return Err(EncodeError::InvalidInput(
            "5.0 扫频须为 48 kHz、5 秒、峰值不超过 0.02".into(),
        ));
    }
    let codec = EncodedAudioCodec::Ac3;
    let (mut pcm, lead) = guarded_pcm(codec, 29 * 48_000);
    for (index, slot) in [0, 1, 2, 4, 5].into_iter().enumerate() {
        let start = lead + index * 6 * 48_000;
        for (offset, &sample) in sweep.iter().enumerate() {
            pcm[(start + offset) * ENCODED_CHANNELS + slot] =
                (sample * i32::MAX as f32).round() as i32;
        }
    }
    encode_pcm_carrier_fixture(codec, pcm)
}

pub fn build_channel_sequence_carrier_fixture(
    codec: EncodedAudioCodec,
) -> Result<EncodedCarrierFixture, EncodeError> {
    build_selected_channel_sequence_carrier_fixture(codec, &[0, 1, 2, 3, 4, 5])
}

pub fn build_selected_channel_sequence_carrier_fixture(
    codec: EncodedAudioCodec,
    channels: &[usize],
) -> Result<EncodedCarrierFixture, EncodeError> {
    build_timed_channel_sequence_carrier_fixture(codec, channels, 10_000, 1_000)
}

pub fn build_timed_channel_sequence_carrier_fixture(
    codec: EncodedAudioCodec,
    channels: &[usize],
    tone_ms: usize,
    gap_ms: usize,
) -> Result<EncodedCarrierFixture, EncodeError> {
    build_scaled_channel_sequence_carrier_fixture(codec, channels, tone_ms, gap_ms, 0.025)
}

pub fn build_scaled_channel_sequence_carrier_fixture(
    codec: EncodedAudioCodec,
    channels: &[usize],
    tone_ms: usize,
    gap_ms: usize,
    amplitude: f64,
) -> Result<EncodedCarrierFixture, EncodeError> {
    const FADE_MS: usize = 20;
    const STANDARD_FREQUENCY_HZ: f64 = 700.0;
    const LFE_FREQUENCY_HZ: f64 = 60.0;

    if !(100..=30_000).contains(&tone_ms)
        || gap_ms > 5_000
        || !amplitude.is_finite()
        || !(0.001..=0.1).contains(&amplitude)
    {
        return Err(EncodeError::InvalidInput(
            "逐声道 fixture 的时长、间隔或电平无效".to_string(),
        ));
    }
    let tone_frames = ENCODED_SAMPLE_RATE as usize * tone_ms / 1_000;
    let gap_frames = ENCODED_SAMPLE_RATE as usize * gap_ms / 1_000;
    let fade_frames = ENCODED_SAMPLE_RATE as usize * FADE_MS / 1_000;
    if channels.is_empty()
        || channels.len() > ENCODED_CHANNELS
        || channels.iter().any(|channel| *channel >= ENCODED_CHANNELS)
    {
        return Err(EncodeError::InvalidInput(
            "逐声道 fixture 包含无效声道".to_string(),
        ));
    }
    let sequence_frames = channels.len() * (tone_frames + gap_frames);
    let (mut pcm, lead) = guarded_pcm(codec, sequence_frames);
    let amplitude = i32::MAX as f64 * amplitude;

    for (segment, channel) in channels.iter().copied().enumerate() {
        let segment_start = lead + segment * (tone_frames + gap_frames);
        let frequency = if channel == 3 {
            LFE_FREQUENCY_HZ
        } else {
            STANDARD_FREQUENCY_HZ
        };
        for offset in 0..tone_frames {
            let fade_in = (offset as f64 / fade_frames as f64).min(1.0);
            let fade_out = ((tone_frames - offset) as f64 / fade_frames as f64).min(1.0);
            let envelope = fade_in.min(fade_out);
            let time = offset as f64 / ENCODED_SAMPLE_RATE as f64;
            let sample = (TAU * frequency * time).sin() * amplitude * envelope;
            pcm[(segment_start + offset) * ENCODED_CHANNELS + channel] = sample.round() as i32;
        }
    }
    encode_pcm_carrier_fixture(codec, pcm)
}

#[allow(clippy::manual_is_multiple_of)] // Keep the crate compatible with the Rust 1.80 MSRV.
fn encode_pcm_carrier_fixture(
    codec: EncodedAudioCodec,
    pcm: Vec<i32>,
) -> Result<EncodedCarrierFixture, EncodeError> {
    let frame_samples = codec.frame_samples();
    if pcm.is_empty() || pcm.len() % (frame_samples * ENCODED_CHANNELS) != 0 {
        return Err(EncodeError::InvalidInput(
            "fixture PCM 必须按编码帧和六声道对齐".to_string(),
        ));
    }
    let frame_count = pcm.len() / (frame_samples * ENCODED_CHANNELS);
    let mut encoder = ffmpeg::FfmpegPrototypeEncoder::discover(codec)?;
    let mut encoded = Vec::new();
    encoder.encode(&pcm, &mut encoded)?;
    let frames = inspect_encoded_frames(codec, &encoded)?;
    if frames.len() != frame_count {
        return Err(EncodeError::InvalidBitstream(format!(
            "{} fixture 需要 {frame_count} 帧，编码器实际输出 {} 帧",
            codec.display_name(),
            frames.len()
        )));
    }

    let mut carrier =
        Vec::with_capacity(frames.iter().map(|frame| frame.samples * 4).sum::<usize>());
    let mut total_samples = 0_usize;
    for frame in &frames {
        let burst = pack_iec61937_burst(codec, &frame.payload)?;
        validate_iec61937_burst(codec, &burst.bytes)?;
        total_samples += burst.period_samples;
        carrier.extend_from_slice(&burst.bytes);
    }
    if carrier.len() != total_samples * 4 {
        return Err(EncodeError::InvalidBurst(
            "IEC 61937 fixture 长度与载波采样周期不一致".to_string(),
        ));
    }

    Ok(EncodedCarrierFixture {
        codec,
        sample_rate: ENCODED_SAMPLE_RATE,
        period_samples: frames[0].samples * codec.carrier_sample_rate() as usize
            / ENCODED_SAMPLE_RATE as usize,
        burst_count: frames.len(),
        encoded_bytes: encoded.len(),
        duration_ms: (total_samples as u64 * 1_000 / codec.carrier_sample_rate() as u64) as u32,
        carrier,
    })
}

pub fn run_encoder_self_test(
    codec: EncodedAudioCodec,
) -> Result<EncodedAudioSelfTestResult, EncodeError> {
    let mut encoder = ffmpeg::FfmpegPrototypeEncoder::discover(codec)?;
    let input_frames = codec.frame_samples() * SELF_TEST_FRAME_COUNT;
    let pcm = self_test_pcm(input_frames);
    let mut encoded = Vec::new();
    let info = encoder.encode(&pcm, &mut encoded)?;
    let frames = inspect_encoded_frames(codec, &encoded)?;
    if frames.len() != info.frame_count || frames.is_empty() {
        return Err(EncodeError::InvalidBitstream(format!(
            "{} 自检帧数不一致",
            codec.display_name()
        )));
    }
    let burst = pack_iec61937_burst(codec, &frames[0].payload)?;
    validate_iec61937_burst(codec, &burst.bytes)?;
    let round_trip_decode_passed =
        ffmpeg::round_trip_decode(encoder.executable(), codec, &encoded)?;
    if !round_trip_decode_passed {
        return Err(EncodeError::InvalidBitstream(format!(
            "{} 编码结果无法由 FFmpeg 回读",
            codec.display_name()
        )));
    }

    let duration_seconds =
        frames.iter().map(|frame| frame.samples as f64).sum::<f64>() / ENCODED_SAMPLE_RATE as f64;
    let average_bitrate_kbps =
        encoded.len() as f64 * 8.0 / duration_seconds.max(f64::EPSILON) / 1_000.0;
    let mut warnings = vec![
        "当前只完成内存编码与格式自检，未向 HDMI 或功放发送码流。".to_string(),
        "FFmpeg 原型不会随正式闭源安装包分发。".to_string(),
    ];
    match codec {
        EncodedAudioCodec::Ac3 => {
            warnings.push("AC-3 商业发布前仍需确认 Dolby 专利、商标与编码授权。".to_string())
        }
        EncodedAudioCodec::Eac3 => warnings.push(
            "Dolby Digital Plus 商业发布前需使用获得 Dolby 授权的生产编码器并完成实现测试。"
                .to_string(),
        ),
        EncodedAudioCodec::DtsCore => warnings.push(
            "FFmpeg dca 编码器属于 experimental；商业发布前需获得 Xperi/DTS 书面授权。".to_string(),
        ),
    }

    Ok(EncodedAudioSelfTestResult {
        codec,
        codec_name: codec.display_name().to_string(),
        encoder: codec.ffmpeg_encoder().to_string(),
        sample_rate: ENCODED_SAMPLE_RATE,
        channels: ENCODED_CHANNELS,
        input_frames,
        encoded_frames: frames.len(),
        encoded_bytes: encoded.len(),
        average_bitrate_kbps,
        samples_per_encoded_frame: frames[0].samples,
        iec61937_data_type: burst.data_type,
        iec61937_burst_bytes: burst.bytes.len(),
        iec61937_payload_bits: burst.payload_bits,
        round_trip_decode_passed,
        prototype_only: true,
        warnings,
    })
}

fn self_test_pcm(frames: usize) -> Vec<i32> {
    let frequencies = [997.0, 1_103.0, 1_307.0, 79.0, 1_487.0, 1_681.0];
    let phases = [0.0, 0.4, 0.8, 1.2, 1.6, 2.0];
    let amplitude = i32::MAX as f64 * 0.06;
    let mut pcm = Vec::with_capacity(frames * ENCODED_CHANNELS);
    for frame in 0..frames {
        let time = frame as f64 / ENCODED_SAMPLE_RATE as f64;
        for channel in 0..ENCODED_CHANNELS {
            let fade_frames = 64_usize.min(frames / 2).max(1);
            let fade_in = (frame as f64 / fade_frames as f64).min(1.0);
            let fade_out = ((frames - frame) as f64 / fade_frames as f64).min(1.0);
            let envelope = fade_in.min(fade_out);
            let sample =
                (TAU * frequencies[channel] * time + phases[channel]).sin() * amplitude * envelope;
            pcm.push(sample.round() as i32);
        }
    }
    pcm
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn self_test_signal_has_expected_shape_bits_ut() {
        let frames = 1_536;
        let pcm = self_test_pcm(frames);
        assert_eq!(pcm.len(), frames * ENCODED_CHANNELS);
        assert!(pcm.iter().any(|sample| *sample != 0));
        assert!(pcm
            .iter()
            .all(|sample| sample.unsigned_abs() < (i32::MAX as u32 / 10)));
    }

    #[test]
    fn codec_transport_contract_is_fixed_to_legacy_avr_format_bits_ut() {
        assert_eq!(EncodedAudioCodec::Ac3.frame_samples(), 1_536);
        assert_eq!(EncodedAudioCodec::Eac3.frame_samples(), 1_536);
        assert_eq!(EncodedAudioCodec::Eac3.carrier_sample_rate(), 192_000);
        assert_eq!(EncodedAudioCodec::DtsCore.frame_samples(), 512);
        assert_eq!(EncoderPcmFormat::default().sample_rate, 48_000);
        assert_eq!(EncoderPcmFormat::default().channels, 6);
    }

    #[test]
    fn installed_ffmpeg_builds_bounded_silence_carriers_bits_ut() {
        let availability = probe_ffmpeg_encoders();
        for codec in [
            EncodedAudioCodec::Ac3,
            EncodedAudioCodec::Eac3,
            EncodedAudioCodec::DtsCore,
        ] {
            let available = match codec {
                EncodedAudioCodec::Ac3 => availability.ac3_available,
                EncodedAudioCodec::Eac3 => availability.eac3_available,
                EncodedAudioCodec::DtsCore => availability.dts_core_available,
            };
            if available {
                let fixture = build_silence_carrier_fixture(codec, 2_000).unwrap();
                assert!(fixture.duration_ms >= 2_000);
                assert_eq!(
                    fixture.duration_ms,
                    (fixture.carrier.len() as u64 * 1_000
                        / (codec.carrier_sample_rate() as u64 * 4)) as u32
                );
                assert!(fixture.burst_count > 1);
                let sequence = build_channel_sequence_carrier_fixture(codec).unwrap();
                assert!((69_000..=69_050).contains(&sequence.duration_ms));
                assert!(sequence.carrier.len() > fixture.carrier.len());
            }
        }
    }
}
