import { computed, ref } from 'vue'
import {
  getAuthStatus,
  type AuthStatus,
} from '../services/backend'

const defaultStatus: AuthStatus = {
  signed_in: false,
  is_guest: false,
  user_id: null,
  email: null,
  display_name: null,
  plan: 'free',
  is_pro: false,
  offline: false,
  offline_expires_at: null,
  api_configured: false,
  message: '正在检查账户',
}

export const authStatus = ref<AuthStatus>({ ...defaultStatus })
export const authLoaded = ref(false)
let loading: Promise<AuthStatus> | null = null

export const isSignedIn = computed(() => authStatus.value.signed_in)
export const isGuest = computed(() => authStatus.value.is_guest)
export const hasMeasurementAccess = computed(
  () => authStatus.value.signed_in || authStatus.value.is_guest,
)
export const isPro = computed(() => authStatus.value.is_pro)

export async function refreshAuthStatus(force = false): Promise<AuthStatus> {
  if (loading && !force) return loading
  loading = getAuthStatus()
    .then((status) => {
      authStatus.value = status
      authLoaded.value = true
      return status
    })
    .finally(() => {
      loading = null
    })
  return loading
}

export function setAuthStatus(status: AuthStatus): void {
  authStatus.value = status
  authLoaded.value = true
}

export function clearAuthStatus(): void {
  authStatus.value = {
    ...defaultStatus,
    message: '可登录账户，或连接手机后选择游客继续',
  }
  authLoaded.value = true
}
