<template>
  <WizardLayout
    :title="hdmi ? '5.0 扫频 · 连接手机' : '连接测量麦克风'"
    :current-step="hdmi ? 1 : connectStep()"
    :total-steps="hdmi ? 2 : wizardTotalSteps(config.deviceType, config.listeningMode)"
    :can-proceed="canProceed"
    :next-text="hdmi ? '进入 5.0 扫频准备' : isResume ? '继续上次测量' : '继续：记录环境噪声'"
    @next="next"
    @back="back"
  >
    <div class="connect-page">
      <div v-if="!hdmi" class="method-switch">
        <button
          v-for="method in methods"
          :key="method.id"
          type="button"
          class="method"
          :class="{ active: config.connectionMode === method.id }"
          @click="selectMethod(method.id)"
        >
          <strong>{{ method.name }}</strong>
          <span>{{ method.desc }}</span>
        </button>
      </div>

      <div v-if="webMode" class="pairing-mode-switch">
        <button
          type="button"
          :class="{ active: pairingMode === 'cloud' }"
          @click="selectPairingMode('cloud')"
        >
          <strong>公网域名</strong>
          <span>mobile.samluo.top，无需安装证书</span>
        </button>
        <button
          type="button"
          :class="{ active: pairingMode === 'lan' }"
          @click="selectPairingMode('lan')"
        >
          <strong>局域网直连</strong>
          <span>完全本地，首次需信任 CA</span>
        </button>
      </div>

      <template v-if="webMode">
        <section class="panel">
          <div class="qr-shell">
            <canvas ref="qrcodeCanvas" width="240" height="240"></canvas>
          </div>
          <div class="pairing-copy">
            <span class="eyebrow">
              {{
                showingCaQr
                  ? '首次信任本地 CA'
                  : pairingMode === 'cloud'
                    ? 'SAMLUO.TOP + WEBRTC'
                    : 'LAN HTTPS + WEBRTC'
              }}
            </span>
            <h3>{{ showingCaQr ? '先扫描并安装证书' : '用手机浏览器扫描' }}</h3>
            <p>
              {{
                showingCaQr
                  ? '证书只用于本机局域网 HTTPS。安装后需在系统设置中开启完全信任，再返回配对二维码。'
                  : pairingMode === 'cloud'
                    ? '手机页面和一次性配对信令使用自有域名；音频仍通过 WebRTC 点对点传输，不经过云端。'
                    : '页面由电脑内置 HTTPS 服务提供；配对信令和音频都不经过云端。'
              }}
            </p>
            <div
              v-if="!showingCaQr"
              class="status"
              :class="{ connected: phoneConnected, failed: errorMessage }"
            >
              <span class="status-dot"></span>
              <span>{{ statusText }}</span>
            </div>
            <code v-if="activeQrUrl">{{ activeQrUrl }}</code>
            <div class="pairing-actions">
              <button
                v-if="caDownloadUrl"
                type="button"
                class="btn btn-secondary compact"
                @click="toggleCertificateQr"
              >
                {{ showingCaQr ? '返回配对二维码' : '首次使用：安装证书' }}
              </button>
              <button
                v-if="!showingCaQr"
                type="button"
                class="btn btn-secondary compact"
                @click="createPairing"
              >
                重新生成配对码
              </button>
            </div>
            <details v-if="caDownloadUrl" class="certificate-guide">
              <summary>手机证书信任步骤</summary>
              <p>iPhone：安装描述文件后，在“关于本机 > 证书信任设置”开启完全信任。</p>
              <p>Android：在“安全 > 安装证书 > CA 证书”中安装。</p>
            </details>
            <p v-if="errorMessage" class="error" role="alert">{{ errorMessage }}</p>
            <div v-if="!showingCaQr" class="room-scan-status" role="status" aria-live="polite">
              <div class="room-scan-heading">
                <span class="eyebrow">房间扫描</span>
                <button
                  v-if="roomScan"
                  type="button"
                  class="scan-clear"
                  @click="clearCurrentRoomScan"
                >
                  清除
                </button>
              </div>
              <strong>{{ roomScanStatusText }}</strong>
              <p class="room-scan-note">支持 WebXR 的手机可扫描，iPhone 可手动录入摆位。</p>
            </div>
          </div>
        </section>

        <AudioWaveform
          v-if="microphoneReady"
          class="waveform-debug"
          title="手机到电脑的实时音频"
        />
      </template>

      <section v-else-if="config.connectionMode === 'usb'" class="panel usb-panel">
        <div class="usb-heading">
          <div>
            <span class="eyebrow">USB INPUT + CALIBRATION</span>
            <h3>准备 USB 测量麦克风</h3>
            <p>选择系统输入设备，并导入麦克风随附的频响校准文件。</p>
          </div>
          <span class="engineering-status">采集接口准备中</span>
        </div>

        <div class="usb-controls">
          <div class="field">
            <label for="usbInputDevice">音频输入设备</label>
            <div class="input-row">
              <select
                id="usbInputDevice"
                v-model="config.usbInputDeviceId"
                :disabled="loadingInputDevices || !inputDevices.length"
              >
                <option v-if="!inputDevices.length" :value="null">
                  {{ loadingInputDevices ? '正在扫描输入设备…' : '没有检测到输入设备' }}
                </option>
                <option v-for="device in inputDevices" :key="device.id" :value="device.id">
                  {{ device.name }}{{ device.is_default ? '（系统默认）' : '' }}
                </option>
              </select>
              <button
                type="button"
                class="btn btn-secondary refresh-button"
                :disabled="loadingInputDevices"
                @click="loadInputDevices"
              >
                刷新
              </button>
            </div>
            <small v-if="selectedInputDevice">
              {{ selectedInputDevice.channels }} 声道 · {{ formatSampleRate(selectedInputDevice.sample_rate) }}
            </small>
          </div>

          <div class="field">
            <label for="calibrationFile">麦克风校准文件</label>
            <input
              id="calibrationFile"
              ref="calibrationFileInput"
              class="visually-hidden"
              type="file"
              accept=".cal,.txt,.csv,text/plain,text/csv"
              @change="importCalibrationFile"
            />
            <label
              for="calibrationFile"
              class="file-picker"
              :class="{ disabled: importingCalibration }"
            >
              <strong>{{ importingCalibration ? '正在解析…' : '选择校准文件' }}</strong>
              <span>支持 .cal、.txt、.csv，最大 2 MB</span>
            </label>
          </div>
        </div>

        <div v-if="usbMicrophoneCalibration" class="calibration-summary">
          <div>
            <span>校准文件已导入</span>
            <strong>{{ usbMicrophoneCalibration.file_name }}</strong>
          </div>
          <dl>
            <div>
              <dt>频率范围</dt>
              <dd>
                {{ formatFrequency(usbMicrophoneCalibration.min_frequency_hz) }}
                –
                {{ formatFrequency(usbMicrophoneCalibration.max_frequency_hz) }}
              </dd>
            </div>
            <div>
              <dt>校准点</dt>
              <dd>{{ usbMicrophoneCalibration.points.length }}</dd>
            </div>
            <div>
              <dt>修正范围</dt>
              <dd>
                {{ formatSignedDb(usbMicrophoneCalibration.min_gain_db) }}
                –
                {{ formatSignedDb(usbMicrophoneCalibration.max_gain_db) }}
              </dd>
            </div>
          </dl>
          <button type="button" class="remove-calibration" @click="removeCalibration">
            移除
          </button>
        </div>

        <p v-if="inputDeviceError || calibrationError" class="error" role="alert">
          {{ calibrationError || inputDeviceError }}
        </p>
        <p class="usb-boundary">
          设备枚举、文件校验和频响修正接口已可用；实时 CPAL 采集接入前不会开放下一步。
        </p>
      </section>

      <section v-else class="panel unavailable">
        <span class="eyebrow">{{ selectedMethod?.name }}</span>
        <h3>该连接方式正在工程化</h3>
        <p>原生 App 将复用同一 WebRTC 协议，用于网页受限或硬件连接场景。</p>
      </section>
    </div>
  </WizardLayout>
