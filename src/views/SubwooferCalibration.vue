<template>
  <WizardLayout
    title="调节模拟 2.1 低音炮"
    :current-step="subwooferStep(config.deviceType, config.listeningMode)"
    :total-steps="wizardTotalSteps(config.deviceType, config.listeningMode)"
    :can-proceed="!!subwooferIntegration && subwooferHardwareValidated && !testing"
    :next-text="subwooferIntegration ? nextLabel : '完成三次测试后继续'"
    :show-skip="canSkip"
    @next="next"
    @back="back"
    @skip="next"
  >
    <div class="subwoofer-page">
      <section class="topology-card">
        <div>
          <span class="eyebrow">共享立体声输入</span>
          <h2>低音炮不能被电脑单独静音或扫频</h2>
          <p>
            你的 3.5 mm 信号先进入低音炮，再由莲花线送往左右音箱。软件会用三次相同的双声道扫频，
            由你切换低音炮电源与相位，比较分频附近的真实响应。
          </p>
        </div>
        <div class="safety-note">
          <strong>保持不变</strong>
          <span>电脑系统音量、音响总音量、手机位置</span>
        </div>
      </section>

      <section class="test-card" :class="{ running: testing, complete: !!subwooferIntegration }">
        <div class="test-heading">
          <div>
            <span class="eyebrow">{{ stageEyebrow }}</span>
            <h3>{{ stageTitle }}</h3>
          </div>
          <span class="stage-pill">{{ completedTests }} / 3</span>
        </div>
        <p>{{ stageInstruction }}</p>

        <div v-if="!subwooferIntegration" class="control-grid">
          <div v-for="item in physicalSettings" :key="item.label">
            <span>{{ item.label }}</span>
            <strong>{{ item.value }}</strong>
          </div>
        </div>
        <label v-if="stage === 'baseline'" class="center-gate">
          <input v-model="centerConfirmed" type="checkbox" @change="publishMobileWorkflow">
          <span>{{ baselineConfirmation }}</span>
        </label>

        <SpeakerLayout3D
          class="layout-model"
          layout="2.1"
          :active-channels="activeChannels"
          compact
        />

        <AudioWaveform
          v-if="testing"
          class="test-waveform"
          title="低音炮整合测试实时输入"
          compact
        />

        <div v-if="subwooferIntegration" class="result-grid">
          <div>
            <span>分频旋钮建议</span>
            <strong>约 {{ Math.round(subwooferIntegration.recommended_crossover_hz) }} Hz</strong>
          </div>
          <div>
            <span>相位按钮建议</span>
            <strong>{{ subwooferIntegration.recommended_phase_deg }}°</strong>
          </div>
          <div>
            <span>相位优势</span>
            <strong>{{ subwooferIntegration.phase_advantage_db.toFixed(1) }} dB</strong>
          </div>
          <div>
            <span>低音炮音量</span>
            <strong>{{ levelRecommendation }}</strong>
          </div>
        </div>

        <div v-if="subwooferIntegration" class="result-note">
          <strong>{{ confidenceTitle }}</strong>
          <p>{{ confidenceMessage }}</p>
          <p v-if="!verificationComplete" class="verification-required">
            请按建议实际调整低音炮旋钮，再运行一次完整三轮测试；验证通过后才会进入后续校正。
          </p>
          <p v-else-if="!subwooferHardwareValidated" class="verification-required">
            第二轮实测已完成。请把测试中切换过的相位恢复到最终建议值，并确认旋钮已经固定。
          </p>
        </div>

        <label v-if="subwooferIntegration && verificationComplete" class="final-gate">
          <input
            v-model="subwooferHardwareValidated"
            type="checkbox"
            @change="publishMobileWorkflow"
          >
          <span>
            我已将分频设为约 {{ Math.round(subwooferIntegration.recommended_crossover_hz) }} Hz、
            相位设为 {{ subwooferIntegration.recommended_phase_deg }}°，并完成最终音量调整
          </span>
        </label>

        <button
          type="button"
          class="btn btn-primary"
          :disabled="testing || (stage === 'baseline' && !centerConfirmed)"
          @click="subwooferIntegration ? startVerification() : runCurrentTest()"
        >
          {{
            testing
              ? phaseText
              : subwooferIntegration
                ? verificationComplete ? '重新运行验证' : '按建议调整后重新验证'
                : stageButtonLabel
          }}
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
import SpeakerLayout3D from '../components/SpeakerLayout3D.vue'
import WizardLayout from '../components/WizardLayout.vue'
import {
  routeAfterSubwoofer,
  routeBeforeSubwoofer,
  subwooferStep,
  wizardTotalSteps,
} from '../models/workflow'
import {
  analyzeSubwooferIntegration,
  estimateSubwooferCrossover,
  playSubwooferTestSignal,
  submitAuxiliaryMeasurementRecording,
  type MeasurementResult,
  type SubwooferIntegrationResult,
} from '../services/backend'
import { measurementPeer } from '../services/webrtc'
import {
  config,
  measurementSession,
  subwooferHardwareValidated,
  subwooferIntegration,
} from '../stores/tuning'
import type { SpeakerChannelId } from '../models/speakerLayouts'

