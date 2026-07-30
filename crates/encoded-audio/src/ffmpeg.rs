use crate::{
    encode_pcm_carrier_fixture, guarded_pcm, inspect_encoded_frames, EncodeError,
    EncodedAudioCodec, EncodedCarrierFixture, EncodedFrameInfo, EncoderPcmFormat,
    StreamingSurroundEncoder, SurroundEncoder, ENCODED_CHANNELS, ENCODED_SAMPLE_RATE,
};
use serde::Serialize;
use std::collections::HashSet;
use std::ffi::OsString;
use std::f64::consts::TAU;
use std::io::{BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Output, Stdio};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

const FFMPEG_PATH_ENV: &str = "SOUNDMIXER_FFMPEG_PATH";

#[derive(Debug, Clone, Serialize)]
pub struct PrototypeCodecAvailability {
    pub codec: EncodedAudioCodec,
    pub codec_name: String,
    pub encoder: String,
    pub available: bool,
    pub experimental: bool,
    pub nominal_bitrate_kbps: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct FfmpegPrototypeAvailability {
    pub ffmpeg_available: bool,
    pub executable: Option<String>,
    pub version: Option<String>,
    pub gpl_enabled: bool,
    pub ac3_available: bool,
    pub eac3_available: bool,
    pub dts_core_available: bool,
    pub codecs: Vec<PrototypeCodecAvailability>,
    pub prototype_only: bool,
    pub message: String,
}

struct FfmpegProbe {
    executable: PathBuf,
    version: String,
    configuration: String,
    encoders: HashSet<String>,
}

pub(crate) struct FfmpegPrototypeEncoder {
    executable: PathBuf,
    codec: EncodedAudioCodec,
}

impl FfmpegPrototypeEncoder {
    pub(crate) fn discover(codec: EncodedAudioCodec) -> Result<Self, EncodeError> {
        let probe = find_ffmpeg().ok_or_else(|| {
            EncodeError::EncoderUnavailable(format!(
                "未找到 FFmpeg；可安装本机开发版或设置 {FFMPEG_PATH_ENV}"
            ))
        })?;
        if !probe.encoders.contains(codec.ffmpeg_encoder()) {
            return Err(EncodeError::EncoderUnavailable(format!(
                "当前 FFmpeg 不包含 {} 编码器 {}",
                codec.display_name(),
                codec.ffmpeg_encoder()
            )));
        }
        Ok(Self {
            executable: probe.executable,
            codec,
        })
    }

    pub(crate) fn executable(&self) -> &Path {
        &self.executable
    }
}

pub struct FfmpegPersistentEncoder {
    codec: EncodedAudioCodec,
    child: Child,
    stdin: Option<ChildStdin>,
    frames: Receiver<Result<Vec<u8>, String>>,
    stdout_reader: Option<JoinHandle<()>>,
    stderr: Arc<Mutex<Vec<u8>>>,
    stderr_reader: Option<JoinHandle<()>>,
}

impl FfmpegPersistentEncoder {
    pub fn discover(codec: EncodedAudioCodec) -> Result<Self, EncodeError> {
        let probe = find_ffmpeg().ok_or_else(|| {
            EncodeError::EncoderUnavailable(format!(
                "未找到 FFmpeg；可安装本机开发版或设置 {FFMPEG_PATH_ENV}"
            ))
        })?;
        if !probe.encoders.contains(codec.ffmpeg_encoder()) {
            return Err(EncodeError::EncoderUnavailable(format!(
                "当前 FFmpeg 不包含 {} 编码器 {}",
                codec.display_name(),
                codec.ffmpeg_encoder()
            )));
        }
        let mut command = encoder_command(&probe.executable, codec, Path::new("pipe:1"), true);
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command
            .spawn()
            .map_err(|error| EncodeError::ProcessFailed(format!("无法启动常驻 FFmpeg: {error}")))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| EncodeError::ProcessFailed("常驻 FFmpeg stdin 不可用".to_string()))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| EncodeError::ProcessFailed("常驻 FFmpeg stdout 不可用".to_string()))?;
        let mut child_stderr = child
            .stderr
            .take()
            .ok_or_else(|| EncodeError::ProcessFailed("常驻 FFmpeg stderr 不可用".to_string()))?;
        let stderr = Arc::new(Mutex::new(Vec::new()));
        let reader_stderr = stderr.clone();
        let stderr_reader = std::thread::Builder::new()
            .name(format!(
                "{}-ffmpeg-stderr",
                codec.display_name().to_lowercase()
            ))
            .spawn(move || {
                let mut chunk = [0_u8; 512];
                while let Ok(count) = child_stderr.read(&mut chunk) {
                    if count == 0 {
                        break;
                    }
                    let mut buffer = reader_stderr
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    buffer.extend_from_slice(&chunk[..count]);
                    if buffer.len() > 8_192 {
                        let remove = buffer.len() - 8_192;
                        buffer.drain(..remove);
                    }
                }
            })
            .map_err(|error| {
                let _ = child.kill();
                let _ = child.wait();
                EncodeError::ProcessFailed(format!("无法启动常驻 FFmpeg stderr 线程: {error}"))
            })?;
        let (frame_sender, frames) = mpsc::sync_channel(64);
        let stdout_reader = std::thread::Builder::new()
            .name(format!(
                "{}-ffmpeg-stdout",
                codec.display_name().to_lowercase()
            ))
            .spawn(move || {
                let mut stdout = BufReader::new(stdout);
                loop {
                    match read_persistent_frame(codec, &mut stdout) {
                        Ok(frame) => {
                            if frame_sender.send(Ok(frame)).is_err() {
                                break;
                            }
                        }
                        Err(error) => {
                            let _ = frame_sender.send(Err(error));
                            break;
                        }
                    }
                }
            })
            .map_err(|error| {
                let _ = child.kill();
                let _ = child.wait();
                EncodeError::ProcessFailed(format!("无法启动常驻 FFmpeg stdout 线程: {error}"))
            })?;
        Ok(Self {
            codec,
            child,
            stdin: Some(stdin),
            frames,
            stdout_reader: Some(stdout_reader),
            stderr,
            stderr_reader: Some(stderr_reader),
        })
    }

    fn failure(&mut self, operation: &str, error: impl std::fmt::Display) -> EncodeError {
        let status = self.child.try_wait().ok().flatten();
        let stderr = self
            .stderr
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        EncodeError::ProcessFailed(format!(
            "{operation}失败: {error}; status={status:?}; stderr={}",
            stderr_message(&stderr)
        ))
    }
}

