<template>
  <WizardLayout
    title="新建测量"
    variant="device-first"
    class="signal-step"
    :current-step="ambientStep()"
    :total-steps="wizardTotalSteps(config.deviceType, config.listeningMode)"
    :can-proceed="canProceed"
    next-text="下一步"
    @next="next"
    @back="back"
  >
    <template #footer-leading>
      <span class="microphone-state" :class="{ ready: signalAvailable }" role="status">
        {{ signalAvailable ? '麦克风已就绪' : '等待麦克风音频' }}
      </span>
    </template>
    <div class="ambient-page">
      <section class="intro">
        <h2>记录环境噪声</h2>
        <p>
          静音音响，手机放在主听音位，麦克风朝上。记录期间保持安静 3 秒。
        </p>
      </section>

      <AudioWaveform class="ambient-waveform" title="环境声实时输入" @level="handleSignalLevel" @stale="clearSignal" />

      <section class="result-section" :class="profileStatus">
        <div v-if="ambientNoiseProfile || recording" class="status-line" aria-live="polite">
          <div>
          <h3>{{ statusTitle }}</h3>
          <p>{{ statusMessage }}</p>
          </div>
          <span v-if="recording" class="elapsed">
            {{ elapsedSeconds.toFixed(1) }} / 3.0 s
          </span>
        </div>

        <div v-if="ambientNoiseProfile" class="metrics">
          <div>
            <span>环境 RMS</span>
            <strong>{{ formatDb(ambientNoiseProfile.rms_dbfs) }}</strong>
          </div>
          <div>
            <span>最高峰值</span>
            <strong>{{ formatDb(ambientNoiseProfile.peak_dbfs) }}</strong>
          </div>
          <div>
            <span>记录时长</span>
            <strong>{{ formatDuration(ambientNoiseProfile.duration_seconds) }}</strong>
          </div>
        </div>

        <div v-if="recording" class="record-progress" aria-live="polite">
          <span :style="{ width: `${progressPercent}%` }"></span>
        </div>

        <button
          type="button"
          :class="canProceed ? 'btn btn-secondary' : 'btn btn-primary'"
          :disabled="recording || !signalAvailable"
          @click="recordAmbient"
        >
          {{
            recording
              ? `正在记录 ${elapsedSeconds.toFixed(1)} / 3.0 秒`
              : ambientNoiseProfile
                ? '重新记录环境声'
                : '开始记录环境声'
          }}
        </button>

        <label v-if="profileStatus === 'warning'" class="override">
          <input v-model="continueWithWarning" type="checkbox">
          <span>暂时无法进一步降低环境噪声，保留警告并继续</span>
        </label>
        <p v-if="errorMessage" class="error" role="alert">{{ errorMessage }}</p>
      </section>
    </div>
  </WizardLayout>
</template>

<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { useRouter } from 'vue-router'
import AudioWaveform from '../components/AudioWaveform.vue'
import WizardLayout from '../components/WizardLayout.vue'
import { channelLayoutForDeviceType } from '../models/speakerLayouts'
import { ambientStep, wizardTotalSteps } from '../models/workflow'
import {
  createMeasurementSession,
  submitAmbientRecording,
} from '../services/backend'
import { measurementPeer, type AudioFrame } from '../services/webrtc'
import {
  ambientNoiseProfile,
  calibrationResult,
  config,
  currentMeasurementContext,
  microphoneLevelCalibration,
  measurementResults,
  measurementSession,
  setMeasurementSession,
  usbMicrophoneCalibration,
} from '../stores/tuning'

interface SignalLevel {
  rmsDb: number
  peakDb: number
  sampleRate: number
  receivedAt: number
}

type ProfileStatus = 'idle' | 'recording' | 'passed' | 'warning' | 'failed'

const router = useRouter()
const latestLevel = ref<SignalLevel | null>(null)
const recording = ref(false)
const analyzing = ref(false)
const elapsedSeconds = ref(0)
const continueWithWarning = ref(false)
const errorMessage = ref('')
const captured: number[] = []
let capturedSampleRate = 48_000
let activeCaptureId: number | null = null
let captureSequence = 20_000
let startedAt = 0
let progressTimer = 0
let monitorActive = false
let disposeAudio: (() => void) | null = null
let disposeStatus: (() => void) | null = null
let disposeRemoteAction: (() => void) | null = null
let mobileSignalReady = false
let publishedProgressQuarter = -1

