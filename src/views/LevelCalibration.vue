<template>
  <WizardLayout
    title="校准测量音量"
    :current-step="levelStep()"
    :total-steps="wizardTotalSteps(config.deviceType, config.listeningMode)"
    :can-proceed="resultStatus === 'passed' && (!config.hasKnobs || knobsConfirmed)"
    :next-text="nextLabel"
    @next="next"
    @back="back"
  >
    <div class="level-page">
      <section class="status-card" :class="resultStatus">
        <div class="status-copy" aria-live="polite">
          <template v-if="resultStatus === 'idle'">
            <span class="eyebrow">主听音位 · 手机相对校准</span>
            <h2>先用接近常见内容的参考响度</h2>
            <p>
              手机放在耳朵位置、麦克风朝上。测试粉噪已与正式扫频响度靠近，请把它调到舒适且不刺激的音量。
            </p>
            <div class="volume-targets">
              <span><strong>45–55 dBA</strong>外部声级计参考</span>
              <span><strong>约 -19 dBFS</strong>测试粉噪数字 RMS</span>
              <span><strong>{{ noiseFloorLabel }}</strong>本手机底噪基线</span>
              <span><strong>≥ {{ MIN_SIGNAL_TO_NOISE_DB }} dB</strong>高于基线</span>
              <span><strong>≥ {{ MIN_SIGNAL_RMS_DBFS }} dBFS</strong>最低输入保护</span>
            </div>
            <label v-if="config.hasKnobs" class="knob-gate">
              <input v-model="knobsConfirmed" type="checkbox">
              <span>我已将音响本体的高低音旋钮恢复到中点 / 0，再开始测试</span>
            </label>
          </template>
          <template v-else>
            <span class="eyebrow">手机麦克风相对校准</span>
            <h2>{{ resultTitle }}</h2>
            <p>{{ resultMessage }}</p>
            <div v-if="result" class="result-metrics">
              <span><strong>{{ formatDb(result.rmsDb) }}</strong>测试 RMS</span>
              <span><strong>{{ formatDb(result.noiseRmsDb) }}</strong>底噪基线</span>
              <span><strong>{{ formatDb(result.peakDb) }}</strong>最高峰值</span>
              <span><strong>{{ result.signalToNoiseDb.toFixed(1) }} dB</strong>相对底噪</span>
            </div>
          </template>
        </div>
        <div class="action-area">
          <button
            type="button"
            class="btn btn-primary"
            :disabled="testing || !signalAvailable || (config.hasKnobs && !knobsConfirmed)"
            @click="runCalibration"
          >
            {{
              testing
                ? '正在播放测试噪声…'
                : resultStatus === 'idle'
                  ? '开始音量测试'
                  : '重新测试音量'
            }}
          </button>
          <small v-if="signalAvailable">
            相对通过：RMS ≥ {{ MIN_SIGNAL_RMS_DBFS }} dBFS、比底噪高
            {{ MIN_SIGNAL_TO_NOISE_DB }} dB、峰值低于 {{ MAX_SIGNAL_PEAK_DBFS }} dBFS
          </small>
          <small v-if="signalAvailable" class="program-hint">
            外部节目仍会因母带和播放器设置产生约数 dB 差异；建议同时开启播放器的响度标准化。
          </small>
          <small v-else>
            正在等待手机实时音频
          </small>
          <small v-if="config.hasKnobs && !knobsConfirmed" class="knob-hint">
            先确认高低音旋钮在中点 / 0，避免把硬件音调误当成房间问题。
          </small>
        </div>
        <p v-if="errorMessage" class="error" role="alert">{{ errorMessage }}</p>
      </section>

      <div class="monitoring-grid">
        <SpeakerLayout3D
          class="position-model"
          :layout="layoutId"
          :active-channels="calibrationActiveChannels"
          compact
        />

        <AudioWaveform
          class="input-waveform"
          title="主听音位实时输入"
          compact
          :minimum-good-rms-db="MIN_SIGNAL_RMS_DBFS"
          @level="handleSignalLevel"
        />
      </div>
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
import {
  routeAfterLevel,
  levelStep,
  usesSubwooferSetup,
  wizardTotalSteps,
} from '../models/workflow'
import { playLevelCalibrationSignal } from '../services/backend'
import { measurementPeer } from '../services/webrtc'
import {
  ambientNoiseProfile,
  config,
  microphoneLevelCalibration,
} from '../stores/tuning'

interface SignalLevel {
  rmsDb: number
  peakDb: number
  sampleRate: number
  receivedAt: number
}

interface CalibrationSummary {
  noiseRmsDb: number
  rmsDb: number
  peakDb: number
  signalToNoiseDb: number
}

type ResultStatus = 'idle' | 'running' | 'passed' | 'low' | 'high' | 'noisy' | 'failed'

const MIN_SIGNAL_RMS_DBFS = -48
const MAX_SIGNAL_RMS_DBFS = -10
const MAX_SIGNAL_PEAK_DBFS = -1
const MIN_SIGNAL_TO_NOISE_DB = 10

