<template>
  <WizardLayout
    title="自动检查音响摆位"
    :current-step="placementStep(config.deviceType)"
    :total-steps="wizardTotalSteps(config.deviceType, config.listeningMode)"
    :can-proceed="canProceed"
    next-text="继续距离补偿"
    @next="next"
    @back="back"
  >
    <div class="placement-page">
      <section class="test-card" :class="testStatus">
        <div class="test-header">
          <div>
            <span class="eyebrow">左右声道对称性</span>
            <h2>{{ statusTitle }}</h2>
          </div>
          <span class="status-pill" aria-live="polite">{{ statusLabel }}</span>
        </div>
        <p>{{ statusMessage }}</p>

        <SpeakerLayout3D
          class="placement-model"
          :layout="layoutId"
          :active-channels="activeChannels"
          show-angles
          compact
        />

        <AudioWaveform
          v-if="testing"
          class="live-waveform"
          title="摆位测试实时输入"
          compact
        />

        <div v-if="testing" class="test-progress" aria-live="polite">
          <span class="progress-line"></span>
          <strong>{{ phaseText }}</strong>
        </div>

        <div v-if="placementResult" class="metrics">
          <div>
            <strong>{{ formatSignedDb(placementResult.levelDifferenceDb) }}</strong>
            <span>左减右平均电平</span>
          </div>
          <div>
            <strong>{{ placementResult.shapeDifferenceDb.toFixed(1) }} dB</strong>
            <span>归一化频响差</span>
          </div>
          <div>
            <strong>200 Hz–4 kHz</strong>
            <span>判断频段</span>
          </div>
          <div>
            <strong>{{ formatSoftwareTrim(placementResult.softwareTrimDb) }}</strong>
            <span>软件配平建议</span>
          </div>
        </div>

        <ul v-if="placementResult" class="recommendations">
          <li v-for="message in placementResult.messages" :key="message">{{ message }}</li>
        </ul>

        <button class="btn btn-primary" :disabled="testing" @click="runPlacementTest">
          {{ testing ? '正在测试左右声道…' : placementResult ? '调整后重新测试' : '开始自动摆位测试' }}
        </button>

        <label v-if="testStatus === 'warning'" class="override">
          <input v-model="continueWithWarning" type="checkbox">
          <span>房间条件暂时无法继续调整，保留警告并继续距离补偿</span>
        </label>
        <p v-if="errorMessage" class="error" role="alert">{{ errorMessage }}</p>
      </section>

      <section class="manual-card">
        <span class="eyebrow">测试边界</span>
        <h3>自动测试后仍需保留的三项目视检查</h3>
        <div class="manual-grid">
          <div v-for="(check, index) in manualChecks" :key="check.title">
            <span>{{ index + 1 }}</span>
            <strong>{{ check.title }}</strong>
            <p>{{ check.detail }}</p>
          </div>
        </div>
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
  activeChannelsForSweep,
  channelLayoutForDeviceType,
  layoutForDeviceType,
  type SpeakerChannelId,
} from '../models/speakerLayouts'
import {
  placementStep,
  routeBeforePlacement,
  usesSubwooferSetup,
  wizardTotalSteps,
} from '../models/workflow'
import {
  createMeasurementSession,
  playMeasurementSweep,
  submitAuxiliaryMeasurementRecording,
  type MeasurementResult,
} from '../services/backend'
import { measurementPeer } from '../services/webrtc'
import {
  calibrationResult,
  config,
  currentMeasurementContext,
  measurementResults,
  measurementSession,
  setMeasurementSession,
  usbMicrophoneCalibration,
} from '../stores/tuning'

interface PlacementResult {
  passed: boolean
  levelDifferenceDb: number
  shapeDifferenceDb: number
  softwareTrimDb: [number, number]
  messages: string[]
}

type TestStatus = 'idle' | 'running' | 'passed' | 'warning' | 'failed'

const router = useRouter()
const testing = ref(false)
const testStatus = ref<TestStatus>('idle')
const phaseText = ref('')
const errorMessage = ref('')
const placementResult = ref<PlacementResult | null>(null)
const continueWithWarning = ref(false)
const activeChannels = ref<SpeakerChannelId[]>([])
const captured: number[] = []
let capturedSampleRate = 48_000
let captureSequence = 1000
let activeCaptureId: number | null = null
let disposeAudio: (() => void) | null = null
let disposeStatus: (() => void) | null = null
let disposeRemoteAction: (() => void) | null = null

