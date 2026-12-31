<template>
  <WizardLayout
    class="connect-wizard"
    variant="device-first"
    :title="hdmi ? '独立诊断 · HDMI 5.0' : isResume ? '恢复测量 · 重新连接' : '新建测量'"
    :current-step="hdmi ? 1 : isResume ? measurementStep(config.deviceType, config.listeningMode) : connectStep()"
    :show-progress="!hdmi"
    :back-label="isResume || hdmi ? '返回首页' : undefined"
    :total-steps="hdmi ? 2 : wizardTotalSteps(config.deviceType, config.listeningMode)"
    :can-proceed="canProceed"
    :next-text="hdmi ? '进入 5.0 扫频准备' : isResume ? '继续上次测量' : '下一步'"
    @next="next"
    @back="back"
  >
    <template #footer-leading>
      <span
        class="connect-status"
        :class="connectStatusClass"
        role="status"
        aria-live="polite"
      >
        <svg
          class="connect-status-icon"
          viewBox="0 0 18 18"
          aria-hidden="true"
          focusable="false"
        >
          <g v-if="connectStatusClass === 'is-ready'">
            <circle cx="9" cy="9" r="8.5" fill="currentColor" />
            <path
              d="m5.2 9.3 2.5 2.5 5.1-5.3"
              fill="none"
              stroke="#fff"
              stroke-width="1.9"
              stroke-linecap="round"
              stroke-linejoin="round"
            />
          </g>
          <circle v-else cx="9" cy="9" r="4.5" fill="currentColor" />
        </svg>
        <span>{{ connectStatusLabel }}</span>
      </span>
    </template>

    <div class="connect-page" :class="{ 'is-paired': showReady }">
      <header class="connect-intro">
        <h1>{{ hdmi ? '连接手机 · 5.0 扫频' : '连接测量麦克风' }}</h1>

        <div v-if="!hdmi" class="method-switch" role="tablist" aria-label="手机或麦克风连接方式">
          <button
            v-for="method in methods"
            :key="method.id"
            type="button"
            role="tab"
            class="method"
            :aria-selected="config.connectionMode === method.id"
            :class="{ active: config.connectionMode === method.id }"
            @click="selectMethod(method.id)"
          >
            <strong>{{ method.name }}</strong>
          </button>
        </div>

      </header>

      <template v-if="webMode">
        <section v-if="showReady" class="paired-panel" aria-live="polite">
          <div class="paired-waveform">
            <AudioWaveform
              pairing
              :connection-label="connectionLabel"
              @level="handleWaveformLevel"
            />
          </div>

          <aside class="placement-guide">
            <svg viewBox="0 0 144 224" aria-hidden="true" focusable="false">
              <ellipse
                cx="58"
                cy="216.5"
                rx="31.5"
                ry="4.8"
                fill="#c8d9f7"
                stroke="none"
                opacity="0.82"
              />
              <g stroke-width="2.05">
                <path d="M93.5 12.5c3.5-3.8 7.5-4.4 14.5-4 14 1 24 6.5 28 16" />
                <path d="M97.5 21.5c2.5-3 5.5-3.2 10.5-3 9 .8 17 4.8 19.5 13" />
                <path d="M101.5 31.5c2.5-2 5.5-2.3 8.5-1.8 4 1 8 4 9 7.8" />
              </g>
              <g stroke-width="2.4">
                <path d="M57 46.2c2-1 4-1.1 7-1.1h32c5.2 0 8.1 3.4 7 9-3 26-11 62-19 81-2 5-5 5.8-9 5.8H36c-5.5 0-8.1-3-7-8.3l20-78.5c1-4.5 3.8-7.2 8-7.9Z" />
                <path d="M98 50c-3 31-9 65-18 86" />
                <path d="M68 51h16" stroke-width="3.4" />
                <path d="M35 113.5c-4.5.3-7 2.5-8 7.5l-4.5 15c-1.2 4.8 1.5 8 6 8h60c4 0 6-2.5 5.5-7.5l1.4-14.5c.6-4.5-1.4-7.2-6.4-6.5" />
                <path d="M53 144v6.2M61 144v6.2" />
                <rect x="47" y="150.3" width="19" height="14" rx="4.5" />
                <path d="M49 165c-9 15-21 34-32.5 48-2.7 4-.3 7 4 6 4.3-1 10.5-15 20.5-31 7-12 11.8-19 13.5-22Z" />
                <path d="M53 164v45.5c0 4.5 8 4.5 8 0V164" />
                <path d="M65.5 165c9 15 21 34 32.5 48 2.7 4 .3 7-4 6-4.3-1-10.5-15-20.5-31-7-12-11.8-19-14-22Z" />
              </g>
            </svg>
            <h2>将手机放在听音位</h2>
            <p class="placement-line">麦克风与耳朵同高，避免遮挡。</p>
            <p>保持手机页面打开。</p>
            <button
              type="button"
              class="link-action repair-action"
              :disabled="creatingPairing"
              @click="restartPairing"
            >
              重新配对
            </button>
          </aside>
        </section>

        <section v-else class="pairing-panel">
          <div class="qr-column">
            <div class="qr-card" :class="{ loading: creatingPairing || !serverUrl }">
              <canvas
                ref="qrcodeCanvas"
                width="600"
                height="600"
                role="img"
                :aria-label="showingCaQr ? '本地证书下载二维码' : '手机配对二维码'"
              ></canvas>
              <span v-if="creatingPairing || !serverUrl" class="qr-placeholder">
                {{ creatingPairing ? '正在生成…' : '暂未生成' }}
              </span>
            </div>
            <button
              v-if="!showingCaQr"
              type="button"
              class="refresh-action"
              :disabled="creatingPairing"
              @click="refreshPairing"
            >
              <svg viewBox="0 0 24 24" aria-hidden="true" focusable="false">
                <path d="M19.8 8.4A8.2 8.2 0 1 0 19 16.1" />
                <path d="M19.8 4.2v5.3h-5.3" />
              </svg>
              <span>刷新配对码</span>
            </button>
            <span v-else class="qr-caption">本地 CA 下载</span>
          </div>

          <div class="guide-column">
            <label
              v-if="!phoneConnected"
              class="connection-field"
              for="pairingModeSelect"
            >
              <span>连接方式</span>
              <span class="pairing-select-wrap">
                <select
                  id="pairingModeSelect"
                  :value="pairingMode"
                  aria-label="配对连接方式"
                  @change="handlePairingModeChange"
                >
                  <option value="lan">局域网直连</option>
                  <option value="cloud">公网域名</option>
                </select>
              </span>
            </label>
            <h2 v-if="showingCaQr">用手机扫描并安装证书</h2>

            <ol v-if="!showingCaQr" class="guide-steps">
              <li>
                <span class="step-index">1</span>
                <p>用手机相机扫描左侧二维码</p>
              </li>
              <li>
                <span class="step-index">2</span>
                <p>在浏览器中允许使用麦克风</p>
              </li>
              <li>
                <span class="step-index">3</span>
                <p>将手机放在听音位</p>
              </li>
              <li>
                <span class="step-icon" aria-hidden="true">
                  <svg viewBox="0 0 24 24" focusable="false">
                    <path d="M7.25 10.5V7.25a4.75 4.75 0 0 1 9.5 0v3.25" />
                    <rect x="3" y="10.5" width="18" height="11" rx="3.2" />
                  </svg>
                </span>
                <p class="direct-note">音频由手机直传电脑</p>
              </li>
            </ol>

            <template v-else>
              <p class="certificate-note">
                证书仅用于本机局域网 HTTPS，安装后需在系统设置中开启完全信任。
              </p>
              <ol class="guide-steps certificate-steps">
                <li>
                  <span class="step-index">1</span>
                  <p>用手机相机扫描左侧二维码，安装描述文件</p>
                </li>
                <li>
                  <span class="step-index">2</span>
                  <p>iPhone 在“关于本机 &gt; 证书信任设置”开启完全信任</p>
                </li>
                <li>
                  <span class="step-index">3</span>
                  <p>Android 在“安全 &gt; 安装证书 &gt; CA 证书”中安装</p>
                </li>
              </ol>
            </template>

            <div v-if="caDownloadUrl" class="certificate-actions">
              <button type="button" class="link-action" @click="toggleCertificateQr">
                {{ showingCaQr ? '返回配对二维码' : '首次使用：安装证书' }}
              </button>
              <details class="certificate-guide">
                <summary>如何开启证书信任</summary>
                <p>安装后在系统证书设置中开启完全信任，再返回配对二维码。</p>
              </details>
            </div>

            <p v-if="errorMessage" class="error" role="alert">{{ errorMessage }}</p>
          </div>
        </section>

        <div
          class="room-scan-row"
          :class="{ 'has-warning': !currentOutputId }"
          role="status"
          aria-live="polite"
        >
          <span class="room-scan-icon" aria-hidden="true">
            <svg viewBox="0 0 24 24" focusable="false">
              <path d="m12 2.5 8.5 4.5v10L12 21.5 3.5 17V7L12 2.5Z" />
              <path d="M3.5 7 12 12l8.5-5M12 12v9.5" />
            </svg>
          </span>
          <div class="room-scan-copy">
            <strong>房间扫描（可选）</strong>
            <span>{{ showReady ? '可在手机上扫描或手动录入摆位' : '连接后可在手机上设置' }}</span>
            <small v-if="roomScan || !currentOutputId">{{ roomScanStatusText }}</small>
          </div>
          <button
            v-if="roomScan"
            type="button"
            class="scan-clear"
            @click="clearCurrentRoomScan"
          >
            清除
          </button>
        </div>
      </template>

      <section v-else-if="config.connectionMode === 'usb'" class="usb-panel">
        <div class="usb-heading">
          <div>
            <h2>USB 测量麦克风</h2>
            <p>选择输入设备，并导入随附的校准文件。</p>
          </div>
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
                  {{ loadingInputDevices ? '正在查找输入设备…' : '未检测到输入设备' }}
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
              {{ formatChannels(selectedInputDevice.channels) }} ·
              {{ formatSampleRate(selectedInputDevice.sample_rate) }}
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
              <span>.cal、.txt 或 .csv，最大 2 MB</span>
            </label>
          </div>
        </div>

        <div v-if="usbMicrophoneCalibration" class="calibration-summary">
          <div class="calibration-file">
            <div>
              <span>已导入校准文件</span>
              <strong>{{ usbMicrophoneCalibration.file_name || '—' }}</strong>
            </div>
            <button type="button" class="remove-calibration" @click="removeCalibration">
              移除
            </button>
          </div>
          <dl>
            <div>
              <dt>频率范围</dt>
              <dd>{{ formatFrequencyRange(
                usbMicrophoneCalibration.min_frequency_hz,
                usbMicrophoneCalibration.max_frequency_hz,
              ) }}</dd>
            </div>
            <div>
              <dt>校准点</dt>
              <dd>{{ formatCount(usbMicrophoneCalibration.points.length) }}</dd>
            </div>
            <div>
              <dt>修正范围</dt>
              <dd>{{ formatSignedDbRange(
                usbMicrophoneCalibration.min_gain_db,
                usbMicrophoneCalibration.max_gain_db,
              ) }}</dd>
            </div>
          </dl>
        </div>

        <p v-if="inputDeviceError || calibrationError" class="error" role="alert">
          {{ calibrationError || inputDeviceError }}
        </p>
        <p class="usb-boundary">
          当前版本可准备输入设备与校准文件，USB 实时采集接入后才能继续。
        </p>
      </section>

      <section v-else class="unavailable">
        <h2>{{ selectedMethod?.name }}暂未开放</h2>
        <p>请先使用手机网页连接测量麦克风。</p>
      </section>
    </div>
  </WizardLayout>
