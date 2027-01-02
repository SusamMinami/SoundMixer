#[cfg(target_os = "windows")]
use crate::audio_output::{equalizer_apo_enabled, output_device_channel_count, output_device_name};
#[cfg(target_os = "macos")]
use crate::macos_process_tap::MacProcessTapBackend;
use async_trait::async_trait;
#[cfg(target_os = "windows")]
use dsp_core::UpmixMode;
use dsp_core::{BiquadFilter, MixedPhaseFir, UpmixConfig};
use encoded_audio_core::feedback::PlaybackFeedback;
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
    pub level_trim_channels_db: Vec<f32>,
    pub delay_channels_ms: Vec<f32>,
    pub upmix_config: Option<UpmixConfig>,
}

#[derive(Debug, Clone, Serialize)]
pub struct EqBackendStatus {
    pub backend: String,
    pub installed: bool,
    pub configured: bool,
    pub enabled: bool,
    pub upmix_enabled: bool,
    pub selected_device_id: Option<String>,
    pub selected_device_name: Option<String>,
    pub device_apo_enabled: Option<bool>,
    pub root_include_registered: bool,
    pub message: String,
}

#[cfg(target_os = "macos")]
#[derive(Debug, Clone, Copy, Serialize)]
pub struct EqRealtimeDiagnostics {
    pub callback_count: u64,
    pub non_silent_callback_count: u64,
    pub input_peak: f32,
}

#[async_trait]
pub trait SystemEqBackend: Send + Sync {
    async fn status(&self, output_device_id: Option<&str>) -> EqBackendStatus;
    async fn apply(&self, profile: &EqProfile) -> Result<(), String>;
    async fn apply_upmix(&self, profile: &EqProfile) -> Result<(), String> {
        self.apply(profile).await
    }
    async fn upmix_feedback(
        &self,
        device_id: &str,
    ) -> Option<std::sync::Arc<PlaybackFeedback>> {
        let _ = device_id;
        None
    }
    async fn set_enabled(&self, enabled: bool) -> Result<(), String>;
    async fn prepare_measurement(&self) -> Result<(), String>;
    /// This is a read-only gate; never claims an APO config reload completed.
    fn validate_speaker_test(
        &self,
        _output_device_id: &str,
        _mode: crate::speaker_test_policy::TestMode,
    ) -> Result<(), String> {
        Ok(())
    }
    #[cfg(target_os = "macos")]
    fn realtime_diagnostics(
        &self,
        _output_device_id: Option<&str>,
    ) -> Option<EqRealtimeDiagnostics> {
        None
    }
}