</template>

<script setup lang="ts">
import { useLocalControl } from '../services/localControl'
import { computed, nextTick, onMounted, onUnmounted, ref } from 'vue'
import { onBeforeRouteLeave, useRoute, useRouter } from 'vue-router'
import QRCode from 'qrcode'
import AudioWaveform from '../components/AudioWaveform.vue'
import WizardLayout from '../components/WizardLayout.vue'
import { layoutForDeviceType, type SpeakerLayoutId } from '../models/speakerLayouts'
import { connectStep, wizardTotalSteps } from '../models/workflow'
import {
  acceptPairedAuth,
  getAuthClientConfig,
  getInputDevices,
  getServerInfo,
  importMicrophoneCalibration,
  startGuestSession,
  type AudioInputDevice,
  type ServerInfo,
} from '../services/backend'
import {
  measurementPeer,
  type PairedAuthRequest,
} from '../services/webrtc'
import {
  authStatus,
  hasMeasurementAccess,
  setAuthStatus,
} from '../stores/account'
import {
  config,
  measurementSession,
  phoneConnected,
  serverUrl,
  restoreMeasurementSession,
  type ConnectionMode,
  usbMicrophoneCalibration,
} from '../stores/tuning'
import {
  clearRoomScan,
  getRoomScan,
  setRoomScan,
  type RoomScan,
} from '../stores/roomScan'
import { workspaceOutput } from '../stores/speakerScene'

