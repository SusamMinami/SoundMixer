//! Fail-closed checks for discrete PCM tests. Unlike normal playback, these
//! signals must not enter a stereo-to-surround processor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TestMode {
    Raw,
    Corrected,
}

pub const ENCODED_BUSY: &str =
    "HDMI 压缩源码（AC-3/DD+/DTS）尚未恢复到 PCM。请先停止上混并恢复 PCM，再核对独立声道。";
pub const AUDIO_BUSY: &str = "另一个音频测试或音频配置操作正在进行，请稍后再试。";
#[cfg(any(target_os = "windows", test))]
pub const UPMIX_BUSY: &str =
    "所选设备正在使用 PCM 上混。请先关闭上混；校正后复测需重新应用不含上混的校正方案。";

pub fn require_pcm_test_target(phase_idle: bool, device: Option<String>) -> Result<String, String> {
    if !phase_idle {
        return Err(ENCODED_BUSY.to_string());
    }
    device
        .filter(|id| !id.trim().is_empty())
        .ok_or_else(|| "请明确选择测试输出设备；不能使用系统默认设备代替。".to_string())
}

pub fn validate_layout(selected: usize, expected: usize, actual: usize) -> Result<(), String> {
    if !matches!(expected, 2 | 4 | 5 | 6) || selected >= expected {
        return Err("测试声道不属于所选音箱布局。".to_string());
    }
    // A stereo pair can deliberately use the front two outputs of a wider
    // endpoint, but discrete surround positions depend on the exact layout.
    if actual < expected || (expected > 2 && actual != expected) {
        return Err(format!(
            "所选布局需要 {expected} 个独立 PCM 声道，实际输出设备为 {actual} 声道；请核对系统扬声器配置。"
        ));
    }
    Ok(())
}

#[cfg(any(target_os = "windows", test))]
fn command<'a>(line: &'a str, name: &str) -> Option<&'a str> {
    let (key, value) = line.trim().split_once(':')?;
    key.trim().eq_ignore_ascii_case(name).then(|| value.trim())
}

/// Only inspect our managed include, never rewrite it for a short test. APO
/// configuration-file writes have no runtime reload acknowledgement, and
/// automatically restarting a live encoded session would require a new
/// user safety confirmation.
#[cfg(any(target_os = "windows", test))]
pub fn validate_managed_apo(
    managed: Option<&str>,
    selected_device: &str,
    mode: TestMode,
) -> Result<(), String> {
    let no_correction = || match mode {
        TestMode::Raw => Ok(()),
        TestMode::Corrected => {
            Err("校正后复测需要先为所选设备应用不含上混的校正方案。".to_string())
        }
    };
    let Some(config) = managed else {
        return no_correction();
    };
    let targets: Vec<_> = config
        .lines()
        .filter_map(|line| command(line, "Device"))
        .collect();
    let has_upmix = config
        .lines()
        .any(|line| command(line, "VSTPlugin").is_some());
    let correction = config
        .lines()
        .any(|line| line.trim() == "# TUNING_EXPERT_ENABLED");
    if targets.len() == 1 && targets[0].eq_ignore_ascii_case(selected_device) {
        if has_upmix {
            return Err(UPMIX_BUSY.to_string());
        }
        if correction {
            if config.lines().any(|line| {
                let line = line.trim();
                !line.is_empty()
                    && !line.starts_with('#')
                    && ![
                        "Device",
                        "Preamp",
                        "Channel",
                        "Delay",
                        "Convolution",
                        "Filter",
                    ]
                    .iter()
                    .any(|name| command(line, name).is_some())
            }) {
                return Err("托管校正中包含未知指令，无法确认独立声道复测。".to_string());
            }
            return match mode {
                TestMode::Raw => {
                    Err("声道核对需要关闭本软件的校正与上混，请先旁路校正再试。".to_string())
                }
                TestMode::Corrected => Ok(()),
            };
        }
    } else if correction || has_upmix {
        // An unbound or unrecognised managed profile could still affect the
        // selected endpoint. Only two distinct explicit GUIDs prove separation.
        let is_guid = |id: &str| {
            id.len() == 38
                && id.starts_with('{')
                && id.ends_with('}')
                && id[1..37].chars().all(|c| c.is_ascii_hexdigit() || c == '-')
        };
        if targets.len() == 1 && is_guid(targets[0]) && is_guid(selected_device) {
            return no_correction();
        }
        return Err(
            "无法确认当前托管校正/上混是否影响所选设备，请先停止上混并核对输出设备。".to_string(),
        );
    }

    // Our own measurement bypass and level-matched bypass contain no routing
    // command. A fixed preamp may attenuate a raw short channel tone, but does
    // not mix it into another channel. The formal measurement session already
    // switches to unity gain before recording.
    if config.lines().any(|line| {
        let line = line.trim();
        !line.is_empty()
            && !line.starts_with('#')
            && command(line, "Device").is_none()
            && command(line, "Preamp").is_none()
    }) {
        return Err(
            "托管 APO 配置中存在未确认的音频处理指令，不能安全进行独立声道测试。".to_string(),
        );
    }
    no_correction()
}