const signalAvailable = computed(() => (
  !!latestLevel.value && Date.now() - latestLevel.value.receivedAt < 2_000
))
const profileStatus = computed<ProfileStatus>(() => {
  if (recording.value) return 'recording'
  const profile = ambientNoiseProfile.value
  if (!profile) return 'idle'
  if (profile.peak_dbfs >= -3 || profile.rms_dbfs > -28) return 'warning'
  return 'passed'
})
const canProceed = computed(() => (
  profileStatus.value === 'passed'
  || (profileStatus.value === 'warning' && continueWithWarning.value)
))
const progressPercent = computed(() => Math.min(100, elapsedSeconds.value / 3 * 100))
const statusTitle = computed(() => (
  analyzing.value
    ? '正在分析环境声'
    : {
        idle: '准备记录环境声',
        recording: '正在记录环境声',
        passed: '环境噪声已记录',
        warning: '环境噪声偏高',
        failed: '环境声未记录成功',
      }[profileStatus.value]
))
const statusMessage = computed(() => (
  analyzing.value
    ? '正在生成环境噪声画像。'
    : {
        idle: '用于降低稳定背景噪声，不能消除说话声或移动声。',
        recording: '保持房间和手机静止，音响不要播放声音。',
        passed: '后续扫频会保守抑制这段稳定背景噪声。',
        warning: '建议关闭明显噪声源后重录；继续会降低低信噪比频段的可信度。',
        failed: '请检查手机音频连接后重试。',
      }[profileStatus.value]
))

async function recordAmbient() {
  if (!signalAvailable.value || recording.value) return
  errorMessage.value = ''
  continueWithWarning.value = false
  microphoneLevelCalibration.value = null
  captured.length = 0
  elapsedSeconds.value = 0
  recording.value = true
  analyzing.value = false
  publishMobileWorkflow()
  try {
    if (!measurementSession.value) {
      setMeasurementSession(await createMeasurementSession(
        channelLayoutForDeviceType(config.deviceType),
        config.listeningMode,
        currentMeasurementContext(),
        config.connectionMode === 'usb' ? usbMicrophoneCalibration.value : null,
      ))
      measurementResults.value = []
      calibrationResult.value = null
    }
    const captureId = ++captureSequence
    activeCaptureId = captureId
    measurementPeer.send({
      type: 'measurement-point',
      point: 0,
      total: 5,
      name: '主听音位 · 环境噪声画像',
    })
    measurementPeer.send({ type: 'start-measurement', captureId })
    startedAt = window.performance.now()
    progressTimer = window.setInterval(() => {
      elapsedSeconds.value = Math.min(
        3,
        (window.performance.now() - startedAt) / 1_000,
      )
      const progressQuarter = Math.floor(elapsedSeconds.value * 4)
      if (progressQuarter !== publishedProgressQuarter) {
        publishedProgressQuarter = progressQuarter
        publishMobileWorkflow()
      }
    }, 50)
    await wait(3_000)
    await measurementPeer.stopMeasurement(captureId)
    activeCaptureId = null
    elapsedSeconds.value = 3
    analyzing.value = true
    publishMobileWorkflow()
    if (captured.length < capturedSampleRate * 2) {
      throw new Error('收到的环境声不足 2 秒，请保持连接后重试')
    }
    ambientNoiseProfile.value = await submitAmbientRecording(
      capturedSampleRate,
      [...captured],
    )
  } catch (error) {
    errorMessage.value = error instanceof Error ? error.message : String(error)
  } finally {
    if (progressTimer) window.clearInterval(progressTimer)
    progressTimer = 0
    recording.value = false
    analyzing.value = false
    publishedProgressQuarter = -1
    publishMobileWorkflow()
  }
}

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
}

function handleAudio(frame: AudioFrame) {
  if (!recording.value) return
  capturedSampleRate = frame.sampleRate
  captured.push(...frame.samples)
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
  const warning = profileStatus.value === 'warning'
  measurementPeer.publishWorkflow({
    stage: 'ambient',
    eyebrow: `步骤 ${ambientStep()} · 环境噪声`,
    title: statusTitle.value,
    instruction: statusMessage.value,
    placementHint: '音响保持静音。手机放在主听音位、麦克风朝上，录制时不要触碰手机。',
    levelMode: 'ambient',
    busy: recording.value,
    progress: {
      current: recording.value ? elapsedSeconds.value : ambientNoiseProfile.value ? 3 : 0,
      total: 3,
      label: '环境声画像',
    },
    actions: [
      {
        id: 'primary',
        label: ambientNoiseProfile.value ? '重新记录环境声' : '开始记录环境声',
        enabled: mobileSignalReady && !recording.value,
      },
      {
        id: 'next',
        label: warning ? '保留警告并继续' : '继续音量测试',
        enabled: !recording.value && (canProceed.value || warning),
      },
      {
        id: 'back',
        label: '返回连接页',
        enabled: !recording.value,
        kind: 'secondary',
      },
    ],
  })
}

