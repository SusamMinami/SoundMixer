use cpal::traits::{DeviceTrait, HostTrait};
use serde::{Deserialize, Serialize};

const MAX_CALIBRATION_FILE_BYTES: usize = 2 * 1024 * 1024;
const MAX_CALIBRATION_POINTS: usize = 20_000;

#[derive(Debug, Clone, Serialize)]
pub struct AudioInputDevice {
    pub id: String,
    pub name: String,
    pub is_default: bool,
    pub sample_rate: u32,
    pub channels: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MicrophoneCalibrationPoint {
    pub frequency_hz: f32,
    pub gain_db: f32,
    pub phase_deg: Option<f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MicrophoneCalibrationProfile {
    pub file_name: String,
    pub points: Vec<MicrophoneCalibrationPoint>,
    pub sensitivity_db: Option<f32>,
    pub min_frequency_hz: f32,
    pub max_frequency_hz: f32,
    pub min_gain_db: f32,
    pub max_gain_db: f32,
}

impl MicrophoneCalibrationProfile {
    pub fn correction_db(&self, frequency_hz: f32) -> f32 {
        if self.points.is_empty() || !frequency_hz.is_finite() || frequency_hz <= 0.0 {
            return 0.0;
        }
        let upper = self
            .points
            .partition_point(|point| point.frequency_hz < frequency_hz);
        if upper == 0 {
            return self.points[0].gain_db;
        }
        if upper >= self.points.len() {
            return self.points[self.points.len() - 1].gain_db;
        }
        let lower = &self.points[upper - 1];
        let upper = &self.points[upper];
        let lower_log = lower.frequency_hz.ln();
        let upper_log = upper.frequency_hz.ln();
        let ratio = (frequency_hz.ln() - lower_log) / (upper_log - lower_log).max(f32::EPSILON);
        lower.gain_db + (upper.gain_db - lower.gain_db) * ratio.clamp(0.0, 1.0)
    }
}

pub fn list_input_devices() -> Result<Vec<AudioInputDevice>, String> {
    let host = cpal::default_host();
    let default_name = host
        .default_input_device()
        .and_then(|device| device.name().ok());
    let devices = host
        .input_devices()
        .map_err(|error| format!("无法枚举音频输入设备: {error}"))?
        .filter_map(|device| {
            let name = device.name().ok()?;
            let config = device.default_input_config().ok()?;
            Some(AudioInputDevice {
                id: name.clone(),
                is_default: default_name.as_deref() == Some(name.as_str()),
                name,
                sample_rate: config.sample_rate().0,
                channels: config.channels(),
            })
        })
        .collect();
    Ok(devices)
}

pub fn parse_calibration_file(
    file_name: String,
    contents: String,
) -> Result<MicrophoneCalibrationProfile, String> {
    let file_name = file_name.trim();
    if file_name.is_empty() {
        return Err("校准文件缺少文件名".to_string());
    }
    if contents.len() > MAX_CALIBRATION_FILE_BYTES {
        return Err("校准文件不能超过 2 MB".to_string());
    }
    let extension = file_name
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase())
        .unwrap_or_default();
    if !matches!(extension.as_str(), "cal" | "txt" | "csv") {
        return Err("仅支持 .cal、.txt 或 .csv 麦克风校准文件".to_string());
    }

    let mut points = Vec::new();
    let mut sensitivity_db = None;
    for raw_line in contents.lines() {
        let line = raw_line.trim().trim_start_matches('\u{feff}').trim();
        if line.is_empty()
            || line.starts_with('*')
            || line.starts_with('#')
            || line.starts_with("//")
        {
            continue;
        }
        if line.to_ascii_lowercase().contains("sens") {
            sensitivity_db = sensitivity_db.or_else(|| parse_sensitivity(line));
            continue;
        }
        let normalized = line.replace([',', ';', '\t'], " ");
        let mut values = normalized.split_whitespace();
        let Some(frequency) = values.next() else {
            continue;
        };
        let Ok(frequency_hz) = frequency.parse::<f32>() else {
            continue;
        };
        let gain_db = values
            .next()
            .ok_or_else(|| format!("校准数据缺少增益列: {line}"))?
            .parse::<f32>()
            .map_err(|_| format!("校准数据的增益不是有效数值: {line}"))?;
        let phase_deg = values.next().and_then(|value| value.parse::<f32>().ok());
        if !frequency_hz.is_finite()
            || !(1.0..=200_000.0).contains(&frequency_hz)
            || !gain_db.is_finite()
            || !(-100.0..=100.0).contains(&gain_db)
            || phase_deg.is_some_and(|phase| !phase.is_finite() || phase.abs() > 3_600.0)
        {
            return Err(format!("校准文件包含无效数据: {line}"));
        }
        points.push(MicrophoneCalibrationPoint {
            frequency_hz,
            gain_db,
            phase_deg,
        });
        if points.len() > MAX_CALIBRATION_POINTS {
            return Err("校准文件的频率点超过 20000 个".to_string());
        }
    }
    if points.len() < 2 {
        return Err("校准文件至少需要两个“频率 Hz + 增益 dB”数据点".to_string());
    }

    points.sort_by(|left, right| left.frequency_hz.total_cmp(&right.frequency_hz));
    points.dedup_by(|right, left| {
        if right.frequency_hz == left.frequency_hz {
            *left = right.clone();
            true
        } else {
            false
        }
    });
    if points.len() < 2 {
        return Err("校准文件至少需要两个不同的频率点".to_string());
    }

    let min_frequency_hz = points[0].frequency_hz;
    let max_frequency_hz = points[points.len() - 1].frequency_hz;
    let (min_gain_db, max_gain_db) = points.iter().fold(
        (f32::INFINITY, f32::NEG_INFINITY),
        |(minimum, maximum), point| (minimum.min(point.gain_db), maximum.max(point.gain_db)),
    );
    Ok(MicrophoneCalibrationProfile {
        file_name: file_name.chars().take(255).collect(),
        points,
        sensitivity_db,
        min_frequency_hz,
        max_frequency_hz,
        min_gain_db,
        max_gain_db,
    })
}

fn parse_sensitivity(line: &str) -> Option<f32> {
    let value = line.split_once('=').map(|(_, value)| value).unwrap_or(line);
    value
        .split(|character: char| {
            !(character.is_ascii_digit()
                || character == '.'
                || character == '-'
                || character == '+')
        })
        .find_map(|token| {
            if token.is_empty() || token == "+" || token == "-" {
                None
            } else {
                token.parse::<f32>().ok().filter(|value| value.is_finite())
            }
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_rew_calibration_and_interpolates_on_log_frequency_bits_ut() {
        let profile = parse_calibration_file(
            "umik.cal".to_string(),
            "Sens Factor = -0.75 dB, SERNO: 1234\n20 -3.0 0\n200 -1.0 2\n2000 1.0 4".to_string(),
        )
        .unwrap();

        assert_eq!(profile.points.len(), 3);
        assert_eq!(profile.sensitivity_db, Some(-0.75));
        assert!((profile.correction_db(200.0) + 1.0).abs() < 0.001);
        assert!(profile.correction_db(632.4555).abs() < 0.01);
    }

    #[test]
    fn parses_csv_and_rejects_invalid_files_bits_ut() {
        let profile = parse_calibration_file(
            "microphone.csv".to_string(),
            "frequency,gain\n100,1.5,dB\n1000,-0.5".to_string(),
        )
        .unwrap();
        assert_eq!(profile.min_frequency_hz, 100.0);
        assert_eq!(profile.max_frequency_hz, 1000.0);
        assert_eq!(profile.points[0].phase_deg, None);

        let error =
            parse_calibration_file("microphone.json".to_string(), "100 1\n1000 -1".to_string())
                .unwrap_err();
        assert!(error.contains(".cal"));
    }
}
