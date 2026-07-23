<template>
  <WizardLayout
    title="校准测量音量"
    :current-step="3"
    :total-steps="7"
    :can-proceed="resultStatus === 'passed'"
    next-text="继续：自动摆位检查"
    @next="next"
    @back="back"
  >
    <div class="level-page">
      <section class="instruction-card">
        <span class="eyebrow">主听音位</span>
        <h2>先把手机放在耳朵所在的位置</h2>
        <p>手机麦克风朝上，保持耳朵高度。房间安静后播放 3 秒测试噪声，再根据结果调整音响音量。</p>
        <div class="position-hints">
          <span>手机固定不动</span>
          <span>关闭系统音效</span>
          <span>从较低音量开始</span>
        </div>
      </section>

      <SpeakerLayout3D
        :layout="layoutId"
        :active-channels="calibrationActiveChannels"
        compact
      />

      <AudioWaveform
        title="主听音位实时输入"
        @level="handleSignalLevel"
      />

      <section class="calibration-card" :class="resultStatus">
        <div class="result-copy" aria-live="polite">
          <span class="eyebrow">输入余量测试</span>
          <h3>{{ resultTitle }}</h3>
          <p>{{ resultMessage }}</p>
        </div>
        <div v-if="result" class="result-metrics">
          <span><strong>{{ formatDb(result.rmsDb) }}</strong>测试 RMS</span>
          <span><strong>{{ formatDb(result.peakDb) }}</strong>最高峰值</span>
          <span><strong>{{ result.signalToNoiseDb.toFixed(1) }} dB</strong>相对底噪</span>
        </div>
        <button
          class="btn btn-primary"
          :disabled="testing || !signalAvailable"
          @click="runCalibration"
        >
          {{ testing ? '正在播放测试噪声…' : result ? '重新测试音量' : '播放测试噪声' }}
        </button>
        <p v-if="!signalAvailable" class="waiting-note">正在等待手机实时音频，请确认手机麦克风已允许。</p>
        <p v-if="errorMessage" class="error" role="alert">{{ errorMessage }}</p>
      </section>
    </div>
  </WizardLayout>
</template>

<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { useRouter } from 'vue-router'
import AudioWaveform from '../components/AudioWaveform.vue'
import SpeakerLayout3D from '../components/SpeakerLayout3D.vue'
import WizardLayout from '../components/WizardLayout.vue'
import {
  layoutForDeviceType,
  type SpeakerChannelId,
} from '../models/speakerLayouts'
import { playLevelCalibrationSignal } from '../services/backend'
import { measurementPeer } from '../services/webrtc'
import { config } from '../stores/tuning'

interface SignalLevel {
  rmsDb: number
  peakDb: number
  sampleRate: number
  receivedAt: number
}

interface CalibrationSummary {
  rmsDb: number
  peakDb: number
  signalToNoiseDb: number
}

type ResultStatus = 'idle' | 'passed' | 'low' | 'high' | 'noisy' | 'failed'

const router = useRouter()
const latestLevel = ref<SignalLevel | null>(null)
const result = ref<CalibrationSummary | null>(null)
const resultStatus = ref<ResultStatus>('idle')
const testing = ref(false)
const errorMessage = ref('')
const collectedRms: number[] = []
let collectedPeak = -96
let collecting = false
let monitorActive = false
let disposeStatus: (() => void) | null = null

const signalAvailable = computed(() => (
  !!latestLevel.value && Date.now() - latestLevel.value.receivedAt < 2000
))
const layoutId = computed(() => layoutForDeviceType(config.deviceType))
const calibrationActiveChannels = computed<SpeakerChannelId[]>(() => {
  if (!testing.value) return []
  const channels: SpeakerChannelId[] = ['front-left', 'front-right']
  if (layoutId.value === '2.1') channels.push('subwoofer')
  return channels
})

const resultTitle = computed(() => ({
  idle: '准备检查手机录音余量',
  passed: '音量适合开始测量',
  low: '测试信号偏低',
  high: '测试信号过高',
  noisy: '测试信号与底噪差距不足',
  failed: '没有收到完整测试信号',
}[resultStatus.value]))

const resultMessage = computed(() => ({
  idle: '该测试只校准手机录音是否清晰且不削波，不代表绝对声压级。',
  passed: '当前输入有足够余量且未接近削波。保持系统音量不变，继续摆位检查。',
  low: '请小幅提高 Mac 系统音量或音响音量，然后重新测试。',
  high: '请降低系统或音响音量，避免正式扫频时手机录音削波。',
  noisy: '请先降低环境噪声；若房间已安静，可小幅提高音响音量后重测。',
  failed: '请检查实时波形是否持续更新，并重新播放测试噪声。',
}[resultStatus.value]))

