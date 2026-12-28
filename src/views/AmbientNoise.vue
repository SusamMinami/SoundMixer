<template>
  <WizardLayout
    title="记录环境噪声"
    :current-step="ambientStep()"
    :total-steps="wizardTotalSteps(config.deviceType, config.listeningMode)"
    :can-proceed="canProceed"
    next-text="继续：校准测量音量"
    @next="next"
    @back="back"
  >
    <div class="ambient-page">
      <section class="instruction-card">
        <span class="eyebrow">噪声画像</span>
        <h2>保持音响静音，记录 3 秒房间环境声</h2>
        <p>
          手机继续放在主听音位并保持麦克风朝上。关闭空调强风、说话声和系统提示音，录制期间不要触碰手机。
        </p>
        <div class="hints">
          <span>音响不播放声音</span>
          <span>保持主听音位</span>
          <span>后续按频谱保守抑制</span>
        </div>
      </section>

      <AudioWaveform title="环境声实时输入" @level="handleSignalLevel" />

      <section class="profile-card" :class="profileStatus">
        <div>
          <span class="eyebrow">环境噪声分析</span>
          <h3>{{ statusTitle }}</h3>
          <p>{{ statusMessage }}</p>
        </div>

        <div v-if="ambientNoiseProfile" class="metrics">
          <span>
            <strong>{{ formatDb(ambientNoiseProfile.rms_dbfs) }}</strong>
            环境 RMS
          </span>
          <span>
            <strong>{{ formatDb(ambientNoiseProfile.peak_dbfs) }}</strong>
            最高峰值
          </span>
          <span>
            <strong>{{ ambientNoiseProfile.duration_seconds.toFixed(1) }} s</strong>
            画像长度
          </span>
        </div>

        <div v-if="recording" class="record-progress" aria-live="polite">
          <span :style="{ width: `${progressPercent}%` }"></span>
        </div>

        <button
          type="button"
          class="btn btn-primary"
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
        <p v-if="!signalAvailable" class="waiting-note">
          正在等待手机实时音频，请确认手机麦克风权限和连接状态。
        </p>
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
    ? '录音已结束 · 正在分析环境声'
    : {
        idle: '准备建立房间噪声画像',
        recording: '正在记录环境声',
        passed: '环境噪声适合测量',
        warning: '环境噪声偏高',
        failed: '环境声记录失败',
      }[profileStatus.value]
))
const statusMessage = computed(() => (
  analyzing.value
    ? '手机已停止本段 PCM 写入，电脑正在生成环境噪声画像。'
    : {
        idle: '该画像用于降低稳定背景噪声的影响，不会声称删除突发说话声或移动声。',
        recording: '请保持房间和手机静止，音响不要播放任何声音。',
        passed: '后续每次扫频都会使用该噪声功率谱做保相位的最低增益抑制。',
        warning: '建议关闭明显噪声源后重录；继续测量时低信噪比频段的可信度会降低。',
        failed: '请检查手机音频连接后重新记录。',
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

function handleSignalLevel(level: SignalLevel) {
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
      mobileSignalReady = false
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
const formatDb = (value: number) => `${value.toFixed(1)} dBFS`
const next = () => router.push('/level')
const back = () => router.push('/connect')
</script>

<style scoped>
.ambient-page { width: 720px; max-width: 100%; display: grid; gap: 14px; }
.instruction-card, .profile-card { padding: 20px; border: 1px solid #e5e5e7; border-radius: 16px; background: #fff; }
.eyebrow { color: #0066cc; font-size: 10px; font-weight: 700; letter-spacing: .65px; text-transform: uppercase; }
h2, h3 { margin: 7px 0; color: #1d1d1f; }
h2 { font-size: 22px; }
h3 { font-size: 18px; }
p { margin: 0; color: #6e6e73; line-height: 1.5; }
.hints { display: flex; flex-wrap: wrap; gap: 8px; margin-top: 15px; }
.hints span { padding: 6px 9px; border-radius: 999px; background: #f2f2f7; color: #515154; font-size: 11px; }
.profile-card { display: grid; grid-template-columns: 1fr auto; gap: 16px; align-items: center; }
.profile-card.passed { border-color: #80c990; background: #f7fcf8; }
.profile-card.warning, .profile-card.failed { border-color: #efc27a; background: #fffaf2; }
.metrics { grid-column: 1 / -1; display: grid; grid-template-columns: repeat(3, 1fr); gap: 8px; }
.metrics span { padding: 10px; border-radius: 10px; background: rgba(255,255,255,.8); color: #6e6e73; font-size: 10px; }
.metrics strong { display: block; margin-bottom: 2px; color: #1d1d1f; font-size: 14px; font-variant-numeric: tabular-nums; }
.record-progress { grid-column: 1 / -1; height: 5px; overflow: hidden; border-radius: 999px; background: #e5e5e7; }
.record-progress span { display: block; height: 100%; border-radius: inherit; background: #0066cc; transition: width .1s linear; }
.override { grid-column: 1 / -1; display: flex; align-items: flex-start; gap: 9px; color: #6e6e73; font-size: 12px; cursor: pointer; }
.waiting-note, .error { grid-column: 1 / -1; font-size: 12px; }
.error { color: #b42318; }
@container (max-width: 640px) {
  .profile-card { grid-template-columns: 1fr; }
  .metrics { grid-template-columns: 1fr; }
}
@media (prefers-reduced-motion: reduce) {
  .record-progress span { transition: none; }
}
</style>