const manualChecks = computed(() => [
  {
    title: '高音单元接近耳朵高度',
    detail: '单点手机录音不能可靠判断垂直角度，请确认左右高度一致。',
  },
  {
    title: '音箱前方没有遮挡',
    detail: '显示器、桌面物品或家具会造成自动测试看到的左右频响差。',
  },
  {
    title: usesSubwooferSetup(config.deviceType) ? '暂不调节低音炮' : '保持音响设置不变',
    detail: usesSubwooferSetup(config.deviceType)
      ? '低音炮分频、相位和音量会在距离测试之后单独测量并验证。'
      : '摆位检查与正式测量期间不要调整音量或音调旋钮。',
  },
])

const canProceed = computed(() => (
  testStatus.value === 'passed'
  || (testStatus.value === 'warning' && continueWithWarning.value)
))
const layoutId = computed(() => layoutForDeviceType(config.deviceType))

const statusTitle = computed(() => ({
  idle: '手机保持在主听音位',
  running: '正在比较左右声道',
  passed: '左右声道在主听音位较为对称',
  warning: '检测到需要调整的摆位差异',
  failed: '摆位测试未完成',
}[testStatus.value]))

const statusLabel = computed(() => ({
  idle: '待测试',
  running: '测试中',
  passed: '通过',
  warning: '建议调整',
  failed: '失败',
}[testStatus.value]))

const statusMessage = computed(() => ({
  idle: '将分别播放左右扫频，比较主听音位的中频电平和频响形状。测试期间请保持手机不动。',
  running: '测试约需 13 秒。请保持房间安静，不要移动手机。',
  passed: '自动检查没有发现明显左右不平衡。下一步先完成距离补偿，再进入后续测量。',
  warning: '根据下面建议调整音箱后重新测试。该判断不替代卷尺和目视检查。',
  failed: '检查实时波形、手机连接和输出设备后重新测试。',
}[testStatus.value]))

async function runPlacementTest() {
  if (!config.outputDeviceId) {
    errorMessage.value = '请返回设备选择页指定输出设备'
    return
  }
  testing.value = true
  testStatus.value = 'running'
  errorMessage.value = ''
  placementResult.value = null
  continueWithWarning.value = false
  publishMobileWorkflow()
  try {
    if (!measurementSession.value) {
      setMeasurementSession(await createMeasurementSession(
        channelLayoutForDeviceType(config.deviceType),
        config.listeningMode,
        currentMeasurementContext(),
        config.connectionMode === 'usb' ? usbMicrophoneCalibration.value : null,
      ))
    }
    measurementResults.value = []
    calibrationResult.value = null
    measurementPeer.send({
      type: 'measurement-point',
      point: 1,
      total: 5,
      name: '主听音位 · 摆位检查',
    })
    const left = await captureChannel(0, '正在播放左声道扫频')
    const right = await captureChannel(1, '正在播放右声道扫频')
    placementResult.value = compareChannels(left, right)
    testStatus.value = placementResult.value.passed ? 'passed' : 'warning'
  } catch (error) {
    if (activeCaptureId !== null) {
      try { await measurementPeer.stopMeasurement(activeCaptureId) } catch {}
      activeCaptureId = null
    }
    testStatus.value = 'failed'
    errorMessage.value = error instanceof Error ? error.message : String(error)
  } finally {
    testing.value = false
    activeChannels.value = []
    publishMobileWorkflow()
  }
}

async function captureChannel(
  channel: number,
  label: string,
): Promise<MeasurementResult> {
  captured.length = 0
  const captureId = ++captureSequence
  activeCaptureId = captureId
  activeChannels.value = activeChannelsForSweep(layoutId.value, channel)
  measurementPeer.send({ type: 'start-measurement', captureId })
  setPhase('采集背景噪声')
  await wait(650)
  setPhase(label)
  await playMeasurementSweep(channel, config.outputDeviceId)
  setPhase('采集房间尾响')
  await wait(850)
  await measurementPeer.stopMeasurement(captureId)
  activeCaptureId = null
  setPhase('录音已结束 · 正在分析左右摆位')
  if (!captured.length) throw new Error('没有收到手机 PCM，请检查实时波形')
  return submitAuxiliaryMeasurementRecording(
    capturedSampleRate,
    [...captured],
  )
}

