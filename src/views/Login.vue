<template>
  <div class="account-page">
    <section class="account-card">
      <div>
        <span class="eyebrow">桌面账户</span>
        <h1>{{ mode === 'login' ? '邮箱登录' : '创建邮箱账户' }}</h1>
        <p>邮箱账户可在手机或电脑登录，专业版权益也会绑定到这个邮箱。</p>
      </div>

      <form class="email-login" @submit.prevent="submit">
        <label>
          <span>邮箱</span>
          <input v-model.trim="email" type="email" autocomplete="email" required>
        </label>
        <label>
          <span>密码</span>
          <input
            v-model="password"
            type="password"
            :autocomplete="mode === 'login' ? 'current-password' : 'new-password'"
            minlength="8"
            required
          >
        </label>
        <button class="btn btn-primary" :disabled="busy || !authStatus.api_configured">
          {{ busy ? '请稍候…' : mode === 'login' ? '登录' : '注册并登录' }}
        </button>
      </form>
      <button class="text-button compact" @click="toggleMode">
        {{ mode === 'login' ? '没有账户？用邮箱注册' : '已有账户？返回登录' }}
      </button>

      <section v-if="socialLogin" class="qr-login">
        <canvas ref="qrCanvas" width="220" height="220"></canvas>
        <div>
          <span class="eyebrow">{{ providerName(socialLogin.provider) }}</span>
          <h2>请扫码并确认授权</h2>
          <p>{{ socialStatus }}</p>
          <small>二维码十分钟内有效。授权令牌只由服务端返回桌面应用，不会出现在回调网址中。</small>
          <button type="button" class="text-button compact" @click="openAuthorizationPage">
            重新打开官方授权页
          </button>
          <button type="button" class="text-button compact" @click="cancelSocialLogin">取消扫码</button>
        </div>
      </section>

      <details class="social-login-options">
        <summary>微信、支付宝、QQ 登录（暂未开放）</summary>
        <div class="social-actions">
          <button
            type="button"
            class="social-button wechat"
            :disabled="busy || !authCapabilities.social_login.wechat"
            @click="beginSocialLogin('wechat')"
          >
            <span>微信</span>
            <strong>微信登录</strong>
          </button>
          <button
            type="button"
            class="social-button alipay"
            :disabled="busy || !authCapabilities.social_login.alipay"
            @click="beginSocialLogin('alipay')"
          >
            <span>支付宝</span>
            <strong>支付宝登录</strong>
          </button>
          <button
            type="button"
            class="social-button qq"
            :disabled="busy || !authCapabilities.social_login.qq"
            @click="beginSocialLogin('qq')"
          >
            <span>QQ</span>
            <strong>QQ 登录</strong>
          </button>
        </div>
        <p v-if="!socialLoginAvailable" class="notice">
          第三方平台审核与备案尚未完成，目前统一使用邮箱账户。
        </p>
      </details>

      <p v-if="!authStatus.api_configured" class="notice">
        当前构建尚未配置授权服务地址与许可证公钥。部署授权服务后即可登录。
      </p>
      <p v-if="errorMessage" class="error">{{ errorMessage }}</p>

      <div class="plan-note">
        <strong>免费版</strong>
        <span>摆位引导、完整测量和结果预览，不保存或应用配置。</span>
        <strong>专业版</strong>
        <span>一次性购买，解锁系统 EQ、混合相位、A/B 和命名方案恢复。</span>
      </div>
      <footer class="page-navigation">
        <PageBackButton label="返回首页" @click="router.push('/')" />
      </footer>
    </section>
  </div>
</template>

<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import QRCode from 'qrcode'
import PageBackButton from '../components/PageBackButton.vue'
import {
  checkSocialLogin,
  getAuthCapabilities,
  login,
  openSocialLoginUrl,
  register,
  startSocialLogin,
  type AuthCapabilities,
  type SocialProvider,
  type SocialLoginStart,
} from '../services/backend'
import {
  authStatus,
  refreshAuthStatus,
  setAuthStatus,
} from '../stores/account'

const route = useRoute()
const router = useRouter()
const mode = ref<'login' | 'register'>('login')
const email = ref('')
const password = ref('')
const busy = ref(false)
const errorMessage = ref('')
const socialLogin = ref<SocialLoginStart | null>(null)
const socialStatus = ref('')
const authCapabilities = ref<AuthCapabilities>({
  email_login: false,
  social_login: { wechat: false, alipay: false, qq: false },
})
const qrCanvas = ref<HTMLCanvasElement | null>(null)
let pollTimer = 0
const socialLoginAvailable = computed(() => (
  authCapabilities.value.social_login.wechat
  || authCapabilities.value.social_login.alipay
  || authCapabilities.value.social_login.qq
))

function toggleMode() {
  mode.value = mode.value === 'login' ? 'register' : 'login'
  errorMessage.value = ''
}

async function submit() {
  busy.value = true
  errorMessage.value = ''
  try {
    const status = mode.value === 'login'
      ? await login(email.value, password.value)
      : await register(email.value, password.value)
    setAuthStatus(status)
    const redirect = typeof route.query.redirect === 'string'
      ? route.query.redirect
      : '/'
    await router.replace(redirect)
  } catch (error) {
    errorMessage.value = error instanceof Error ? error.message : String(error)
  } finally {
    busy.value = false
  }
}