const router = useRouter()
const route = useRoute()
const hdmi = typeof route.query.hdmi === 'string' ? route.query.hdmi : ''
const webMode = computed(() => !!hdmi || config.connectionMode === 'web')
const qrcodeCanvas = ref<HTMLCanvasElement | null>(null)
const statusText = ref('正在创建安全配对会话')
const errorMessage = ref('')
const signalingBase = ref('')
const mobilePageBase = ref('')
const caDownloadUrl = ref('')
const showingCaQr = ref(false)
const microphoneReady = ref(false)
const inputDevices = ref<AudioInputDevice[]>([])
const inputDeviceError = ref('')
const calibrationError = ref('')
const pairingMode = ref<'cloud' | 'lan'>(hdmi ? 'lan' : 'cloud')
const pairingServerInfo = ref<ServerInfo | null>(null)
const loadingInputDevices = ref(false)
const importingCalibration = ref(false)
const calibrationFileInput = ref<HTMLInputElement | null>(null)
let disposeStatus: (() => void) | null = null
let disposeAuthRequest: (() => void) | null = null
let disposeRoomScan: (() => void) | null = null
let monitorActive = false
let authSyncBusy = false
let authApiUrl: string | null = null

const methods: Array<{ id: ConnectionMode; name: string; desc: string }> = [
  { id: 'web', name: '手机网页', desc: '推荐，无需安装' },
  { id: 'app', name: '手机 App', desc: '硬件连接场景' },
  { id: 'usb', name: 'USB 测量麦', desc: '校准级精度' },
]

const selectedMethod = computed(() => methods.find((method) => method.id === config.connectionMode))
const selectedInputDevice = computed(
  () => inputDevices.value.find((device) => device.id === config.usbInputDeviceId) ?? null,
)
const currentOutputId = computed(
  () => hdmi || config.outputDeviceId || workspaceOutput.value || '',
)
const currentLayout = computed<SpeakerLayoutId>(
  () => (hdmi ? '5.0' : layoutForDeviceType(config.deviceType)),
)
const roomScan = computed(() => (
  currentOutputId.value
    ? getRoomScan(currentOutputId.value, currentLayout.value)
    : null
))
const roomScanStatusText = computed(() => {
  if (!currentOutputId.value) return '缺少输出设备，无法保存房间扫描'
  if (roomScan.value) {
    return `已接收 ${roomScan.value.speakers.length} 个音箱${phoneConnected.value ? '' : '（已保存）'}`
  }
  if (!phoneConnected.value) return '等待手机连接后接收房间扫描'
  return '扫描配置已发送，等待手机返回数据'
})
const canProceed = computed(
  () => (
    webMode.value
    && phoneConnected.value
    && microphoneReady.value
    && hasMeasurementAccess.value
  ),
)
const activeQrUrl = computed(() => (
  showingCaQr.value ? caDownloadUrl.value : serverUrl.value
))
const isResume = computed(() => route.query.resume === '1' && !!measurementSession.value)

