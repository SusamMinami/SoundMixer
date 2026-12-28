import { computed, ref } from 'vue'
import type { AuthStatus } from '../services/backend'

// All local features are unlocked. Login, registration and payment are no
// longer required; the store keeps the existing shape for components that
// still read account state.
const openStatus: AuthStatus = {
  signed_in: true,
  is_guest: false,
  user_id: 'local',
  email: null,
  display_name: '本地用户',
  plan: 'pro',
  is_pro: true,
  offline: false,
  offline_expires_at: null,
  api_configured: false,
  message: '全部功能已开放',
}

export const authStatus = ref<AuthStatus>({ ...openStatus })
export const authLoaded = ref(true)

export const isSignedIn = computed(() => true)
export const isGuest = computed(() => false)
export const hasMeasurementAccess = computed(() => true)
export const isPro = computed(() => true)

export async function refreshAuthStatus(_force = false): Promise<AuthStatus> {
  authStatus.value = { ...openStatus }
  authLoaded.value = true
  return authStatus.value
}

export function setAuthStatus(_status: AuthStatus): void {
  authStatus.value = { ...openStatus }
  authLoaded.value = true
}

export function clearAuthStatus(): void {
  authStatus.value = { ...openStatus }
  authLoaded.value = true
}
