use crate::{EncodeError, EncodedAudioCodec};
use serde::Serialize;

const IEC61937_PA: u16 = 0xf872;
const IEC61937_PB: u16 = 0x4e1f;
const IEC61937_AC3: u16 = 0x01;
const IEC61937_PAUSE: u16 = 0x03;
const IEC61937_DTS_TYPE_I: u16 = 0x0b;
const IEC61937_DTS_TYPE_II: u16 = 0x0c;
const IEC61937_DTS_TYPE_III: u16 = 0x0d;
const IEC61937_EAC3: u16 = 0x15;
const AC3_FRAME_SAMPLES: usize = 1_536;
const EAC3_CARRIER_MULTIPLIER: usize = 4;
const PAUSE_REPETITION_FRAMES: usize = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncodedFrame {
    pub payload: Vec<u8>,
    pub samples: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Iec61937Burst {
    pub data_type: u16,
    pub burst_info: u16,
    pub payload_bits: usize,
    pub period_samples: usize,
    pub bytes: Vec<u8>,
}

pub fn inspect_encoded_frames(
    codec: EncodedAudioCodec,
    encoded: &[u8],
) -> Result<Vec<EncodedFrame>, EncodeError> {
    match codec {
        EncodedAudioCodec::Ac3 => inspect_ac3_frames(encoded),
        EncodedAudioCodec::Eac3 => inspect_eac3_frames(encoded),
        EncodedAudioCodec::DtsCore => inspect_dts_frames(encoded),
    }
}

pub fn pack_iec61937_burst(
    codec: EncodedAudioCodec,
    encoded_frame: &[u8],
) -> Result<Iec61937Burst, EncodeError> {
    let frames = inspect_encoded_frames(codec, encoded_frame)?;
    if frames.len() != 1 || frames[0].payload.len() != encoded_frame.len() {
        return Err(EncodeError::InvalidBitstream(
            "IEC 61937 packer 每次只接受一个完整编码帧".to_string(),
        ));
    }
    let frame = &frames[0];
    let data_type = match codec {
        EncodedAudioCodec::Ac3 => IEC61937_AC3,
        EncodedAudioCodec::Eac3 => IEC61937_EAC3,
        EncodedAudioCodec::DtsCore => dts_data_type(frame.samples)?,
    };
    let burst_info = match codec {
        EncodedAudioCodec::Ac3 => ((encoded_frame[5] & 0x07) as u16) << 8,
        EncodedAudioCodec::Eac3 | EncodedAudioCodec::DtsCore => 0,
    };
    let payload_bits = encoded_frame
        .len()
        .checked_mul(8)
        .ok_or_else(|| EncodeError::InvalidBurst("IEC 61937 payload 长度溢出".to_string()))?;
    let length_code = match codec {
        EncodedAudioCodec::Eac3 => encoded_frame.len(),
        EncodedAudioCodec::Ac3 | EncodedAudioCodec::DtsCore => payload_bits,
    };
    if length_code > u16::MAX as usize {
        return Err(EncodeError::InvalidBurst(
            "IEC 61937 Pd 无法表示当前 payload 长度".to_string(),
        ));
    }
    let period_samples = match codec {
        EncodedAudioCodec::Eac3 => frame.samples * EAC3_CARRIER_MULTIPLIER,
        EncodedAudioCodec::Ac3 | EncodedAudioCodec::DtsCore => frame.samples,
    };
    let burst_bytes = period_samples
        .checked_mul(4)
        .ok_or_else(|| EncodeError::InvalidBurst("IEC 61937 burst 周期长度溢出".to_string()))?;
    let padded_payload_bytes = (encoded_frame.len() + 1) & !1;
    if 8 + padded_payload_bytes > burst_bytes {
        return Err(EncodeError::InvalidBurst(format!(
            "{} 帧为 {} 字节，超过 {} 样本 IEC 61937 burst 容量",
            codec.display_name(),
            encoded_frame.len(),
            frame.samples
        )));
    }

    let mut bytes = vec![0_u8; burst_bytes];
    write_u16_le(&mut bytes[0..2], IEC61937_PA);
    write_u16_le(&mut bytes[2..4], IEC61937_PB);
    write_u16_le(&mut bytes[4..6], data_type | burst_info);
    write_u16_le(&mut bytes[6..8], length_code as u16);
    for (index, pair) in encoded_frame.chunks(2).enumerate() {
        bytes[8 + index * 2] = pair.get(1).copied().unwrap_or(0);
        bytes[8 + index * 2 + 1] = pair[0];
    }

    Ok(Iec61937Burst {
        data_type,
        burst_info,
        payload_bits,
        period_samples,
        bytes,
    })
}

pub fn build_iec61937_pause_burst() -> Iec61937Burst {
    build_iec61937_pause_burst_for_codec(EncodedAudioCodec::Ac3)
}

pub fn build_iec61937_pause_burst_for_codec(codec: EncodedAudioCodec) -> Iec61937Burst {
    let period_samples = if codec == EncodedAudioCodec::Eac3 {
        4
    } else {
        PAUSE_REPETITION_FRAMES
    };
    let mut bytes = vec![0_u8; period_samples * 4];
    write_u16_le(&mut bytes[0..2], IEC61937_PA);
    write_u16_le(&mut bytes[2..4], IEC61937_PB);
    write_u16_le(&mut bytes[4..6], IEC61937_PAUSE);
    write_u16_le(&mut bytes[6..8], 0);
    Iec61937Burst {
        data_type: IEC61937_PAUSE,
        burst_info: 0,
        payload_bits: 0,
        period_samples,
        bytes,
    }
}

#[allow(clippy::manual_is_multiple_of)] // Keep the crate compatible with the Rust 1.80 MSRV.
pub fn validate_iec61937_burst(codec: EncodedAudioCodec, burst: &[u8]) -> Result<(), EncodeError> {
    if burst.len() < 8 || read_u16_le(&burst[0..2]) != IEC61937_PA {
        return Err(EncodeError::InvalidBurst(
            "IEC 61937 Pa preamble 无效".to_string(),
        ));
    }
    if read_u16_le(&burst[2..4]) != IEC61937_PB {
        return Err(EncodeError::InvalidBurst(
            "IEC 61937 Pb preamble 无效".to_string(),
        ));
    }
    let pc = read_u16_le(&burst[4..6]);
    let data_type = pc & 0x1f;
    let length_code = read_u16_le(&burst[6..8]) as usize;
    let payload_bytes = match codec {
        EncodedAudioCodec::Eac3 => length_code,
        EncodedAudioCodec::Ac3 | EncodedAudioCodec::DtsCore => {
            if length_code == 0 || length_code % 8 != 0 {
                return Err(EncodeError::InvalidBurst(
                    "IEC 61937 Pd 必须是非零整字节 payload".to_string(),
                ));
            }
            length_code / 8
        }
    };
    if payload_bytes == 0 {
        return Err(EncodeError::InvalidBurst(
            "IEC 61937 Pd 不能为零".to_string(),
        ));
    }
    let padded_payload_bytes = (payload_bytes + 1) & !1;
    if 8 + padded_payload_bytes > burst.len() {
        return Err(EncodeError::InvalidBurst(
            "IEC 61937 payload 超出 burst 边界".to_string(),
        ));
    }
    let mut encoded = Vec::with_capacity(payload_bytes);
    for pair in burst[8..8 + padded_payload_bytes].chunks_exact(2) {
        encoded.push(pair[1]);
        if encoded.len() < payload_bytes {
            encoded.push(pair[0]);
        }
    }
    let frames = inspect_encoded_frames(codec, &encoded)?;
    if frames.len() != 1 || frames[0].payload.len() != encoded.len() {
        return Err(EncodeError::InvalidBurst(
            "IEC 61937 payload 不是一个完整编码帧".to_string(),
        ));
    }
    let expected_data_type = match codec {
        EncodedAudioCodec::Ac3 => IEC61937_AC3,
        EncodedAudioCodec::Eac3 => IEC61937_EAC3,
        EncodedAudioCodec::DtsCore => dts_data_type(frames[0].samples)?,
    };
    if data_type != expected_data_type {
        return Err(EncodeError::InvalidBurst(format!(
            "IEC 61937 data type 0x{data_type:02x} 与 payload 不匹配"
        )));
    }
    if codec == EncodedAudioCodec::Ac3 {
        let expected_burst_info = ((encoded[5] & 0x07) as u16) << 8;
        if pc & 0x0700 != expected_burst_info {
            return Err(EncodeError::InvalidBurst(
                "IEC 61937 AC-3 bsmod 与 payload 不匹配".to_string(),
            ));
        }
    }
    let expected_burst_bytes = match codec {
        EncodedAudioCodec::Eac3 => frames[0].samples * EAC3_CARRIER_MULTIPLIER * 4,
        EncodedAudioCodec::Ac3 | EncodedAudioCodec::DtsCore => frames[0].samples * 4,
    };
    if burst.len() != expected_burst_bytes {
        return Err(EncodeError::InvalidBurst(format!(
            "IEC 61937 burst 应为 {expected_burst_bytes} 字节，实际为 {} 字节",
            burst.len()
        )));
    }
    if burst[8 + padded_payload_bytes..]
        .iter()
        .any(|byte| *byte != 0)
    {
        return Err(EncodeError::InvalidBurst(
            "IEC 61937 payload 后存在非零填充".to_string(),
        ));
    }
    Ok(())
}

fn inspect_ac3_frames(encoded: &[u8]) -> Result<Vec<EncodedFrame>, EncodeError> {
    const BITRATES_KBPS: [usize; 19] = [
        32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384, 448, 512, 576, 640,
    ];
    let mut frames = Vec::new();
    let mut offset = 0;
    while offset < encoded.len() {
        let remaining = &encoded[offset..];
        if remaining.len() < 7 || remaining[0..2] != [0x0b, 0x77] {
            return Err(EncodeError::InvalidBitstream(format!(
                "AC-3 帧在字节 {offset} 缺少 0x0b77 syncword"
            )));
        }
        let fscod = remaining[4] >> 6;
        if fscod != 0 {
            return Err(EncodeError::InvalidBitstream(
                "AC-3 原型只接受 48 kHz 帧".to_string(),
            ));
        }
        let frmsizecod = remaining[4] & 0x3f;
        let bitrate_index = (frmsizecod / 2) as usize;
        let Some(bitrate_kbps) = BITRATES_KBPS.get(bitrate_index) else {
            return Err(EncodeError::InvalidBitstream(
                "AC-3 frmsizecod 无效".to_string(),
            ));
        };
        let frame_bytes = bitrate_kbps * 4;
        if frame_bytes > remaining.len() {
            return Err(EncodeError::InvalidBitstream(
                "AC-3 输出末尾包含不完整帧".to_string(),
            ));
        }
        let bsid = remaining[5] >> 3;
        if bsid > 10 {
            return Err(EncodeError::InvalidBitstream(format!(
                "AC-3 bsid {bsid} 不是兼容的 legacy AC-3"
            )));
        }
        frames.push(EncodedFrame {
            payload: remaining[..frame_bytes].to_vec(),
            samples: AC3_FRAME_SAMPLES,
        });
        offset += frame_bytes;
    }
    if frames.is_empty() {
        return Err(EncodeError::InvalidBitstream("AC-3 输出为空".to_string()));
    }
    Ok(frames)
}

fn inspect_eac3_frames(encoded: &[u8]) -> Result<Vec<EncodedFrame>, EncodeError> {
    let mut frames = Vec::new();
    let mut offset = 0;
    while offset < encoded.len() {
        let remaining = &encoded[offset..];
        if remaining.len() < 6 || remaining[0..2] != [0x0b, 0x77] {
            return Err(EncodeError::InvalidBitstream(format!(
                "E-AC-3 帧在字节 {offset} 缺少 0x0b77 syncword"
            )));
        }
        let stream_type = remaining[2] >> 6;
        let substream_id = (remaining[2] >> 3) & 0x07;
        let frame_bytes =
            (((((remaining[2] & 0x07) as usize) << 8) | remaining[3] as usize) + 1) * 2;
        let fscod = remaining[4] >> 6;
        let numblkscod = (remaining[4] >> 4) & 0x03;
        let bsid = remaining[5] >> 3;
        if stream_type != 0
            || substream_id != 0
            || fscod != 0
            || numblkscod != 3
            || !(11..=16).contains(&bsid)
        {
            return Err(EncodeError::InvalidBitstream(
                "E-AC-3 原型只接受 48 kHz、六音频块的独立主子流".to_string(),
            ));
        }
        if frame_bytes < 6 || frame_bytes > remaining.len() {
            return Err(EncodeError::InvalidBitstream(
                "E-AC-3 输出末尾包含不完整帧".to_string(),
            ));
        }
        frames.push(EncodedFrame {
            payload: remaining[..frame_bytes].to_vec(),
            samples: AC3_FRAME_SAMPLES,
        });
        offset += frame_bytes;
    }

    if frames.is_empty() {
        return Err(EncodeError::InvalidBitstream("E-AC-3 输出为空".to_string()));
    }
    Ok(frames)
}

fn inspect_dts_frames(encoded: &[u8]) -> Result<Vec<EncodedFrame>, EncodeError> {
    let mut frames = Vec::new();
    let mut offset = 0;
    while offset < encoded.len() {
        let remaining = &encoded[offset..];
        if remaining.len() < 10 || remaining[0..4] != [0x7f, 0xfe, 0x80, 0x01] {
            return Err(EncodeError::InvalidBitstream(format!(
                "DTS Core 帧在字节 {offset} 不是 16-bit big-endian syncword"
            )));
        }
        let samples = (read_bits(remaining, 39, 7)? as usize + 1) * 32;
        if !matches!(samples, 512 | 1_024 | 2_048) {
            return Err(EncodeError::InvalidBitstream(format!(
                "DTS Core 每帧采样数 {samples} 无法映射到 IEC 61937 type I/II/III"
            )));
        }
        let frame_bytes = read_bits(remaining, 46, 14)? as usize + 1;
        if frame_bytes < 10 || frame_bytes > remaining.len() {
            return Err(EncodeError::InvalidBitstream(
                "DTS Core 输出末尾包含不完整帧".to_string(),
            ));
        }
        frames.push(EncodedFrame {
            payload: remaining[..frame_bytes].to_vec(),
            samples,
        });
        offset += frame_bytes;
    }
    if frames.is_empty() {
        return Err(EncodeError::InvalidBitstream(
            "DTS Core 输出为空".to_string(),
        ));
    }
    Ok(frames)
}

fn dts_data_type(samples: usize) -> Result<u16, EncodeError> {
    match samples {
        512 => Ok(IEC61937_DTS_TYPE_I),
        1_024 => Ok(IEC61937_DTS_TYPE_II),
        2_048 => Ok(IEC61937_DTS_TYPE_III),
        _ => Err(EncodeError::InvalidBurst(format!(
            "DTS Core 每帧采样数 {samples} 没有对应的 IEC 61937 data type"
        ))),
    }
}

fn read_bits(bytes: &[u8], start_bit: usize, bit_count: usize) -> Result<u32, EncodeError> {
    if bit_count > 32 || start_bit + bit_count > bytes.len() * 8 {
        return Err(EncodeError::InvalidBitstream(
            "编码帧头位字段超出边界".to_string(),
        ));
    }
    let mut value = 0_u32;
    for bit in start_bit..start_bit + bit_count {
        value = (value << 1) | u32::from((bytes[bit / 8] >> (7 - bit % 8)) & 1);
    }
    Ok(value)
}

fn write_u16_le(destination: &mut [u8], value: u16) {
    destination.copy_from_slice(&value.to_le_bytes());
}

fn read_u16_le(source: &[u8]) -> u16 {
    u16::from_le_bytes([source[0], source[1]])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ac3_frame() -> Vec<u8> {
        let mut frame = vec![0_u8; 2_560];
        frame[0..2].copy_from_slice(&[0x0b, 0x77]);
        frame[4] = 36;
        frame[5] = (8 << 3) | 3;
        frame
    }

    fn dts_frame(frame_bytes: usize, samples: usize) -> Vec<u8> {
        let mut frame = vec![0_u8; frame_bytes];
        frame[0..4].copy_from_slice(&[0x7f, 0xfe, 0x80, 0x01]);
        write_bits(&mut frame, 39, 7, (samples / 32 - 1) as u32);
        write_bits(&mut frame, 46, 14, (frame_bytes - 1) as u32);
        frame
    }

    fn eac3_frame() -> Vec<u8> {
        let mut frame = vec![0_u8; 4_096];
        frame[0..6].copy_from_slice(&[0x0b, 0x77, 0x07, 0xff, 0x3f, 0x87]);
        frame
    }

    fn write_bits(bytes: &mut [u8], start_bit: usize, bit_count: usize, value: u32) {
        for offset in 0..bit_count {
            let bit = (value >> (bit_count - offset - 1)) & 1;
            let target = start_bit + offset;
            bytes[target / 8] &= !(1 << (7 - target % 8));
            bytes[target / 8] |= (bit as u8) << (7 - target % 8);
        }
    }

    #[test]
    fn ac3_frame_and_burst_are_valid_bits_ut() {
        let frame = ac3_frame();
        let parsed = inspect_encoded_frames(EncodedAudioCodec::Ac3, &frame).unwrap();
        assert_eq!(parsed[0].samples, 1_536);
        let burst = pack_iec61937_burst(EncodedAudioCodec::Ac3, &frame).unwrap();
        assert_eq!(
            &burst.bytes[..8],
            &[0x72, 0xf8, 0x1f, 0x4e, 0x01, 0x03, 0x00, 0x50]
        );
        assert_eq!(&burst.bytes[8..12], &[0x77, 0x0b, 0x00, 0x00]);
        assert_eq!(burst.bytes.len(), 6_144);
        validate_iec61937_burst(EncodedAudioCodec::Ac3, &burst.bytes).unwrap();
    }

    #[test]
    fn dts_type_is_derived_from_frame_samples_bits_ut() {
        for (samples, expected_type) in [(512, 0x0b), (1_024, 0x0c), (2_048, 0x0d)] {
            let frame = dts_frame(100, samples);
            let burst = pack_iec61937_burst(EncodedAudioCodec::DtsCore, &frame).unwrap();
            assert_eq!(burst.data_type, expected_type);
            assert_eq!(burst.bytes.len(), samples * 4);
            validate_iec61937_burst(EncodedAudioCodec::DtsCore, &burst.bytes).unwrap();
        }
    }

    #[test]
    fn eac3_frame_uses_192khz_carrier_and_byte_length_code_bits_ut() {
        let frame = eac3_frame();
        let parsed = inspect_encoded_frames(EncodedAudioCodec::Eac3, &frame).unwrap();
        assert_eq!(parsed[0].samples, 1_536);
        let burst = pack_iec61937_burst(EncodedAudioCodec::Eac3, &frame).unwrap();
        assert_eq!(
            &burst.bytes[..8],
            &[0x72, 0xf8, 0x1f, 0x4e, 0x15, 0x00, 0x00, 0x10]
        );
        assert_eq!(&burst.bytes[8..12], &[0x77, 0x0b, 0xff, 0x07]);
        assert_eq!(burst.bytes.len(), 24_576);
        assert_eq!(burst.period_samples, 6_144);
        validate_iec61937_burst(EncodedAudioCodec::Eac3, &burst.bytes).unwrap();
    }

    #[test]
    fn dts_burst_rejects_payload_larger_than_period_bits_ut() {
        let frame = dts_frame(2_041, 512);
        let error = pack_iec61937_burst(EncodedAudioCodec::DtsCore, &frame).unwrap_err();
        assert!(error.to_string().contains("超过"));
    }

    #[test]
    fn burst_validation_rejects_nonzero_padding_bits_ut() {
        let frame = dts_frame(100, 512);
        let mut burst = pack_iec61937_burst(EncodedAudioCodec::DtsCore, &frame)
            .unwrap()
            .bytes;
        *burst.last_mut().unwrap() = 1;
        assert!(validate_iec61937_burst(EncodedAudioCodec::DtsCore, &burst).is_err());
    }

    #[test]
    fn pause_burst_uses_three_carrier_frames_and_no_payload_bits_ut() {
        let burst = build_iec61937_pause_burst();
        assert_eq!(burst.data_type, IEC61937_PAUSE);
        assert_eq!(burst.payload_bits, 0);
        assert_eq!(burst.period_samples, 3);
        assert_eq!(
            burst.bytes,
            [0x72, 0xf8, 0x1f, 0x4e, 0x03, 0x00, 0x00, 0x00, 0, 0, 0, 0]
        );
    }
}
