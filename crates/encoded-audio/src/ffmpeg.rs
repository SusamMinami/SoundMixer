use crate::{
    inspect_encoded_frames, EncodeError, EncodedAudioCodec, EncodedFrameInfo, EncoderPcmFormat,
    StreamingSurroundEncoder, SurroundEncoder, ENCODED_CHANNELS,
};
use serde::Serialize;
use std::collections::HashSet;
use std::ffi::OsString;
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
        EncodedAudioCodec::DtsCore => 10,
    };
    let mut encoded = vec![0_u8; header_bytes];
    reader
        .read_exact(&mut encoded)
        .map_err(|error| format!("读取 {} 帧头失败: {error}", codec.display_name()))?;
    let frame_bytes = match codec {
        EncodedAudioCodec::Ac3 => ac3_frame_bytes(&encoded),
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
            dts_core_available: false,
            codecs: codec_availability(false, false),
            prototype_only: true,
            message: format!("未找到 FFmpeg；工程自检需要本机安装 FFmpeg 或设置 {FFMPEG_PATH_ENV}"),
        };
    };
    let ac3_available = probe.encoders.contains("ac3");
    let dts_core_available = probe.encoders.contains("dca");
    let gpl_enabled = probe.configuration.contains("--enable-gpl");
    let message = if ac3_available && dts_core_available {
        if gpl_enabled {
            "检测到 AC-3 与 DTS Core 原型编码器；当前 FFmpeg 启用了 GPL 组件，只能用于本机工程验证"
                .to_string()
        } else {
            "检测到 AC-3 与 DTS Core 原型编码器；正式分发前仍需完成编解码授权与许可证审查"
                .to_string()
        }
    } else {
        "FFmpeg 可用，但没有同时提供 AC-3 与 DTS Core 原型编码器".to_string()
    };
    FfmpegPrototypeAvailability {
        ffmpeg_available: true,
        executable: Some(probe.executable.to_string_lossy().into_owned()),
        version: Some(probe.version),
        gpl_enabled,
        ac3_available,
        dts_core_available,
        codecs: codec_availability(ac3_available, dts_core_available),
        prototype_only: true,
        message,
    }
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
    dts_core_available: bool,
) -> Vec<PrototypeCodecAvailability> {
    [
        (EncodedAudioCodec::Ac3, ac3_available, false),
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
    fn installed_ffmpeg_encoders_pass_round_trip_bits_ut() {
        let availability = probe_ffmpeg_encoders();
        for codec in [EncodedAudioCodec::Ac3, EncodedAudioCodec::DtsCore] {
            let available = match codec {
                EncodedAudioCodec::Ac3 => availability.ac3_available,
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
        for codec in [EncodedAudioCodec::Ac3, EncodedAudioCodec::DtsCore] {
            let available = match codec {
                EncodedAudioCodec::Ac3 => availability.ac3_available,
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
        for codec in [EncodedAudioCodec::Ac3, EncodedAudioCodec::DtsCore] {
            let available = match codec {
                EncodedAudioCodec::Ac3 => availability.ac3_available,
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