impl Drop for FfmpegPersistentEncoder {
    fn drop(&mut self) {
        self.stdin.take();
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(reader) = self.stdout_reader.take() {
            let _ = reader.join();
        }
        if let Some(reader) = self.stderr_reader.take() {
            let _ = reader.join();
        }
    }
}

impl StreamingSurroundEncoder for FfmpegPersistentEncoder {
    fn codec(&self) -> EncodedAudioCodec {
        self.codec
    }

    fn input_format(&self) -> EncoderPcmFormat {
        EncoderPcmFormat::default()
    }

    fn frame_samples(&self) -> usize {
        self.codec.frame_samples()
    }

    fn submit_pcm(&mut self, pcm: &[i32]) -> Result<(), EncodeError> {
        validate_pcm(self.codec, pcm)?;
        if pcm.len() != self.codec.frame_samples() * ENCODED_CHANNELS {
            return Err(EncodeError::InvalidInput(
                "常驻 FFmpeg 每次只接受一个精确编码帧".to_string(),
            ));
        }
        let bytes = pcm_to_le_bytes(pcm);
        let write_result = match self.stdin.as_mut() {
            Some(stdin) => stdin.write_all(&bytes).and_then(|_| stdin.flush()),
            None => return Err(EncodeError::ProcessFailed("常驻 FFmpeg 已停止".to_string())),
        };
        if let Err(error) = write_result {
            return Err(self.failure("写入常驻 FFmpeg", error));
        }
        Ok(())
    }

    fn try_receive(
        &mut self,
        encoded: &mut Vec<u8>,
    ) -> Result<Option<EncodedFrameInfo>, EncodeError> {
        encoded.clear();
        let frame = match self.frames.try_recv() {
            Ok(Ok(frame)) => frame,
            Ok(Err(error)) => return Err(self.failure("解析常驻 FFmpeg 输出", error)),
            Err(TryRecvError::Empty) => return Ok(None),
            Err(TryRecvError::Disconnected) => {
                return Err(self.failure("读取常驻 FFmpeg 输出", "stdout 线程已退出"))
            }
        };
        encoded.extend_from_slice(&frame);
        let frames = inspect_encoded_frames(self.codec, encoded)?;
        let first = frames.first().ok_or_else(|| {
            EncodeError::InvalidBitstream("常驻 FFmpeg 未返回完整编码帧".to_string())
        })?;
        if frames.len() != 1 || first.samples != self.codec.frame_samples() {
            return Err(EncodeError::InvalidBitstream(
                "常驻 FFmpeg 返回了意外的帧数量或周期".to_string(),
            ));
        }
        Ok(Some(EncodedFrameInfo {
            frame_count: 1,
            frame_sizes: vec![frame.len()],
            samples_per_frame: first.samples,
        }))
    }
}

impl SurroundEncoder for FfmpegPrototypeEncoder {
    fn codec(&self) -> EncodedAudioCodec {
        self.codec
    }

    fn input_format(&self) -> EncoderPcmFormat {
        EncoderPcmFormat::default()
    }

    fn frame_samples(&self) -> usize {
        self.codec.frame_samples()
    }

    fn encode(
        &mut self,
        pcm: &[i32],
        encoded: &mut Vec<u8>,
    ) -> Result<EncodedFrameInfo, EncodeError> {
        validate_pcm(self.codec, pcm)?;
        let mut command = encoder_command(&self.executable, self.codec, Path::new("pipe:1"), false);
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let child = command
            .spawn()
            .map_err(|error| EncodeError::ProcessFailed(format!("无法启动 FFmpeg: {error}")))?;
        let input = pcm_to_le_bytes(pcm);
        let output = finish_process_with_input(child, input, "FFmpeg 编码")?;
        if !output.status.success() {
            return Err(EncodeError::ProcessFailed(format!(
                "{} 编码失败: {}",
                self.codec.display_name(),
                stderr_message(&output.stderr)
            )));
        }
        if output.stdout.is_empty() {
            return Err(EncodeError::InvalidBitstream(format!(
                "{} 编码器没有输出数据",
                self.codec.display_name()
            )));
        }

        encoded.clear();
        encoded.extend_from_slice(&output.stdout);
        let frames = inspect_encoded_frames(self.codec, encoded)?;
        let Some(first) = frames.first() else {
            return Err(EncodeError::InvalidBitstream(format!(
                "{} 输出不包含完整帧",
                self.codec.display_name()
            )));
        };
        if frames.iter().any(|frame| frame.samples != first.samples) {
            return Err(EncodeError::InvalidBitstream(
                "编码输出包含不一致的每帧采样数".to_string(),
            ));
        }
        Ok(EncodedFrameInfo {
            frame_count: frames.len(),
            frame_sizes: frames.iter().map(|frame| frame.payload.len()).collect(),
            samples_per_frame: first.samples,
        })
    }
}

