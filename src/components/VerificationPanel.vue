<template>
  <section class="verification-panel" :class="{ complete: allComplete }">
    <div class="verification-header">
      <div>
        <span class="eyebrow">真实校正后复测</span>
        <h2>{{ panelTitle }}</h2>
        <p>
          {{
            wholeRoom
              ? '保持校正开启，再按原路径移动手机完成逐声道空间复测。'
              : '手机回到主听音位并保持不动，系统会逐声道重放安全扫频。'
          }}
        </p>
      </div>
      <button
        type="button"
        class="btn btn-primary"
        :disabled="verifying || !ready || !measurementSession"
        @click="runVerification"
      >
        {{ verifying ? '正在真实复测…' : allComplete ? '重新验证' : '开始校正后验证' }}
      </button>
    </div>

    <div v-if="verificationResults.length" class="verification-metrics">
      <span><strong>{{ averageBeforeError.toFixed(1) }} dB</strong>校正前实测误差</span>
      <span><strong>{{ averageVerifiedError.toFixed(1) }} dB</strong>校正后实测误差</span>
      <span :class="{ improved: averageImprovement > 0, regressed: averageImprovement < 0 }">
        <strong>{{ formatSigned(averageImprovement) }} dB</strong>真实改善
      </span>
      <span
        v-if="lowMidSummary"
        :class="{
          improved: lowMidSummary.after < lowMidSummary.before,
          regressed: lowMidSummary.after > lowMidSummary.before,
        }"
      >
        <strong>{{ lowMidSummary.before.toFixed(1) }} → {{ lowMidSummary.after.toFixed(1) }} dB</strong>
        100–300 Hz 实测误差
      </span>
      <span
        v-if="midrangeSummary"
        :class="{
          improved: midrangeSummary.after < midrangeSummary.before,
          regressed: midrangeSummary.after > midrangeSummary.before,
        }"
      >
        <strong>{{ midrangeSummary.before.toFixed(1) }} → {{ midrangeSummary.after.toFixed(1) }} dB</strong>
        300 Hz–2 kHz 中频保护
      </span>
      <span v-if="hasResidual" :class="{ improved: residualImprovement > 0, regressed: residualImprovement < 0 }">
        <strong>{{ averageBeforeResidual.toFixed(1) }} → {{ averageVerifiedResidual.toFixed(1) }} dB</strong>
        失真 + 噪声残差估计
      </span>
      <span
        v-if="stereoBalance"
        :class="{
          improved: Math.abs(stereoBalance.after) < Math.abs(stereoBalance.before),
          regressed: Math.abs(stereoBalance.after) > Math.abs(stereoBalance.before),
        }"
      >
        <strong>
          {{ formatBalance(stereoBalance.before) }} → {{ formatBalance(stereoBalance.after) }}
        </strong>
        左右主位中频电平差
      </span>
    </div>

    <div v-if="verificationResults.length" class="channel-results">
      <div
        v-for="result in verificationResults"
        :key="result.id"
        :class="{ improved: result.improvement_db > 0, regressed: result.improvement_db < 0 }"
      >
        <strong>{{ result.label }}</strong>
        <span>前 {{ result.before_error_db.toFixed(1) }} dB</span>
        <span>后 {{ result.verified_error_db.toFixed(1) }} dB</span>
        <small>{{ formatSigned(result.improvement_db) }} dB</small>
      </div>
    </div>

    <div v-if="verifying" class="live-status" aria-live="polite">
      <div>
        <strong>{{ phaseText }}</strong>
        <span>{{ currentChannelLabel }} · {{ currentChannelIndex + 1 }}/{{ channelCount }}</span>
      </div>
      <AudioWaveform title="校正后复测实时输入" compact />
    </div>

    <p v-if="allComplete" class="result-note" :class="{ warning: averageImprovement <= 0 }">
      {{
        averageImprovement > 0
          ? '真实复测优于校正前主听音位记录。建议仍用 A/B 试听检查音色和声像。'
          : '真实复测没有改善，请不要仅依据预测曲线继续使用；建议返回微调或检查测量一致性。'
      }}
    </p>
    <p v-if="stereoBalance" class="balance-note">
      左右 RMS 误差表示频响形状偏离目标，不等于哪边更响。上方电平差使用未归一化的
      200–1,000 Hz 主听音位参考；系统会在差值达到 0.5 dB 时仅衰减较响一侧，最多
      6 dB，并由当前真实复测检查配平后的结果。
    </p>
    <p v-if="!ready" class="waiting-note">
      请先应用并启用校正，再开始真实复测。
    </p>
    <p v-if="errorMessage" class="error" role="alert">{{ errorMessage }}</p>
  </section>
</template>

<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from 'vue'
import AudioWaveform from './AudioWaveform.vue'
import {
  playVerificationRoomScanSignal,
  playVerificationSweep,
  submitVerificationRecording,
} from '../services/backend'
import { measurementPeer } from '../services/webrtc'
import {
  config,
  measurementSession,
  verificationResults,
} from '../stores/tuning'

const props = defineProps<{
  ready: boolean
}>()
const emit = defineEmits<{
  busy: [value: boolean]
}>()