</template>

<script setup lang="ts">
import { useLocalControl } from '../services/localControl'
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue'
import { onBeforeRouteLeave, useRoute, useRouter } from 'vue-router'
import QRCode from 'qrcode'
import AudioWaveform from '../components/AudioWaveform.vue'
import WizardLayout from '../components/WizardLayout.vue'
import { layoutForDeviceType, type SpeakerLayoutId } from '../models/speakerLayouts'
import { connectStep, measurementStep, wizardTotalSteps } from '../models/workflow'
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
  type AudioFrame,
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

interface SignalLevel {
  rmsDb: number
  peakDb: number
  sampleRate: number
  receivedAt: number
}

interface PairingJob {
  revision: number
  clearError: boolean
}

type PairingMode = 'cloud' | 'lan'

const AUDIO_FRESH_MS = 1_800
const AUDIO_START_TIMEOUT_MS = 12_000
const AUDIO_LOST_TIMEOUT_MS = 3_000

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
const audioReceived = ref(false)
const lastAudioAt = ref(0)
const freshnessClock = ref(Date.now())
const creatingPairing = ref(false)
const inputDevices = ref<AudioInputDevice[]>([])
const inputDeviceError = ref('')
const calibrationError = ref('')
const pairingMode = ref<PairingMode>('lan')
const pairingServerInfo = ref<ServerInfo | null>(null)
const loadingInputDevices = ref(false)
const importingCalibration = ref(false)
const calibrationFileInput = ref<HTMLInputElement | null>(null)
let disposeStatus: (() => void) | null = null
let disposeAudio: (() => void) | null = null
let disposeAuthRequest: (() => void) | null = null
let disposeRoomScan: (() => void) | null = null
let monitorActive = false
let authSyncBusy = false
let authApiUrl: string | null = null
let pairingRevision = 0
let pendingPairing: PairingJob | null = null
let connectionTimeout = 0
let freshnessTimer = 0
let suppressDisconnect = false
let peerWasConnected = false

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
const showReady = computed(
  () => webMode.value
    && phoneConnected.value
    && microphoneReady.value
    && audioFresh.value,
)
const audioFresh = computed(
  () => audioReceived.value
    && freshnessClock.value - lastAudioAt.value <= AUDIO_FRESH_MS,
)
const canProceed = computed(
  () => showReady.value && hasMeasurementAccess.value,
)
const canMonitorAudio = computed(
  () => webMode.value
    && phoneConnected.value
    && microphoneReady.value
    && hasMeasurementAccess.value,
)
const connectionLabel = computed(() => (
  pairingMode.value === 'cloud' ? '公网域名' : '局域网直连'
))
const connectStatusLabel = computed(() => {
  if (!webMode.value) {
    return config.connectionMode === 'usb' ? '正在准备 USB 输入' : '当前连接方式尚未开放'
  }
  if (showReady.value) return '麦克风已就绪'
  return statusText.value
})
const connectStatusClass = computed(() => {
  if (showReady.value) return 'is-ready'
  if (!webMode.value) return 'is-waiting'
  return statusText.value === '无法创建配对' ? 'is-error' : 'is-waiting'
})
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

