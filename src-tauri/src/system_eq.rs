#[cfg(target_os = "windows")]
use crate::audio_output::{equalizer_apo_enabled, output_device_name};
use async_trait::async_trait;
use dsp_core::{BiquadFilter, MixedPhaseFir};
use serde::Serialize;
#[cfg(target_os = "windows")]
use std::path::Path;
use std::path::PathBuf;

#[cfg(target_os = "windows")]
use winreg::{
    enums::{HKEY_LOCAL_MACHINE, KEY_READ},
    RegKey,
};

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
#[derive(Debug, Clone)]
pub struct EqProfile {
    pub name: String,
    pub output_device_id: Option<String>,
    pub preamp_db: f32,
    pub peq_channels: Vec<Vec<BiquadFilter>>,
    pub fir_channels: Vec<MixedPhaseFir>,
    pub channel_names: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct EqBackendStatus {
    pub backend: String,
    pub installed: bool,
    pub configured: bool,
    pub enabled: bool,
    pub selected_device_id: Option<String>,
    pub selected_device_name: Option<String>,
    pub device_apo_enabled: Option<bool>,
    pub root_include_registered: bool,
    pub message: String,
}

#[async_trait]
pub trait SystemEqBackend: Send + Sync {
    async fn status(&self, output_device_id: Option<&str>) -> EqBackendStatus;
    async fn apply(&self, profile: &EqProfile) -> Result<(), String>;
    async fn set_enabled(&self, enabled: bool) -> Result<(), String>;
}

pub fn create_system_eq_backend(app_data_dir: PathBuf) -> Box<dyn SystemEqBackend> {
    #[cfg(target_os = "windows")]
    {
        Box::new(EqualizerApoBackend::new(app_data_dir))
    }
    #[cfg(target_os = "macos")]
    {
        Box::new(MacProcessTapBackend::new(app_data_dir))
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        Box::new(UnsupportedBackend)
    }
}

pub fn open_equalizer_apo_device_selector() -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        let config_dir =
            find_equalizer_apo_config_dir().ok_or_else(|| "未检测到 Equalizer APO".to_string())?;
        let executable = config_dir
            .parent()
            .map(|directory| directory.join("DeviceSelector.exe"))
            .filter(|path| path.is_file())
            .ok_or_else(|| "未找到 Equalizer APO Device Selector".to_string())?;
        std::process::Command::new(executable)
            .spawn()
            .map_err(|error| format!("无法打开 Equalizer APO Device Selector: {error}"))?;
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        Err("Device Selector 仅适用于 Windows".to_string())
    }
}

#[cfg(target_os = "windows")]
struct EqualizerApoBackend {
    config_dir: Option<PathBuf>,
    state_dir: PathBuf,
    require_device_binding: bool,
}

#[cfg(target_os = "windows")]
impl EqualizerApoBackend {
    fn new(state_dir: PathBuf) -> Self {
        Self {
            config_dir: find_equalizer_apo_config_dir(),
            state_dir,
            require_device_binding: true,
        }
    }

    fn include_path(&self) -> Option<PathBuf> {
        self.config_dir
            .as_ref()
            .map(|directory| directory.join("tuning-expert.txt"))
    }

    fn saved_profile_path(&self) -> PathBuf {
        self.state_dir.join("active-eq.txt")
    }
}

#[cfg(target_os = "windows")]
#[async_trait]
impl SystemEqBackend for EqualizerApoBackend {
    async fn status(&self, output_device_id: Option<&str>) -> EqBackendStatus {
        let installed = self.config_dir.is_some();
        let root_include_registered = self
            .config_dir
            .as_deref()
            .map(root_include_registered)
            .unwrap_or(false);
        let saved_profile = std::fs::read_to_string(self.saved_profile_path()).ok();
        let managed_profile = self
            .include_path()
            .and_then(|path| std::fs::read_to_string(path).ok());
        let configured = saved_profile
            .as_deref()
            .map(|content| config_targets_device(content, output_device_id))
            .unwrap_or(false)
            && self
                .include_path()
                .map(|path| path.is_file())
                .unwrap_or(false)
            && root_include_registered;
        let enabled = managed_profile
            .as_deref()
            .map(|content| {
                content.contains("# TUNING_EXPERT_ENABLED")
                    && config_targets_device(content, output_device_id)
            })
            .unwrap_or(false);
        let selected_device_id = output_device_id.map(str::to_string);
        let selected_device_name = output_device_id.and_then(output_device_name);
        let device_apo_enabled = output_device_id.and_then(equalizer_apo_enabled);
        let message = if !installed {
            "未检测到 Equalizer APO，请先完成安装".to_string()
        } else {
            match device_apo_enabled {
                Some(true) => "Equalizer APO 已为所选输出设备启用".to_string(),
                Some(false) => {
                    "所选输出设备尚未启用 Equalizer APO，请先在 Device Selector 中启用并重启电脑"
                        .to_string()
                }
                None if output_device_id.is_some() => {
                    "无法确认所选输出设备的 Equalizer APO 状态，请重新选择设备".to_string()
                }
                None => "Equalizer APO 已安装，请选择输出设备".to_string(),
            }
        };
        EqBackendStatus {
            backend: "equalizer-apo".to_string(),
            installed,
            configured,
            enabled,
            selected_device_id,
            selected_device_name,
            device_apo_enabled,
            root_include_registered,
            message,
        }
    }