fn encoder_command(
    executable: &Path,
    codec: EncodedAudioCodec,
    output: &Path,
    low_latency: bool,
) -> Command {
    let mut command = Command::new(executable);
    command.args(["-hide_banner", "-loglevel", "error", "-y"]);
    if low_latency {
        command.args([
            "-fflags",
            "nobuffer",
            "-flags",
            "low_delay",
            "-probesize",
            "32",
            "-analyzeduration",
            "0",
        ]);
    }
    command.args([
        "-f",
        "s32le",
        "-ar",
        "48000",
        "-ac",
        "6",
        "-channel_layout",
        "5.1(side)",
        "-blocksize",
        "4096",
        "-i",
        "pipe:0",
        "-map",
        "0:a:0",
        "-c:a",
        codec.ffmpeg_encoder(),
    ]);
    if codec == EncodedAudioCodec::DtsCore {
        command.args(["-strict", "-2"]);
    }
    let bitrate = codec.nominal_bitrate().to_string();
    command.args([
        "-b:a",
        &bitrate,
        "-ar",
        "48000",
        "-ac",
        "6",
        "-channel_layout",
        "5.1(side)",
        "-map_metadata",
        "-1",
        "-avioflags",
        "direct",
        "-flush_packets",
        "1",
        "-f",
        codec.ffmpeg_muxer(),
    ]);
    command.arg(output);
    command
}

fn read_persistent_frame<R: Read>(
    codec: EncodedAudioCodec,
    reader: &mut R,
) -> Result<Vec<u8>, String> {
    let header_bytes = match codec {
        EncodedAudioCodec::Ac3 => 7,
        EncodedAudioCodec::Eac3 => 6,
        EncodedAudioCodec::DtsCore => 10,
    };
    let mut encoded = vec![0_u8; header_bytes];
    reader
        .read_exact(&mut encoded)
        .map_err(|error| format!("读取 {} 帧头失败: {error}", codec.display_name()))?;
    let frame_bytes = match codec {
        EncodedAudioCodec::Ac3 => ac3_frame_bytes(&encoded),
        EncodedAudioCodec::Eac3 => eac3_frame_bytes(&encoded),
        EncodedAudioCodec::DtsCore => dts_frame_bytes(&encoded),
    }
    .map_err(|error| error.to_string())?;
    encoded.resize(frame_bytes, 0);
    reader
        .read_exact(&mut encoded[header_bytes..])
        .map_err(|error| format!("读取 {} 帧失败: {error}", codec.display_name()))?;
    Ok(encoded)
}

fn ac3_frame_bytes(header: &[u8]) -> Result<usize, EncodeError> {
    const BITRATES_KBPS: [usize; 19] = [
        32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384, 448, 512, 576, 640,
    ];
    if header.len() < 7 || header[0..2] != [0x0b, 0x77] || header[4] >> 6 != 0 {
        return Err(EncodeError::InvalidBitstream(
            "常驻 AC-3 输出帧头无效".to_string(),
        ));
    }
    BITRATES_KBPS
        .get(((header[4] & 0x3f) / 2) as usize)
        .map(|bitrate| bitrate * 4)
        .ok_or_else(|| EncodeError::InvalidBitstream("AC-3 frmsizecod 无效".to_string()))
}

fn eac3_frame_bytes(header: &[u8]) -> Result<usize, EncodeError> {
    if header.len() < 6 || header[0..2] != [0x0b, 0x77] {
        return Err(EncodeError::InvalidBitstream(
            "常驻 E-AC-3 输出帧头无效".to_string(),
        ));
    }
    let stream_type = header[2] >> 6;
    let frame_bytes = ((((header[2] & 0x07) as usize) << 8) | header[3] as usize) + 1;
    let frame_bytes = frame_bytes * 2;
    let fscod = header[4] >> 6;
    let numblkscod = (header[4] >> 4) & 0x03;
    let bsid = header[5] >> 3;
    if stream_type > 2
        || fscod != 0
        || numblkscod != 3
        || !(11..=16).contains(&bsid)
        || frame_bytes < 6
    {
        return Err(EncodeError::InvalidBitstream(
            "常驻 E-AC-3 输出不是 48 kHz 六块独立子流帧".to_string(),
        ));
    }
    Ok(frame_bytes)
}

