<template>
  <WizardLayout
    title="连接测量麦克风"
    :current-step="2"
    :total-steps="8"
    :can-proceed="canProceed"
    next-text="继续：记录环境噪声"
    @next="next"
    @back="back"
  >
    <div class="connect-page">
      <div class="method-switch">
        <button
          v-for="method in methods"
          :key="method.id"
          class="method"
          :class="{ active: config.connectionMode === method.id }"
          @click="selectMethod(method.id)"
        >
          <strong>{{ method.name }}</strong>
          <span>{{ method.desc }}</span>
        </button>
      </div>

      <section v-if="config.connectionMode === 'web'" class="panel">
        <div class="qr-shell">
          <canvas ref="qrcodeCanvas" width="240" height="240"></canvas>
        </div>
        <div class="pairing-copy">
          <span class="eyebrow">HTTPS + WebRTC</span>
          <h3>用手机浏览器扫描</h3>
          <p>页面通过 HTTPS 获取麦克风权限；音频建立连接后点对点传输，不经过云端。</p>
          <div class="status" :class="{ connected: phoneConnected, failed: errorMessage }">
            <span class="status-dot"></span>
            <span>{{ statusText }}</span>
          </div>
          <code v-if="serverUrl">{{ serverUrl }}</code>
          <button class="btn btn-secondary compact" @click="createPairing">
            重新生成配对码
          </button>
          <p v-if="errorMessage" class="error" role="alert">{{ errorMessage }}</p>
        </div>
      </section>

      <AudioWaveform
        v-if="config.connectionMode === 'web' && microphoneReady"
        class="waveform-debug"
        title="手机到 Mac 的实时音频"
      />

      <section v-if="config.connectionMode !== 'web'" class="panel unavailable">
        <span class="eyebrow">{{ selectedMethod?.name }}</span>
        <h3>该连接方式正在工程化</h3>
        <p>
          {{ config.connectionMode === 'app'
            ? '原生 App 将复用同一 WebRTC 协议，用于网页受限或硬件连接场景。'
            : 'USB 麦克风需要接入 CPAL 输入与校准文件解析，当前不会模拟成功。' }}
        </p>
      </section>
    </div>
  </WizardLayout>
</template>

<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref } from 'vue'
import { useRouter } from 'vue-router'
import QRCode from 'qrcode'
import AudioWaveform from '../components/AudioWaveform.vue'
import WizardLayout from '../components/WizardLayout.vue'
import { getServerInfo } from '../services/backend'
import { measurementPeer } from '../services/webrtc'
import {
  config,
  phoneConnected,
  serverUrl,
  type ConnectionMode,
} from '../stores/tuning'

const router = useRouter()
const qrcodeCanvas = ref<HTMLCanvasElement | null>(null)
const statusText = ref('正在创建安全配对会话')
const errorMessage = ref('')
const signalingBase = ref('')
const mobilePageBase = ref('')
const microphoneReady = ref(false)
let disposeStatus: (() => void) | null = null
let monitorActive = false

const methods: Array<{ id: ConnectionMode; name: string; desc: string }> = [
  { id: 'web', name: '手机网页', desc: '推荐，无需安装' },
  { id: 'app', name: '手机 App', desc: '硬件连接场景' },
  { id: 'usb', name: 'USB 测量麦', desc: '校准级精度' },
]

const selectedMethod = computed(() => methods.find((method) => method.id === config.connectionMode))
const canProceed = computed(
  () => config.connectionMode === 'web' && phoneConnected.value && microphoneReady.value,
)