    async fn apply(&self, profile: &EqProfile) -> Result<(), String> {
        let config_dir = self
            .config_dir
            .as_ref()
            .ok_or_else(|| "未检测到 Equalizer APO".to_string())?;
        if let Some(device_id) = profile.output_device_id.as_deref() {
            match equalizer_apo_enabled(device_id) {
                Some(true) => {}
                Some(false) => return Err(
                    "所选输出设备尚未启用 Equalizer APO，请先在 Device Selector 中启用并重启电脑"
                        .to_string(),
                ),
                None => return Err("无法确认所选输出设备，请返回并重新选择".to_string()),
            }
        }
        std::fs::create_dir_all(&self.state_dir)
            .map_err(|error| format!("无法创建配置目录: {error}"))?;
        let fir_dir = config_dir.join("tuning-expert");
        std::fs::create_dir_all(&fir_dir).map_err(|error| format!("无法创建 FIR 目录: {error}"))?;

        let mut lines = vec![
            "# Tuning Expert managed configuration".to_string(),
            "# TUNING_EXPERT_ENABLED".to_string(),
            format!("# Profile: {}", profile.name.replace(['\r', '\n'], " ")),
        ];
        if let Some(device_id) = profile.output_device_id.as_deref() {
            lines.push(format!("Device: {device_id}"));
        }
        lines.push(format!("Preamp: {:.1} dB", profile.preamp_db));
        let channel_count = profile.fir_channels.len().max(profile.peq_channels.len());
        for index in 0..channel_count {
            let channel_name = profile
                .channel_names
                .get(index)
                .cloned()
                .unwrap_or_else(|| default_apo_channel_name(index).to_string());
            lines.push(format!("Channel: {channel_name}"));
            if let Some(fir) = profile.fir_channels.get(index) {
                let wav_path = fir_dir.join(format!("correction-ch{}.wav", index + 1));
                write_float_wav(&wav_path, fir)?;
                lines.push(format!(
                    "Convolution: tuning-expert/correction-ch{}.wav",
                    index + 1
                ));
            }
            if let Some(filters) = profile.peq_channels.get(index) {
                for filter in filters {
                    lines.push(format!(
                        "Filter: ON PK Fc {:.1} Hz Gain {:.1} dB Q {:.2}",
                        filter.frequency_hz, filter.gain_db, filter.q
                    ));
                }
            }
        }
        if channel_count > 0 {
            lines.push("Channel: all".to_string());
        }

        let config_text = lines.join("\r\n");
        let managed_path = self.include_path().unwrap();
        std::fs::write(&managed_path, &config_text)
            .map_err(|error| format!("无法写入 Equalizer APO 配置: {error}"))?;
        std::fs::write(self.saved_profile_path(), config_text)
            .map_err(|error| format!("无法保存校正配置: {error}"))?;
        ensure_root_include(config_dir)?;
        Ok(())
    }

    async fn set_enabled(&self, enabled: bool) -> Result<(), String> {
        let managed = self
            .include_path()
            .ok_or_else(|| "未检测到 Equalizer APO".to_string())?;
        let saved = std::fs::read_to_string(self.saved_profile_path())
            .map_err(|_| "没有可恢复的校正配置，请重新应用".to_string())?;
        if enabled {
            if self.require_device_binding {
                let device_id = config_device_id(&saved)
                    .ok_or_else(|| "旧版校正未绑定输出设备，请重新测量并应用".to_string())?;
                if equalizer_apo_enabled(device_id) != Some(true) {
                    return Err(
                        "校正绑定的输出设备当前未启用 Equalizer APO，请重新检查设备".to_string()
                    );
                }
            }
            std::fs::write(managed, saved).map_err(|error| format!("无法启用校正: {error}"))?;
        } else {
            let preamp = saved
                .lines()
                .find(|line| line.starts_with("Preamp:"))
                .unwrap_or("Preamp: -3 dB");
            let device = saved.lines().find(|line| line.starts_with("Device:"));
            let mut bypass = "# Tuning Expert level-matched bypass\r\n".to_string();
            if let Some(device) = device {
                bypass.push_str(device);
                bypass.push_str("\r\n");
            }
            bypass.push_str(preamp);
            bypass.push_str("\r\n");
            std::fs::write(managed, bypass).map_err(|error| format!("无法旁路校正: {error}"))?;
        }
        Ok(())
    }
}