function handleRoomScan(scan: RoomScan) {
  const outputId = currentOutputId.value
  if (!outputId || scan.layout !== currentLayout.value) return
  setRoomScan(outputId, scan.layout, scan)
}

function clearCurrentRoomScan() {
  if (!currentOutputId.value) return
  clearRoomScan(currentOutputId.value, currentLayout.value)
}

async function createPairing() {
  errorMessage.value = ''
  statusText.value = '正在创建安全配对会话'
  phoneConnected.value = false
  microphoneReady.value = false
  monitorActive = false
  try {
    if (!pairingServerInfo.value) {
      pairingServerInfo.value = await getServerInfo()
    }
    const info = pairingServerInfo.value
    if (pairingMode.value === 'cloud') {
      signalingBase.value = info.cloud_api_url
      mobilePageBase.value = info.cloud_mobile_url
      caDownloadUrl.value = ''
    } else {
      if (!info.local_api_url || !info.secure_mobile_url) {
        throw new Error(info.local_error || '电脑未能启动局域网配对服务')
      }
      signalingBase.value = info.local_api_url
      mobilePageBase.value = info.secure_mobile_url
      caDownloadUrl.value = info.local_ca_url || ''
    }
    const pairing = await measurementPeer.createPairing(
      signalingBase.value,
      mobilePageBase.value,
    )
    measurementPeer.publishScanConfig(currentLayout.value)
    serverUrl.value = pairing.url
    showingCaQr.value = false
    await nextTick()
    await renderQr(pairing.url)
    statusText.value = '等待手机连接'
  } catch (error) {
    errorMessage.value = error instanceof Error ? error.message : String(error)
    statusText.value = '无法创建配对'
  }
}

async function selectPairingMode(mode: 'cloud' | 'lan') {
  if (pairingMode.value === mode) return
  pairingMode.value = mode
  showingCaQr.value = false
  signalingBase.value = ''
  mobilePageBase.value = ''
  caDownloadUrl.value = ''
  measurementPeer.close()
  await createPairing()
}

async function toggleCertificateQr() {
  if (!caDownloadUrl.value || !serverUrl.value) return
  showingCaQr.value = !showingCaQr.value
  await nextTick()
  await renderQr(activeQrUrl.value)
}

async function renderQr(value: string) {
  if (!qrcodeCanvas.value || !value) return
  await QRCode.toCanvas(qrcodeCanvas.value, value, {
    width: 240,
    margin: 1,
    color: { dark: '#1d1d1f', light: '#ffffff' },
  })
}

async function selectMethod(method: ConnectionMode) {
  if (config.connectionMode === method) return
  if (config.connectionMode === 'web' && method !== 'web') {
    if (monitorActive) {
      try { measurementPeer.send({ type: 'stop-monitor' }) } catch {}
    }
    monitorActive = false
    measurementPeer.close()
  }
  config.connectionMode = method
  if (method === 'web') {
    await nextTick()
    await createPairing()
  } else if (method === 'usb' && !inputDevices.value.length) {
    await loadInputDevices()
  }
}

