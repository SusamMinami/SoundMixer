import { reactive } from 'vue'
import {
  getPlatformCapabilities,
  type PlatformCapabilities,
} from '../services/backend'

const browserIsWindows = navigator.userAgent.includes('Windows')

export const platformCapabilities = reactive<PlatformCapabilities>({
  platform: browserIsWindows ? 'windows' : 'macos',
  display_name: browserIsWindows ? 'Windows' : 'macOS',
  audio_backend: browserIsWindows ? 'equalizer-apo' : 'core-audio-process-tap',
  supports_system_eq_apply: browserIsWindows,
  supports_system_eq_toggle: browserIsWindows,
  supports_system_upmix: browserIsWindows,
  supports_device_selector: browserIsWindows,
  supports_endpoint_metadata: browserIsWindows,
  supports_embedded_local_pairing: false,
  supports_native_input_capture: false,
  supports_channel_verification: true,
  supports_post_correction_verification: browserIsWindows,
})

export async function refreshPlatformCapabilities(): Promise<void> {
  Object.assign(platformCapabilities, await getPlatformCapabilities())
  document.documentElement.dataset.platform = platformCapabilities.platform
}

export const isWindows = () => platformCapabilities.platform === 'windows'
export const isMacOS = () => platformCapabilities.platform === 'macos'