function clearConnectionTimeout() {
  if (!connectionTimeout) return
  window.clearTimeout(connectionTimeout)
  connectionTimeout = 0
}

function resetPairedState() {
  clearConnectionTimeout()
  phoneConnected.value = false
  microphoneReady.value = false
  audioReceived.value = false
  lastAudioAt.value = 0
  freshnessClock.value = Date.now()
  monitorActive = false
  peerWasConnected = false
}

function stopMonitor() {
  if (!monitorActive) return
  try {
    measurementPeer.send({ type: 'stop-monitor' })
  } catch {}
  monitorActive = false
}

function closeActivePeer() {
  stopMonitor()
  suppressDisconnect = true
  try {
    measurementPeer.close()
  } finally {
    suppressDisconnect = false
  }
}

function createPairing(options: { clearError?: boolean } = {}) {
  const job: PairingJob = {
    revision: ++pairingRevision,
    clearError: options.clearError !== false,
  }
  pendingPairing = job
  if (job.clearError) errorMessage.value = ''
  resetPairedState()
  showingCaQr.value = false
  serverUrl.value = ''
  statusText.value = '正在创建安全配对会话'
  freshnessClock.value = Date.now()
  if (!creatingPairing.value) void drainPairingQueue()
}

async function drainPairingQueue() {
  if (creatingPairing.value) return
  creatingPairing.value = true
  try {
    while (pendingPairing) {
      const job = pendingPairing
      pendingPairing = null
      await performPairing(job)
    }
  } finally {
    creatingPairing.value = false
  }
}