fn dts_frame_bytes(header: &[u8]) -> Result<usize, EncodeError> {
    if header.len() < 10 || header[0..4] != [0x7f, 0xfe, 0x80, 0x01] {
        return Err(EncodeError::InvalidBitstream(
            "常驻 DTS 输出帧头无效".to_string(),
        ));
    }
    let value = read_be_bits(header, 46, 14)? as usize + 1;
    if value < 10 {
        return Err(EncodeError::InvalidBitstream(
            "常驻 DTS 输出帧长度无效".to_string(),
        ));
    }
    Ok(value)
}

fn read_be_bits(bytes: &[u8], start_bit: usize, bit_count: usize) -> Result<u32, EncodeError> {
    if bit_count > 32 || start_bit + bit_count > bytes.len() * 8 {
        return Err(EncodeError::InvalidBitstream(
            "常驻编码帧头字段超出边界".to_string(),
        ));
    }
    let mut value = 0_u32;
    for bit in start_bit..start_bit + bit_count {
        value = (value << 1) | u32::from((bytes[bit / 8] >> (7 - bit % 8)) & 1);
    }
    Ok(value)
}

pub fn probe_ffmpeg_encoders() -> FfmpegPrototypeAvailability {
    let Some(probe) = find_ffmpeg() else {
        return FfmpegPrototypeAvailability {
            ffmpeg_available: false,
            executable: None,
            version: None,
            gpl_enabled: false,
            ac3_available: false,
            eac3_available: false,
            dts_core_available: false,
            codecs: codec_availability(false, false, false),
            prototype_only: true,
            message: format!("未找到 FFmpeg；工程自检需要本机安装 FFmpeg 或设置 {FFMPEG_PATH_ENV}"),
        };
    };
    let ac3_available = probe.encoders.contains("ac3");
    let eac3_available = probe.encoders.contains("eac3");
    let dts_core_available = probe.encoders.contains("dca");
    let gpl_enabled = probe.configuration.contains("--enable-gpl");
    let message = if ac3_available && eac3_available && dts_core_available {
        if gpl_enabled {
            "检测到 Dolby Digital Plus、AC-3 与 DTS Core 原型编码器；当前 FFmpeg 启用了 GPL 组件，只能用于本机工程验证"
                .to_string()
        } else {
            "检测到 Dolby Digital Plus、AC-3 与 DTS Core 原型编码器；正式分发前仍需完成编解码授权与许可证审查"
                .to_string()
        }
    } else {
        "FFmpeg 可用，但没有同时提供 Dolby Digital Plus、AC-3 与 DTS Core 原型编码器".to_string()
    };
    FfmpegPrototypeAvailability {
        ffmpeg_available: true,
        executable: Some(probe.executable.to_string_lossy().into_owned()),
        version: Some(probe.version),
        gpl_enabled,
        ac3_available,
        eac3_available,
        dts_core_available,
        codecs: codec_availability(ac3_available, eac3_available, dts_core_available),
        prototype_only: true,
        message,
    }
}

const ISOLATED_TONE_FADE_MS: usize = 20;
const ISOLATED_TONE_CHANNELS: [usize; 5] = [0, 1, 2, 4, 5];

struct IsolatedTonePcm {
    pcm: Vec<i32>,
    lead_frames: usize,
    tone_frames: usize,
    peak_limit: i32,
}

/// Builds one isolated AC-3 tone with two seconds of encoded lead silence and
/// one second of tail silence, framed with linear fades and verified against
/// its strict dBFS peak ceiling.
pub fn build_isolated_tone_fixture(
    channel: usize,
    duration: u32,
    frequency: u32,
    level: i32,
) -> Result<EncodedCarrierFixture, EncodeError> {
    let tone = build_isolated_tone_pcm(channel, duration, frequency, level)?;
    encode_pcm_carrier_fixture(EncodedAudioCodec::Ac3, tone.pcm)
}

fn build_isolated_tone_pcm(
    channel: usize,
    duration: u32,
    frequency: u32,
    level: i32,
) -> Result<IsolatedTonePcm, EncodeError> {
    if !ISOLATED_TONE_CHANNELS.contains(&channel) {
        return Err(EncodeError::InvalidInput(
            "独立测试音声道只能是 0、1、2、4 或 5，禁止使用 3（LFE）".to_string(),
        ));
    }
    if !(1..=10).contains(&duration) {
        return Err(EncodeError::InvalidInput(
            "独立测试音时长必须是 1 至 10 的整数秒".to_string(),
        ));
    }
    if !(200..=2_000).contains(&frequency) {
        return Err(EncodeError::InvalidInput(
            "独立测试音频率必须是 200 至 2000 的整数赫兹".to_string(),
        ));
    }
    if !(-60..=-30).contains(&level) {
        return Err(EncodeError::InvalidInput(
            "独立测试音电平必须是 -60 至 -30 的整数 dBFS".to_string(),
        ));
    }

    let gain = 10_f64.powf(level as f64 / 20.0);
    let peak_limit = (i32::MAX as f64 * gain).floor();
    if !peak_limit.is_finite() || peak_limit < 1.0 || peak_limit > i32::MAX as f64 {
        return Err(EncodeError::InvalidInput(
            "独立测试音的峰值换算无效".to_string(),
        ));
    }
    let peak_limit = peak_limit as i32;
    let codec = EncodedAudioCodec::Ac3;
    let tone_frames = ENCODED_SAMPLE_RATE as usize * duration as usize;
    let (mut pcm, lead_frames) = guarded_pcm(codec, tone_frames);
    let fade_frames = (ENCODED_SAMPLE_RATE as usize * ISOLATED_TONE_FADE_MS / 1_000)
        .min(tone_frames / 2)
        .max(1);
    let amplitude = peak_limit as f64;

    for offset in 0..tone_frames {
        let fade_in = (offset as f64 / fade_frames as f64).min(1.0);
        let fade_out = ((tone_frames - 1 - offset) as f64 / fade_frames as f64).min(1.0);
        let envelope = fade_in.min(fade_out);
        let time = offset as f64 / ENCODED_SAMPLE_RATE as f64;
        let sample = (TAU * frequency as f64 * time).sin() * amplitude * envelope;
        let sample = sample
            .round()
            .clamp(-(peak_limit as f64), peak_limit as f64) as i32;
        pcm[(lead_frames + offset) * ENCODED_CHANNELS + channel] = sample;
    }

    let tone = IsolatedTonePcm {
        pcm,
        lead_frames,
        tone_frames,
        peak_limit,
    };
    verify_isolated_tone_pcm(&tone, channel)?;
    Ok(tone)
}

