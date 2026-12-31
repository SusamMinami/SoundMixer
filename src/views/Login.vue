<template>
  <div class="account-page">
    <section class="account-card">
      <header class="login-header">
        <h1>{{ mode === 'login' ? '邮箱登录' : '创建邮箱账户' }}</h1>
        <p>邮箱账户可在手机或电脑登录，专业版权益也会绑定到这个邮箱。</p>
      </header>

      <p v-if="!authStatus.api_configured" class="notice">
        当前构建尚未配置授权服务地址与许可证公钥。部署授权服务后即可登录。
      </p>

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
        <button type="submit" class="btn btn-primary" :disabled="busy || !authStatus.api_configured">
          {{ busy ? '请稍候…' : mode === 'login' ? '登录' : '注册并登录' }}
        </button>
      </form>
      <button type="button" class="text-button compact mode-toggle" @click="toggleMode">
        {{ mode === 'login' ? '没有账户？用邮箱注册' : '已有账户？返回登录' }}
      </button>

      <p v-if="errorMessage" class="error" role="alert">{{ errorMessage }}</p>

      <section v-if="socialLogin" class="qr-login">
        <canvas
          ref="qrCanvas"
          width="220"
          height="220"
          role="img"
          aria-label="扫码登录二维码"
        ></canvas>
        <div class="qr-copy">
          <h2>请扫码并确认授权</h2>
          <p class="qr-status" aria-live="polite">{{ socialStatus }}</p>
          <small>二维码十分钟内有效。授权令牌只由服务端返回桌面应用，不会出现在回调网址中。</small>
          <div class="qr-actions">
            <button type="button" class="text-button compact" @click="openAuthorizationPage">
              重新打开官方授权页
            </button>
            <button type="button" class="text-button compact" @click="cancelSocialLogin">取消扫码</button>
          </div>
        </div>
      </section>

      <details class="social-login-options">
        <summary>
          微信、支付宝、QQ 登录{{ socialLoginAvailable ? '' : '（暂未开放）' }}
        </summary>
        <div class="social-actions" role="group" aria-label="第三方账号登录">
          <button
            type="button"
            class="social-button"
            :disabled="busy || !authCapabilities.social_login.wechat"
            @click="beginSocialLogin('wechat')"
          >
            微信
          </button>
          <button
            type="button"
            class="social-button"
            :disabled="busy || !authCapabilities.social_login.alipay"
            @click="beginSocialLogin('alipay')"
          >
            支付宝
          </button>
          <button
            type="button"
            class="social-button"
            :disabled="busy || !authCapabilities.social_login.qq"
            @click="beginSocialLogin('qq')"
          >
            QQ
          </button>
        </div>
        <p v-if="!socialLoginAvailable" class="notice">
          第三方平台审核与备案尚未完成，目前统一使用邮箱账户。
        </p>
      </details>

      <dl class="plan-note">
        <div>
          <dt>免费版</dt>
          <dd>摆位引导、完整测量和结果预览，不保存或应用配置。</dd>
        </div>
        <div>
          <dt>专业版</dt>
          <dd>一次性购买，解锁系统 EQ、混合相位、A/B 和命名方案恢复。</dd>
        </div>
      </dl>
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
.account-page {
  height: 100%;
  min-height: 100%;
  display: flex;
  justify-content: center;
  align-items: flex-start;
  padding: 20px 24px 24px;
  overflow-y: auto;
  color: var(--metro-text, #102a43);
}
.account-page .account-card {
  width: min(460px, 100%);
  margin: auto;
  padding: 22px 24px;
  border: 1px solid var(--metro-border, #c5d2e0);
  border-radius: 8px;
  background: var(--metro-surface, #fff);
  box-shadow: none;
}
.login-header h1 {
  margin: 0;
  color: var(--metro-text, #102a43);
  font-size: 25px;
  font-weight: 650;
  line-height: 1.3;
  letter-spacing: 0;
}
.login-header p {
  margin: 6px 0 0;
  color: var(--metro-muted, #526a82);
  font-size: 12.5px;
  line-height: 1.5;
}
.account-page .notice {
  margin: 14px 0 0;
  padding: 9px 11px;
  border: 0;
  border-left: 3px solid #b97900;
  border-radius: 0 6px 6px 0;
  background: #fff7e8;
  color: #6b4700;
  font-size: 12px;
  line-height: 1.5;
}
.email-login {
  display: grid;
  gap: 12px;
  margin-top: 18px;
}
.email-login label span {
  display: block;
  margin-bottom: 5px;
  color: var(--metro-text, #102a43);
  font-size: 12.5px;
  font-weight: 600;
}
.account-page .email-login input {
  width: 100%;
  min-height: 38px;
  padding: 8px 10px;
  border: 1px solid var(--metro-border, #c5d2e0);
  border-radius: 6px;
  background: var(--metro-surface, #fff);
  color: var(--metro-text, #102a43);
  font-size: 13px;
}
.account-page .email-login input:hover { border-color: #9fb4ca; }
.account-page .btn {
  width: 100%;
  min-height: 38px;
  border-radius: 6px;
  box-shadow: none;
  font-size: 13px;
}
.account-page .btn:focus-visible { outline: 2px solid var(--metro-accent, #0a64c8); outline-offset: 2px; }
.text-button {
  width: 100%;
  margin-top: 12px;
  padding: 0;
  border: 0;
  border-radius: 4px;
  background: transparent;
  color: var(--metro-accent, #0a64c8);
  cursor: pointer;
  font-size: 12px;
  font-weight: 600;
}
.text-button.compact { width: auto; margin-top: 0; padding: 2px 0; }
.text-button:hover { color: var(--metro-accent-hover, #0757ae); text-decoration: underline; text-underline-offset: 2px; }
.text-button:focus-visible { outline: 2px solid var(--metro-accent, #0a64c8); outline-offset: 2px; }
.error {
  margin: 12px 0 0;
  padding: 8px 10px;
  border-left: 3px solid var(--metro-error, #b42318);
  border-radius: 0 6px 6px 0;
  background: #fff3f1;
  color: #81271e;
  font-size: 12px;
  line-height: 1.5;
}
.account-page .qr-login {
  display: grid;
  grid-template-columns: 132px minmax(0, 1fr);
  gap: 16px;
  align-items: start;
  margin-top: 18px;
  padding: 16px 0 0;
  border: 0;
  border-top: 1px solid #dfe8f1;
  border-radius: 0;
  background: transparent;
}
.qr-login canvas {
  display: block;
  width: 132px;
  height: 132px;
  border: 1px solid #d5e0ec;
  border-radius: 6px;
  background: #fff;
}
.qr-copy { min-width: 0; }
.qr-copy h2 {
  margin: 0;
  color: var(--metro-text, #102a43);
  font-size: 16px;
  font-weight: 650;
  line-height: 1.35;
}
.qr-status {
  margin: 5px 0 0;
  color: var(--metro-muted, #526a82);
  font-size: 12px;
  line-height: 1.45;
}
.qr-copy small {
  display: block;
  margin-top: 8px;
  color: #5b7085;
  font-size: 11px;
  line-height: 1.5;
}
.qr-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 6px 14px;
  margin-top: 8px;
}
.social-login-options {
  margin-top: 16px;
  padding-top: 12px;
  border-top: 1px solid #dfe8f1;
}
.social-login-options summary {
  width: fit-content;
  border-radius: 4px;
  color: var(--metro-muted, #526a82);
  cursor: pointer;
  font-size: 12px;
  font-weight: 600;
  line-height: 1.5;
}
.social-login-options summary:hover { color: var(--metro-text, #102a43); }
.social-login-options summary:focus-visible { outline: 2px solid var(--metro-accent, #0a64c8); outline-offset: 3px; }
.social-actions {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 8px;
  margin-top: 10px;
}
.account-page .social-button {
  min-height: 34px;
  padding: 6px 8px;
  border: 1px solid var(--metro-border, #c5d2e0);
  border-radius: 6px;
  background: var(--metro-surface, #fff);
  color: var(--metro-text, #102a43);
  font-size: 12px;
  font-weight: 600;
}
.account-page .social-button:hover:not(:disabled) { border-color: #9fb4ca; background: #eef5fc; }
.account-page .social-button:disabled { cursor: not-allowed; opacity: .48; }
.social-login-options .notice { margin-top: 10px; }
.plan-note {
  display: grid;
  gap: 8px;
  margin: 18px 0 0;
  padding: 14px 0 0;
  border-top: 1px solid #dfe8f1;
  font-size: 12px;
  line-height: 1.5;
}
.plan-note > div {
  display: grid;
  grid-template-columns: 54px minmax(0, 1fr);
  gap: 10px;
  align-items: baseline;
}
.plan-note dt { color: var(--metro-text, #102a43); font-weight: 650; }
.plan-note dd { margin: 0; color: var(--metro-muted, #526a82); }
.page-navigation {
  display: flex;
  justify-content: flex-start;
  margin-top: 16px;
  padding-top: 14px;
  border-top: 1px solid #dfe8f1;
}
.account-page :deep(.page-back-button) {
  min-height: 34px;
  padding: 6px 10px;
  border-radius: 6px;
  box-shadow: none;
  font-size: 12px;
}
</style>