async function createPairing() {
  errorMessage.value = ''
  statusText.value = '正在创建安全配对会话'
  phoneConnected.value = false
  microphoneReady.value = false
  monitorActive = false
  try {
    if (!signalingBase.value) {
      const serverInfo = await getServerInfo()
      signalingBase.value = serverInfo.local_api_url
      mobilePageBase.value = serverInfo.secure_mobile_url
    }
    const pairing = await measurementPeer.createPairing(
      signalingBase.value,
      mobilePageBase.value,
    )
    serverUrl.value = pairing.url
    await nextTick()
    if (qrcodeCanvas.value) {
      await QRCode.toCanvas(qrcodeCanvas.value, pairing.url, {
        width: 240,
        margin: 1,
        color: { dark: '#1d1d1f', light: '#ffffff' },
      })
    }
    statusText.value = '等待手机连接'
  } catch (error) {
    errorMessage.value = error instanceof Error ? error.message : String(error)
    statusText.value = '无法创建配对'
  }
}

function selectMethod(method: ConnectionMode) {
  config.connectionMode = method
}

onMounted(async () => {
  disposeStatus = measurementPeer.onStatus((status) => {
    phoneConnected.value = status.connected
    microphoneReady.value = status.microphoneReady
    if (status.microphoneReady && !monitorActive) {
      try {
        measurementPeer.send({ type: 'start-monitor' })
        monitorActive = true
      } catch (error) {
        errorMessage.value = error instanceof Error ? error.message : String(error)
      }
    } else if (!status.connected) {
      monitorActive = false
    }
    statusText.value = status.microphoneReady
      ? `麦克风已就绪 · ${status.sampleRate ?? 0} Hz`
      : status.connected
        ? '已连接，请在手机上允许麦克风'
        : '等待手机连接'
  })
  await createPairing()
})

onUnmounted(() => {
  if (monitorActive) {
    try { measurementPeer.send({ type: 'stop-monitor' }) } catch {}
  }
  disposeStatus?.()
})

const next = () => router.push('/ambient')
const back = () => router.push('/device')
</script>

<style scoped>
.connect-page { width: 680px; max-width: 100%; }
.method-switch {
  display: grid;
  grid-template-columns: repeat(3, 1fr);
  gap: 8px;
  padding: 5px;
  margin-bottom: 18px;
  border-radius: 12px;
  background: #e8e8ed;
}
.method {
  padding: 11px 14px;
  border: 0;
  border-radius: 9px;
  background: transparent;
  color: #1d1d1f;
  cursor: pointer;
}
.method.active { background: white; box-shadow: 0 1px 3px rgba(0,0,0,.08); }
.method strong, .method span { display: block; }
.method strong { margin-bottom: 3px; font-size: 14px; }
.method span { color: #6e6e73; font-size: 12px; }
.panel {
  display: grid;
  grid-template-columns: 272px 1fr;
  gap: 28px;
  padding: 28px;
  border: 1px solid #e5e5e7;
  border-radius: 18px;
  background: #fff;
}
.qr-shell {
  display: grid;
  place-items: center;
  padding: 16px;
  border: 1px solid #ececf0;
  border-radius: 14px;
}
.pairing-copy { display: flex; flex-direction: column; align-items: flex-start; justify-content: center; }
.eyebrow { color: #0066cc; font-size: 12px; font-weight: 600; text-transform: uppercase; letter-spacing: .7px; }
h3 { margin: 8px 0; color: #1d1d1f; font-size: 22px; }
p { color: #6e6e73; line-height: 1.55; }
.status { display: flex; gap: 8px; align-items: center; margin: 18px 0 12px; color: #6e6e73; font-size: 14px; }
.status-dot { width: 9px; height: 9px; border-radius: 50%; background: #ff9f0a; }
.status.connected { color: #187a31; }
.status.connected .status-dot { background: #34c759; }
.status.failed, .error { color: #b42318; }
code { width: 100%; overflow: hidden; padding: 9px 10px; border-radius: 8px; background: #f5f5f7; color: #6e6e73; font-size: 11px; text-overflow: ellipsis; white-space: nowrap; }
.compact { margin-top: 12px; padding: 8px 14px; font-size: 13px; }
.waveform-debug { margin-top: 14px; }
.unavailable { display: block; min-height: 230px; }
@media (max-width: 640px) {
  .panel { grid-template-columns: 1fr; }
  .method-switch { grid-template-columns: 1fr; }
}
</style>