fn verify_isolated_tone_pcm(tone: &IsolatedTonePcm, channel: usize) -> Result<(), EncodeError> {
    if tone.pcm.is_empty() || tone.pcm.len() % ENCODED_CHANNELS != 0 {
        return Err(EncodeError::InvalidInput(
            "独立测试音 PCM 必须按六声道对齐".to_string(),
        ));
    }
    let frames = tone.pcm.len() / ENCODED_CHANNELS;
    let tone_end = tone
        .lead_frames
        .checked_add(tone.tone_frames)
        .filter(|end| *end <= frames)
        .ok_or_else(|| EncodeError::InvalidInput("独立测试音 PCM 区间无效".to_string()))?;
    let peak_limit = tone.peak_limit as u32;
    let mut observed_peak = 0_u32;

    for (frame_index, frame) in tone.pcm.chunks_exact(ENCODED_CHANNELS).enumerate() {
        let in_tone = (tone.lead_frames..tone_end).contains(&frame_index);
        for (slot, &sample) in frame.iter().enumerate() {
            let magnitude = sample.unsigned_abs();
            if magnitude > peak_limit {
                return Err(EncodeError::InvalidInput(format!(
                    "独立测试音峰值 {magnitude} 超过上限 {peak_limit}"
                )));
            }
            if slot == channel {
                if !in_tone && magnitude != 0 {
                    return Err(EncodeError::InvalidInput(
                        "独立测试音的前导或尾部静音不是全零".to_string(),
                    ));
                }
                observed_peak = observed_peak.max(magnitude);
            } else if magnitude != 0 {
                return Err(EncodeError::InvalidInput(format!(
                    "独立测试音泄漏到非目标声道 {slot}"
                )));
            }
        }
    }
    if observed_peak == 0 {
        return Err(EncodeError::InvalidInput(
            "独立测试音没有可测峰值".to_string(),
        ));
    }
    let first = (tone.lead_frames * ENCODED_CHANNELS) + channel;
    let last = ((tone_end - 1) * ENCODED_CHANNELS) + channel;
    if tone.pcm[first] != 0 || tone.pcm[last] != 0 {
        return Err(EncodeError::InvalidInput(
            "独立测试音淡入淡出端点必须为零".to_string(),
        ));
    }
    Ok(())
}

pub(crate) fn round_trip_decode(
    executable: &Path,
    codec: EncodedAudioCodec,
    encoded: &[u8],
) -> Result<bool, EncodeError> {
    let child = Command::new(executable)
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            codec.ffmpeg_muxer(),
            "-i",
            "pipe:0",
            "-map",
            "0:a:0",
            "-f",
            "null",
            "-",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| EncodeError::ProcessFailed(format!("无法启动 FFmpeg 回读: {error}")))?;
    let output = finish_process_with_input(child, encoded.to_vec(), "FFmpeg 回读")?;
    if output.status.success() {
        Ok(true)
    } else {
        Err(EncodeError::InvalidBitstream(format!(
            "{} 回读失败: {}",
            codec.display_name(),
            stderr_message(&output.stderr)
        )))
    }
}

#[allow(clippy::manual_is_multiple_of)] // Keep the crate compatible with the Rust 1.80 MSRV.
fn validate_pcm(codec: EncodedAudioCodec, pcm: &[i32]) -> Result<(), EncodeError> {
    if pcm.is_empty() || pcm.len() % ENCODED_CHANNELS != 0 {
        return Err(EncodeError::InvalidInput(
            "编码输入必须是非空的六声道交错 S32 PCM".to_string(),
        ));
    }
    let frames = pcm.len() / ENCODED_CHANNELS;
    if frames % codec.frame_samples() != 0 {
        return Err(EncodeError::InvalidInput(format!(
            "{} 输入帧数必须是 {} 的整数倍",
            codec.display_name(),
            codec.frame_samples()
        )));
    }
    Ok(())
}

fn pcm_to_le_bytes(pcm: &[i32]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(std::mem::size_of_val(pcm));
    for sample in pcm {
        bytes.extend_from_slice(&sample.to_le_bytes());
    }
    bytes
}

