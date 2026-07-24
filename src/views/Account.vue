<template>
  <div class="account-page">
    <section class="account-card">
      <header>
        <div>
          <span class="eyebrow">账户与授权</span>
          <h1>{{ authStatus.display_name || authStatus.email }}</h1>
          <p>{{ authStatus.message }}</p>
        </div>
        <span class="plan-badge" :class="{ pro: isPro }">
          {{ isPro ? '专业版' : '免费版' }}
        </span>
      </header>

      <div class="entitlements">
        <div><span>摆位与测量</span><strong>已解锁</strong></div>
        <div><span>结果预览</span><strong>已解锁</strong></div>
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
          :disabled="appUpdate.status === 'checking'"
          @click="checkForUpdates(true)"
        >
          {{ appUpdate.status === 'checking' ? '正在检查…' : '检查更新' }}
        </button>
      </section>

      <section v-if="!isPro" class="upgrade">
        <h2>解锁桌面专业版</h2>
        <p>一次性购买，手机网页与伴侣 App 免费，不需要手机登录。</p>
        <div class="providers">
          <button
            class="provider"
            :class="{ active: provider === 'wechat' }"
            @click="provider = 'wechat'"
          >
            微信支付
          </button>
          <button
            class="provider"
            :class="{ active: provider === 'alipay' }"
            @click="provider = 'alipay'"
          >
            支付宝
          </button>
        </div>
        <button class="btn btn-primary" :disabled="busy || !authStatus.api_configured" @click="createOrder">
          {{ busy ? '正在创建订单…' : '生成支付二维码' }}
        </button>

        <div v-if="order" class="order">
          <canvas ref="qrCanvas" width="150" height="150" aria-label="支付二维码"></canvas>
          <div>
            <strong>¥{{ formatAmount(order.amount_cny_fen) }}</strong>
            <span>{{ providerName(order.provider) }} · {{ statusName(order.status) }}</span>
            <small>支付成功后本页会自动刷新专业版权益。</small>
          </div>
        </div>
      </section>

      <p v-if="errorMessage" class="error">{{ errorMessage }}</p>
      <footer>
        <button class="btn btn-secondary" @click="router.push('/')">返回</button>
        <button class="btn btn-secondary" @click="signOut">退出登录</button>
      </footer>
    </section>
  </div>
</template>

<script setup lang="ts">
import { nextTick, onMounted, onUnmounted, ref } from 'vue'
import { useRouter } from 'vue-router'
import QRCode from 'qrcode'
import {
  checkPaymentOrder,
  createPaymentOrder,
  logout,
  type PaymentOrder,
  type PaymentProvider,
} from '../services/backend'
import {
  authStatus,
  clearAuthStatus,
  isPro,
  refreshAuthStatus,
} from '../stores/account'
import {
  appUpdate,
  checkForUpdates,
  initializeUpdater,
} from '../services/appUpdater'

const router = useRouter()
const provider = ref<PaymentProvider>('wechat')
const order = ref<PaymentOrder | null>(null)
const qrCanvas = ref<HTMLCanvasElement | null>(null)
const busy = ref(false)
const errorMessage = ref('')
let pollTimer: number | null = null

async function createOrder() {
  busy.value = true
  errorMessage.value = ''
  stopPolling()
  try {
    order.value = await createPaymentOrder(provider.value)
    await nextTick()
    if (qrCanvas.value) {
      await QRCode.toCanvas(qrCanvas.value, order.value.qr_code_url, {
        width: 150,
        margin: 1,
        color: { dark: '#1d1d1f', light: '#ffffff' },
      })
    }
    schedulePoll()
  } catch (error) {
    errorMessage.value = error instanceof Error ? error.message : String(error)
  } finally {
    busy.value = false
  }
}

async function pollOrder() {
  if (!order.value) return
  try {
    order.value = await checkPaymentOrder(order.value.order_id)
    if (order.value.status === 'paid') {
      await refreshAuthStatus(true)
      return
    }
    if (order.value.status === 'pending') schedulePoll()
  } catch (error) {
    errorMessage.value = error instanceof Error ? error.message : String(error)
  }
}

function schedulePoll() {
  pollTimer = window.setTimeout(pollOrder, 2000)
}

function stopPolling() {
  if (pollTimer !== null) window.clearTimeout(pollTimer)
  pollTimer = null
}

async function signOut() {
  stopPolling()
  await logout()
  clearAuthStatus()
  await router.replace('/login')
}

const formatAmount = (cents: number) => (cents / 100).toFixed(2)
const providerName = (value: PaymentProvider) => value === 'wechat' ? '微信支付' : '支付宝'
const statusName = (value: PaymentOrder['status']) => ({
  pending: '等待支付',
  paid: '支付成功',
  closed: '订单已关闭',
  expired: '二维码已过期',
}[value])

onMounted(() => {
  void initializeUpdater()
})
onUnmounted(stopPolling)
</script>

<style scoped>
.account-page { min-height: 100%; display: grid; place-items: center; padding: 30px; overflow-y: auto; }
.account-card { width: min(700px, 100%); padding: 30px; border: 1px solid #e5e5e7; border-radius: 20px; background: #fff; }
header { display: flex; align-items: flex-start; justify-content: space-between; gap: 20px; }
.eyebrow { color: #0066cc; font-size: 12px; font-weight: 700; letter-spacing: .7px; text-transform: uppercase; }
h1 { margin: 8px 0; font-size: 28px; } p { color: #6e6e73; }
.plan-badge { padding: 7px 12px; border-radius: 999px; background: #f2f2f7; color: #6e6e73; font-size: 13px; }
.plan-badge.pro { background: #e3f6e8; color: #187a31; }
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
.providers { display: flex; gap: 8px; margin: 18px 0 12px; }
.provider { flex: 1; padding: 11px; border: 1px solid #d2d2d7; border-radius: 9px; background: #fff; cursor: pointer; }
.provider.active { border-color: #0066cc; color: #0066cc; }
.order { display: flex; align-items: center; gap: 18px; margin-top: 18px; }
.order canvas { width: 150px; height: 150px; padding: 6px; border: 1px solid #e5e5e7; background: #fff; }
.order strong, .order span, .order small { display: block; margin-bottom: 6px; }
.order strong { font-size: 24px; }.order span, .order small { color: #6e6e73; }
.error { color: #b42318; }
footer { display: flex; justify-content: flex-end; gap: 9px; margin-top: 22px; }
</style>