function compareChannels(
  left: MeasurementResult,
  right: MeasurementResult,
): PlacementResult {
  const indices = left.frequencies_hz
    .map((frequency, index) => ({ frequency, index }))
    .filter(({ frequency, index }) => (
      frequency >= 200
      && frequency <= 4000
      && Number.isFinite(left.magnitude_db[index])
      && Number.isFinite(right.magnitude_db[index])
    ))
    .map(({ index }) => index)
  if (indices.length < 8) throw new Error('左右声道有效频率点不足')

  const leftMean = average(indices.map((index) => left.magnitude_db[index]))
  const rightMean = average(indices.map((index) => right.magnitude_db[index]))
  const levelDifferenceDb = leftMean - rightMean
  const shapeDifferenceDb = Math.sqrt(average(indices.map((index) => {
    const leftNormalized = left.magnitude_db[index] - leftMean
    const rightNormalized = right.magnitude_db[index] - rightMean
    return (leftNormalized - rightNormalized) ** 2
  })))
  const messages: string[] = []
  const softwareTrimDb: [number, number] = [0, 0]

  if (Math.abs(levelDifferenceDb) > 3) {
    const louder = levelDifferenceDb > 0 ? '左' : '右'
    const quieter = levelDifferenceDb > 0 ? '右' : '左'
    messages.push(`${louder}声道约高 ${Math.abs(levelDifferenceDb).toFixed(1)} dB；检查${quieter}音箱是否更远、被遮挡或音量设置不同。`)
  }
  if (shapeDifferenceDb > 5.5) {
    messages.push(`左右频响形状差 ${shapeDifferenceDb.toFixed(1)} dB；检查距墙距离、桌面反射和内倾角是否对称。`)
  }
  if (!messages.length) {
    messages.push('左右平均电平差不超过 3 dB，频响形状差处于当前测试阈值内。')
  }
  if (Math.abs(levelDifferenceDb) >= 0.5) {
    const attenuation = Math.min(Math.abs(levelDifferenceDb), 6)
    const louderIndex = levelDifferenceDb > 0 ? 0 : 1
    const louder = louderIndex === 0 ? '左' : '右'
    softwareTrimDb[louderIndex] = -attenuation
    messages.push(
      `生成正式校正时会仅衰减较响的${louder}声道约 ${attenuation.toFixed(1)} dB，不提升较弱声道；最终值以主听音位正式测量为准。`,
    )
  } else {
    messages.push('左右差低于 0.5 dB，不写入软件电平配平。')
  }
  return {
    passed: Math.abs(levelDifferenceDb) <= 3 && shapeDifferenceDb <= 5.5,
    levelDifferenceDb,
    shapeDifferenceDb,
    softwareTrimDb,
    messages,
  }
}

const average = (values: number[]) => values.reduce((sum, value) => sum + value, 0) / values.length
const wait = (ms: number) => new Promise((resolve) => window.setTimeout(resolve, ms))
const formatSignedDb = (value: number) => `${value > 0 ? '+' : ''}${value.toFixed(1)} dB`
const formatSoftwareTrim = ([left, right]: [number, number]) => (
  left < -0.05
    ? `左 ${left.toFixed(1)} dB`
    : right < -0.05
      ? `右 ${right.toFixed(1)} dB`
      : '无需配平'
)
const next = () => router.push('/distance')
const back = () => router.push(routeBeforePlacement(config.deviceType))

function setPhase(value: string) {
  phaseText.value = value
  publishMobileWorkflow()
}

function publishMobileWorkflow() {
  const warning = testStatus.value === 'warning'
  measurementPeer.publishWorkflow({
    stage: 'placement',
    eyebrow: `步骤 ${placementStep(config.deviceType)} · 音响摆位`,
    title: testing.value ? phaseText.value || statusTitle.value : statusTitle.value,
    instruction: statusMessage.value,
    placementHint: warning
      ? placementResult.value?.messages.join(' ') || '根据桌面端建议调整左右音箱后重新测试。'
      : '确认高音单元接近耳朵高度、左右距墙和内倾角尽量对称、音箱前方没有遮挡。',
    levelMode: 'signal',
    busy: testing.value,
    actions: [
      {
        id: 'primary',
        label: placementResult.value ? '调整后重新测试' : '开始摆位测试',
        enabled: !testing.value,
      },
      {
        id: 'next',
        label: warning ? '保留警告并继续' : '继续距离补偿',
        enabled: !testing.value && (testStatus.value === 'passed' || warning),
      },
      {
        id: 'back',
        label: '返回音量测试',
        enabled: !testing.value,
        kind: 'secondary',
      },
    ],
  })
}

