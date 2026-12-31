<template>
  <div class="account-page">
    <section class="account-card">
      <header class="account-header">
        <div class="account-identity">
          <h1>账户与授权</h1>
          <p>{{ accountTitle }}<template v-if="authStatus.message"> · {{ authStatus.message }}</template></p>
        </div>
        <span class="plan-state" :class="{ pro: isPro }">{{ planLabel }}</span>
      </header>

      <dl class="entitlements" aria-label="当前功能权限">
        <div><dt>功能浏览</dt><dd>已开放</dd></div>
        <div>
          <dt>摆位、测量与结果预览</dt>
          <dd>{{ hasMeasurementAccess ? '已开放' : '配对后开放' }}</dd>
        </div>
        <div><dt>系统 EQ 与 A/B</dt><dd>{{ isPro ? '已解锁' : '专业版' }}</dd></div>
        <div><dt>命名方案与快速恢复</dt><dd>{{ isPro ? '已解锁' : '专业版' }}</dd></div>
      </dl>

      <section class="app-version" aria-label="应用版本">
        <div class="version-copy">
          <span>应用版本</span>
          <strong>{{ appUpdate.currentVersion || '—' }}</strong>
          <small v-if="appUpdate.error" class="version-error">{{ appUpdate.error }}</small>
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
            <strong>{{ authStatus.email || '—' }}</strong>
          </div>
          <ol class="manual-steps">
            <li>在正式收款页扫描真实个人收款码，并备注会员邮箱。</li>
            <li>管理员按交易记录和邮箱人工核对，不依赖截图自动放行。</li>
            <li>收到开通通知后退出并重新登录，取得新的专业版签名许可证。</li>
          </ol>
          <p class="pending-payment">收款码和公开购买页尚未配置到此构建，当前不会显示占位二维码。</p>
        </template>
        <template v-else>
          <p>人工开通按邮箱识别会员。请先创建邮箱账户；游客测量不会绑定购买记录。</p>
          <button type="button" class="btn btn-primary upgrade-action" @click="router.push('/login')">
            {{ isGuest ? '登录或注册邮箱账户' : '创建邮箱账户' }}
          </button>
        </template>
      </section>

      <section v-if="!hasMeasurementAccess" class="guest-entry">
        <strong>也可以先作为游客体验</strong>
        <p>从首页进入测量，手机配对后选择“游客继续”。游客数据只用于本次本地体验。</p>
      </section>

      <p v-if="errorMessage" class="error" role="alert">{{ errorMessage }}</p>
      <footer>
        <PageBackButton label="返回首页" @click="router.push('/')" />
        <button v-if="hasMeasurementAccess" type="button" class="btn btn-secondary" @click="signOut">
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
const planLabel = computed(() => (
  isPro.value
    ? '专业版'
    : isGuest.value
      ? '游客'
      : isSignedIn.value
        ? '免费版'
        : '未登录'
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
.account-page {
  height: 100%;
  min-height: 100%;
  display: flex;
  justify-content: center;
  align-items: flex-start;
  padding: 18px 24px 20px;
  overflow-y: auto;
  color: var(--metro-text, #102a43);
}
.account-page .account-card {
  width: min(680px, 100%);
  margin: auto;
  padding: 20px 24px;
  border: 1px solid var(--metro-border, #c5d2e0);
  border-radius: 8px;
  background: var(--metro-surface, #fff);
  box-shadow: none;
}
.account-header {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 20px;
}
.account-identity { min-width: 0; }
.account-identity h1 {
  margin: 0;
  color: var(--metro-text, #102a43);
  font-size: 24px;
  font-weight: 650;
  line-height: 1.3;
  overflow-wrap: anywhere;
}
.account-identity p {
  margin: 6px 0 0;
  color: var(--metro-muted, #526a82);
  font-size: 13px;
  line-height: 1.5;
}
.plan-state {
  flex: none;
  padding-top: 4px;
  color: var(--metro-muted, #526a82);
  font-size: 12px;
  font-weight: 600;
  white-space: nowrap;
}
.plan-state.pro { color: var(--metro-accent, #0a64c8); }
.entitlements {
  margin: 14px 0 0;
  border-top: 1px solid #dfe8f1;
  border-bottom: 1px solid #dfe8f1;
}
.entitlements > div {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 16px;
  padding: 7px 0;
  border-bottom: 1px solid #e8eef5;
  font-size: 13px;
}
.entitlements > div:last-child { border-bottom: 0; }
.entitlements dt { color: var(--metro-text, #102a43); font-weight: 500; }
.entitlements dd {
  margin: 0;
  color: var(--metro-muted, #526a82);
  font-size: 12px;
  font-weight: 600;
  text-align: right;
  white-space: nowrap;
}
.app-version {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
  padding: 10px 0;
  border-bottom: 1px solid #dfe8f1;
}
.version-copy {
  display: flex;
  min-width: 0;
  flex-wrap: wrap;
  align-items: baseline;
  gap: 4px 10px;
}
.version-copy span { color: var(--metro-muted, #526a82); font-size: 12px; }
.version-copy strong {
  color: var(--metro-text, #102a43);
  font-size: 13px;
  font-variant-numeric: tabular-nums;
}
.version-error {
  flex-basis: 100%;
  color: #8a3b12;
  font-size: 11px;
  line-height: 1.45;
}
.account-page .btn {
  min-height: 34px;
  padding: 6px 12px;
  border-radius: 6px;
  box-shadow: none;
  font-size: 12px;
}
.account-page .btn:focus-visible { outline: 2px solid var(--metro-accent, #0a64c8); outline-offset: 2px; }
.upgrade { padding: 14px 0 0; }
.upgrade h2 {
  margin: 0 0 4px;
  color: var(--metro-text, #102a43);
  font-size: 16px;
  font-weight: 650;
  line-height: 1.35;
}
.upgrade p {
  margin: 0;
  color: var(--metro-muted, #526a82);
  font-size: 12.5px;
  line-height: 1.5;
}
.account-page .activation-email {
  display: flex;
  align-items: baseline;
  gap: 12px;
  margin-top: 9px;
  padding: 7px 0;
  border-top: 1px solid #e8eef5;
  border-bottom: 1px solid #e8eef5;
}
.account-page .activation-email span { flex: none; color: var(--metro-muted, #526a82); font-size: 12px; }
.account-page .activation-email strong {
  min-width: 0;
  color: var(--metro-text, #102a43);
  font-size: 13.5px;
  font-weight: 650;
  overflow-wrap: anywhere;
}
.manual-steps {
  display: grid;
  gap: 2px;
  margin: 9px 0 0;
  padding: 0 0 0 20px;
  color: var(--metro-muted, #526a82);
  font-size: 12.5px;
  line-height: 1.5;
}
.manual-steps li { padding-left: 2px; }
.manual-steps li::marker {
  color: var(--metro-accent, #0a64c8);
  font-weight: 650;
  font-variant-numeric: tabular-nums;
}
.pending-payment {
  margin-top: 9px !important;
  padding: 7px 9px;
  border-left: 3px solid #b97900;
  border-radius: 0 6px 6px 0;
  background: #fff7e8;
  color: #6b4700 !important;
  font-size: 12px !important;
  line-height: 1.5 !important;
}
.upgrade-action { margin-top: 12px; }
.account-page .guest-entry {
  margin-top: 14px;
  padding-top: 10px;
  border-top: 1px solid #dfe8f1;
}
.account-page .guest-entry strong {
  display: block;
  color: var(--metro-text, #102a43);
  font-size: 12.5px;
  font-weight: 650;
}
.account-page .guest-entry p {
  margin: 3px 0 0;
  color: var(--metro-muted, #526a82);
  font-size: 12px;
  line-height: 1.5;
}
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
footer {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  margin-top: 12px;
  padding-top: 10px;
  border-top: 1px solid #dfe8f1;
}
.account-page footer :deep(.page-back-button) {
  min-height: 34px;
  padding: 6px 10px;
  border-radius: 6px;
  box-shadow: none;
  font-size: 12px;
}
</style>