async function loadInputDevices() {
  loadingInputDevices.value = true
  inputDeviceError.value = ''
  try {
    inputDevices.value = await getInputDevices()
    if (!inputDevices.value.length) throw new Error('没有检测到可用的音频输入设备')
    if (!inputDevices.value.some((device) => device.id === config.usbInputDeviceId)) {
      config.usbInputDeviceId = (
        inputDevices.value.find((device) => device.is_default)
        ?? inputDevices.value[0]
      ).id
    }
  } catch (error) {
    inputDeviceError.value = error instanceof Error ? error.message : String(error)
  } finally {
    loadingInputDevices.value = false
  }
}

async function importCalibrationFile(event: Event) {
  const input = event.target as HTMLInputElement
  const file = input.files?.[0]
  if (!file) return
  calibrationError.value = ''
  importingCalibration.value = true
  try {
    if (file.size > 2 * 1024 * 1024) throw new Error('校准文件不能超过 2 MB')
    usbMicrophoneCalibration.value = await importMicrophoneCalibration(
      file.name,
      await file.text(),
    )
  } catch (error) {
    calibrationError.value = error instanceof Error ? error.message : String(error)
  } finally {
    importingCalibration.value = false
    input.value = ''
  }
}

function removeCalibration() {
  usbMicrophoneCalibration.value = null
  calibrationError.value = ''
  if (calibrationFileInput.value) calibrationFileInput.value.value = ''
}

function publishAuthContext(error = '') {
  measurementPeer.publishAuthContext({
    apiUrl: authApiUrl,
    signedIn: authStatus.value.signed_in,
    isGuest: authStatus.value.is_guest,
    displayName: authStatus.value.display_name || authStatus.value.email,
    plan: authStatus.value.plan,
    message: authStatus.value.message,
    ...(error ? { error } : {}),
  })
}

async function handlePairedAuth(request: PairedAuthRequest) {
  if (authSyncBusy) return
  authSyncBusy = true
  try {
    const status = request.type === 'paired-auth'
      ? await acceptPairedAuth(request.accessToken, request.licenseToken)
      : await startGuestSession()
    setAuthStatus(status)
    if (status.signed_in) await restoreMeasurementSession()
    publishAuthContext()
  } catch (error) {
    publishAuthContext(error instanceof Error ? error.message : String(error))
  } finally {
    authSyncBusy = false
  }
}