type TestStage = 'baseline' | 'phase-zero' | 'phase-inverted' | 'complete'

const router = useRouter()
const testing = ref(false)
const phaseText = ref('准备测试')
const errorMessage = ref('')
const centerConfirmed = ref(false)
const verificationRound = ref(false)
const verificationComplete = ref(subwooferHardwareValidated.value)
const initialRecommendation = ref<SubwooferIntegrationResult | null>(null)
const suggestedCrossover = ref<number | null>(
  subwooferIntegration.value?.recommended_crossover_hz ?? null,
)
const baseline = ref<MeasurementResult | null>(null)
const phaseZero = ref<MeasurementResult | null>(null)
const phaseInverted = ref<MeasurementResult | null>(null)
const activeChannels = ref<SpeakerChannelId[]>([])
const captured: number[] = []
let capturedSampleRate = 48_000
let captureSequence = 40_000
let activeCaptureId: number | null = null
let disposeAudio: (() => void) | null = null
let disposeStatus: (() => void) | null = null
let disposeRemoteAction: (() => void) | null = null

const stage = computed<TestStage>(() => {
  if (subwooferIntegration.value) return 'complete'
  if (!baseline.value) return 'baseline'
  if (!phaseZero.value) return 'phase-zero'
  if (!phaseInverted.value) return 'phase-inverted'
  return 'complete'
})
const completedTests = computed(() => (
  Number(!!baseline.value) + Number(!!phaseZero.value) + Number(!!phaseInverted.value)
))
const canSkip = computed(() => (
  !verificationRound.value
  && !subwooferIntegration.value
  && completedTests.value === 0
))
const stageEyebrow = computed(() => ({
  baseline: '测试 1 · 主音箱基线',
  'phase-zero': '测试 2 · 相位 0°',
  'phase-inverted': '测试 3 · 相位 180°',
  complete: verificationComplete.value ? '第二轮验证已完成' : '旋钮建议已生成',
}[stage.value]))
const stageTitle = computed(() => ({
  baseline: '关闭低音炮，测量左右音箱的低频下潜',
  'phase-zero': '开启低音炮并将相位设为 0°',
  'phase-inverted': '只把相位按钮切换到 180°',
  complete: verificationComplete.value ? '恢复并固定最终旋钮设置' : '按建议固定低音炮旋钮',
}[stage.value]))
const stageInstruction = computed(() => {
  if (stage.value === 'baseline') {
    return verificationRound.value
      ? '保持上一轮建议的分频和音量，关闭低音炮建立验证基线。不要把旋钮重新拨回中点。'
      : '先把分频和音量置于中点、相位设为 0°，确认后关闭低音炮建立左右音箱基线。手机保持在主听音位耳朵高度。'
  }
  if (stage.value === 'phase-zero') {
    return verificationRound.value
      ? `开启低音炮，保持约 ${Math.round(suggestedCrossover.value ?? 80)} Hz 和上一轮建议音量，只把相位设为 0°。`
      : `开启低音炮，将分频旋钮设到约 ${Math.round(suggestedCrossover.value ?? 80)} Hz，音量先放在中低档，再把相位设为 0°。`
  }
  if (stage.value === 'phase-inverted') {
    return '不要改动分频、低音炮音量或手机位置，只将相位按钮从 0° 切换到 180°。'
  }
  return verificationComplete.value
    ? '下面是第二轮实测结果。请恢复最终建议的相位和音量设置，再确认继续。'
    : '下面的数值来自同一位置三次实测。按建议调整后还需要完整复测一次。'
})
const baselineConfirmation = computed(() => {
  const result = initialRecommendation.value
  if (verificationRound.value && result) {
    return `我已保持约 ${Math.round(result.recommended_crossover_hz)} Hz、相位 ${result.recommended_phase_deg}° 和建议音量，并关闭低音炮准备验证`
  }
  return '我已先将低音炮分频和音量置于中点、相位设为 0°；基线测试前会关闭低音炮'
})
const physicalSettings = computed(() => {
  if (stage.value === 'baseline' && verificationRound.value) {
    return [
      { label: '低音炮电源', value: '关闭' },
      { label: '分频 / 音量', value: '保持建议值' },
      { label: '相位', value: `${initialRecommendation.value?.recommended_phase_deg ?? 0}°` },
    ]
  }
  return {
    baseline: [
      { label: '低音炮电源', value: '关闭' },
      { label: '分频 / 音量', value: '先置中点' },
      { label: '相位', value: '0°' },
    ],
    'phase-zero': [
      { label: '低音炮电源', value: '开启' },
      { label: '分频', value: `约 ${Math.round(suggestedCrossover.value ?? 80)} Hz` },
      { label: '相位', value: '0°' },
    ],
    'phase-inverted': [
      { label: '分频与音量', value: '保持不动' },
      { label: '相位', value: '180°' },
      { label: '手机', value: '主听音位不动' },
    ],
    complete: [],
  }[stage.value]
})
const stageButtonLabel = computed(() => ({
  baseline: '低音炮已关闭，开始基线测试',
  'phase-zero': '已设为 0°，开始测试',
  'phase-inverted': '已设为 180°，开始测试',
  complete: '重新测试',
}[stage.value]))
const nextLabel = computed(() => (
  config.listeningMode === 'whole-room' ? '继续全屋覆盖扫描' : '继续正式测量'
))
const levelRecommendation = computed(() => {
  const adjustment = subwooferIntegration.value?.level_adjustment_db ?? 0
  if (Math.abs(adjustment) < 1) return '保持当前'
  return adjustment > 0
    ? `小幅调高（约 +${adjustment.toFixed(1)} dB）`
    : `小幅调低（约 ${adjustment.toFixed(1)} dB）`
})
const confidenceTitle = computed(() => (
  (subwooferIntegration.value?.phase_advantage_db ?? 0) >= 1
    ? `${subwooferIntegration.value?.recommended_phase_deg}° 在分频区衔接更好`
    : '两档相位差异较小'
))
const confidenceMessage = computed(() => {
  const result = subwooferIntegration.value
  if (!result) return ''
  const integration = result.crossover_integration_db
  const integrationText = integration >= 0
    ? `低音炮让分频区平均增加 ${integration.toFixed(1)} dB。`
    : `分频区仍比主音箱基线低 ${Math.abs(integration).toFixed(1)} dB。`
  return result.phase_advantage_db >= 1
    ? `${integrationText} 相位结论只适用于当前低音炮位置和主听音位。`
    : `${integrationText} 当前两档相位接近，先采用建议值；移动低音炮后应重新测试。`
})

