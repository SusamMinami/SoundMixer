<template>
  <WizardLayout
    title="音箱距离与到达时间"
    :current-step="distanceStep(config.deviceType)"
    :total-steps="wizardTotalSteps(config.deviceType, config.listeningMode)"
    :can-proceed="!!distanceCompensation && !testing"
    :next-text="distanceCompensation ? nextLabel : '完成测试后继续'"
    :show-skip="!distanceCompensation"
    @next="next"
    @back="back"
    @skip="next"
  >
    <div class="distance-page">
      <section class="explanation-card">
        <div>
          <span class="eyebrow">独立时钟校正</span>
          <h2>一次连续录音，分离时钟漂移与声学距离</h2>
          <p>
            手机固定在主听音位。系统连续播放三轮短探测信号，并用左前置的首尾锚点拟合录音时钟；
            只把拟合后的逐声道残差用于距离补偿。
            5.1 的 LFE 不参与几何距离测试，继续交由功放 bass management 管理。
          </p>
        </div>
        <div class="method-grid">
          <span><strong>共同启动偏移</strong>由拟合截距消除</span>
          <span><strong>采样时钟漂移</strong>由多锚点斜率校正</span>
          <span><strong>房间反射与误检</strong>由三轮重复性拒绝</span>
        </div>
      </section>

      <section class="test-card" :class="{ running: testing, passed: !!distanceCompensation }">
        <div>
          <span class="eyebrow">相对到达时间</span>
          <h3>{{ testTitle }}</h3>
          <p>{{ testMessage }}</p>
        </div>

        <div v-if="testing" class="test-progress" aria-live="polite">
          <span :style="{ width: `${progressPercent}%` }"></span>
        </div>

        <AudioWaveform
          v-if="testing"
          title="距离探测实时输入"
          compact
        />

        <div v-if="distanceCompensation" class="result-list">
          <article
            v-for="channel in distanceCompensation.channels"
            :key="channel.id"
          >
            <div>
              <strong>{{ channel.label }}</strong>
              <small>相对左前置 {{ formatSigned(channel.relative_distance_m, ' m') }}</small>
            </div>
            <span>
              <strong>{{ channel.compensation_delay_ms.toFixed(2) }} ms</strong>
              应用延迟
            </span>
            <span>
              <strong>{{ channel.repeatability_ms.toFixed(2) }} ms</strong>
              三轮离散度
            </span>
          </article>
        </div>

        <button
          type="button"
          class="btn btn-primary"
          :disabled="testing"
          @click="runDistanceTest"
        >
          {{ testing ? phaseText : distanceCompensation ? '重新测试距离' : '开始距离补偿测试' }}
        </button>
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
import {
  distanceStep,
  routeAfterDistance,
  usesSubwooferSetup,
  wizardTotalSteps,
} from '../models/workflow'
import {
  playDistanceTestSignal,
  prepareDistanceTest,
  submitDistanceRecording,
} from '../services/backend'
import { measurementPeer } from '../services/webrtc'
import {
  config,
  distanceCompensation,
  measurementSession,
} from '../stores/tuning'

const router = useRouter()
const testing = ref(false)
const phaseText = ref('准备测试')
const errorMessage = ref('')
const elapsedSeconds = ref(0)
const expectedSeconds = ref(1)
const captured: number[] = []
let capturedSampleRate = 48_000
let captureSequence = 30_000
let activeCaptureId: number | null = null
let progressTimer = 0
let startedAt = 0
let publishedProgressBucket = -1
let disposeAudio: (() => void) | null = null
let disposeStatus: (() => void) | null = null
let disposeRemoteAction: (() => void) | null = null

const progressPercent = computed(
  () => Math.min(100, elapsedSeconds.value / expectedSeconds.value * 100),
)
const nextLabel = computed(() => (
  usesSubwooferSetup(config.deviceType) ? '继续低音炮调节' : '继续正式测量'
))
const testTitle = computed(() => (
  testing.value
    ? phaseText.value
    : distanceCompensation.value
      ? '距离补偿测试已通过'
      : '保持手机和音箱位置不动'
))
const testMessage = computed(() => {
  if (testing.value) {
    return '请保持安静。探测音会依次从每只音箱播放，不要移动手机或调整音量。'
  }
  if (distanceCompensation.value) {
    return `检测到录音时钟漂移 ${formatSigned(distanceCompensation.value.clock_drift_ppm, ' ppm')}，已从距离结果中扣除。`
  }
  return '该测试只计算音箱之间的相对距离和对齐延迟，不声称测得手机到音箱的绝对米数。'
})

