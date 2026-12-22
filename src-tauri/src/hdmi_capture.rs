use base64::Engine;
use std::fs;
use std::path::Path;

use tauri::Manager;

const MIN_CAPTURE_SECONDS: u64 = 32;
const MAX_CAPTURE_SECONDS: u64 = 65;

#[derive(Clone, Copy, Debug, Default, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum ListeningPoint {
    #[default]
    Center,
    Front,
    Back,
    Left,
    Right,
}

impl ListeningPoint {
    fn filename(self) -> String {
        let id = uuid::Uuid::new_v4();
        match self {
            Self::Center => format!("{id}.wav"),
            Self::Front => format!("{id}-front20.wav"),
            Self::Back => format!("{id}-back20.wav"),
            Self::Left => format!("{id}-left20.wav"),
            Self::Right => format!("{id}-right20.wav"),
        }
    }
}

#[tauri::command]
pub(crate) fn save_hdmi_capture(
    app: tauri::AppHandle,
    sample_rate: u32,
    pcm: String,
    point: Option<ListeningPoint>,
) -> Result<String, String> {
    if pcm.len() > 34_000_000 || !(32000..=96000).contains(&sample_rate) {
        return Err("手机录音过长或采样率超出范围".into());
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(pcm)
        .map_err(|_| "手机录音编码无效")?;
    if bytes.len() % 4 != 0 {
        return Err("手机录音数据不完整".into());
    }
    let samples: Vec<f32> = bytes
        .chunks_exact(4)
        .map(|v| f32::from_le_bytes([v[0], v[1], v[2], v[3]]))
        .collect();
    let app_data_dir = app
        .path()
        .app_data_dir()
        .map_err(|error| format!("无法获取应用数据目录: {error}"))?;
    save_capture_to_data_dir(
        &app_data_dir,
        sample_rate,
        &samples,
        point.unwrap_or_default(),
    )
}

fn save_capture_to_data_dir(
    app_data_dir: &Path,
    sample_rate: u32,
    samples: &[f32],
    point: ListeningPoint,
) -> Result<String, String> {
    validate_capture(sample_rate, samples)?;

    let app_data_dir = if app_data_dir.is_absolute() {
        app_data_dir.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|error| format!("无法获取当前目录以生成绝对保存路径: {error}"))?
            .join(app_data_dir)
    };
    let capture_dir = app_data_dir.join("measurements").join("hdmi-50");
    fs::create_dir_all(&capture_dir)
        .map_err(|error| format!("无法创建 HDMI 录音目录 {}: {error}", capture_dir.display()))?;

    let path = capture_dir.join(point.filename());
    if let Err(error) = write_float32_mono_wav(&path, sample_rate, samples) {
        let _ = fs::remove_file(&path);
        return Err(error);
    }

    let Some(saved_path) = path.to_str() else {
        let _ = fs::remove_file(&path);
        return Err("HDMI 录音保存路径不是有效的 UTF-8 字符串".to_string());
    };
    if !path.is_absolute() {
        let _ = fs::remove_file(&path);
        return Err("HDMI 录音保存路径不是绝对路径".to_string());
    }
    Ok(saved_path.to_string())
}

fn validate_capture(sample_rate: u32, samples: &[f32]) -> Result<(), String> {
    if sample_rate == 0 {
        return Err("采样率必须大于 0".to_string());
    }

    let sample_rate = u64::from(sample_rate);
    let sample_count =
        u64::try_from(samples.len()).map_err(|_| "录音采样点数量超出支持范围".to_string())?;
    let min_samples = sample_rate * MIN_CAPTURE_SECONDS;
    let max_samples = sample_rate * MAX_CAPTURE_SECONDS;
    if !(min_samples..=max_samples).contains(&sample_count) {
        return Err(format!(
            "HDMI 连续录音时长必须为 32-65 秒，当前约为 {:.3} 秒",
            sample_count as f64 / sample_rate as f64
        ));
    }

    if let Some((index, _)) = samples
        .iter()
        .enumerate()
        .find(|(_, sample)| !sample.is_finite())
    {
        return Err(format!(
            "HDMI 录音采样数据包含非有限值（NaN 或 Inf），索引为 {index}"
        ));
    }

    Ok(())
}