async function runCurrentTest() {
  if (testing.value) return
  if (stage.value === 'baseline' && !centerConfirmed.value) {
    errorMessage.value = verificationRound.value
      ? '请先确认已经保持上一轮建议设置并关闭低音炮'
      : '请先确认低音炮分频、音量在中点且相位为 0°'
    return
  }
  if (!config.outputDeviceId || !measurementSession.value) {
    errorMessage.value = '测量会话或输出设备不存在，请返回环境噪声步骤后重试'
    return
  }
  testing.value = true
  errorMessage.value = ''
  captured.length = 0
  activeChannels.value = stage.value === 'baseline'
    ? ['front-left', 'front-right']
    : ['front-left', 'front-right', 'subwoofer']
  publishMobileWorkflow()
  try {
    const captureId = ++captureSequence
    activeCaptureId = captureId
    measurementPeer.send({
      type: 'measurement-point',
      point: completedTests.value + 1,
      total: 3,
      name: stageTitle.value,
    })
    measurementPeer.send({ type: 'start-measurement', captureId })
    setPhase('采集背景噪声')
    await wait(650)
    setPhase('正在播放双声道扫频')
    await playSubwooferTestSignal(config.outputDeviceId)
    setPhase('采集房间尾响')
    await wait(850)
    await measurementPeer.stopMeasurement(captureId)
    activeCaptureId = null
    setPhase('录音已结束 · 正在分析低音炮整合')
    if (!captured.length) throw new Error('没有收到手机 PCM，请检查实时波形')
    const measurement = await submitAuxiliaryMeasurementRecording(
      capturedSampleRate,
      [...captured],
    )
    if (stage.value === 'baseline') {
      const crossover = await estimateSubwooferCrossover(measurement)
      baseline.value = measurement
      suggestedCrossover.value = crossover
    } else if (stage.value === 'phase-zero') {
      phaseZero.value = measurement
    } else if (stage.value === 'phase-inverted') {
      const result = await analyzeSubwooferIntegration(
        baseline.value!,
        phaseZero.value!,
        measurement,
      )
      phaseInverted.value = measurement
      subwooferIntegration.value = result
      verificationComplete.value = verificationRound.value
      subwooferHardwareValidated.value = false
    }
  } catch (error) {
    if (activeCaptureId !== null) {
      try { await measurementPeer.stopMeasurement(activeCaptureId) } catch {}
      activeCaptureId = null
    }
    errorMessage.value = error instanceof Error ? error.message : String(error)
  } finally {
    testing.value = false
    activeChannels.value = []
    publishMobileWorkflow()
  }
}

