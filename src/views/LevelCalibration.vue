<template>
  <WizardLayout
    title="新建测量"
    variant="device-first"
    class="signal-step"
    :current-step="levelStep()"
    :total-steps="wizardTotalSteps(config.deviceType, config.listeningMode)"
    :can-proceed="resultStatus === 'passed' && (!config.hasKnobs || knobsConfirmed)"
    next-text="下一步"
    @next="next"
    @back="back"
  >
    <template #footer-leading>
      <span class="microphone-state" :class="{ ready: signalAvailable }" role="status">
        {{ signalAvailable ? '麦克风已就绪' : '等待麦克风音频' }}
      </span>
    </template>
    <div class="level-page">
      <section class="status-section" :class="resultStatus">
        <div class="status-copy" aria-live="polite">
          <template v-if="resultStatus === 'idle'">
            <h2>校准测量音量</h2>
            <p>
              手机放在耳边高度，麦克风朝上。请先调低音量，再逐渐调到舒适、不刺耳。
            </p>
            <label v-if="config.hasKnobs" class="knob-confirm">
              <input v-model="knobsConfirmed" type="checkbox">
              <span>我已将音响本体的高低音旋钮恢复到中点 / 0，再开始测试</span>
            </label>
          </template>
          <template v-else>
            <h2>{{ resultTitle }}</h2>
            <p>{{ resultMessage }}</p>
            <div v-if="result" class="result-metrics">
              <div>
                <span>测试 RMS</span>
                <strong>{{ formatDb(result.rmsDb) }}</strong>
              </div>
              <div>
                <span>底噪基线</span>
                <strong>{{ formatDb(result.noiseRmsDb) }}</strong>
              </div>
              <div>
                <span>最高峰值</span>
                <strong>{{ formatDb(result.peakDb) }}</strong>
              </div>
              <div>
                <span>相对底噪</span>
                <strong>{{ formatDelta(result.signalToNoiseDb) }}</strong>
              </div>
            </div>
          </template>
        </div>
        <AudioWaveform
          class="level-waveform"
          title="主听音位实时输入"
          compact
          :minimum-good-rms-db="MIN_SIGNAL_RMS_DBFS"
          @level="handleSignalLevel" @stale="clearSignal"
        />
        <div class="level-readout">
          <div class="level-track" aria-hidden="true">
            <div v-if="latestLevel" class="level-fill" :class="levelTone"
              :style="{ width: meterPosition(latestLevel.rmsDb) }"></div>
            <span v-if="recordedFloor != null" class="floor-mark"
              :style="{ left: meterPosition(recordedFloor) }"></span>
          </div>
          <span>环境底噪 {{ recordedFloor == null ? '—' : formatDb(recordedFloor) }}</span>
          <span>输入电平 {{ latestLevel ? formatDb(latestLevel.rmsDb) : '—' }}</span>
        </div>
        <div class="action-area">
          <button
            type="button"
            :class="
              resultStatus === 'passed' && (!config.hasKnobs || knobsConfirmed)
                ? 'btn btn-secondary'
                : 'btn btn-primary'
            "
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
        </div>
        <p v-if="errorMessage" class="error" role="alert">{{ errorMessage }}</p>
      </section>


    </div>
  </WizardLayout>
</template>

<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { useRouter } from 'vue-router'
import AudioWaveform from '../components/AudioWaveform.vue'
import { useSpeakerScene } from '../stores/speakerScene'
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
const recordedFloor = computed(() => {
  const db = ambientNoiseProfile.value?.rms_dbfs
  return typeof db === 'number' && Number.isFinite(db) ? db : null
})
const meterPosition = (db: number) => `${Math.min(100, Math.max(0, (db + 96) / 96 * 100))}%`
const levelTone = computed(() => {
  const input = latestLevel.value
  if (!input) return ''
  if (input.peakDb >= MAX_SIGNAL_PEAK_DBFS || input.rmsDb > -10) return 'hot'
  return input.rmsDb < MIN_SIGNAL_RMS_DBFS ? 'low' : ''
})
const layoutId = computed(() => layoutForDeviceType(config.deviceType))
const nextLabel = computed(() => {
  return config.listeningMode === 'whole-room'
    ? usesSubwooferSetup(config.deviceType) ? '继续：调节低音炮' : '继续：全屋覆盖扫描'
    : '继续：摆位与距离'
})
const calibrationActiveChannels = computed<SpeakerChannelId[]>(() => {
  if (!testing.value) return []
  const channels: SpeakerChannelId[] = ['front-left', 'front-right']
  if (layoutId.value === '2.1') channels.push('subwoofer')
  return channels
})

const resultTitle = computed(() => ({
  idle: '把测试噪声调到舒适音量',
  running: '正在播放 3 秒测试噪声',
  passed: '音量通过，保持当前设置',
  low: '测试信号偏低',
  high: '测试信号过高',
  noisy: '与底噪差距不足',
  failed: '没有收到完整测试信号',
}[resultStatus.value]))