fn write_float32_mono_wav(path: &Path, sample_rate: u32, samples: &[f32]) -> Result<(), String> {
    let specification = hound::WavSpec {
        channels: 1,
        sample_rate,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut writer = hound::WavWriter::create(path, specification)
        .map_err(|error| format!("无法创建 HDMI 录音 WAV: {error}"))?;

    for sample in samples {
        writer
            .write_sample(*sample)
            .map_err(|error| format!("无法写入 HDMI 录音 WAV: {error}"))?;
    }
    writer
        .finalize()
        .map_err(|error| format!("无法完成 HDMI 录音 WAV: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    struct TestDirectory {
        path: PathBuf,
    }

    impl TestDirectory {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "soundmixer-hdmi-capture-test-{}",
                uuid::Uuid::new_v4()
            ));
            fs::create_dir_all(&path).expect("create test directory");
            Self { path }
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    #[test]
    fn listening_points_have_distinct_suffixes() {
        for name in ["front", "back", "left", "right"] {
            let point: ListeningPoint = serde_json::from_value(serde_json::json!(name)).unwrap();
            assert!(point.filename().ends_with(&format!("-{name}20.wav")));
        }
        assert!(serde_json::from_str::<ListeningPoint>(r#""other""#).is_err());
    }

    #[test]
    fn validates_duration_and_finite_samples() {
        for sample_rate in [44_100, 48_000] {
            let minimum = vec![0.0_f32; sample_rate as usize * 32];
            assert!(validate_capture(sample_rate, &minimum).is_ok());

            assert!(validate_capture(0, &minimum).is_err());
            assert!(validate_capture(sample_rate, &minimum[..minimum.len() - 1]).is_err());

            let mut too_long = minimum.clone();
            too_long.resize(sample_rate as usize * 65 + 1, 0.0);
            assert!(validate_capture(sample_rate, &too_long).is_err());
            too_long.pop();
            assert!(validate_capture(sample_rate, &too_long).is_ok());
        }

        let mut samples = vec![0.0_f32; 44_100 * 32];
        samples[17] = f32::NAN;
        assert!(validate_capture(44_100, &samples).is_err());
        samples[17] = f32::INFINITY;
        assert!(validate_capture(44_100, &samples).is_err());
        samples[17] = f32::NEG_INFINITY;
        assert!(validate_capture(44_100, &samples).is_err());
    }

    #[test]
    fn saves_float32_mono_wav_in_hdmi_measurement_directory() {
        let test_directory = TestDirectory::new();
        let sample_rate: u32 = 44_100;
        let mut samples = vec![0.0_f32; sample_rate as usize * 32];
        samples[0] = 0.25;
        let last_index = samples.len() - 1;
        samples[last_index] = -0.5;

        let saved_path = save_capture_to_data_dir(
            &test_directory.path,
            sample_rate,
            &samples,
            ListeningPoint::Center,
        )
        .unwrap();
        let saved_path = PathBuf::from(saved_path);

        assert!(saved_path.is_absolute());
        assert_eq!(
            saved_path.parent(),
            Some(
                test_directory
                    .path
                    .join("measurements")
                    .join("hdmi-50")
                    .as_path()
            )
        );
        assert_eq!(
            saved_path.extension().and_then(|value| value.to_str()),
            Some("wav")
        );
        assert!(uuid::Uuid::parse_str(
            saved_path
                .file_stem()
                .and_then(|value| value.to_str())
                .unwrap()
        )
        .is_ok());

        let mut reader = hound::WavReader::open(&saved_path).unwrap();
        assert_eq!(
            reader.spec(),
            hound::WavSpec {
                channels: 1,
                sample_rate,
                bits_per_sample: 32,
                sample_format: hound::SampleFormat::Float,
            }
        );
        let written: Vec<f32> = reader.samples::<f32>().map(Result::unwrap).collect();
        assert_eq!(written, samples);
    }

    #[test]
    fn invalid_capture_does_not_create_output() {
        let test_directory = TestDirectory::new();
        let samples = vec![0.0_f32; 44_100 * 31];

        assert!(save_capture_to_data_dir(
            &test_directory.path,
            44_100,
            &samples,
            ListeningPoint::Center
        )
        .is_err());
        assert!(!test_directory.path.join("measurements").exists());
    }
}