#[cfg(target_os = "windows")]
fn find_equalizer_apo_config_dir() -> Option<PathBuf> {
    let registry_path = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey_with_flags(r"SOFTWARE\EqualizerAPO", KEY_READ)
        .ok()
        .and_then(|key| key.get_value::<String, _>("ConfigPath").ok())
        .map(PathBuf::from);
    registry_path
        .into_iter()
        .chain([
            PathBuf::from(r"C:\Program Files\EqualizerAPO\config"),
            PathBuf::from(r"C:\Program Files (x86)\EqualizerAPO\config"),
        ])
        .find(|path| path.is_dir())
}

#[cfg(target_os = "windows")]
fn ensure_root_include(config_dir: &Path) -> Result<(), String> {
    let root = config_dir.join("config.txt");
    let include_line = "Include: tuning-expert.txt";
    let existing = std::fs::read_to_string(&root).unwrap_or_default();
    if !existing
        .lines()
        .any(|line| line.trim().eq_ignore_ascii_case(include_line))
    {
        let backup = config_dir.join("config.tuning-expert.backup.txt");
        if root.exists() && !backup.exists() {
            std::fs::copy(&root, &backup)
                .map_err(|error| format!("无法备份 Equalizer APO 配置: {error}"))?;
        }
        let mut updated = existing;
        if !updated.ends_with('\n') && !updated.is_empty() {
            updated.push_str("\r\n");
        }
        updated.push_str(include_line);
        updated.push_str("\r\n");
        std::fs::write(root, updated).map_err(|error| format!("无法注册托管配置: {error}"))?;
    }
    Ok(())
}

#[cfg(target_os = "windows")]
fn root_include_registered(config_dir: &Path) -> bool {
    std::fs::read_to_string(config_dir.join("config.txt"))
        .map(|content| {
            content.lines().any(|line| {
                line.trim()
                    .eq_ignore_ascii_case("Include: tuning-expert.txt")
            })
        })
        .unwrap_or(false)
}

#[cfg(target_os = "windows")]
fn config_targets_device(config: &str, output_device_id: Option<&str>) -> bool {
    let Some(output_device_id) = output_device_id else {
        return true;
    };
    config.lines().any(|line| {
        line.split_once(':')
            .filter(|(command, _)| command.trim().eq_ignore_ascii_case("Device"))
            .map(|(_, value)| {
                value
                    .split(';')
                    .any(|pattern| pattern.trim().eq_ignore_ascii_case(output_device_id))
            })
            .unwrap_or(false)
    })
}

#[cfg(target_os = "windows")]
fn config_device_id(config: &str) -> Option<&str> {
    config.lines().find_map(|line| {
        line.split_once(':')
            .filter(|(command, _)| command.trim().eq_ignore_ascii_case("Device"))
            .and_then(|(_, value)| value.split(';').next())
            .map(str::trim)
            .filter(|value| !value.is_empty())
    })
}

#[cfg(target_os = "windows")]
fn default_apo_channel_name(index: usize) -> &'static str {
    ["L", "R", "C", "LFE", "SL", "SR"]
        .get(index)
        .copied()
        .unwrap_or("all")
}

#[cfg(target_os = "windows")]
fn write_float_wav(path: &Path, fir: &MixedPhaseFir) -> Result<(), String> {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: fir.sample_rate,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut writer = hound::WavWriter::create(path, spec)
        .map_err(|error| format!("无法创建 FIR WAV: {error}"))?;
    for sample in &fir.taps {
        writer
            .write_sample(*sample)
            .map_err(|error| format!("无法写入 FIR WAV: {error}"))?;
    }
    writer
        .finalize()
        .map_err(|error| format!("无法完成 FIR WAV: {error}"))
}

#[cfg(target_os = "macos")]
struct MacProcessTapBackend {
    _state_dir: PathBuf,
}

#[cfg(target_os = "macos")]
impl MacProcessTapBackend {
    fn new(state_dir: PathBuf) -> Self {
        Self {
            _state_dir: state_dir,
        }
    }
}