fn finish_process_with_input(
    mut child: Child,
    input: Vec<u8>,
    operation: &str,
) -> Result<Output, EncodeError> {
    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| EncodeError::ProcessFailed(format!("{operation} stdin 不可用")))?;
    let writer = std::thread::spawn(move || stdin.write_all(&input));
    let output = child.wait_with_output();
    let write_result = writer
        .join()
        .map_err(|_| EncodeError::ProcessFailed(format!("{operation} stdin 写入线程异常退出")))?;
    let output = output
        .map_err(|error| EncodeError::ProcessFailed(format!("等待 {operation} 失败: {error}")))?;
    if output.status.success() {
        write_result.map_err(|error| {
            EncodeError::ProcessFailed(format!("写入 {operation} 失败: {error}"))
        })?;
    }
    Ok(output)
}

fn codec_availability(
    ac3_available: bool,
    eac3_available: bool,
    dts_core_available: bool,
) -> Vec<PrototypeCodecAvailability> {
    [
        (EncodedAudioCodec::Ac3, ac3_available, false),
        (EncodedAudioCodec::Eac3, eac3_available, false),
        (EncodedAudioCodec::DtsCore, dts_core_available, true),
    ]
    .into_iter()
    .map(
        |(codec, available, experimental)| PrototypeCodecAvailability {
            codec,
            codec_name: codec.display_name().to_string(),
            encoder: codec.ffmpeg_encoder().to_string(),
            available,
            experimental,
            nominal_bitrate_kbps: codec.nominal_bitrate() as f64 / 1_000.0,
        },
    )
    .collect()
}

fn find_ffmpeg() -> Option<FfmpegProbe> {
    let mut candidates = Vec::new();
    if let Some(configured) = std::env::var_os(FFMPEG_PATH_ENV).filter(|path| !path.is_empty()) {
        candidates.push(configured);
    }
    candidates.extend([
        OsString::from("ffmpeg"),
        OsString::from("/opt/homebrew/bin/ffmpeg"),
        OsString::from("/usr/local/bin/ffmpeg"),
    ]);
    // Finder launches normally omit user shell PATH entries.
    #[cfg(target_os = "macos")]
    if let Some(home) = std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
    {
        candidates.push(home.join("bin/ffmpeg").into_os_string());
        candidates.push(home.join(".local/bin/ffmpeg").into_os_string());
    }
    let mut visited = HashSet::new();
    candidates.into_iter().find_map(|candidate| {
        let key = candidate.to_string_lossy().into_owned();
        if !visited.insert(key) {
            return None;
        }
        inspect_ffmpeg(PathBuf::from(candidate))
    })
}

fn inspect_ffmpeg(executable: PathBuf) -> Option<FfmpegProbe> {
    let version_output = Command::new(&executable).arg("-version").output().ok()?;
    if !version_output.status.success() {
        return None;
    }
    let version_text = String::from_utf8_lossy(&version_output.stdout);
    let version = version_text.lines().next()?.trim().to_string();
    let configuration = version_text
        .lines()
        .find(|line| line.starts_with("configuration:"))
        .unwrap_or_default()
        .to_string();
    let encoder_output = Command::new(&executable)
        .args(["-hide_banner", "-encoders"])
        .output()
        .ok()?;
    if !encoder_output.status.success() {
        return None;
    }
    let encoders = String::from_utf8_lossy(&encoder_output.stdout)
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let flags = fields.next()?;
            let name = fields.next()?;
            (flags.starts_with('A') && !name.starts_with('=')).then(|| name.to_string())
        })
        .collect();
    Some(FfmpegProbe {
        executable,
        version,
        configuration,
        encoders,
    })
}