const resultMessage = computed(() => ({
  idle: '调好音量后再开始，后续扫频会沿用当前设置。',
  running: '保持手机和音量不动。',
  passed: '保持当前音量和旋钮位置，后续扫频无需继续调大。',
  low: '小幅提高系统或音响音量，再重新测试。',
  high: '降低系统或音响音量，避免扫频时手机削波。',
  noisy: '先降低环境噪声；仍偏高时再小幅提高音量重测。',
  failed: '检查实时波形是否持续更新，再重新播放测试噪声。',
}[resultStatus.value]))

function clearSignal() {
  latestLevel.value = null
  if (!mobileSignalReady) return
  mobileSignalReady = false
  publishMobileWorkflow()
}

function handleSignalLevel(level: SignalLevel) {
  if (errorMessage.value === '手机连接已断开，请返回上一步重新配对') errorMessage.value = ''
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
      clearSignal()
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

const formatDb = (value: number) => (
  Number.isFinite(value) ? `${value.toFixed(1)} dBFS` : '—'
)
const formatDelta = (value: number) => (
  Number.isFinite(value) ? `${value.toFixed(1)} dB` : '—'
)
const next = () => router.push(routeAfterLevel(config.deviceType, config.listeningMode))
const back = () => router.push('/ambient')
useSpeakerScene(() => ({ layout: layoutId.value, activeChannels: calibrationActiveChannels.value }))
</script>

<style scoped>
.level-page {
  width: min(88%, 820px);
  margin: auto;
  text-align: center;
  max-width: 100%;
  display: grid;
  gap: 14px;
  color: var(--metro-text, #102a43);
}
.status-section {
  display: grid;
  gap: 12px;
  padding: 10px;
}
.status-section.running {
  border-left: 3px solid #0a64c8;
}
.status-section.low,
.status-section.high,
.status-section.noisy,
.status-section.failed {
  border-color: #e6c88f;
  border-left: 3px solid #c27a08;
  background: #fff8ec;
}
.status-copy {
  min-width: 0;
  display: grid;
  gap: 8px;
}
.status-copy h2 {
  margin: 0;
  color: var(--metro-text, #102a43);
  font-size: clamp(22px, 3vw, 28px);
  font-weight: 650;
  line-height: 1.35;
}
.status-copy p {
  margin: 0;
  color: var(--metro-muted, #526a82);
  font-size: 12px;
  line-height: 1.55;
}
.level-readout {
  display: flex;
  flex-wrap: wrap;
  justify-content: space-between;
  gap: 8px;
  font-size: 12px;
  color: #49647b;
  font-variant-numeric: tabular-nums;
}
.level-track { position: relative; width: 100%; height: 9px; background: #dce6f0; }
.level-fill { height: 100%; background: #578fae; }
.level-fill.low { background: #859ba9; }
.level-fill.hot { background: #be765a; }
.floor-mark { position: absolute; top: -4px; bottom: -4px; width: 2px; background: #253f58; }
.level-page :deep(.signal-monitor .metrics) { display: none; }
.result-metrics span,
.result-metrics strong {
  display: block;
}
.result-metrics span {
  color: #60788f;
  font-size: 10px;
  line-height: 1.35;
}
.result-metrics {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  border-top: 1px solid #d9e6f2;
}
.result-metrics > div {
  min-width: 0;
  padding: 9px 10px;
  border-bottom: 1px solid #d9e6f2;
}
.result-metrics > div:nth-child(odd) {
  padding-left: 0;
}
.result-metrics > div:nth-child(even) {
  border-left: 1px solid #d9e6f2;
}
.result-metrics strong {
  margin-top: 3px;
  color: var(--metro-text, #102a43);
  font-size: 15px;
  font-weight: 650;
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}
.knob-confirm {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  padding: 9px 10px;
  border-radius: 6px;
  background: #fff2d8;
  color: #6e4a00;
  font-size: 11px;
  line-height: 1.45;
  cursor: pointer;
}
.knob-confirm input {
  flex: none;
  margin-top: 2px;
}
.action-area {
  display: grid;
  gap: 7px;
}
.level-page .btn {
  justify-self: center;
  min-width: 180px;
  border-radius: 6px;
}
.waiting-note,
.program-hint,
.error {
  margin: 0;
  font-size: 11px;
  line-height: 1.45;
}
.waiting-note,
.program-hint {
  color: var(--metro-muted, #526a82);
}
.error {
  color: var(--metro-error, #b42318);
}
.level-page :deep(canvas) {
  border-radius: 6px;
}
.level-page :is(button, input):focus-visible {
  outline: 2px solid #0a64c8;
  outline-offset: 2px;
}
</style>
