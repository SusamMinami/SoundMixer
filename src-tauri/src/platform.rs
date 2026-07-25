use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct PlatformCapabilities {
    pub platform: &'static str,
    pub display_name: &'static str,
    pub audio_backend: &'static str,
    pub supports_system_eq_apply: bool,
    pub supports_system_eq_toggle: bool,
    pub supports_system_upmix: bool,
    pub supports_device_selector: bool,
    pub supports_endpoint_metadata: bool,
    pub supports_embedded_local_pairing: bool,
    pub supports_native_input_capture: bool,
    pub supports_channel_verification: bool,
    pub supports_post_correction_verification: bool,
}

pub fn current_platform_capabilities() -> PlatformCapabilities {
    #[cfg(target_os = "windows")]
    {
        PlatformCapabilities {
            platform: "windows",
            display_name: "Windows",
            audio_backend: "equalizer-apo",
            supports_system_eq_apply: true,
            supports_system_eq_toggle: true,
            supports_system_upmix: true,
            supports_device_selector: true,
            supports_endpoint_metadata: true,
            supports_embedded_local_pairing: true,
            supports_native_input_capture: false,
            supports_channel_verification: true,
            supports_post_correction_verification: true,
        }
    }

    #[cfg(target_os = "macos")]
    {
        PlatformCapabilities {
            platform: "macos",
            display_name: "macOS",
            audio_backend: "core-audio-process-tap",
            supports_system_eq_apply: true,
            supports_system_eq_toggle: true,
            supports_system_upmix: false,
            supports_device_selector: false,
            supports_endpoint_metadata: false,
            supports_embedded_local_pairing: true,
            supports_native_input_capture: true,
            supports_channel_verification: true,
            supports_post_correction_verification: true,
        }
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        PlatformCapabilities {
            platform: "unsupported",
            display_name: "当前平台",
            audio_backend: "unsupported",
            supports_system_eq_apply: false,
            supports_system_eq_toggle: false,
            supports_system_upmix: false,
            supports_device_selector: false,
            supports_endpoint_metadata: false,
            supports_embedded_local_pairing: false,
            supports_native_input_capture: false,
            supports_channel_verification: false,
            supports_post_correction_verification: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capabilities_match_compiled_platform_bits_ut() {
        let capabilities = current_platform_capabilities();
        #[cfg(target_os = "windows")]
        {
            assert_eq!(capabilities.platform, "windows");
            assert!(capabilities.supports_system_eq_apply);
            assert!(capabilities.supports_system_upmix);
            assert!(capabilities.supports_device_selector);
        }
        #[cfg(target_os = "macos")]
        {
            assert_eq!(capabilities.platform, "macos");
            assert!(capabilities.supports_system_eq_apply);
            assert!(!capabilities.supports_system_upmix);
            assert!(!capabilities.supports_device_selector);
        }
    }
}