onMounted(() => {
  disposeAudio = measurementPeer.onAudio((frame) => {
    if (!testing.value) return
    capturedSampleRate = frame.sampleRate
    captured.push(...frame.samples)
  })
  disposeRemoteAction = measurementPeer.onRemoteAction((action) => {
    if (action === 'primary' && !testing.value) void runPlacementTest()
    if (
      action === 'next'
      && !testing.value
      && (testStatus.value === 'passed' || testStatus.value === 'warning')
    ) {
      if (testStatus.value === 'warning') continueWithWarning.value = true
      next()
    }
    if (action === 'back' && !testing.value) back()
  })
  disposeStatus = measurementPeer.onStatus((status) => {
    if (status.connected) publishMobileWorkflow()
  })
})

onUnmounted(() => {
  disposeAudio?.()
  disposeStatus?.()
  disposeRemoteAction?.()
  if (activeCaptureId !== null) {
    void measurementPeer.stopMeasurement(activeCaptureId).catch(() => {})
  }
})
</script>

<style scoped>
.placement-page { width: 760px; max-width: 100%; display: grid; gap: 14px; }
.test-card, .manual-card { padding: 22px; border: 1px solid #e5e5e7; border-radius: 18px; background: #fff; }
.test-card.passed { border-color: #80c990; background: #f7fcf8; }
.test-card.warning, .test-card.failed { border-color: #efc27a; background: #fffaf2; }
.test-header { display: flex; align-items: flex-start; justify-content: space-between; gap: 16px; }
.eyebrow { color: #0066cc; font-size: 10px; font-weight: 700; letter-spacing: .65px; text-transform: uppercase; }
h2, h3 { margin: 7px 0; color: #1d1d1f; }
h2 { font-size: 23px; }
h3 { font-size: 17px; }
p { margin: 0; color: #6e6e73; line-height: 1.5; }
.status-pill { padding: 7px 10px; border-radius: 999px; background: #f2f2f7; color: #6e6e73; font-size: 11px; font-weight: 600; white-space: nowrap; }
.passed .status-pill { background: #e3f6e8; color: #187a31; }
.warning .status-pill, .failed .status-pill { background: #fff1d6; color: #8a4b08; }
.live-waveform { margin-top: 16px; }
.placement-model { margin-top: 16px; }
.test-progress { display: flex; align-items: center; gap: 10px; margin: 16px 0; color: #0066cc; font-size: 13px; }
.progress-line { width: 34px; height: 3px; border-radius: 3px; background: #0066cc; }
.metrics { display: grid; grid-template-columns: repeat(4, 1fr); gap: 8px; margin: 17px 0; }
.metrics div { padding: 12px; border-radius: 11px; background: rgba(255,255,255,.8); }
.metrics strong, .metrics span { display: block; }
.metrics strong { color: #1d1d1f; font-size: 15px; font-variant-numeric: tabular-nums; }
.metrics span { margin-top: 3px; color: #6e6e73; font-size: 10px; }
.recommendations { margin: 0 0 16px; padding-left: 20px; color: #515154; font-size: 13px; line-height: 1.55; }
.btn { margin-top: 18px; }
.override { display: flex; align-items: flex-start; gap: 9px; margin-top: 14px; color: #6e6e73; font-size: 12px; line-height: 1.45; cursor: pointer; }
.override input { margin-top: 2px; accent-color: #0066cc; }
.error { margin-top: 12px; color: #b42318; font-size: 12px; }
.manual-grid { display: grid; grid-template-columns: repeat(3, 1fr); gap: 9px; margin-top: 14px; }
.manual-grid div { padding: 13px; border-radius: 11px; background: #f5f5f7; }
.manual-grid span { display: grid; place-items: center; width: 24px; height: 24px; margin-bottom: 9px; border-radius: 50%; background: #e1e1e6; color: #515154; font-size: 11px; font-weight: 700; }
.manual-grid strong { display: block; margin-bottom: 5px; color: #1d1d1f; font-size: 12px; }
.manual-grid p { font-size: 11px; }
@media (max-width: 660px) {
  .metrics, .manual-grid { grid-template-columns: 1fr; }
}
</style>