function resetTests(preserveRecommendation = false) {
  subwooferIntegration.value = null
  if (!preserveRecommendation) suggestedCrossover.value = null
  baseline.value = null
  phaseZero.value = null
  phaseInverted.value = null
  errorMessage.value = ''
  publishMobileWorkflow()
}

function startVerification() {
  initialRecommendation.value = subwooferIntegration.value
  verificationRound.value = true
  verificationComplete.value = false
  subwooferHardwareValidated.value = false
  centerConfirmed.value = false
  resetTests(true)
}

function setPhase(value: string) {
  phaseText.value = value
  publishMobileWorkflow()
}

function publishMobileWorkflow() {
  measurementPeer.publishWorkflow({
    stage: 'subwoofer',
    eyebrow: `步骤 ${subwooferStep(config.deviceType, config.listeningMode)} · 模拟 2.1 低音炮`,
    title: testing.value ? phaseText.value : stageTitle.value,
    instruction: stageInstruction.value,
    placementHint: subwooferIntegration.value
      ? verificationComplete.value
        ? `第二轮实测完成：请恢复分频约 ${Math.round(subwooferIntegration.value.recommended_crossover_hz)} Hz、相位 ${subwooferIntegration.value.recommended_phase_deg}°；${levelRecommendation.value}，然后确认。`
        : `先按建议调整分频约 ${Math.round(subwooferIntegration.value.recommended_crossover_hz)} Hz、相位 ${subwooferIntegration.value.recommended_phase_deg}°，${levelRecommendation.value}，然后重新验证。`
      : centerConfirmed.value
        ? '基线测试前关闭低音炮；其他旋钮保持页面要求的值。'
        : baselineConfirmation.value,
    levelMode: 'signal',
    busy: testing.value,
    progress: {
      current: completedTests.value,
      total: 3,
      label: '低音炮整合测试',
    },
    actions: [
      {
        id: 'primary',
        label: subwooferIntegration.value ? '重新验证低音炮' : stageButtonLabel.value,
        enabled: !testing.value && (stage.value !== 'baseline' || centerConfirmed.value),
      },
      {
        id: 'next',
        label: canSkip.value ? '暂时跳过此步骤' : nextLabel.value,
        enabled: !testing.value && (canSkip.value || subwooferHardwareValidated.value),
      },
      {
        id: 'back',
        label: config.listeningMode === 'whole-room' ? '返回音量测试' : '返回距离补偿',
        enabled: !testing.value,
        kind: 'secondary',
      },
    ],
  })
}

const wait = (milliseconds: number) => new Promise(
  (resolve) => window.setTimeout(resolve, milliseconds),
)
const next = () => router.push(routeAfterSubwoofer(config.listeningMode))
const back = () => router.push(routeBeforeSubwoofer(config.deviceType, config.listeningMode))