const router = useRouter()
const latestLevel = ref<SignalLevel | null>(null)
const result = ref<CalibrationSummary | null>(null)
const resultStatus = ref<ResultStatus>('idle')
const knobsConfirmed = ref(!config.hasKnobs)
const testing = ref(false)
const errorMessage = ref('')
const collectedRms: number[] = []
let collectedPeak = -96
let collecting = false
let monitorActive = false
let disposeStatus: (() => void) | null = null
let disposeRemoteAction: (() => void) | null = null
let mobileSignalReady = false

const signalAvailable = computed(() => (
  !!latestLevel.value && Date.now() - latestLevel.value.receivedAt < 2000
))
const noiseFloorRmsDb = computed(
  () => ambientNoiseProfile.value?.rms_dbfs ?? latestLevel.value?.rmsDb ?? -96,
)
const noiseFloorLabel = computed(() => formatDb(noiseFloorRmsDb.value))
const layoutId = computed(() => layoutForDeviceType(config.deviceType))
const nextLabel = computed(() => {
  return config.listeningMode === 'whole-room'
    ? usesSubwooferSetup(config.deviceType) ? '继续：调节低音炮' : '继续：全屋覆盖扫描'
    : '继续：自动摆位检查'
})
const calibrationActiveChannels = computed<SpeakerChannelId[]>(() => {
  if (!testing.value) return []
  const channels: SpeakerChannelId[] = ['front-left', 'front-right']
  if (layoutId.value === '2.1') channels.push('subwoofer')
  return channels
})

const resultTitle = computed(() => ({
  idle: '准备检查手机录音余量',
  running: '正在播放 3 秒测试噪声',
  passed: '相对校准通过，音量已经足够',
  low: '测试信号偏低',
  high: '测试信号过高',
  noisy: '测试信号与底噪差距不足',
  failed: '没有收到完整测试信号',
}[resultStatus.value]))

const resultMessage = computed(() => ({
  idle: '粉噪使用约 -19 dBFS RMS、-6 dBFS 峰值参考，接近正式扫频但不代表绝对声压级。',
  running: '保持手机和音量不动。该参考比旧粉噪更接近正式扫频和常见节目响度。',
  passed: '当前信号相对底噪已有足够余量；保持此音量，不需要为后续扫频继续调大。',
  low: '请小幅提高系统音量或音响音量，然后重新测试。',
  high: '请降低系统或音响音量，避免正式扫频时手机录音削波。',
  noisy: '优先降低环境噪声；房间已安静时，再小幅提高音量后重测。',
  failed: '请检查实时波形是否持续更新，并重新播放测试噪声。',
}[resultStatus.value]))

function handleSignalLevel(level: SignalLevel) {
  latestLevel.value = level
  if (!mobileSignalReady) {
    mobileSignalReady = true
    publishMobileWorkflow()
  }
  if (!collecting) return
  collectedRms.push(level.rmsDb)
  collectedPeak = Math.max(collectedPeak, level.peakDb)
}