async function beginSocialLogin(provider: SocialProvider) {
  if (!authCapabilities.value.social_login[provider]) return
  cancelSocialLogin()
  busy.value = true
  errorMessage.value = ''
  socialStatus.value = '正在生成安全登录二维码'
  try {
    socialLogin.value = await startSocialLogin(provider)
    socialStatus.value = `等待${providerName(provider)}确认`
    await nextTick()
    if (!qrCanvas.value) throw new Error('登录二维码画布不可用')
    await QRCode.toCanvas(qrCanvas.value, socialLogin.value.authorization_url, {
      width: 220,
      margin: 1,
      errorCorrectionLevel: 'M',
      color: { dark: '#111827', light: '#ffffff' },
    })
    await openAuthorizationPage()
    const interval = Math.max(1, socialLogin.value.poll_interval_seconds) * 1_000
    pollTimer = window.setInterval(() => void pollSocialLogin(), interval)
  } catch (error) {
    socialLogin.value = null
    errorMessage.value = error instanceof Error ? error.message : String(error)
  } finally {
    busy.value = false
  }
}

async function openAuthorizationPage() {
  if (!socialLogin.value) return
  try {
    await openSocialLoginUrl(socialLogin.value.authorization_url)
    socialStatus.value = `已打开${providerName(socialLogin.value.provider)}官方授权页`
  } catch {
    socialStatus.value = `请使用${providerName(socialLogin.value.provider)}扫描左侧二维码`
  }
}

async function pollSocialLogin() {
  const login = socialLogin.value
  if (!login) return
  try {
    const result = await checkSocialLogin(login.login_id, login.poll_secret)
    if (result.status === 'pending') return
    if (result.status === 'complete' && result.auth_status) {
      cancelSocialLogin()
      setAuthStatus(result.auth_status)
      await finishLogin()
      return
    }
    cancelSocialLogin()
    errorMessage.value = result.message || '扫码登录未完成'
  } catch (error) {
    cancelSocialLogin()
    errorMessage.value = error instanceof Error ? error.message : String(error)
  }
}

function cancelSocialLogin() {
  if (pollTimer) window.clearInterval(pollTimer)
  pollTimer = 0
  socialLogin.value = null
  socialStatus.value = ''
}

async function finishLogin() {
  const redirect = typeof route.query.redirect === 'string'
    ? route.query.redirect
    : '/'
  await router.replace(redirect)
}

const providerName = (provider: SocialProvider) => {
  if (provider === 'wechat') return '微信登录'
  if (provider === 'alipay') return '支付宝登录'
  return 'QQ 登录'
}

onMounted(async () => {
  const status = await refreshAuthStatus()
  if (status.signed_in) await router.replace('/')
  if (status.api_configured) {
    try {
      authCapabilities.value = await getAuthCapabilities()
    } catch (error) {
      errorMessage.value = error instanceof Error ? error.message : String(error)
    }
  }
})
onUnmounted(cancelSocialLogin)
</script>

<style scoped>
.account-page { min-height: 100%; display: grid; place-items: center; padding: 30px; overflow-y: auto; }
.account-card { width: min(460px, 100%); padding: 30px; border: 1px solid #e5e5e7; border-radius: 20px; background: #fff; }
.eyebrow { color: #0066cc; font-size: 12px; font-weight: 700; letter-spacing: .7px; text-transform: uppercase; }
h1 { margin: 8px 0; font-size: 30px; letter-spacing: -.6px; }
p { color: #6e6e73; line-height: 1.55; }
form { display: grid; gap: 12px; margin-top: 14px; }
label span { display: block; margin-bottom: 7px; color: #515154; font-size: 13px; font-weight: 600; }
input { width: 100%; min-height: 42px; padding: 9px 11px; border: 1px solid #d2d2d7; border-radius: 9px; background: #fff; color: #1d1d1f; }
.text-button { width: 100%; margin-top: 16px; border: 0; background: transparent; color: #0066cc; cursor: pointer; }
.text-button.compact { width: auto; margin-top: 9px; padding: 0; font-size: 11px; }
.email-login { margin-top: 22px; }
.social-actions { display: grid; grid-template-columns: repeat(3, 1fr); gap: 10px; margin-top: 22px; }
.social-button { display: flex; align-items: center; gap: 10px; min-height: 54px; padding: 10px 12px; border: 1px solid #d2d2d7; border-radius: 11px; background: #fff; color: #1d1d1f; cursor: pointer; }
.social-button span { display: grid; place-items: center; width: 30px; height: 30px; border-radius: 8px; color: #fff; font-size: 10px; }
.social-button.wechat span { background: #07c160; }
.social-button.alipay span { background: #1677ff; }
.social-button.qq span { background: #12b7f5; }
.social-button strong { font-size: 12px; }
.social-button:disabled { cursor: default; opacity: .48; }
.qr-login { display: grid; grid-template-columns: 150px 1fr; gap: 16px; align-items: center; margin-top: 16px; padding: 14px; border: 1px solid #cddfea; border-radius: 12px; background: #f7fbfe; }
.qr-login canvas { width: 150px; height: 150px; border-radius: 8px; background: #fff; }
.qr-login h2 { margin: 4px 0; font-size: 18px; }
.qr-login p { margin: 0; font-size: 12px; }
.qr-login small { display: block; margin-top: 7px; color: #6e6e73; font-size: 9px; line-height: 1.5; }
.social-login-options { margin-top: 18px; padding-top: 14px; border-top: 1px solid #ececf0; }
.social-login-options summary { color: #6e6e73; cursor: pointer; font-size: 12px; }
.notice { padding: 11px 12px; border-radius: 9px; background: #fff7e8; color: #8a4b08; font-size: 13px; }
.error { color: #b42318; font-size: 13px; }
.plan-note { display: grid; grid-template-columns: 72px 1fr; gap: 8px 12px; margin-top: 22px; padding-top: 18px; border-top: 1px solid #ececf0; font-size: 12px; line-height: 1.5; }
.plan-note span { color: #6e6e73; }
.page-navigation { display: flex; justify-content: flex-start; margin-top: 22px; }
</style>