fn stderr_message(stderr: &[u8]) -> String {
    let message = String::from_utf8_lossy(stderr).trim().to_string();
    if message.is_empty() {
        "FFmpeg 未提供错误详情".to_string()
    } else {
        message.chars().take(1_000).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{pack_iec61937_burst, self_test_pcm};

    #[test]
    fn pcm_serialization_is_explicitly_little_endian_bits_ut() {
        assert_eq!(
            pcm_to_le_bytes(&[0x0102_0304, -2]),
            vec![0x04, 0x03, 0x02, 0x01, 0xfe, 0xff, 0xff, 0xff]
        );
    }

    #[test]
    fn rejects_partial_codec_frames_bits_ut() {
        let pcm = vec![0_i32; ENCODED_CHANNELS * 511];
        assert!(validate_pcm(EncodedAudioCodec::DtsCore, &pcm).is_err());
    }

    #[test]
    fn isolated_tone_rejects_invalid_parameters_bits_ut() {
        for channel in [3, 6, usize::MAX] {
            assert!(matches!(
                crate::build_isolated_tone_fixture(channel, 1, 1_000, -48),
                Err(EncodeError::InvalidInput(_))
            ));
        }
        for duration in [0, 11] {
            assert!(matches!(
                build_isolated_tone_fixture(0, duration, 1_000, -48),
                Err(EncodeError::InvalidInput(_))
            ));
        }
        for frequency in [199, 2_001] {
            assert!(matches!(
                build_isolated_tone_fixture(0, 1, frequency, -48),
                Err(EncodeError::InvalidInput(_))
            ));
        }
        for level in [-61, -29] {
            assert!(matches!(
                build_isolated_tone_fixture(0, 1, 1_000, level),
                Err(EncodeError::InvalidInput(_))
            ));
        }
    }

    #[test]
    fn isolated_tone_pcm_is_faded_isolated_and_peak_bounded_bits_ut() {
        let channel = 4;
        let duration = 2_u32;
        let level = -48_i32;
        let tone = build_isolated_tone_pcm(channel, duration, 1_000, level).unwrap();
        let tone_frames = ENCODED_SAMPLE_RATE as usize * duration as usize;
        let lead_frames = crate::LEAD_MS * 48;
        let tail_frames = crate::TAIL_MS * 48;
        let frame_samples = EncodedAudioCodec::Ac3.frame_samples();
        let expected_frames =
            (lead_frames + tone_frames + tail_frames).div_ceil(frame_samples) * frame_samples;
        let expected_peak =
            (i32::MAX as f64 * 10_f64.powf(level as f64 / 20.0)).floor() as i32;

        assert_eq!(tone.lead_frames, lead_frames);
        assert_eq!(tone.tone_frames, tone_frames);
        assert_eq!(tone.peak_limit, expected_peak);
        assert_eq!(tone.pcm.len(), expected_frames * ENCODED_CHANNELS);
        assert!(tone.pcm[..lead_frames * ENCODED_CHANNELS]
            .iter()
            .all(|sample| *sample == 0));
        assert!(tone.pcm[(lead_frames + tone_frames) * ENCODED_CHANNELS..]
            .iter()
            .all(|sample| *sample == 0));

        let mut target_peak = 0_u32;
        for frame in tone.pcm.chunks_exact(ENCODED_CHANNELS) {
            for (slot, &sample) in frame.iter().enumerate() {
                assert!(sample.unsigned_abs() <= expected_peak as u32);
                if slot == channel {
                    target_peak = target_peak.max(sample.unsigned_abs());
                } else {
                    assert_eq!(sample, 0, "unexpected energy in slot {slot}");
                }
            }
        }
        assert_eq!(target_peak, expected_peak as u32);

        let tone_start = lead_frames * ENCODED_CHANNELS + channel;
        let tone_end = (lead_frames + tone_frames - 1) * ENCODED_CHANNELS + channel;
        assert_eq!(tone.pcm[tone_start], 0);
        assert_eq!(tone.pcm[tone_end], 0);

        let edge_frames = ENCODED_SAMPLE_RATE as usize * ISOLATED_TONE_FADE_MS / 2_000;
        let start_edge_peak = tone.pcm[lead_frames * ENCODED_CHANNELS
            ..(lead_frames + edge_frames) * ENCODED_CHANNELS]
            .chunks_exact(ENCODED_CHANNELS)
            .map(|frame| frame[channel].unsigned_abs())
            .max()
            .unwrap();
        let end_edge_peak = tone.pcm[(lead_frames + tone_frames - edge_frames) * ENCODED_CHANNELS
            ..(lead_frames + tone_frames) * ENCODED_CHANNELS]
            .chunks_exact(ENCODED_CHANNELS)
            .map(|frame| frame[channel].unsigned_abs())
            .max()
            .unwrap();
        assert!(start_edge_peak < target_peak);
        assert!(end_edge_peak < target_peak);
    }

    #[test]
    fn installed_ffmpeg_builds_isolated_tone_fixture_bits_ut() {
        if !probe_ffmpeg_encoders().ac3_available {
            return;
        }
        let fixture = crate::build_isolated_tone_fixture(4, 1, 1_000, -48).unwrap();
        assert_eq!(fixture.codec, EncodedAudioCodec::Ac3);
        assert_eq!(fixture.sample_rate, ENCODED_SAMPLE_RATE);
        assert_eq!(fixture.period_samples, EncodedAudioCodec::Ac3.frame_samples());
        assert_eq!(fixture.duration_ms, 4_000);
        assert_eq!(fixture.burst_count, 125);
        assert!(fixture.encoded_bytes > 0);
        assert_eq!(
            fixture.carrier.len(),
            fixture.burst_count * fixture.period_samples * 4
        );
    }

    #[test]
    fn installed_ffmpeg_encoders_pass_round_trip_bits_ut() {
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
                let result = crate::run_encoder_self_test(codec).unwrap();
                assert!(result.round_trip_decode_passed);
                assert_eq!(result.encoded_frames, 3);
                assert!(result.iec61937_burst_bytes > result.encoded_bytes / 3);
            }
        }
    }

    #[test]
    fn persistent_ffmpeg_encoder_emits_frames_without_closing_stdin_bits_ut() {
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
            if !available {
                continue;
            }
            eprintln!("persistent FFmpeg test: {codec:?}");
            let mut encoder = FfmpegPersistentEncoder::discover(codec).unwrap();
            let pcm = self_test_pcm(codec.frame_samples());
            let submitted = 32;
            for _ in 0..submitted {
                encoder.submit_pcm(&pcm).unwrap();
            }
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
            let mut received = 0;
            while received < submitted && std::time::Instant::now() < deadline {
                let mut encoded = Vec::new();
                if let Some(info) = encoder.try_receive(&mut encoded).unwrap() {
                    assert_eq!(info.frame_count, 1);
                    assert_eq!(info.samples_per_frame, codec.frame_samples());
                    assert_eq!(info.frame_sizes, vec![encoded.len()]);
                    assert_eq!(inspect_encoded_frames(codec, &encoded).unwrap().len(), 1);
                    received += 1;
                } else {
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
            }
            let maximum_pipeline_frames = match codec {
                EncodedAudioCodec::Ac3 => 4,
                EncodedAudioCodec::Eac3 => 4,
                EncodedAudioCodec::DtsCore => 8,
            };
            assert!(
                received >= submitted - maximum_pipeline_frames,
                "{} persistent encoder emitted {received}/{submitted} frames",
                codec.display_name()
            );
        }
    }

    #[test]
    fn iec61937_burst_matches_ffmpeg_spdif_muxer_bits_ut() {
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
            if !available {
                continue;
            }
            let mut encoder = FfmpegPrototypeEncoder::discover(codec).unwrap();
            let pcm = self_test_pcm(codec.frame_samples() * 2);
            let mut encoded = Vec::new();
            encoder.encode(&pcm, &mut encoded).unwrap();
            let frames = inspect_encoded_frames(codec, &encoded).unwrap();
            let expected = ffmpeg_spdif(encoder.executable(), codec, &encoded);
            let actual = pack_iec61937_burst(codec, &frames[0].payload).unwrap();
            assert!(expected.len() >= actual.bytes.len());
            assert_eq!(
                actual.bytes,
                expected[..actual.bytes.len()],
                "{} IEC 61937 burst differs from FFmpeg",
                codec.display_name()
            );
        }
    }

    fn decode_ac3_carrier(carrier: Vec<u8>) -> std::process::Output {
        let child = Command::new(find_ffmpeg().unwrap().executable)
            .args([
                "-v", "error", "-f", "spdif", "-i", "pipe:0", "-f", "f32le", "pipe:1",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let decoded = finish_process_with_input(child, carrier, "AC-3 slot check").unwrap();
        assert!(
            decoded.status.success(),
            "{}",
            String::from_utf8_lossy(&decoded.stderr)
        );
        decoded
    }

    #[test]
    fn isolated_tones_survive_ac3_round_trip() {
        if !probe_ffmpeg_encoders().ac3_available {
            return;
        }
        for route in [0, 1, 2, 4, 5] {
            let fixture = crate::build_isolated_tone_fixture(route, 3, 600, -48).unwrap();
            let decoded = decode_ac3_carrier(fixture.carrier);
            let mut peak = [0_f32; ENCODED_CHANNELS];
            for frame in decoded.stdout.chunks_exact(4 * ENCODED_CHANNELS) {
                for (slot, sample) in frame.chunks_exact(4).enumerate() {
                    let value = f32::from_le_bytes(sample.try_into().unwrap());
                    assert!(value.is_finite());
                    peak[slot] = peak[slot].max(value.abs());
                }
            }
            for (slot, value) in peak.iter().enumerate() {
                let db = 20.0 * value.log10();
                if slot == route {
                    assert!((-49.0..-47.0).contains(&db), "route {route}: {db} dBFS");
                } else {
                    assert!(db < -85.0, "route {route} leaked into {slot}: {db} dBFS");
                }
            }
        }
    }

    #[test]
    fn ac3_receiver_sequence_preserves_six_discrete_slots() {
        if !probe_ffmpeg_encoders().ac3_available {
            return;
        }
        let fixture = crate::build_timed_channel_sequence_carrier_fixture(
            EncodedAudioCodec::Ac3,
            &[0, 1, 2, 3, 4, 5],
            400,
            100,
        )
        .unwrap();
        let decoded = decode_ac3_carrier(fixture.carrier);
        let quiet = |bytes: &[u8]| {
            bytes
                .chunks_exact(4)
                .all(|v| f32::from_le_bytes(v.try_into().unwrap()).abs() < 0.00001)
        };
        assert!(quiet(&decoded.stdout[..48_000 * 24]));
        assert!(quiet(&decoded.stdout[decoded.stdout.len() - 24_000 * 24..]));
        // Inspect the middle 200 ms of each tone, away from codec delay and fades.
        for slot in 0..6 {
            let start = (crate::LEAD_MS * 48 + slot * 24000 + 4800) * 24;
            let mut power = [0.0_f64; 6];
            for frame in decoded.stdout[start..start + 9600 * 24].chunks_exact(24) {
                for (channel, sample) in frame.chunks_exact(4).enumerate() {
                    power[channel] +=
                        (f32::from_le_bytes(sample.try_into().unwrap()) as f64).powi(2);
                }
            }
            assert!(power[slot] > 0.01, "silent slot {slot}: {power:?}");
            for (index, &other) in power.iter().enumerate() {
                assert!(
                    index == slot || other < power[slot] * 0.001,
                    "slot {slot}: {power:?}"
                );
            }
        }
    }

    fn ffmpeg_spdif(executable: &Path, codec: EncodedAudioCodec, encoded: &[u8]) -> Vec<u8> {
        let child = Command::new(executable)
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                codec.ffmpeg_muxer(),
                "-i",
                "pipe:0",
                "-map",
                "0:a:0",
                "-c:a",
                "copy",
                "-f",
                "spdif",
                "pipe:1",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let output = finish_process_with_input(child, encoded.to_vec(), "FFmpeg SPDIF").unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        output.stdout
    }
}