function handleSignalLevel(level: SignalLevel) {
  latestLevel.value = level
  if (!collecting) return
  collectedRms.push(level.rmsDb)
  collectedPeak = Math.max(collectedPeak, level.peakDb)
}

async function runCalibration() {
  if (!signalAvailable.value) return
  if (!config.outputDeviceId) {
    errorMessage.value = '请返回上一步选择扫频输出设备'
    return
  }
  testing.value = true
  errorMessage.value = ''
  result.value = null
  resultStatus.value = 'idle'
  collectedRms.length = 0
  collectedPeak = -96
  const ambientRms = latestLevel.value?.rmsDb ?? -96
  collecting = true
  try {
    await playLevelCalibrationSignal(config.outputDeviceId)
    collecting = false
    const validRms = collectedRms.filter(Number.isFinite).sort((left, right) => left - right)
    if (validRms.length < 12) {
      resultStatus.value = 'failed'
      return
    }
    const medianRms = validRms[Math.floor(validRms.length / 2)]
    const signalToNoiseDb = medianRms - ambientRms
    result.value = {
      rmsDb: medianRms,
      peakDb: collectedPeak,
      signalToNoiseDb,
    }
    if (collectedPeak >= -1 || medianRms > -10) {
      resultStatus.value = 'high'
    } else if (medianRms < -36) {
      resultStatus.value = 'low'
    } else if (signalToNoiseDb < 10) {
      resultStatus.value = 'noisy'
    } else {
      resultStatus.value = 'passed'
    }
  } catch (error) {
    resultStatus.value = 'failed'
    errorMessage.value = error instanceof Error ? error.message : String(error)
  } finally {
    collecting = false
    testing.value = false
  }
}

function startMonitor() {
  if (monitorActive) return
  try {
    measurementPeer.send({ type: 'start-monitor' })
    monitorActive = true
  } catch (error) {
    errorMessage.value = error instanceof Error ? error.message : String(error)
  }
}

onMounted(() => {
  disposeStatus = measurementPeer.onStatus((status) => {
    if (status.microphoneReady) startMonitor()
    if (!status.connected) {
      monitorActive = false
      errorMessage.value = '手机连接已断开，请返回上一步重新配对'
    }
  })
})

onUnmounted(() => {
  if (monitorActive) {
    try { measurementPeer.send({ type: 'stop-monitor' }) } catch {}
  }
  disposeStatus?.()
})

const formatDb = (value: number) => `${value.toFixed(1)} dBFS`
const next = () => router.push('/placement')
const back = () => router.push('/connect')
</script>

<style scoped>
.level-page { width: 720px; max-width: 100%; display: grid; gap: 14px; }
.instruction-card, .calibration-card { padding: 20px; border: 1px solid #e5e5e7; border-radius: 16px; background: #fff; }
.eyebrow { color: #0066cc; font-size: 10px; font-weight: 700; letter-spacing: .65px; text-transform: uppercase; }
h2, h3 { margin: 7px 0; color: #1d1d1f; }
h2 { font-size: 22px; }
h3 { font-size: 18px; }
p { margin: 0; color: #6e6e73; line-height: 1.5; }
.position-hints { display: flex; flex-wrap: wrap; gap: 8px; margin-top: 15px; }
.position-hints span { padding: 6px 9px; border-radius: 999px; background: #f2f2f7; color: #515154; font-size: 11px; }
.calibration-card { display: grid; grid-template-columns: 1fr auto; gap: 16px; align-items: center; }
.calibration-card.passed { border-color: #80c990; background: #f7fcf8; }
.calibration-card.low, .calibration-card.high, .calibration-card.noisy, .calibration-card.failed { border-color: #efc27a; background: #fffaf2; }
.result-metrics { grid-column: 1 / -1; display: grid; grid-template-columns: repeat(3, 1fr); gap: 8px; }
.result-metrics span { padding: 10px; border-radius: 10px; background: rgba(255,255,255,.76); color: #6e6e73; font-size: 10px; }
.result-metrics strong { display: block; margin-bottom: 2px; color: #1d1d1f; font-size: 14px; font-variant-numeric: tabular-nums; }
.waiting-note, .error { grid-column: 1 / -1; font-size: 12px; }
.error { color: #b42318; }
@media (max-width: 640px) {
  .calibration-card { grid-template-columns: 1fr; }
  .result-metrics { grid-template-columns: 1fr; }
}
</style>