const verifying = ref(false)
const currentChannelIndex = ref(0)
const phaseText = ref('准备复测')
const errorMessage = ref('')
const captured: number[] = []
let capturedSampleRate = 48_000
let captureSequence = 80_000
let activeCaptureId: number | null = null
let disposeAudio: (() => void) | null = null
let disposeRemoteAction: (() => void) | null = null

const wholeRoom = computed(() => config.listeningMode === 'whole-room')
const channelCount = computed(() => measurementSession.value?.channels.length ?? 0)
const currentChannelLabel = computed(
  () => measurementSession.value?.channels[currentChannelIndex.value]?.label ?? '当前声道',
)
const allComplete = computed(() => (
  channelCount.value > 0 && verificationResults.value.length === channelCount.value
))
const panelTitle = computed(() => (
  allComplete.value
    ? averageImprovement.value > 0
      ? '真实复测确认校正有效'
      : '真实复测未确认改善'
    : '不要只相信预测曲线'
))
const averageBeforeError = computed(() => average(
  verificationResults.value.map((result) => result.before_error_db),
))
const averageVerifiedError = computed(() => average(
  verificationResults.value.map((result) => result.verified_error_db),
))
const averageImprovement = computed(
  () => averageBeforeError.value - averageVerifiedError.value,
)
const lowMidSummary = computed(() => summarizeBand(
  verificationResults.value.flatMap((result) => {
    const before = result.low_mid_before_error_db
    const after = result.low_mid_verified_error_db
    return Number.isFinite(before) && Number.isFinite(after)
      ? [{ before: before as number, after: after as number }]
      : []
  }),
))
const midrangeSummary = computed(() => summarizeBand(
  verificationResults.value.flatMap((result) => {
    const before = result.midrange_before_error_db
    const after = result.midrange_verified_error_db
    return Number.isFinite(before) && Number.isFinite(after)
      ? [{ before: before as number, after: after as number }]
      : []
  }),
))
const residualPairs = computed(() => verificationResults.value
  .filter((result) => (
    Number.isFinite(result.before_residual_db)
    && Number.isFinite(result.verified_residual_db)
  )))
const hasResidual = computed(() => residualPairs.value.length > 0)
const averageBeforeResidual = computed(() => average(
  residualPairs.value.map((result) => result.before_residual_db as number),
))
const averageVerifiedResidual = computed(() => average(
  residualPairs.value.map((result) => result.verified_residual_db as number),
))
const residualImprovement = computed(
  () => averageBeforeResidual.value - averageVerifiedResidual.value,
)
const stereoBalance = computed(() => {
  const left = verificationResults.value.find((result) => result.id === 'front-left')
  const right = verificationResults.value.find((result) => result.id === 'front-right')
  if (
    !left
    || !right
    || !Number.isFinite(left.before_reference_level_db)
    || !Number.isFinite(right.before_reference_level_db)
    || !Number.isFinite(left.verified_reference_level_db)
    || !Number.isFinite(right.verified_reference_level_db)
  ) return null
  return {
    before: left.before_reference_level_db - right.before_reference_level_db,
    after: left.verified_reference_level_db - right.verified_reference_level_db,
  }
})

async function runVerification() {
  const session = measurementSession.value
  if (!props.ready || !session || !config.outputDeviceId || verifying.value) return
  verifying.value = true
  emit('busy', true)
  errorMessage.value = ''
  verificationResults.value = []
  publishMobileWorkflow()
  try {
    for (const [channelIndex, channel] of session.channels.entries()) {
      currentChannelIndex.value = channelIndex
      captured.length = 0
      const captureId = ++captureSequence
      activeCaptureId = captureId
      measurementPeer.send({
        type: 'measurement-point',
        point: channelIndex + 1,
        total: session.channels.length,
        name: `校正后验证 · ${channel.label}`,
      })
      measurementPeer.send({ type: 'start-measurement', captureId })
      if (wholeRoom.value) {
        setPhase(`移动复测 ${channel.label}`)
        await playVerificationRoomScanSignal(channel.output_channel, 12, config.outputDeviceId)
      } else {
        setPhase(`稳定录音 · ${channel.label}`)
        await wait(650)
        setPhase(`播放 ${channel.label} 校正后扫频`)
        await playVerificationSweep(channel.output_channel, config.outputDeviceId)
        setPhase('采集房间尾响')
        await wait(850)
      }
      await measurementPeer.stopMeasurement(captureId)
      activeCaptureId = null
      setPhase(`${channel.label}录音已结束 · 正在分析`)
      const result = await submitVerificationRecording(
        channelIndex,
        capturedSampleRate,
        [...captured],
      )
      verificationResults.value = [...verificationResults.value, result]
      publishMobileWorkflow()
    }
  } catch (error) {
    if (activeCaptureId !== null) {
      try { await measurementPeer.stopMeasurement(activeCaptureId) } catch {}
      activeCaptureId = null
    }
    errorMessage.value = error instanceof Error ? error.message : String(error)
  } finally {
    verifying.value = false
    emit('busy', false)
    publishMobileWorkflow()
  }
}