async function runCalibration() {
  if (!signalAvailable.value) return
  if (config.hasKnobs && !knobsConfirmed.value) {
    errorMessage.value = '请先将音响本体高低音旋钮恢复到中点 / 0'
    return
  }
  if (!config.outputDeviceId) {
    errorMessage.value = '请返回上一步选择扫频输出设备'
    return
  }
  testing.value = true
  errorMessage.value = ''
  result.value = null
  microphoneLevelCalibration.value = null
  resultStatus.value = 'running'
  publishMobileWorkflow()
  collectedRms.length = 0
  collectedPeak = -96
  const noiseRmsDb = noiseFloorRmsDb.value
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
    const signalToNoiseDb = medianRms - noiseRmsDb
    result.value = {
      noiseRmsDb,
      rmsDb: medianRms,
      peakDb: collectedPeak,
      signalToNoiseDb,
    }
    microphoneLevelCalibration.value = {
      noiseRmsDbfs: noiseRmsDb,
      signalRmsDbfs: medianRms,
      peakDbfs: collectedPeak,
      signalToNoiseDb,
      sampleRate: latestLevel.value?.sampleRate ?? 0,
      measuredAt: Date.now(),
    }
    if (collectedPeak >= MAX_SIGNAL_PEAK_DBFS || medianRms > MAX_SIGNAL_RMS_DBFS) {
      resultStatus.value = 'high'
    } else if (medianRms < MIN_SIGNAL_RMS_DBFS) {
      resultStatus.value = 'low'
    } else if (signalToNoiseDb < MIN_SIGNAL_TO_NOISE_DB) {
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
    publishMobileWorkflow()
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

function publishMobileWorkflow() {
  measurementPeer.publishWorkflow({
    stage: 'level',
    eyebrow: `步骤 ${levelStep()} · 音量余量`,
    title: resultTitle.value,
    instruction: resultMessage.value,
    placementHint: config.hasKnobs && !knobsConfirmed.value
      ? '请先把音响本体高低音旋钮恢复到中点 / 0，再开始测试。'
      : '手机放在主听音位的耳朵高度，麦克风朝上。测试通过后保持系统和音响音量不变。',
    levelMode: 'signal',
    levelReference: {
      noiseRmsDbfs: noiseFloorRmsDb.value,
      minimumSignalRmsDbfs: MIN_SIGNAL_RMS_DBFS,
      minimumSignalToNoiseDb: MIN_SIGNAL_TO_NOISE_DB,
      maximumPeakDbfs: MAX_SIGNAL_PEAK_DBFS,
    },
    busy: testing.value,
    progress: {
      current: resultStatus.value === 'passed' ? 1 : 0,
      total: 1,
      label: '录音余量检查',
    },
    actions: [
      {
        id: 'primary',
        label: resultStatus.value === 'idle' ? '开始音量测试' : '重新测试音量',
        enabled: mobileSignalReady
          && !testing.value
          && (!config.hasKnobs || knobsConfirmed.value),
      },
      {
        id: 'next',
        label: nextLabel.value.replace('继续：', '继续'),
        enabled: resultStatus.value === 'passed' && !testing.value,
      },
      {
        id: 'back',
        label: '返回环境噪声',
        enabled: !testing.value,
        kind: 'secondary',
      },
    ],
  })
}

onMounted(() => {
  disposeRemoteAction = measurementPeer.onRemoteAction((action) => {
    if (action === 'primary' && !testing.value) void runCalibration()
    if (action === 'next' && resultStatus.value === 'passed' && !testing.value) next()
    if (action === 'back' && !testing.value) back()
  })
  disposeStatus = measurementPeer.onStatus((status) => {
    if (status.microphoneReady) {
      startMonitor()
      publishMobileWorkflow()
    }
    if (!status.connected) {
      monitorActive = false
      mobileSignalReady = false
      errorMessage.value = '手机连接已断开，请返回上一步重新配对'
    }
  })
})

onUnmounted(() => {
  if (monitorActive) {
    try { measurementPeer.send({ type: 'stop-monitor' }) } catch {}
  }
  disposeStatus?.()
  disposeRemoteAction?.()
})

const formatDb = (value: number) => `${value.toFixed(1)} dBFS`
const next = () => router.push(routeAfterLevel(config.deviceType, config.listeningMode))
const back = () => router.push('/ambient')
</script>

<style scoped>
.level-page { width: 720px; max-width: 100%; display: grid; gap: 14px; }
.status-card { display: grid; grid-template-columns: minmax(0, 1fr) 190px; gap: 18px; align-items: center; padding: 18px 20px; border: 1px solid #e5e5e7; border-radius: 16px; background: #fff; }
.status-copy { min-width: 0; }
.eyebrow { color: #0066cc; font-size: 10px; font-weight: 700; letter-spacing: .65px; text-transform: uppercase; }
h2 { margin: 6px 0; color: #1d1d1f; font-size: 21px; }
p { margin: 0; color: #6e6e73; line-height: 1.5; }
.volume-targets, .result-metrics { display: grid; grid-template-columns: repeat(auto-fit, minmax(92px, 1fr)); gap: 7px; margin-top: 12px; }
.volume-targets span, .result-metrics span { min-width: 0; padding: 8px 9px; border-radius: 9px; background: #f5f5f7; color: #6e6e73; font-size: 9px; }
.volume-targets strong, .result-metrics strong { display: block; margin-bottom: 2px; color: #1d1d1f; font-size: 12px; font-variant-numeric: tabular-nums; white-space: nowrap; }
.result-metrics strong { font-size: 14px; }
.knob-gate { display: flex; align-items: flex-start; gap: 7px; margin-top: 12px; padding: 9px 10px; border-radius: 9px; background: #fff4df; color: #7a5200; font-size: 11px; line-height: 1.4; }
.knob-gate input { flex: none; margin-top: 2px; }
.action-area { display: grid; gap: 8px; align-content: center; }
.action-area .btn { width: 100%; }
.action-area small { color: #6e6e73; font-size: 10px; line-height: 1.45; text-align: center; }
.action-area .knob-hint { color: #9a6700; }
.action-area .program-hint { color: #315c69; }
.status-card.running { border-color: #9bc5ee; background: #f5f9fe; }
.status-card.passed { border-color: #80c990; background: #f7fcf8; }
.status-card.low, .status-card.high, .status-card.noisy, .status-card.failed { border-color: #efc27a; background: #fffaf2; }
.status-card.passed .result-metrics span { background: rgba(255,255,255,.8); }
.monitoring-grid { display: grid; grid-template-columns: minmax(0, 1.35fr) minmax(250px, .65fr); gap: 14px; align-items: start; }
.monitoring-grid > * { min-width: 0; }
.error { grid-column: 1 / -1; margin: 0; color: #b42318; font-size: 12px; }
@media (max-width: 700px) {
  .status-card, .monitoring-grid { grid-template-columns: 1fr; }
  .action-area { grid-template-columns: minmax(180px, auto) 1fr; align-items: center; }
  .action-area small { text-align: left; }
}
@media (max-width: 480px) {
  .volume-targets, .result-metrics, .action-area { grid-template-columns: 1fr; }
}
</style>