onMounted(() => {
  if (config.deviceType !== '2.1') {
    void router.replace(routeAfterSubwoofer(config.listeningMode))
    return
  }
  disposeAudio = measurementPeer.onAudio((frame) => {
    if (!testing.value) return
    capturedSampleRate = frame.sampleRate
    captured.push(...frame.samples)
  })
  disposeRemoteAction = measurementPeer.onRemoteAction((action) => {
    if (action === 'primary' && !testing.value) {
      if (subwooferIntegration.value) startVerification()
      else void runCurrentTest()
    }
    if (
      action === 'next'
      && !testing.value
      && (canSkip.value || subwooferHardwareValidated.value)
    ) next()
    if (action === 'back' && !testing.value) back()
  })
  disposeStatus = measurementPeer.onStatus((status) => {
    if (status.connected) publishMobileWorkflow()
  })
  publishMobileWorkflow()
})

onUnmounted(() => {
  if (activeCaptureId !== null) {
    void measurementPeer.stopMeasurement(activeCaptureId).catch(() => {})
  }
  disposeAudio?.()
  disposeStatus?.()
  disposeRemoteAction?.()
})
</script>

<style scoped>
.subwoofer-page { width: 760px; max-width: 100%; display: grid; gap: 14px; }
.topology-card, .test-card { padding: 20px; border: 1px solid #e5e5e7; border-radius: 16px; background: #fff; }
.topology-card { display: grid; grid-template-columns: minmax(0, 1fr) 190px; gap: 18px; align-items: center; }
.eyebrow { color: #0066cc; font-size: 10px; font-weight: 700; letter-spacing: .65px; text-transform: uppercase; }
h2, h3 { margin: 7px 0; color: #1d1d1f; }
h2 { font-size: 21px; }
h3 { font-size: 19px; }
p { margin: 0; color: #6e6e73; line-height: 1.5; }
.safety-note { padding: 12px; background: #f5f5f7; }
.safety-note strong, .safety-note span { display: block; }
.safety-note strong { color: #1d1d1f; font-size: 12px; }
.safety-note span { margin-top: 4px; color: #6e6e73; font-size: 10px; line-height: 1.45; }
.test-card.running { border-color: #9bc5ee; background: #f5f9fe; }
.test-card.complete { border-color: #80c990; background: #f7fcf8; }
.test-heading { display: flex; align-items: flex-start; justify-content: space-between; gap: 16px; }
.stage-pill { padding: 6px 9px; background: #f2f2f7; color: #515154; font-size: 11px; font-weight: 700; font-variant-numeric: tabular-nums; }
.control-grid, .result-grid { display: grid; grid-template-columns: repeat(3, 1fr); gap: 7px; margin-top: 14px; }
.control-grid div, .result-grid div { padding: 10px; background: rgba(255,255,255,.82); }
.control-grid span, .control-grid strong, .result-grid span, .result-grid strong { display: block; }
.control-grid span, .result-grid span { color: #6e6e73; font-size: 9px; }
.control-grid strong, .result-grid strong { margin-top: 3px; color: #1d1d1f; font-size: 13px; }
.result-grid { grid-template-columns: repeat(4, 1fr); }
.layout-model { margin-top: 14px; }
.test-waveform { margin-top: 14px; }
.result-note { margin-top: 12px; padding: 11px 12px; background: rgba(255,255,255,.82); }
.result-note strong { display: block; margin-bottom: 4px; color: #187a31; font-size: 12px; }
.result-note p { font-size: 11px; }
.center-gate, .final-gate { display: flex; align-items: flex-start; gap: 7px; margin-top: 12px; padding: 9px 10px; border-radius: 9px; background: #fff4df; color: #7a5200; font-size: 11px; line-height: 1.45; }
.center-gate input, .final-gate input { flex: none; margin-top: 2px; }
.final-gate { border: 1px solid #80c990; background: #f4fbf6; color: #187a31; }
.verification-required { margin-top: 6px; color: #9a6700; }
.btn { margin-top: 15px; }
.error { margin-top: 10px; color: #b42318; font-size: 12px; }
@media (max-width: 680px) {
  .topology-card, .control-grid, .result-grid { grid-template-columns: 1fr; }
}
</style>