function setPhase(value: string) {
  phaseText.value = value
  publishMobileWorkflow()
}

function publishMobileWorkflow() {
  measurementPeer.publishWorkflow({
    stage: 'verification',
    eyebrow: '校正后真实验证',
    title: verifying.value ? phaseText.value : panelTitle.value,
    instruction: wholeRoom.value
      ? '按正式全屋扫描相同路线缓慢移动手机。'
      : '手机固定在主听音位耳朵高度，等待全部声道复测完成。',
    placementHint: '保持校正开启，不要调整系统音量、音响旋钮或手机麦克风方向。',
    levelMode: 'signal',
    busy: verifying.value,
    progress: {
      current: verificationResults.value.length,
      total: channelCount.value,
      label: '已验证声道',
    },
    actions: [
      {
        id: 'primary',
        label: allComplete.value ? '重新验证' : '开始真实复测',
        enabled: props.ready && !verifying.value && !!measurementSession.value,
      },
    ],
  })
}

onMounted(() => {
  disposeAudio = measurementPeer.onAudio((frame) => {
    if (!verifying.value) return
    capturedSampleRate = frame.sampleRate
    captured.push(...frame.samples)
  })
  disposeRemoteAction = measurementPeer.onRemoteAction((action) => {
    if (action === 'primary' && !verifying.value) void runVerification()
  })
})

onUnmounted(() => {
  if (activeCaptureId !== null) {
    void measurementPeer.stopMeasurement(activeCaptureId).catch(() => {})
  }
  disposeAudio?.()
  disposeRemoteAction?.()
  emit('busy', false)
})

const wait = (milliseconds: number) => new Promise(
  (resolve) => window.setTimeout(resolve, milliseconds),
)
const average = (values: number[]) => (
  values.length ? values.reduce((sum, value) => sum + value, 0) / values.length : 0
)
function summarizeBand(
  pairs: Array<{ before: number, after: number }>,
): { before: number, after: number } | null {
  if (!pairs.length) return null
  return {
    before: average(pairs.map((pair) => pair.before)),
    after: average(pairs.map((pair) => pair.after)),
  }
}
const formatSigned = (value: number) => `${value > 0 ? '+' : ''}${value.toFixed(1)}`
const formatBalance = (value: number) => {
  if (Math.abs(value) < 0.1) return '基本持平'
  return `${value > 0 ? '左高' : '右高'} ${Math.abs(value).toFixed(1)} dB`
}
</script>

<style scoped>
.verification-panel { margin-top: 16px; padding: 17px; border: 1px solid #d8d8dc; border-radius: 12px; background: #fafafc; }
.verification-panel.complete { border-color: #80c990; background: #f7fcf8; }
.verification-header { display: flex; align-items: center; justify-content: space-between; gap: 18px; }
.verification-header > div { min-width: 0; }
.verification-header .btn { flex: 0 0 auto; }
.eyebrow { color: #0066cc; font-size: 10px; font-weight: 700; letter-spacing: .65px; text-transform: uppercase; }
h2 { margin: 5px 0 3px; color: #1d1d1f; font-size: 18px; }
p { margin: 0; color: #6e6e73; font-size: 11px; line-height: 1.5; }
.verification-metrics { display: grid; grid-template-columns: repeat(auto-fit, minmax(145px, 1fr)); gap: 8px; margin-top: 14px; }
.verification-metrics span { padding: 11px; border-radius: 9px; background: #fff; color: #6e6e73; font-size: 9px; }
.verification-metrics strong { display: block; margin-bottom: 2px; color: #1d1d1f; font-size: 15px; }
.verification-metrics .improved strong, .channel-results .improved small { color: #187a31; }
.verification-metrics .regressed strong, .channel-results .regressed small { color: #b42318; }
.channel-results { display: grid; grid-template-columns: repeat(auto-fit, minmax(170px, 1fr)); gap: 7px; margin-top: 8px; }
.channel-results div { display: grid; grid-template-columns: 1fr auto auto auto; gap: 7px; align-items: center; padding: 9px; border-radius: 8px; background: rgba(255,255,255,.82); font-size: 9px; }
.channel-results strong { color: #1d1d1f; }
.channel-results span { color: #6e6e73; }
.channel-results small { font-weight: 700; }
.live-status { display: grid; grid-template-columns: 180px 1fr; gap: 10px; align-items: start; margin-top: 12px; }
.live-status > div { padding: 10px; border-radius: 9px; background: #eef6fd; }
.live-status strong, .live-status span { display: block; }
.live-status strong { color: #1d1d1f; font-size: 11px; }
.live-status span { margin-top: 3px; color: #6e6e73; font-size: 9px; }
.result-note, .balance-note, .waiting-note, .error { margin-top: 11px; }
.result-note { color: #187a31; }
.result-note.warning { color: #9a6700; }
.balance-note { padding-top: 9px; border-top: 1px solid #d8d8dc; color: #515154; }
.error { color: #b42318; }
@media (max-width: 700px) {
  .verification-header { align-items: stretch; flex-direction: column; }
  .verification-metrics, .live-status { grid-template-columns: 1fr; }
}
</style>