#[cfg(test)]
mod tests {
    use super::*;
    const DEVICE_A: &str = "{11111111-1111-1111-1111-111111111111}";
    const DEVICE_B: &str = "{22222222-2222-2222-2222-222222222222}";

    #[test]
    fn active_encoded_refuses_pcm_without_endpoint_fallback() {
        assert_eq!(
            require_pcm_test_target(false, Some(DEVICE_A.into())).unwrap_err(),
            ENCODED_BUSY
        );
        assert!(require_pcm_test_target(true, None).is_err());
        assert!(require_pcm_test_target(true, Some(" ".into())).is_err());
        assert_eq!(
            require_pcm_test_target(true, Some(DEVICE_A.into())).unwrap(),
            DEVICE_A
        );
    }

    #[test]
    fn discrete_layout_never_aliases_channel_or_silent_default() {
        for channels in [2, 4, 5, 6] {
            for selected in 0..channels {
                assert!(validate_layout(selected, channels, channels).is_ok());
            }
            assert!(validate_layout(channels, channels, channels).is_err());
        }
        assert!(validate_layout(0, 4, 6).is_err());
        assert!(validate_layout(0, 6, 2).is_err());
        assert!(validate_layout(0, 5, 6).is_err());
        assert!(validate_layout(1, 2, 6).is_ok());
    }

    #[test]
    fn route_guard_rejects_active_apo_vst_and_preserves_corrected_without_upmix() {
        let original = format!("# TUNING_EXPERT_ENABLED\r\nDevice: {DEVICE_A}\r\nPreamp: -6 dB\r\nChannel: 1\r\nDelay: 1.5 ms\r\nConvolution: correction.wav\r\nFilter: ON PK Fc 500 Hz Gain -3.0 dB Q 4.32\r\n");
        let upmix = format!("{original}VSTPlugin: Library \"tuning-expert-upmix.dll\"\r\n");
        assert_eq!(
            validate_managed_apo(Some(&upmix), DEVICE_A, TestMode::Raw).unwrap_err(),
            UPMIX_BUSY
        );
        assert_eq!(
            validate_managed_apo(Some(&upmix), DEVICE_A, TestMode::Corrected).unwrap_err(),
            UPMIX_BUSY
        );
        assert!(validate_managed_apo(Some(&original), DEVICE_A, TestMode::Raw).is_err());
        assert!(validate_managed_apo(Some(&original), DEVICE_A, TestMode::Corrected).is_ok());
        assert!(original.contains("Convolution: correction.wav\r\n"));
        assert!(validate_managed_apo(
            Some(&(original.clone() + "Copy: L=R\r\n")),
            DEVICE_A,
            TestMode::Corrected
        )
        .is_err());
        assert!(validate_managed_apo(Some(&upmix), DEVICE_B, TestMode::Raw).is_ok());
        assert!(validate_managed_apo(Some(&upmix), DEVICE_B, TestMode::Corrected).is_err());
        assert!(validate_managed_apo(Some(&upmix), "unmapped endpoint", TestMode::Raw).is_err());
        assert!(validate_managed_apo(
            Some("VSTPlugin: Library \"x.dll\""),
            DEVICE_A,
            TestMode::Raw
        )
        .is_err());
    }

    #[test]
    fn unity_and_level_matched_bypass_are_routable_but_not_corrected() {
        assert!(validate_managed_apo(None, DEVICE_A, TestMode::Raw).is_ok());
        assert!(validate_managed_apo(None, DEVICE_A, TestMode::Corrected).is_err());
        let bypass = "# Tuning Expert unity-gain measurement bypass\r\n";
        assert!(validate_managed_apo(Some(bypass), DEVICE_A, TestMode::Raw).is_ok());
        assert!(validate_managed_apo(Some(bypass), DEVICE_A, TestMode::Corrected).is_err());
        let matched = format!(
            "# Tuning Expert level-matched bypass\r\nDevice: {DEVICE_A}\r\nPreamp: -6.0 dB\r\n"
        );
        assert!(validate_managed_apo(Some(&matched), DEVICE_A, TestMode::Raw).is_ok());
        assert!(validate_managed_apo(Some(&matched), DEVICE_A, TestMode::Corrected).is_err());
        assert!(validate_managed_apo(Some("Copy: L=R"), DEVICE_A, TestMode::Raw).is_err());
    }
}