async function performPairing(job: PairingJob) {
  if (job.revision !== pairingRevision) return
  try {
    if (!pairingServerInfo.value) {
      const info = await getServerInfo()
      if (job.revision !== pairingRevision) return
      pairingServerInfo.value = info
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
    if (job.revision !== pairingRevision) return

    const pairing = await measurementPeer.createPairing(
      signalingBase.value,
      mobilePageBase.value,
    )
    if (job.revision !== pairingRevision) {
      suppressDisconnect = true
      try {
        measurementPeer.close()
      } finally {
        suppressDisconnect = false
      }
      return
    }

    measurementPeer.publishScanConfig(currentLayout.value)
    serverUrl.value = pairing.url
    showingCaQr.value = false
    if (!phoneConnected.value) statusText.value = '等待手机连接'
    await nextTick()
    if (job.revision !== pairingRevision) return
    await renderQr(pairing.url)
  } catch (error) {
    if (job.revision !== pairingRevision) return
    errorMessage.value = error instanceof Error ? error.message : String(error)
    statusText.value = '无法创建配对'
  }
}

function refreshPairing() {
  if (creatingPairing.value) return
  closeActivePeer()
  createPairing()
}

function restartPairing() {
  closeActivePeer()
  createPairing()
}

function selectPairingMode(mode: PairingMode) {
  if (pairingMode.value === mode) return
  pairingMode.value = mode
  showingCaQr.value = false
  signalingBase.value = ''
  mobilePageBase.value = ''
  caDownloadUrl.value = ''
  closeActivePeer()
  createPairing()
}

function handlePairingModeChange(event: Event) {
  const value = (event.target as HTMLSelectElement).value
  if (value === 'lan' || value === 'cloud') selectPairingMode(value)
  else (event.target as HTMLSelectElement).value = pairingMode.value
}

async function toggleCertificateQr() {
  if (!caDownloadUrl.value || !serverUrl.value) return
  showingCaQr.value = !showingCaQr.value
  await nextTick()
  if (showingCaQr.value) await renderQr(activeQrUrl.value)
  else await renderQr(serverUrl.value)
}

async function renderQr(value: string) {
  if (!qrcodeCanvas.value || !value) return
  await QRCode.toCanvas(qrcodeCanvas.value, value, {
    width: 600,
    margin: 2,
    color: { dark: '#0c1b33', light: '#ffffff' },
  })
}

async function selectMethod(method: ConnectionMode) {
  if (config.connectionMode === method) return
  if (config.connectionMode === 'web' || webMode.value) {
    pairingRevision += 1
    pendingPairing = null
    closeActivePeer()
    resetPairedState()
    serverUrl.value = ''
    showingCaQr.value = false
  }
  config.connectionMode = method
  if (method === 'web') {
    await nextTick()
    createPairing()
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

function isValidAudioFrame(frame: AudioFrame) {
  if (!(frame.samples instanceof Float32Array) || !frame.samples.length) return false
  if (!Number.isFinite(frame.sampleRate) || frame.sampleRate <= 0) return false
  for (const sample of frame.samples) {
    if (!Number.isFinite(sample)) return false
  }
  return true
}

function markAudioReceived() {
  if (!webMode.value || !phoneConnected.value || !microphoneReady.value) return
  const now = Date.now()
  audioReceived.value = true
  lastAudioAt.value = now
  freshnessClock.value = now
  clearConnectionTimeout()
  statusText.value = '麦克风已就绪'
}

function handleAudioFrame(frame: AudioFrame) {
  if (!webMode.value || !phoneConnected.value || !microphoneReady.value) return
  if (!isValidAudioFrame(frame)) return
  markAudioReceived()
}

function handleWaveformLevel(level: SignalLevel) {
  if (!webMode.value || !phoneConnected.value || !microphoneReady.value) return
  if (!Number.isFinite(level.sampleRate) || level.sampleRate <= 0) return
  if (!Number.isFinite(level.rmsDb) || !Number.isFinite(level.peakDb)) return
  if (!Number.isFinite(level.receivedAt)) return
  markAudioReceived()
}

function startConnectionTimeout() {
  if (connectionTimeout || audioReceived.value || !canMonitorAudio.value) return
  connectionTimeout = window.setTimeout(() => {
    connectionTimeout = 0
    handleAudioTimeout('等待实时音频超时，连接已断开，请重新扫码。')
  }, AUDIO_START_TIMEOUT_MS)
}

function handleAudioTimeout(message: string) {
  if (!canMonitorAudio.value) return
  closeActivePeer()
  errorMessage.value = message
  createPairing({ clearError: false })
}

function checkAudioFreshness() {
  freshnessClock.value = Date.now()
  if (!audioReceived.value) return
  const elapsed = freshnessClock.value - lastAudioAt.value
  if (elapsed >= AUDIO_FRESH_MS && statusText.value === '麦克风已就绪') {
    statusText.value = '等待实时音频'
  }
  if (canMonitorAudio.value && elapsed >= AUDIO_LOST_TIMEOUT_MS) {
    handleAudioTimeout('实时音频已中断，连接已断开，请重新扫码。')
  }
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

function handlePeerStatus(status: {
  connected: boolean
  microphoneReady: boolean
  sampleRate: number | null
}) {
  if (status.connected) {
    const lostMicrophonePermission = microphoneReady.value && !status.microphoneReady
    peerWasConnected = true
    phoneConnected.value = true
    microphoneReady.value = status.microphoneReady
    if (lostMicrophonePermission) {
      audioReceived.value = false
      lastAudioAt.value = 0
      freshnessClock.value = Date.now()
      clearConnectionTimeout()
    }
    if (!audioReceived.value) startConnectionTimeout()
    publishAuthContext()
    if (status.microphoneReady && !monitorActive) {
      try {
        measurementPeer.send({ type: 'start-monitor' })
        monitorActive = true
      } catch (error) {
        errorMessage.value = error instanceof Error ? error.message : String(error)
      }
    }
    statusText.value = audioReceived.value
      ? '麦克风已就绪'
      : status.microphoneReady
        ? '正在接收实时音频'
        : '已连接，请在手机上允许麦克风'
    return
  }

  microphoneReady.value = false
  if (suppressDisconnect || !peerWasConnected) return

  peerWasConnected = false
  closeActivePeer()
  errorMessage.value = '手机连接已断开，已刷新配对码。'
  createPairing({ clearError: false })
}

watch(canMonitorAudio, (canMonitor) => {
  if (!canMonitor) {
    clearConnectionTimeout()
    return
  }
  if (!audioReceived.value) startConnectionTimeout()
})

watch(showReady, async (ready) => {
  if (ready || creatingPairing.value || showingCaQr.value) return
  await nextTick()
  if (
    !showReady.value
    && webMode.value
    && serverUrl.value
    && !creatingPairing.value
  ) {
    await renderQr(serverUrl.value)
  }
})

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
  disposeStatus = measurementPeer.onStatus(handlePeerStatus)
  disposeAudio = measurementPeer.onAudio(handleAudioFrame)
  freshnessTimer = window.setInterval(checkAudioFreshness, 200)
  await Promise.all([
    webMode.value ? Promise.resolve(createPairing()) : Promise.resolve(),
    hdmi ? Promise.resolve() : loadInputDevices(),
  ])
})

onBeforeRouteLeave((to) => {
  measurementPeer.cancelScanConfig()
  const keepsMonitor = hdmi
    ? to.path === '/hdmi-50'
    : to.path === '/ambient' || to.path === '/measure'
  if (!keepsMonitor) stopMonitor()
  if (hdmi && to.path !== '/hdmi-50') {
    suppressDisconnect = true
    try {
      measurementPeer.close()
    } finally {
      suppressDisconnect = false
    }
  }
})

onUnmounted(() => {
  pairingRevision += 1
  pendingPairing = null
  clearConnectionTimeout()
  if (freshnessTimer) window.clearInterval(freshnessTimer)
  freshnessTimer = 0
  measurementPeer.cancelScanConfig()
  disposeStatus?.()
  disposeAudio?.()
  disposeAuthRequest?.()
  disposeRoomScan?.()
})

const next = () => {
  if (!canProceed.value) return
  void router.push(
    hdmi
      ? { path: '/hdmi-50', query: { hdmi } }
      : isResume.value
        ? '/measure'
        : '/ambient',
  )
}
const back = () => router.push(hdmi || isResume.value ? '/' : '/channels')
const formatChannels = (channels: number | null | undefined) => (
  Number.isFinite(channels) && (channels as number) >= 0
    ? `${channels} 声道`
    : '—'
)
const formatSampleRate = (sampleRate: number | null | undefined) => {
  if (!Number.isFinite(sampleRate) || (sampleRate as number) <= 0) return '—'
  const rate = sampleRate as number
  return rate % 1000 === 0
    ? `${rate / 1000} kHz`
    : `${(rate / 1000).toFixed(1)} kHz`
}
const formatFrequency = (frequency: number | null | undefined) => {
  if (!Number.isFinite(frequency) || (frequency as number) < 0) return '—'
  const value = frequency as number
  return value >= 1000
    ? `${Number((value / 1000).toFixed(1))} kHz`
    : `${Number(value.toFixed(1))} Hz`
}
const formatFrequencyRange = (
  minimum: number | null | undefined,
  maximum: number | null | undefined,
) => {
  const low = formatFrequency(minimum)
  const high = formatFrequency(maximum)
  return low === '—' && high === '—' ? '—' : `${low} – ${high}`
}
const formatCount = (value: number | null | undefined) => (
  Number.isFinite(value) && (value as number) >= 0 ? String(value) : '—'
)
const formatSignedDb = (value: number | null | undefined) => (
  Number.isFinite(value)
    ? `${(value as number) > 0 ? '+' : ''}${(value as number).toFixed(1)} dB`
    : '—'
)
const formatSignedDbRange = (
  minimum: number | null | undefined,
  maximum: number | null | undefined,
) => {
  const low = formatSignedDb(minimum)
  const high = formatSignedDb(maximum)
  return low === '—' && high === '—' ? '—' : `${low} – ${high}`
}

if (hdmi) useLocalControl({
  'measure.status': () => ({
    connected: phoneConnected.value,
    microphone_ready: audioFresh.value,
    can_prepare: canProceed.value,
    error: errorMessage.value,
  }),
  'measure.prepare': async ({ position }) => {
    if (!canProceed.value) throw new Error('请先用手机扫码，待收到实时音频后再继续')
    const failure = await router.push({ path: '/hdmi-50', query: { hdmi, position } })
    if (failure || router.currentRoute.value.path !== '/hdmi-50') throw new Error('无法进入测量页面')
    return { position, prepared: true, requires_confirmation: true }
  },
})
</script>

<style scoped>
.connect-wizard {
  --connect-blue: #0164fc;
  --connect-blue-hover: #0758df;
  --connect-ink: #102a43;
  --connect-muted: #526a82;
  --connect-line: #d8e3ef;
  --metro-accent: var(--connect-blue);
  --metro-accent-hover: var(--connect-blue-hover);
}

.connect-wizard :deep(.device-first-pane) {
  width: 100%;
  max-width: none;
  height: 100%;
  padding: 0;
  overflow: visible;
  border-right: 0;
  background: transparent;
  pointer-events: none;
}

.connect-wizard :deep(.first-step-footer) {
  border-color: var(--connect-line);
  background: #f6f9ff;
}

.connect-wizard :deep(.first-step-footer .next-btn) {
  min-width: 132px;
  min-height: 40px;
  padding: 7px 24px;
  border-radius: 8px;
  background: var(--connect-blue);
  color: #fff;
  font-size: 15px;
  font-weight: 500;
}

.connect-wizard :deep(.first-step-footer .next-btn:hover:not(:disabled)) {
  background: var(--connect-blue-hover);
}

.connect-wizard :deep(.first-step-footer .next-btn:disabled) {
  background: #c3d4f6;
  color: #fff;
  opacity: 1;
}

.connect-page {
  box-sizing: border-box;
  width: 100%;
  height: 100%;
  min-height: 0;
  display: flex;
  flex-direction: column;
  align-items: center;
  padding: clamp(16px, 2.8vh, 24px) clamp(20px, 3.2vw, 40px) clamp(10px, 1.8vh, 16px);
  color: var(--connect-ink);
  pointer-events: auto;
  overflow-y: auto;
  scrollbar-width: thin;
  scrollbar-color: #b6c7d8 transparent;
}

.connect-page button:focus-visible,
.connect-page select:focus-visible,
.certificate-guide summary:focus-visible,
.file-picker:focus-visible {
  outline: 2px solid var(--connect-blue);
  outline-offset: 2px;
}

.connect-intro {
  width: 100%;
  flex: none;
  display: flex;
  flex-direction: column;
  align-items: center;
}

.connect-intro h1 {
  margin: 0 0 clamp(12px, 1.8vh, 16px);
  color: var(--connect-ink);
  font-size: clamp(25px, 3vw, 32px);
  font-weight: 650;
  line-height: 1.25;
  letter-spacing: 0;
  text-align: center;
}

.connect-page .method-switch {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 0;
  width: min(360px, 100%);
  height: 36px;
  box-sizing: border-box;
  overflow: hidden;
  border: 1px solid #b9c8df;
  border-radius: 7px;
  background: #edf3fb;
}

.connect-page .method-switch .method {
  min-width: 0;
  min-height: 0;
  height: 34px;
  display: grid;
  place-items: center;
  padding: 0 7px;
  border: 0;
  border-right: 1px solid #c7d4e4;
  border-radius: 0;
  background: transparent !important;
  box-shadow: none !important;
  color: #294761 !important;
  cursor: pointer;
  transition: background-color 140ms ease, color 140ms ease;
}

.connect-page .method-switch .method:last-child {
  border-right: 0;
}

.connect-page .method-switch .method:hover:not(.active) {
  background: #e2ecfa !important;
  color: #0757d5 !important;
}

.connect-page .method-switch .method.active {
  background: var(--connect-blue) !important;
  color: #fff !important;
  box-shadow: none !important;
}

.connect-page .method-switch .method:focus-visible {
  position: relative;
  z-index: 1;
  outline-offset: -2px;
}

.connect-page .method-switch .method strong {
  display: block;
  color: inherit !important;
  font-size: 13px;
  font-weight: 600;
  line-height: 1;
}

.connect-page .guide-column .connection-field {
  display: flex;
  align-items: center;
  justify-content: flex-start;
  gap: 10px;
  width: 100%;
  margin: 0 0 clamp(10px, 1.5vh, 14px);
  color: #294761;
  font-size: 13px;
  font-weight: 500;
}

.connect-page .pairing-select-wrap {
  position: relative;
  display: block;
  flex: 0 1 300px;
  width: min(300px, 100%);
  min-width: 0;
}

.connect-page .pairing-select-wrap::after {
  content: '';
  position: absolute;
  top: 50%;
  right: 14px;
  width: 7px;
  height: 7px;
  border-right: 1.7px solid #294761;
  border-bottom: 1.7px solid #294761;
  transform: translateY(-70%) rotate(45deg);
  pointer-events: none;
}

.connect-page .guide-column .pairing-select-wrap select {
  width: 100%;
  height: 36px;
  min-height: 36px;
  padding: 0 36px 0 12px;
  appearance: none;
  -webkit-appearance: none;
  border: 1px solid #c2d1e1;
  border-radius: 6px;
  background-color: #fff;
  box-shadow: none;
  color: var(--connect-ink);
  font: inherit;
  font-size: 13.5px;
  cursor: pointer;
}

.connect-page .guide-column .pairing-select-wrap select:hover {
  border-color: #93aecb;
}

.pairing-panel {
  width: min(610px, 100%);
  flex: 1 1 auto;
  min-height: 0;
  display: grid;
  grid-template-columns: 176px minmax(0, 1fr);
  justify-content: center;
  align-items: center;
  gap: clamp(32px, 5vw, 56px);
  margin-inline: auto;
  padding: clamp(10px, 1.8vh, 18px) 0;
}

.qr-column {
  width: 176px;
  max-width: 100%;
  min-width: 0;
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 8px;
}

.qr-card {
  position: relative;
  width: 176px;
  max-width: 100%;
  height: 176px;
  box-sizing: border-box;
  display: grid;
  place-items: center;
  padding: 8px;
  border: 1px solid #d4dfed;
  border-radius: 7px;
  background: #fff;
  box-shadow: none;
}

.qr-card canvas {
  display: block;
  width: 100% !important;
  height: 100% !important;
  max-width: 100% !important;
  max-height: 100% !important;
  object-fit: contain;
  border-radius: 4px;
  transition: opacity 140ms ease;
}

.qr-card.loading canvas {
  opacity: 0.14;
}

.qr-placeholder {
  position: absolute;
  inset: 0;
  display: grid;
  place-items: center;
  padding: 24px;
  color: var(--connect-muted);
  font-size: 13px;
  text-align: center;
}

.refresh-action,
.link-action {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 7px;
  padding: 4px 3px;
  border: 0;
  border-radius: 6px;
  background: transparent;
  color: var(--connect-blue);
  font: inherit;
  font-size: 13.5px;
  font-weight: 500;
  cursor: pointer;
}

.refresh-action:hover:not(:disabled),
.link-action:hover:not(:disabled) {
  color: var(--connect-blue-hover);
  text-decoration: underline;
  text-underline-offset: 3px;
}

.refresh-action:disabled,
.link-action:disabled {
  cursor: wait;
  opacity: 0.52;
}

.refresh-action svg {
  width: 18px;
  height: 18px;
  fill: none;
  stroke: currentColor;
  stroke-width: 1.8;
  stroke-linecap: round;
  stroke-linejoin: round;
}

.qr-caption {
  min-height: 27px;
  display: inline-flex;
  align-items: center;
  color: var(--connect-muted);
  font-size: 12.5px;
  font-weight: 500;
}

.guide-column {
  min-width: 0;
  align-self: center;
  padding: 0;
}

.guide-column h2 {
  margin: 0 0 12px;
  color: var(--connect-ink);
  font-size: 20px;
  font-weight: 650;
  line-height: 1.35;
}

.guide-steps {
  display: grid;
  gap: clamp(10px, 1.6vh, 14px);
  margin: 0;
  padding: 0;
  list-style: none;
}

.guide-steps li {
  display: flex;
  align-items: flex-start;
  gap: 11px;
  min-width: 0;
}

.guide-steps p {
  margin: 1px 0 0;
  color: #203a56;
  font-size: clamp(13.5px, 1.2vw, 15px);
  line-height: 1.45;
  overflow-wrap: anywhere;
}

.step-index {
  flex: 0 0 auto;
  width: 24px;
  height: 24px;
  display: grid;
  place-items: center;
  border-radius: 6px;
  background: #e8f1fc;
  color: #145fab;
  font-size: 12px;
  font-weight: 650;
  line-height: 1;
}

.step-icon {
  flex: 0 0 auto;
  width: 24px;
  height: 24px;
  display: grid;
  place-items: center;
  color: #63778d;
}

.step-icon svg {
  width: 18px;
  height: 18px;
  fill: none;
  stroke: currentColor;
  stroke-width: 1.75;
  stroke-linecap: round;
  stroke-linejoin: round;
}

.guide-steps .direct-note {
  align-self: center;
  margin-top: 0;
  color: #63778d;
}

.certificate-note {
  margin: 0 0 12px;
  color: var(--connect-muted);
  font-size: 13px;
  line-height: 1.55;
}

.certificate-steps {
  gap: 10px;
}

.certificate-steps p {
  font-size: 13px;
}

.certificate-actions {
  display: flex;
  flex-direction: column;
  align-items: flex-start;
  gap: 4px;
  margin-top: 14px;
  padding-top: 12px;
  border-top: 1px solid var(--connect-line);
}

.certificate-actions .link-action {
  padding-left: 0;
  font-size: 13.5px;
}

.certificate-guide {
  width: 100%;
  color: var(--connect-muted);
  font-size: 12px;
  line-height: 1.55;
}

.certificate-guide summary {
  width: fit-content;
  border-radius: 5px;
  color: #49627e;
  cursor: pointer;
  font-weight: 600;
}

.certificate-guide p {
  margin: 5px 0 0;
}

.error {
  margin: 10px 0 0;
  padding: 8px 10px;
  border: 1px solid #efc0ba;
  border-radius: 6px;
  background: #fff5f3;
  color: #a52a1e;
  font-size: 12.5px;
  line-height: 1.5;
}

.paired-panel {
  width: min(960px, 100%);
  box-sizing: border-box;
  flex: 1 1 auto;
  min-height: 0;
  display: grid;
  grid-template-columns: minmax(0, 3fr) minmax(210px, 2fr);
  align-items: center;
  gap: clamp(24px, 4vw, 48px);
  padding: clamp(10px, 1.8vh, 18px) clamp(0px, 1vw, 12px);
}

.paired-waveform {
  min-width: 0;
}

.placement-guide {
  min-width: 0;
  display: flex;
  flex-direction: column;
  align-items: center;
  text-align: center;
}

.placement-guide svg {
  width: auto;
  height: clamp(112px, 22vh, 184px);
  margin-bottom: 6px;
  fill: none;
  stroke: var(--connect-blue);
  stroke-width: 2;
  stroke-linecap: round;
  stroke-linejoin: round;
}

.placement-guide h2 {
  margin: 4px 0 6px;
  color: var(--connect-ink);
  font-size: clamp(19px, 1.8vw, 22px);
  font-weight: 650;
  line-height: 1.3;
}

.placement-guide p {
  margin: 0;
  color: #4b6480;
  font-size: clamp(13px, 1.1vw, 14.5px);
  line-height: 1.6;
}

.placement-guide .placement-line {
  white-space: nowrap;
}

.repair-action {
  margin-top: 8px;
  font-size: 14px;
}

.room-scan-row {
  width: min(610px, 100%);
  max-width: 100%;
  flex: none;
  box-sizing: border-box;
  display: flex;
  align-items: center;
  align-self: center;
  justify-content: center;
  gap: 10px;
  margin-top: clamp(6px, 1.2vh, 10px);
  padding: 10px 4px 0;
  border: 0;
  border-top: 1px solid var(--connect-line);
  border-radius: 0;
  background: transparent;
}

.room-scan-icon {
  flex: 0 0 auto;
  width: 22px;
  height: 22px;
  display: grid;
  place-items: center;
  color: #5d7188;
}

.room-scan-icon svg {
  width: 20px;
  height: 20px;
  fill: none;
  stroke: currentColor;
  stroke-width: 1.75;
  stroke-linecap: round;
  stroke-linejoin: round;
}

.room-scan-copy {
  flex: 0 1 auto;
  min-width: 0;
  display: flex;
  flex-wrap: wrap;
  align-items: baseline;
  gap: 2px 12px;
}

.room-scan-copy strong {
  color: var(--connect-ink);
  font-size: 13.5px;
  font-weight: 600;
}

.room-scan-copy span {
  color: var(--connect-muted);
  font-size: 12.5px;
}

.room-scan-copy small {
  flex-basis: 100%;
  color: var(--connect-muted);
  font-size: 11.5px;
  line-height: 1.4;
}

.room-scan-row.has-warning .room-scan-icon,
.room-scan-row.has-warning .room-scan-copy small {
  color: #93600f;
}

.scan-clear {
  flex: none;
  min-height: 28px;
  padding: 3px 10px;
  border: 1px solid #c5d3e2;
  border-radius: 6px;
  background: #fff;
  color: #294761;
  font-size: 12px;
  cursor: pointer;
}

.scan-clear:hover {
  border-color: var(--connect-blue);
  color: var(--connect-blue);
}

.connect-status {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
  color: #93600f;
  font-size: clamp(13px, 1.1vw, 15px);
  font-weight: 500;
  line-height: 1.35;
}

.connect-status-icon {
  flex: 0 0 auto;
  width: 17px;
  height: 17px;
  color: #eba138;
}

.connect-status.is-ready {
  color: #1d7f3b;
}

.connect-status.is-ready .connect-status-icon {
  color: #16ad35;
}

.connect-status.is-error {
  color: #b42318;
}

.connect-status.is-error .connect-status-icon {
  color: #d6453a;
}

.usb-panel {
  width: min(720px, 100%);
  margin: clamp(8px, 3.5vh, 26px) auto 0;
  box-sizing: border-box;
  color: var(--connect-ink);
}

.usb-heading h2 {
  margin: 0;
  color: var(--connect-ink);
  font-size: clamp(22px, 2.4vw, 26px);
  font-weight: 650;
  line-height: 1.3;
}

.usb-heading p {
  margin: 6px 0 0;
  color: var(--connect-muted);
  font-size: 13.5px;
  line-height: 1.5;
}

.usb-controls {
  display: grid;
  grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
  gap: 18px;
  margin-top: 22px;
}

.field {
  min-width: 0;
}

.field > label:first-child {
  display: block;
  margin-bottom: 7px;
  color: var(--connect-ink);
  font-size: 13px;
  font-weight: 600;
}

.field small {
  display: block;
  margin-top: 6px;
  color: var(--connect-muted);
  font-size: 12px;
  line-height: 1.4;
}

.input-row {
  display: grid;
  grid-template-columns: minmax(0, 1fr) auto;
  gap: 7px;
}

.input-row select {
  width: 100%;
  min-width: 0;
  height: 38px;
  min-height: 38px;
  padding: 0 10px;
  border: 1px solid #c2d1e1;
  border-radius: 6px;
  background: #fff;
  color: var(--connect-ink);
  font: inherit;
  font-size: 13px;
}

.input-row select:disabled {
  color: #6f8295;
  background: #f5f8fb;
  cursor: not-allowed;
}

.refresh-button {
  min-height: 38px;
  padding: 6px 13px;
  border: 1px solid #c2d1e1;
  border-radius: 6px;
  background: #fff;
  color: var(--connect-ink);
  font: inherit;
  font-size: 12.5px;
  font-weight: 500;
  box-shadow: none;
}

.refresh-button:hover:not(:disabled) {
  border-color: #93aecb;
  background: #f3f8fe;
}

.refresh-button:disabled {
  cursor: wait;
  opacity: 0.55;
}

.visually-hidden {
  position: absolute;
  width: 1px;
  height: 1px;
  margin: -1px;
  overflow: hidden;
  clip: rect(0, 0, 0, 0);
  white-space: nowrap;
}

.visually-hidden:focus-visible + .file-picker {
  outline: 2px solid var(--connect-blue);
  outline-offset: 2px;
}

.file-picker {
  display: grid;
  align-content: center;
  gap: 2px;
  min-height: 38px;
  padding: 7px 11px;
  border: 1px solid #c2d1e1;
  border-radius: 6px;
  background: #f8fbff;
  cursor: pointer;
  transition: border-color 160ms ease, background-color 160ms ease;
}

.file-picker:hover {
  border-color: var(--connect-blue);
  background: #f1f7ff;
}

.file-picker.disabled {
  cursor: wait;
  opacity: 0.58;
  pointer-events: none;
}

.file-picker strong {
  color: #145fab;
  font-size: 12.5px;
  font-weight: 600;
}

.file-picker span {
  color: var(--connect-muted);
  font-size: 11.5px;
  line-height: 1.35;
}

.calibration-summary {
  margin-top: 20px;
  padding-top: 14px;
  border-top: 1px solid var(--connect-line);
}

.calibration-file {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 12px;
}

.calibration-file > div {
  min-width: 0;
}

.calibration-file span,
.calibration-file strong {
  display: block;
}

.calibration-file span {
  color: var(--connect-muted);
  font-size: 11.5px;
}

.calibration-file strong {
  margin-top: 2px;
  color: var(--connect-ink);
  font-size: 13.5px;
  overflow-wrap: anywhere;
}

.calibration-summary dl {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 12px;
  margin: 12px 0 0;
}

.calibration-summary dl div {
  min-width: 0;
}

.calibration-summary dt {
  color: var(--connect-muted);
  font-size: 11.5px;
}

.calibration-summary dd {
  margin: 2px 0 0;
  color: var(--connect-ink);
  font-size: 12.5px;
  font-variant-numeric: tabular-nums;
  line-height: 1.4;
}

.remove-calibration {
  flex: none;
  padding: 4px 3px;
  border: 0;
  border-radius: 5px;
  background: transparent;
  color: var(--connect-blue);
  cursor: pointer;
  font-size: 12px;
}

.remove-calibration:hover {
  color: #a52a1e;
}

.usb-panel > .error {
  margin: 12px 0 0;
}

.usb-boundary {
  margin: 18px 0 0;
  padding-top: 12px;
  border-top: 1px solid var(--connect-line);
  color: var(--connect-muted);
  font-size: 12.5px;
  line-height: 1.55;
}

.unavailable {
  max-width: 360px;
  margin: auto;
  padding: 24px 12px;
  text-align: center;
}

.unavailable h2 {
  margin: 0;
  color: var(--connect-ink);
  font-size: 20px;
  font-weight: 650;
  line-height: 1.35;
}

.unavailable p {
  margin: 8px 0 0;
  color: var(--connect-muted);
  font-size: 13.5px;
  line-height: 1.55;
}

@media (max-width: 900px) {
  .connect-page {
    padding-inline: 24px;
  }

  .paired-panel {
    gap: 28px;
  }
}

@media (max-height: 700px) {
  .connect-page {
    padding-top: 14px;
  }

  .connect-intro h1 {
    margin-bottom: 10px;
  }

  .guide-steps {
    gap: 9px;
  }

  .pairing-panel {
    padding-block: 8px;
  }
}

@media (prefers-reduced-motion: reduce) {
  .method,
  .qr-card canvas,
  .file-picker {
    transition: none;
  }
}
</style>