async function runDistanceTest() {
  if (testing.value) return
  if (!config.outputDeviceId || !measurementSession.value) {
    errorMessage.value = '测量会话或输出设备不存在，请返回后重试'
    return
  }
  testing.value = true
  errorMessage.value = ''
  captured.length = 0
  elapsedSeconds.value = 0
  distanceCompensation.value = null
  publishMobileWorkflow()
  try {
    const info = await prepareDistanceTest()
    expectedSeconds.value = info.duration_seconds + 0.8
    const captureId = ++captureSequence
    activeCaptureId = captureId
    measurementPeer.send({
      type: 'measurement-point',
      point: 1,
      total: 1,
      name: `距离补偿 · ${info.channel_count} 声道 × ${info.repeats} 轮`,
    })
    measurementPeer.send({ type: 'start-measurement', captureId })
    phaseText.value = '稳定手机与录音时钟'
    startedAt = window.performance.now()
    progressTimer = window.setInterval(() => {
      elapsedSeconds.value = Math.min(
        expectedSeconds.value,
        (window.performance.now() - startedAt) / 1_000,
      )
      const bucket = Math.floor(elapsedSeconds.value * 2)
      if (bucket !== publishedProgressBucket) {
        publishedProgressBucket = bucket
        publishMobileWorkflow()
      }
    }, 100)
    await wait(300)
    phaseText.value = '正在依次播放多声道探测音'
    publishMobileWorkflow()
    await playDistanceTestSignal(config.outputDeviceId)
    phaseText.value = '正在收集最后的房间尾响'
    publishMobileWorkflow()
    await wait(400)
    await measurementPeer.stopMeasurement(captureId)
    activeCaptureId = null
    phaseText.value = '录音已结束 · 正在拟合时钟漂移与相对距离'
    publishMobileWorkflow()
    distanceCompensation.value = await submitDistanceRecording(
      capturedSampleRate,
      [...captured],
    )
  } catch (error) {
    if (activeCaptureId !== null) {
      try { await measurementPeer.stopMeasurement(activeCaptureId) } catch {}
      activeCaptureId = null
    }
    errorMessage.value = error instanceof Error ? error.message : String(error)
  } finally {
    if (progressTimer) window.clearInterval(progressTimer)
    progressTimer = 0
    publishedProgressBucket = -1
    testing.value = false
    publishMobileWorkflow()
  }
}

function publishMobileWorkflow() {
  measurementPeer.publishWorkflow({
    stage: 'distance',
    eyebrow: `步骤 ${distanceStep(config.deviceType)} · 距离补偿`,
    title: testTitle.value,
    instruction: testMessage.value,
    placementHint: '手机固定在主听音位耳朵高度，麦克风朝上；三轮测试期间不要移动。',
    levelMode: 'signal',
    busy: testing.value,
    progress: {
      current: elapsedSeconds.value,
      total: expectedSeconds.value,
      label: '连续多声道探测',
    },
    actions: [
      {
        id: 'primary',
        label: distanceCompensation.value ? '重新测试距离' : '开始距离测试',
        enabled: !testing.value,
      },
      {
        id: 'next',
        label: distanceCompensation.value ? nextLabel.value : '跳过距离补偿',
        enabled: !testing.value,
      },
      {
        id: 'back',
        label: '返回摆位检查',
        enabled: !testing.value,
        kind: 'secondary',
      },
    ],
  })
}

const wait = (ms: number) => new Promise((resolve) => window.setTimeout(resolve, ms))
const formatSigned = (value: number, unit: string) => `${value > 0 ? '+' : ''}${value.toFixed(2)}${unit}`
const next = () => router.push(routeAfterDistance(config.deviceType, config.listeningMode))
const back = () => router.push('/placement')

onMounted(() => {
  if (config.listeningMode === 'whole-room') {
    void router.replace('/measure')
    return
  }
  disposeAudio = measurementPeer.onAudio((frame) => {
    if (!testing.value) return
    capturedSampleRate = frame.sampleRate
    captured.push(...frame.samples)
  })
  disposeRemoteAction = measurementPeer.onRemoteAction((action) => {
    if (action === 'primary' && !testing.value) void runDistanceTest()
    if (action === 'next' && !testing.value) next()
    if (action === 'back' && !testing.value) back()
  })
  disposeStatus = measurementPeer.onStatus((status) => {
    if (status.connected) publishMobileWorkflow()
  })
})

onUnmounted(() => {
  if (progressTimer) window.clearInterval(progressTimer)
  if (activeCaptureId !== null) {
    void measurementPeer.stopMeasurement(activeCaptureId).catch(() => {})
  }
  disposeAudio?.()
  disposeStatus?.()
  disposeRemoteAction?.()
})
</script>

<style scoped>
.distance-page { width: 760px; max-width: 100%; display: grid; gap: 14px; }
.explanation-card, .test-card { padding: 20px; border: 1px solid #e5e5e7; border-radius: 16px; background: #fff; }
.eyebrow { color: #0066cc; font-size: 10px; font-weight: 700; letter-spacing: .65px; text-transform: uppercase; }
h2, h3 { margin: 7px 0; color: #1d1d1f; }
h2 { font-size: 21px; }
h3 { font-size: 19px; }
p { margin: 0; color: #6e6e73; line-height: 1.5; }
.method-grid { display: grid; grid-template-columns: repeat(3, 1fr); gap: 7px; margin-top: 14px; }
.method-grid span { padding: 9px; background: #f5f5f7; color: #6e6e73; font-size: 10px; }
.method-grid strong { display: block; margin-bottom: 3px; color: #1d1d1f; }
.test-card.running { border-color: #9bc5ee; background: #f5f9fe; }
.test-card.passed { border-color: #80c990; background: #f7fcf8; }
.test-progress { height: 5px; margin: 14px 0; overflow: hidden; background: #e5e5e7; }
.test-progress span { display: block; height: 100%; background: #0066cc; transition: width .1s linear; }
.result-list { display: grid; gap: 6px; margin-top: 14px; }
.result-list article { display: grid; grid-template-columns: minmax(0, 1fr) 120px 120px; gap: 10px; align-items: center; padding: 10px 12px; background: rgba(255,255,255,.82); }
.result-list strong, .result-list small, .result-list span { display: block; }
.result-list small, .result-list span { color: #6e6e73; font-size: 10px; }
.result-list span strong { margin-bottom: 2px; color: #1d1d1f; font-size: 13px; }
.btn { margin-top: 16px; }
.error { margin-top: 12px; color: #b42318; font-size: 12px; }
@container (max-width: 640px) {
  .method-grid { grid-template-columns: 1fr; }
  .result-list article { grid-template-columns: 1fr 1fr; }
  .result-list article div { grid-column: 1 / -1; }
}
</style>