#[cfg(target_os = "macos")]
#[async_trait]
impl SystemEqBackend for MacProcessTapBackend {
    async fn status(&self, output_device_id: Option<&str>) -> EqBackendStatus {
        EqBackendStatus {
            backend: "core-audio-process-tap".to_string(),
            installed: false,
            configured: false,
            enabled: false,
            selected_device_id: output_device_id.map(str::to_string),
            selected_device_name: None,
            device_apo_enabled: None,
            root_include_registered: false,
            message: "macOS 测量与滤波器预览可用；系统级 Core Audio 校正仍在开发".to_string(),
        }
    }

    async fn apply(&self, _profile: &EqProfile) -> Result<(), String> {
        Err("请在 macOS 上完成 Core Audio 原生桥接构建".to_string())
    }

    async fn set_enabled(&self, _enabled: bool) -> Result<(), String> {
        Err("请在 macOS 上完成 Core Audio 原生桥接构建".to_string())
    }
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
struct UnsupportedBackend;

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
#[async_trait]
impl SystemEqBackend for UnsupportedBackend {
    async fn status(&self, output_device_id: Option<&str>) -> EqBackendStatus {
        EqBackendStatus {
            backend: "unsupported".to_string(),
            installed: false,
            configured: false,
            enabled: false,
            selected_device_id: output_device_id.map(str::to_string),
            selected_device_name: None,
            device_apo_enabled: None,
            root_include_registered: false,
            message: "当前平台不支持系统级 EQ".to_string(),
        }
    }

    async fn apply(&self, _profile: &EqProfile) -> Result<(), String> {
        Err("当前平台不支持系统级 EQ".to_string())
    }

    async fn set_enabled(&self, _enabled: bool) -> Result<(), String> {
        Err("当前平台不支持系统级 EQ".to_string())
    }
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::*;

    #[tokio::test]
    async fn equalizer_apo_apply_and_level_matched_bypass_bits_ut() {
        let root = std::env::temp_dir().join(format!("tuning-expert-{}", uuid::Uuid::new_v4()));
        let config_dir = root.join("apo-config");
        let state_dir = root.join("state");
        std::fs::create_dir_all(&config_dir).unwrap();
        std::fs::write(config_dir.join("config.txt"), "Include: peace.txt\r\n").unwrap();
        let backend = EqualizerApoBackend {
            config_dir: Some(config_dir.clone()),
            state_dir,
            require_device_binding: false,
        };
        let fir = MixedPhaseFir {
            taps: vec![1.0],
            sample_rate: 48_000,
            pre_delay_ms: 0.0,
            frequencies_hz: Vec::new(),
            magnitude_correction_db: Vec::new(),
            group_delay_correction_ms: Vec::new(),
        };
        let profile = EqProfile {
            name: "test".to_string(),
            output_device_id: None,
            preamp_db: -3.0,
            peq_channels: vec![Vec::new(), Vec::new()],
            fir_channels: vec![fir.clone(), fir],
            channel_names: vec!["L".to_string(), "R".to_string()],
        };

        backend.apply(&profile).await.unwrap();
        let managed = std::fs::read_to_string(config_dir.join("tuning-expert.txt")).unwrap();
        let root_config = std::fs::read_to_string(config_dir.join("config.txt")).unwrap();
        assert!(managed.contains("# TUNING_EXPERT_ENABLED"));
        assert!(managed.contains("Channel: L"));
        assert!(managed.contains("Channel: R"));
        assert!(managed.contains("Convolution: tuning-expert/correction-ch1.wav"));
        assert!(root_config.contains("Include: peace.txt"));
        assert!(root_config.contains("Include: tuning-expert.txt"));

        backend.set_enabled(false).await.unwrap();
        let bypass = std::fs::read_to_string(config_dir.join("tuning-expert.txt")).unwrap();
        assert!(bypass.contains("Preamp: -3.0 dB"));
        assert!(!bypass.contains("# TUNING_EXPERT_ENABLED"));
        let bypass_status = backend.status(None).await;
        assert!(bypass_status.configured);
        assert!(!bypass_status.enabled);

        backend.set_enabled(true).await.unwrap();
        assert!(backend.status(None).await.enabled);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn managed_config_is_scoped_to_selected_endpoint_bits_ut() {
        let config = "Device: {11111111-1111-1111-1111-111111111111}\r\nPreamp: -3.0 dB\r\n";

        assert!(config_targets_device(
            config,
            Some("{11111111-1111-1111-1111-111111111111}")
        ));
        assert!(!config_targets_device(
            config,
            Some("{22222222-2222-2222-2222-222222222222}")
        ));
    }
}