pub fn create_system_eq_backend(
    app_data_dir: PathBuf,
    resource_dir: Option<PathBuf>,
) -> Box<dyn SystemEqBackend> {
    #[cfg(not(target_os = "windows"))]
    let _ = resource_dir;
    #[cfg(target_os = "windows")]
    {
        Box::new(EqualizerApoBackend::new(app_data_dir, resource_dir))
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
    upmix_40_plugin_resource: Option<PathBuf>,
    upmix_51_plugin_resource: Option<PathBuf>,
    hf_model_resource: Option<PathBuf>,
}

#[cfg(target_os = "windows")]
impl EqualizerApoBackend {
    fn new(state_dir: PathBuf, resource_dir: Option<PathBuf>) -> Self {
        Self {
            config_dir: find_equalizer_apo_config_dir(),
            state_dir,
            require_device_binding: true,
            upmix_40_plugin_resource: resource_dir
                .as_ref()
                .map(|directory| directory.join("plugins").join("tuning-expert-upmix-40.dll"))
                .filter(|path| path.is_file()),
            upmix_51_plugin_resource: resource_dir
                .as_ref()
                .map(|directory| directory.join("plugins").join("tuning-expert-upmix-51.dll"))
                .filter(|path| path.is_file()),
            hf_model_resource: resource_dir
                .as_ref()
                .map(|directory| directory.join("models").join("north-star-hf-44k.onnx"))
                .filter(|path| path.is_file()),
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
        let upmix_enabled = enabled
            && managed_profile
                .as_deref()
                .is_some_and(|content| content.contains("VSTPlugin: Library"));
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
            upmix_enabled,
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
        let channel_count = profile
            .fir_channels
            .len()
            .max(profile.peq_channels.len())
            .max(profile.level_trim_channels_db.len())
            .max(profile.delay_channels_ms.len());
        if profile
            .level_trim_channels_db
            .iter()
            .any(|trim| !trim.is_finite() || !(-12.0..=0.0).contains(trim))
        {
            return Err("逐声道电平配平必须在 -12 至 0 dB 之间".to_string());
        }
        if profile
            .delay_channels_ms
            .iter()
            .any(|delay| !delay.is_finite() || !(0.0..=100.0).contains(delay))
        {
            return Err("逐声道延迟必须在 0 至 100 ms 之间".to_string());
        }
        if matches!(channel_count, 4 | 6) {
            if let Some(device_id) = profile.output_device_id.as_deref() {
                let endpoint_channels = output_device_channel_count(device_id)
                    .ok_or_else(|| "无法确认所选输出设备的当前声道数".to_string())?;
                validate_multichannel_layout(channel_count, endpoint_channels)?;
            } else if self.require_device_binding {
                return Err("多声道校正必须绑定输出设备".to_string());
            }
        }
        let effective_preamp_db = profile.preamp_db
            + profile
                .upmix_config
                .map(|config| config.output_gain_db)
                .unwrap_or(0.0);
        lines.push(format!("Preamp: {effective_preamp_db:.1} dB"));
        if let Some(upmix_config) = profile.upmix_config {
            let resource = match channel_count {
                4 => self.upmix_40_plugin_resource.as_ref(),
                6 => self.upmix_51_plugin_resource.as_ref(),
                _ => return Err("立体声上混只适用于四声道或六声道的校正方案".to_string()),
            };
            let source = resource.filter(|path| path.is_file()).ok_or_else(|| {
                "安装包中缺少对应声道布局的上混插件，请重新安装客户端".to_string()
            })?;
            let plugin_path = fir_dir.join("tuning-expert-upmix.dll");
            std::fs::copy(source, &plugin_path)
                .map_err(|error| format!("无法安装 Equalizer APO 上混插件: {error}"))?;
            // The plugin loads the neural model from its own directory. Missing
            // model files make the plugin fall back to the harmonic exciter.
            if let Some(model_source) = self.hf_model_resource.as_ref().filter(|path| path.is_file())
            {
                let model_target = fir_dir.join("north-star-hf-44k.onnx");
                let _ = std::fs::copy(model_source, &model_target);
                let data_source = PathBuf::from(format!("{}.data", model_source.display()));
                if data_source.is_file() {
                    let _ = std::fs::copy(&data_source, fir_dir.join("north-star-hf-44k.onnx.data"));
                }
            }
            lines.push(vst_upmix_line(&plugin_path, upmix_config));
        }
        for index in 0..channel_count {
            let channel_name = profile
                .channel_names
                .get(index)
                .cloned()
                .unwrap_or_else(|| default_apo_channel_name(index).to_string());
            lines.push(format!("Channel: {channel_name}"));
            if let Some(trim_db) = profile
                .level_trim_channels_db
                .get(index)
                .filter(|trim| **trim < -0.05)
            {
                lines.push(format!("Preamp: {trim_db:.1} dB"));
            }
            if let Some(delay_ms) = profile
                .delay_channels_ms
                .get(index)
                .filter(|delay| **delay > 0.001)
            {
                lines.push(format!("Delay: {delay_ms:.3} ms"));
            }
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

    fn validate_speaker_test(
        &self,
        output_device_id: &str,
        mode: crate::speaker_test_policy::TestMode,
    ) -> Result<(), String> {
        use crate::speaker_test_policy::validate_managed_apo;
        let Some(config_dir) = self.config_dir.as_ref() else {
            return validate_managed_apo(None, output_device_id, mode);
        };
        let root_path = config_dir.join("config.txt");
        let root = match std::fs::read_to_string(&root_path) {
            Ok(root) => root,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return validate_managed_apo(None, output_device_id, mode);
            }
            Err(error) => return Err(format!("无法核对 APO 配置: {error}")),
        };
        let registered = root.lines().any(|line| {
            line.trim().split_once(':').is_some_and(|(key, value)| {
                key.trim().eq_ignore_ascii_case("Include")
                    && value.trim().eq_ignore_ascii_case("tuning-expert.txt")
            })
        });
        let managed = match std::fs::read_to_string(config_dir.join("tuning-expert.txt")) {
            Ok(managed) => managed,
            Err(error) if !registered && error.kind() == std::io::ErrorKind::NotFound => {
                return validate_managed_apo(None, output_device_id, mode);
            }
            Err(error) => return Err(format!("无法核对托管 APO 配置: {error}")),
        };
        // A managed file may be indirectly included. For raw tests we fail
        // closed on any active upmix rather than assuming it is not in use.
        if mode == crate::speaker_test_policy::TestMode::Corrected
            && (!registered || equalizer_apo_enabled(output_device_id) != Some(true))
        {
            return Err("无法确认所选 Windows 设备已启用 Equalizer APO 及托管校正。".to_string());
        }
        validate_managed_apo(Some(&managed), output_device_id, mode)
    }

    async fn prepare_measurement(&self) -> Result<(), String> {
        let Some(managed) = self.include_path() else {
            return Ok(());
        };
        if !managed.exists() {
            return Ok(());
        }
        std::fs::write(managed, "# Tuning Expert unity-gain measurement bypass\r\n")
            .map_err(|error| format!("无法切换到测量旁路: {error}"))
    }
}

#[cfg(target_os = "windows")]
fn validate_multichannel_layout(
    profile_channels: usize,
    endpoint_channels: usize,
) -> Result<(), String> {
    if profile_channels != endpoint_channels {
        return Err(format!(
            "方案是 {profile_channels} 声道，但所选 Windows 端点当前为 {endpoint_channels} 声道；请在扬声器配置中切换为相同布局"
        ));
    }
    Ok(())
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
fn vst_upmix_line(path: &Path, config: UpmixConfig) -> String {
    let mode = match config.mode {
        UpmixMode::Music => 0.0,
        UpmixMode::Cinema => 0.5,
        UpmixMode::Ambient => 1.0,
    };
    let center = ((config.center_gain_db + 9.0) / 9.0).clamp(0.0, 1.0);
    let surround = ((config.surround_gain_db + 12.0) / 11.0).clamp(0.0, 1.0);
    let ambience = ((config.ambience - 0.2) / 0.8).clamp(0.0, 1.0);
    let lfe = if config.lfe_enabled { 1.0 } else { 0.0 };
    let hf = if config.effective_hf_restore_enabled() { 1.0 } else { 0.0 };
    let path = path.to_string_lossy().replace('"', "");
    format!(
        "VSTPlugin: Library \"{path}\" Mode {mode:.6} Center {center:.6} Surround {surround:.6} Ambience {ambience:.6} LFE {lfe:.1} HF {hf:.1}"
    )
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
            upmix_enabled: false,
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

    async fn prepare_measurement(&self) -> Result<(), String> {
        Ok(())
    }
}

#[cfg(test)]
mod backend_trait_tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    struct DefaultApplyBackend {
        applied: AtomicBool,
    }

    #[async_trait]
    impl SystemEqBackend for DefaultApplyBackend {
        async fn status(&self, output_device_id: Option<&str>) -> EqBackendStatus {
            EqBackendStatus {
                backend: "test".to_string(),
                installed: true,
                configured: false,
                enabled: false,
                upmix_enabled: false,
                selected_device_id: output_device_id.map(str::to_string),
                selected_device_name: None,
                device_apo_enabled: None,
                root_include_registered: false,
                message: String::new(),
            }
        }

        async fn apply(&self, profile: &EqProfile) -> Result<(), String> {
            assert!(profile.upmix_config.is_some());
            self.applied.store(true, Ordering::Release);
            Ok(())
        }

        async fn set_enabled(&self, _enabled: bool) -> Result<(), String> {
            Ok(())
        }

        async fn prepare_measurement(&self) -> Result<(), String> {
            Ok(())
        }
    }

    #[tokio::test]
    async fn apply_upmix_defaults_to_apply_bits_ut() {
        let backend = DefaultApplyBackend {
            applied: AtomicBool::new(false),
        };
        let profile = EqProfile {
            name: "test".to_string(),
            output_device_id: None,
            preamp_db: 0.0,
            peq_channels: vec![Vec::new(); 6],
            fir_channels: Vec::new(),
            channel_names: (1..=6).map(|index| index.to_string()).collect(),
            level_trim_channels_db: vec![0.0; 6],
            delay_channels_ms: vec![0.0; 6],
            upmix_config: Some(UpmixConfig::default()),
        };

        backend.apply_upmix(&profile).await.unwrap();

        assert!(backend.applied.load(Ordering::Acquire));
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
            upmix_40_plugin_resource: None,
            upmix_51_plugin_resource: None,
            hf_model_resource: None,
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
            level_trim_channels_db: vec![-1.5, 0.0],
            delay_channels_ms: vec![1.25, 0.0],
            upmix_config: None,
        };

        backend.apply(&profile).await.unwrap();
        let managed = std::fs::read_to_string(config_dir.join("tuning-expert.txt")).unwrap();
        let root_config = std::fs::read_to_string(config_dir.join("config.txt")).unwrap();
        assert!(managed.contains("# TUNING_EXPERT_ENABLED"));
        assert!(managed.contains("Channel: L"));
        assert!(managed.contains("Channel: R"));
        assert!(managed.contains("Preamp: -1.5 dB"));
        assert!(managed.contains("Delay: 1.250 ms"));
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

        backend.prepare_measurement().await.unwrap();
        let measurement_bypass =
            std::fs::read_to_string(config_dir.join("tuning-expert.txt")).unwrap();
        assert!(measurement_bypass.contains("unity-gain measurement bypass"));
        assert!(!measurement_bypass.contains("Preamp:"));

        backend.set_enabled(true).await.unwrap();
        assert!(backend.status(None).await.enabled);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn apo_vst_line_hf_scene_policy_bits_ut() {
        for mode in [UpmixMode::Music, UpmixMode::Cinema, UpmixMode::Ambient] {
            for preference in [false, true] {
                let mut config = UpmixConfig::preset(mode, 48_000);
                config.hf_restore_enabled = preference;
                let line = vst_upmix_line(Path::new("test.dll"), config);
                let expected = if preference && mode != UpmixMode::Cinema { "HF 1.0" } else { "HF 0.0" };
                assert!(line.ends_with(expected), "{line}");
                assert_eq!(config.hf_restore_enabled, preference);
            }
        }
    }

    #[tokio::test]
    async fn equalizer_apo_installs_six_channel_upmix_plugin_bits_ut() {
        let root = std::env::temp_dir().join(format!("tuning-upmix-{}", uuid::Uuid::new_v4()));
        let config_dir = root.join("apo-config");
        let plugin_source = root.join("tuning-expert-upmix.dll");
        std::fs::create_dir_all(&config_dir).unwrap();
        std::fs::write(config_dir.join("config.txt"), "").unwrap();
        std::fs::write(&plugin_source, b"test-plugin").unwrap();
        let backend = EqualizerApoBackend {
            config_dir: Some(config_dir.clone()),
            state_dir: root.join("state"),
            require_device_binding: false,
            upmix_40_plugin_resource: None,
            upmix_51_plugin_resource: Some(plugin_source),
            hf_model_resource: None,
        };
        let profile = EqProfile {
            name: "5.1 music".to_string(),
            output_device_id: None,
            preamp_db: -3.0,
            peq_channels: vec![Vec::new(); 6],
            fir_channels: Vec::new(),
            channel_names: (1..=6).map(|index| index.to_string()).collect(),
            level_trim_channels_db: vec![0.0; 6],
            delay_channels_ms: vec![0.0; 6],
            upmix_config: Some(UpmixConfig::default()),
        };

        backend.apply(&profile).await.unwrap();
        let managed = std::fs::read_to_string(config_dir.join("tuning-expert.txt")).unwrap();

        assert!(managed.contains("Preamp: -7.0 dB"));
        assert!(managed.contains("VSTPlugin: Library"));
        assert!(managed.contains("Mode 0.000000"));
        assert!(config_dir
            .join("tuning-expert")
            .join("tuning-expert-upmix.dll")
            .is_file());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn equalizer_apo_installs_four_channel_upmix_plugin_bits_ut() {
        let root = std::env::temp_dir().join(format!("tuning-upmix40-{}", uuid::Uuid::new_v4()));
        let config_dir = root.join("apo-config");
        let plugin_source = root.join("tuning-expert-upmix-40.dll");
        std::fs::create_dir_all(&config_dir).unwrap();
        std::fs::write(config_dir.join("config.txt"), "").unwrap();
        std::fs::write(&plugin_source, b"test-plugin-40").unwrap();
        let backend = EqualizerApoBackend {
            config_dir: Some(config_dir.clone()),
            state_dir: root.join("state"),
            require_device_binding: false,
            upmix_40_plugin_resource: Some(plugin_source),
            upmix_51_plugin_resource: None,
            hf_model_resource: None,
        };
        let profile = EqProfile {
            name: "4.0 music".to_string(),
            output_device_id: None,
            preamp_db: -3.0,
            peq_channels: vec![Vec::new(); 4],
            fir_channels: Vec::new(),
            channel_names: (1..=4).map(|index| index.to_string()).collect(),
            level_trim_channels_db: vec![0.0; 4],
            delay_channels_ms: vec![0.0; 4],
            upmix_config: Some(UpmixConfig::default()),
        };

        backend.apply(&profile).await.unwrap();
        let managed = std::fs::read_to_string(config_dir.join("tuning-expert.txt")).unwrap();

        assert!(managed.contains("Preamp: -7.0 dB"));
        assert!(managed.contains("VSTPlugin: Library"));
        assert!(managed.contains("Channel: 4"));
        assert!(config_dir
            .join("tuning-expert")
            .join("tuning-expert-upmix.dll")
            .is_file());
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

    #[test]
    fn multichannel_profile_requires_exact_endpoint_layout_bits_ut() {
        assert!(validate_multichannel_layout(4, 4).is_ok());
        assert!(validate_multichannel_layout(6, 6).is_ok());
        assert!(validate_multichannel_layout(4, 6)
            .unwrap_err()
            .contains("方案是 4 声道"));
        assert!(validate_multichannel_layout(6, 8)
            .unwrap_err()
            .contains("当前为 8 声道"));
    }
}