onMounted(() => {
  disposeAudio = measurementPeer.onAudio(handleAudio)
  disposeRemoteAction = measurementPeer.onRemoteAction((action) => {
    if (action === 'primary' && !recording.value) void recordAmbient()
    if (
      action === 'next'
      && !recording.value
      && (canProceed.value || profileStatus.value === 'warning')
    ) {
      if (profileStatus.value === 'warning') continueWithWarning.value = true
      next()
    }
    if (action === 'back' && !recording.value) back()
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
  if (progressTimer) window.clearInterval(progressTimer)
  if (activeCaptureId !== null) {
    void measurementPeer.stopMeasurement(activeCaptureId).catch(() => {})
  }
  if (monitorActive) {
    try { measurementPeer.send({ type: 'stop-monitor' }) } catch {}
  }
  disposeAudio?.()
  disposeStatus?.()
  disposeRemoteAction?.()
})

const wait = (ms: number) => new Promise((resolve) => window.setTimeout(resolve, ms))
const formatDb = (value: number) => (
  Number.isFinite(value) ? `${value.toFixed(1)} dBFS` : '—'
)
const formatDuration = (value: number) => (
  Number.isFinite(value) ? `${value.toFixed(1)} s` : '—'
)
const next = () => router.push('/level')
const back = () => router.push('/connect')
</script>

<style scoped>
.ambient-page {
  width: min(88%, 820px);
  margin: auto;
  text-align: center;
  max-width: 100%;
  display: grid;
  gap: 14px;
  color: var(--metro-text, #102a43);
}
.intro h2 {
  margin: 0 0 6px;
  color: var(--metro-text, #102a43);
  font-size: clamp(22px, 3vw, 28px);
  font-weight: 650;
  line-height: 1.35;
}
.intro p,
.status-line p {
  margin: 0;
  color: var(--metro-muted, #526a82);
  font-size: 12px;
  line-height: 1.55;
}
.ambient-page :deep(canvas) {
  border-radius: 6px;
}
.result-section {
  display: grid;
  gap: 12px;
  padding-top: 13px;
  border-top: 1px solid #d5e2f0;
}
.result-section.warning,
.result-section.failed {
  padding: 12px;
  border: 1px solid #e6c88f;
  border-left: 3px solid #c27a08;
  border-radius: 8px;
  background: #fff8ec;
}
.status-line {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 12px;
}
.status-line h3 {
  margin: 0 0 4px;
  color: var(--metro-text, #102a43);
  font-size: 15px;
  font-weight: 650;
  line-height: 1.35;
}
.elapsed {
  flex: none;
  color: #0a64c8;
  font-size: 12px;
  font-weight: 650;
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}
.metrics {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  padding: 10px 0;
  border-top: 1px solid #d9e6f2;
  border-bottom: 1px solid #d9e6f2;
}
.metrics > div {
  min-width: 0;
  padding: 0 10px;
  border-left: 1px solid #d9e6f2;
}
.metrics > div:first-child {
  padding-left: 0;
  border-left: 0;
}
.metrics span,
.metrics strong {
  display: block;
}
.metrics span {
  color: #60788f;
  font-size: 10px;
  line-height: 1.35;
}
.metrics strong {
  margin-top: 3px;
  color: var(--metro-text, #102a43);
  font-size: 14px;
  font-weight: 650;
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}
.record-progress {
  height: 4px;
  overflow: hidden;
  border-radius: 6px;
  background: #d8e5f1;
}
.record-progress span {
  display: block;
  height: 100%;
  border-radius: inherit;
  background: #0a64c8;
  transition: width .1s linear;
}
.ambient-page .btn {
  justify-self: center;
  min-width: 180px;
  border-radius: 6px;
}
.override {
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
.override input {
  flex: none;
  margin-top: 2px;
}
.waiting-note,
.error {
  margin: 0;
  font-size: 11px;
  line-height: 1.45;
}
.error {
  color: var(--metro-error, #b42318);
}
.ambient-page :is(button, input):focus-visible {
  outline: 2px solid #0a64c8;
  outline-offset: 2px;
}
@media (prefers-reduced-motion: reduce) {
  .record-progress span { transition: none; }
}
</style>