onMounted(async () => {
  try {
    authApiUrl = (await getAuthClientConfig()).api_url
  } catch (error) {
    errorMessage.value = error instanceof Error ? error.message : String(error)
  }
  disposeAuthRequest = measurementPeer.onPairedAuthRequest((request) => {
    void handlePairedAuth(request)
  })
  disposeRoomScan = measurementPeer.onRoomScan(handleRoomScan)
  disposeStatus = measurementPeer.onStatus((status) => {
    phoneConnected.value = status.connected
    microphoneReady.value = status.microphoneReady
    if (status.connected) publishAuthContext()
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
  await Promise.all([
    webMode.value ? createPairing() : Promise.resolve(),
    hdmi ? Promise.resolve() : loadInputDevices(),
  ])
})

onBeforeRouteLeave((to) => {
  measurementPeer.cancelScanConfig()
  if (hdmi && to.path !== '/hdmi-50') measurementPeer.close()
})

onUnmounted(() => {
  measurementPeer.cancelScanConfig()
  if (monitorActive) {
    try { measurementPeer.send({ type: 'stop-monitor' }) } catch {}
  }
  disposeStatus?.()
  disposeAuthRequest?.()
  disposeRoomScan?.()
})

const next = () => router.push(hdmi ? { path: '/hdmi-50', query: { hdmi } } : isResume.value ? '/measure' : '/ambient')
const back = () => router.push(hdmi ? '/' : '/channels')
const formatSampleRate = (sampleRate: number) => (
  sampleRate % 1000 === 0
    ? `${sampleRate / 1000} kHz`
    : `${(sampleRate / 1000).toFixed(1)} kHz`
)
const formatFrequency = (frequency: number) => (
  frequency >= 1000
    ? `${Number((frequency / 1000).toFixed(1))} kHz`
    : `${Number(frequency.toFixed(1))} Hz`
)
const formatSignedDb = (value: number) => `${value > 0 ? '+' : ''}${value.toFixed(1)} dB`

if (hdmi) useLocalControl({
  'measure.status': () => ({ connected: phoneConnected.value, microphone_ready: microphoneReady.value, can_prepare: canProceed.value, error: errorMessage.value }),
  'measure.prepare': async ({ position }) => {
    if (!canProceed.value) throw new Error('请先用手机扫码并允许麦克风')
    const failure = await router.push({ path: '/hdmi-50', query: { hdmi, position } })
    if (failure || router.currentRoute.value.path !== '/hdmi-50') throw new Error('无法进入测量页面')
    return { position, prepared: true, requires_confirmation: true }
  },
})
</script>

<style scoped>
.connect-page { width: 680px; max-width: 100%; overflow-x: clip; }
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
.pairing-mode-switch { display: grid; grid-template-columns: 1fr 1fr; gap: 7px; margin-bottom: 12px; }
.pairing-mode-switch button { padding: 9px 11px; border: 1px solid #d2d2d7; border-radius: 9px; background: #fff; color: #1d1d1f; text-align: left; cursor: pointer; }
.pairing-mode-switch button.active { border-color: #0066cc; background: #f2f8ff; }
.pairing-mode-switch strong, .pairing-mode-switch span { display: block; }
.pairing-mode-switch strong { font-size: 12px; }
.pairing-mode-switch span { margin-top: 3px; color: #6e6e73; font-size: 9px; }
.panel {
  display: grid;
  grid-template-columns: 272px 1fr;
  gap: 28px;
  padding: 28px;
  border: 1px solid #e5e5e7;
  border-radius: 18px;
  background: #fff;
}
.panel > * { min-width: 0; }
.qr-shell {
  display: grid;
  place-items: center;
  padding: 16px;
  border: 1px solid #ececf0;
  border-radius: 14px;
}
.qr-shell canvas { width: min(240px, 100%); height: auto; }
.pairing-copy { min-width: 0; display: flex; flex-direction: column; align-items: flex-start; justify-content: center; }
.eyebrow { color: #0066cc; font-size: 12px; font-weight: 600; text-transform: uppercase; letter-spacing: .7px; }
h3 { margin: 8px 0; color: #1d1d1f; font-size: 22px; }
p { max-width: 100%; color: #6e6e73; line-height: 1.55; overflow-wrap: anywhere; }
.status { display: flex; gap: 8px; align-items: center; margin: 18px 0 12px; color: #6e6e73; font-size: 14px; }
.status-dot { width: 9px; height: 9px; border-radius: 50%; background: #ff9f0a; }
.status.connected { color: #187a31; }
.status.connected .status-dot { background: #34c759; }
.status.failed, .error { color: #b42318; }
code { display: block; width: 100%; padding: 9px 10px; border-radius: 8px; background: #f5f5f7; color: #6e6e73; font-size: 11px; line-height: 1.45; overflow-wrap: anywhere; word-break: break-word; white-space: normal; }
.compact { margin-top: 12px; padding: 8px 14px; font-size: 13px; }
.pairing-actions { display: flex; flex-wrap: wrap; gap: 7px; }
.certificate-guide { width: 100%; margin-top: 10px; color: #6e6e73; font-size: 11px; }
.certificate-guide summary { color: #0066cc; cursor: pointer; font-weight: 600; }
.certificate-guide p { margin: 5px 0 0; font-size: 10px; }
.room-scan-status { width: 100%; margin-top: 14px; padding-top: 12px; border-top: 1px solid #ececf0; }
.room-scan-heading { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
.room-scan-status strong { display: block; margin-top: 5px; color: #1d1d1f; font-size: 13px; overflow-wrap: anywhere; }
.room-scan-note { margin: 5px 0 0; color: #6e6e73; font-size: 10px; line-height: 1.5; }
.scan-clear { padding: 3px 7px; border: 1px solid #d2d2d7; border-radius: 0; background: #fff; color: #1d1d1f; cursor: pointer; font-size: 10px; }
.scan-clear:hover { border-color: #0066cc; color: #0066cc; }
.waveform-debug { margin-top: 14px; }
.unavailable { display: block; min-height: 230px; }
.usb-panel { display: block; padding: 24px; }
.usb-heading { display: flex; align-items: flex-start; justify-content: space-between; gap: 20px; }
.usb-heading h3 { margin-bottom: 4px; }
.usb-heading p { margin: 0; }
.engineering-status { flex: 0 0 auto; padding: 6px 9px; border-radius: 999px; background: #fff3d8; color: #8a5200; font-size: 11px; font-weight: 600; }
.usb-controls { display: grid; grid-template-columns: 1fr 1fr; gap: 14px; margin-top: 22px; }
.field { min-width: 0; }
.field > label:first-child { display: block; margin-bottom: 7px; color: #1d1d1f; font-size: 13px; font-weight: 600; }
.field small { display: block; margin-top: 6px; color: #6e6e73; font-size: 11px; }
.input-row { display: grid; grid-template-columns: minmax(0, 1fr) auto; gap: 7px; }
.input-row select { width: 100%; min-width: 0; }
.refresh-button { min-height: 38px; padding: 7px 12px; border-radius: 9px; font-size: 12px; }
.visually-hidden { position: absolute; width: 1px; height: 1px; margin: -1px; overflow: hidden; clip: rect(0, 0, 0, 0); white-space: nowrap; }
.visually-hidden:focus-visible + .file-picker { outline: 2px solid #0071e3; outline-offset: 2px; }
.file-picker { display: grid; gap: 3px; min-height: 38px; padding: 8px 11px; border: 1px dashed #a7a7ab; border-radius: 9px; background: #fafafa; cursor: pointer; transition: border-color .2s ease, background-color .2s ease; }
.file-picker:hover { border-color: #0066cc; background: #f2f8ff; }
.file-picker.disabled { cursor: wait; opacity: .58; pointer-events: none; }
.file-picker strong { color: #0066cc; font-size: 12px; }
.file-picker span { color: #6e6e73; font-size: 10px; }
.calibration-summary { position: relative; margin-top: 14px; padding: 13px 44px 13px 14px; border: 1px solid #b8dfc1; border-radius: 11px; background: #f3fbf5; }
.calibration-summary > div > span, .calibration-summary > div > strong { display: block; }
.calibration-summary > div > span { color: #187a31; font-size: 10px; font-weight: 700; }
.calibration-summary > div > strong { margin-top: 2px; color: #1d1d1f; font-size: 13px; overflow-wrap: anywhere; }
.calibration-summary dl { display: grid; grid-template-columns: repeat(3, 1fr); gap: 8px; margin: 11px 0 0; }
.calibration-summary dl div { min-width: 0; }
.calibration-summary dt { color: #6e6e73; font-size: 9px; }
.calibration-summary dd { margin: 3px 0 0; color: #1d1d1f; font-size: 11px; font-variant-numeric: tabular-nums; }
.remove-calibration { position: absolute; top: 10px; right: 10px; padding: 4px; border: 0; background: transparent; color: #6e6e73; cursor: pointer; font-size: 11px; }
.remove-calibration:hover { color: #b42318; }
.usb-panel > .error { margin: 12px 0 0; font-size: 12px; }
.usb-boundary { margin: 14px 0 0; padding-top: 12px; border-top: 1px solid #ececf0; font-size: 11px; }
@container (max-width: 640px) {
  .panel { grid-template-columns: minmax(0, 1fr); padding: 14px; gap: 12px; }
  .method-switch, .pairing-mode-switch { grid-template-columns: 1fr; }
  .usb-controls, .calibration-summary dl { grid-template-columns: 1fr; }
  .usb-heading { display: block; }
  .engineering-status { display: inline-block; margin-top: 10px; }
}
</style>
