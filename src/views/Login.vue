<template>
  <div class="account-page">
    <section class="account-card">
      <div>
        <span class="eyebrow">桌面账户</span>
        <h1>{{ mode === 'login' ? '登录调音专家' : '创建账户' }}</h1>
        <p>手机网页和伴侣 App 不需要登录；桌面端使用账户同步专业版权益。</p>
      </div>

      <form @submit.prevent="submit">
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
        <button class="btn btn-primary" :disabled="busy">
          {{ busy ? '请稍候…' : mode === 'login' ? '登录' : '注册并登录' }}
        </button>
      </form>

      <button class="text-button" @click="toggleMode">
        {{ mode === 'login' ? '没有账户？创建免费账户' : '已有账户？返回登录' }}
      </button>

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
    </section>
  </div>
</template>

<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import {
  login,
  register,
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

onMounted(async () => {
  const status = await refreshAuthStatus()
  if (status.signed_in) await router.replace('/')
})
</script>

<style scoped>
.account-page { min-height: 100%; display: grid; place-items: center; padding: 30px; overflow-y: auto; }
.account-card { width: min(460px, 100%); padding: 30px; border: 1px solid #e5e5e7; border-radius: 20px; background: #fff; }
.eyebrow { color: #0066cc; font-size: 12px; font-weight: 700; letter-spacing: .7px; text-transform: uppercase; }
h1 { margin: 8px 0; font-size: 30px; letter-spacing: -.6px; }
p { color: #6e6e73; line-height: 1.55; }
form { display: grid; gap: 14px; margin-top: 24px; }
label span { display: block; margin-bottom: 7px; color: #515154; font-size: 13px; font-weight: 600; }
input { width: 100%; min-height: 42px; padding: 9px 11px; border: 1px solid #d2d2d7; border-radius: 9px; background: #fff; color: #1d1d1f; }
.text-button { width: 100%; margin-top: 16px; border: 0; background: transparent; color: #0066cc; cursor: pointer; }
.notice { padding: 11px 12px; border-radius: 9px; background: #fff7e8; color: #8a4b08; font-size: 13px; }
.error { color: #b42318; font-size: 13px; }
.plan-note { display: grid; grid-template-columns: 72px 1fr; gap: 8px 12px; margin-top: 22px; padding-top: 18px; border-top: 1px solid #ececf0; font-size: 12px; line-height: 1.5; }
.plan-note span { color: #6e6e73; }
</style>
