<template>
  <div class="account-page">
    <section class="account-card">
      <header>
        <div>
          <span class="eyebrow">账户与授权</span>
          <h1>{{ accountTitle }}</h1>
          <p>{{ authStatus.message }}</p>
        </div>
        <span class="plan-badge" :class="{ pro: isPro, guest: isGuest }">
          {{ isPro ? '专业版' : isGuest ? '游客' : isSignedIn ? '免费版' : '未登录' }}
        </span>
      </header>

      <div class="entitlements">
        <div><span>功能浏览</span><strong>已开放</strong></div>
        <div><span>摆位、测量与结果预览</span><strong>{{ hasMeasurementAccess ? '已开放' : '配对后开放' }}</strong></div>
        <div><span>系统 EQ 与 A/B</span><strong>{{ isPro ? '已解锁' : '专业版' }}</strong></div>
        <div><span>命名方案与快速恢复</span><strong>{{ isPro ? '已解锁' : '专业版' }}</strong></div>
      </div>

      <section class="update-settings">
        <div>
          <span>应用版本</span>
          <strong>{{ appUpdate.currentVersion || '正在读取' }}</strong>
          <small v-if="appUpdate.error">{{ appUpdate.error }}</small>
        </div>
        <button
          type="button"
          class="btn btn-secondary"
          :disabled="['checking', 'downloading', 'installing'].includes(appUpdate.status)"
          @click="checkForUpdates(true)"
        >
          {{ appUpdate.status === 'checking' ? '正在检查…' : '检查更新' }}
        </button>
      </section>

      <section v-if="!isPro" class="upgrade">
        <h2>解锁桌面专业版</h2>
        <template v-if="isSignedIn">
          <p>专业版采用人工核款开通。付款时必须备注下面的完整邮箱，管理员核对到账后会把该邮箱升级为专业版。</p>
          <div class="activation-email">
            <span>会员邮箱</span>
            <strong>{{ authStatus.email }}</strong>
          </div>
          <div class="manual-steps">
            <span>1</span><p>在正式收款页扫描真实个人收款码，并备注会员邮箱。</p>
            <span>2</span><p>管理员按交易记录和邮箱人工核对，不依赖截图自动放行。</p>
            <span>3</span><p>收到开通通知后退出并重新登录，取得新的专业版签名许可证。</p>
          </div>
          <p class="pending-payment">收款码和公开购买页尚未配置到此构建，当前不会显示占位二维码。</p>
        </template>
        <template v-else>
          <p>人工开通按邮箱识别会员。请先创建邮箱账户；游客测量不会绑定购买记录。</p>
          <button class="btn btn-primary" @click="router.push('/login')">
            {{ isGuest ? '登录或注册邮箱账户' : '创建邮箱账户' }}
          </button>
        </template>
      </section>

      <section v-if="!hasMeasurementAccess" class="guest-entry">
        <div>
          <strong>也可以先作为游客体验</strong>
          <span>从首页进入测量，手机配对后选择“游客继续”。游客数据只用于本次本地体验。</span>
        </div>
      </section>

      <p v-if="errorMessage" class="error">{{ errorMessage }}</p>
      <footer>
        <PageBackButton label="返回首页" @click="router.push('/')" />
        <button v-if="hasMeasurementAccess" class="btn btn-secondary" @click="signOut">
          {{ isGuest ? '退出游客模式' : '退出登录' }}
        </button>
      </footer>
    </section>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useRouter } from 'vue-router'
import PageBackButton from '../components/PageBackButton.vue'
import {
  logout,
} from '../services/backend'
import {
  authStatus,
  clearAuthStatus,
  hasMeasurementAccess,
  isGuest,
  isPro,
  isSignedIn,
} from '../stores/account'
import {
  appUpdate,
  checkForUpdates,
  initializeUpdater,
} from '../services/appUpdater'

const router = useRouter()
const errorMessage = ref('')
const accountTitle = computed(() => (
  authStatus.value.display_name
  || authStatus.value.email
  || '登录或游客体验'
))

async function signOut() {
  await logout()
  clearAuthStatus()
  await router.replace('/')
}

onMounted(() => {
  void initializeUpdater()
})
</script>

<style scoped>
.account-page { min-height: 100%; display: grid; place-items: center; padding: 30px; overflow-y: auto; }
.account-card { width: min(700px, 100%); padding: 30px; border: 1px solid #e5e5e7; border-radius: 20px; background: #fff; }
header { display: flex; align-items: flex-start; justify-content: space-between; gap: 20px; }
.eyebrow { color: #0066cc; font-size: 12px; font-weight: 700; letter-spacing: .7px; text-transform: uppercase; }
h1 { margin: 8px 0; font-size: 28px; } p { color: #6e6e73; }
.plan-badge { padding: 7px 12px; border-radius: 999px; background: #f2f2f7; color: #6e6e73; font-size: 13px; }
.plan-badge.pro { background: #e3f6e8; color: #187a31; }
.plan-badge.guest { background: #fff3d8; color: #8a5200; }
.entitlements { display: grid; grid-template-columns: 1fr 1fr; gap: 9px; margin: 24px 0; }
.entitlements div { display: flex; justify-content: space-between; padding: 13px 14px; border-radius: 10px; background: #f5f5f7; font-size: 13px; }
.entitlements span { color: #6e6e73; }
.update-settings { display: flex; align-items: center; justify-content: space-between; gap: 16px; margin: 0 0 24px; padding: 13px 14px; border: 1px solid #e5e5e7; border-radius: 10px; }
.update-settings span, .update-settings strong, .update-settings small { display: block; }
.update-settings span { color: #6e6e73; font-size: 11px; }
.update-settings strong { margin-top: 3px; color: #1d1d1f; font-size: 14px; }
.update-settings small { margin-top: 3px; color: #6e6e73; }
.upgrade { padding: 20px; border: 1px solid #dce9f7; border-radius: 14px; background: #f7fbff; }
h2 { margin: 0 0 6px; font-size: 19px; }
.activation-email { margin-top: 16px; padding: 12px 14px; border: 1px solid #bdd6ed; border-radius: 10px; background: #fff; }
.activation-email span, .activation-email strong { display: block; }
.activation-email span { color: #6e6e73; font-size: 10px; }
.activation-email strong { margin-top: 4px; color: #1d1d1f; font-size: 15px; overflow-wrap: anywhere; }
.manual-steps { display: grid; grid-template-columns: 24px 1fr; gap: 8px 10px; align-items: start; margin-top: 14px; }
.manual-steps > span { display: grid; width: 22px; height: 22px; place-items: center; border-radius: 50%; background: #dcecf9; color: #075d94; font-size: 10px; font-weight: 700; }
.manual-steps p { margin: 2px 0 0; font-size: 12px; }
.pending-payment { margin: 14px 0 0; color: #8a5200; font-size: 11px; }
.guest-entry { display: flex; align-items: center; justify-content: space-between; gap: 18px; margin-top: 18px; padding: 16px; border: 1px solid #e5e5e7; border-radius: 12px; }
.guest-entry strong, .guest-entry span { display: block; }
.guest-entry strong { font-size: 13px; }
.guest-entry span { margin-top: 4px; color: #6e6e73; font-size: 11px; }
.error { color: #b42318; }
footer { display: flex; justify-content: space-between; gap: 9px; margin-top: 22px; }
</style>
