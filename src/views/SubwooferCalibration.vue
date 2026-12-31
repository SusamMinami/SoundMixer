<template>
  <WizardLayout
    title="调节模拟 2.1 低音炮"
    :current-step="subwooferStep(config.deviceType, config.listeningMode)"
    :total-steps="wizardTotalSteps(config.deviceType, config.listeningMode)"
    :can-proceed="
      !!subwooferIntegration
      && subwooferHardwareValidated
      && !testing
      && !clearingFormalMeasurements
    "
    :next-text="subwooferIntegration ? nextLabel : '完成三次测试后继续'"
    :show-skip="canSkip"
    @next="next"
    @back="back"
    @skip="next"
  >
    <div class="subwoofer-page">
      <section class="intro-section">
        <div class="intro-copy">
          <h2>三次测试，确定低音炮分频与相位</h2>
          <p>
            3.5 mm 信号先经过低音炮，再到左右音箱。按提示切换电源与相位，
            软件会对比分频附近的真实响应。
          </p>
        </div>
        <div class="fixed-note">
          <strong>保持不变</strong>
          <span>电脑系统音量 · 音响总音量 · 手机位置</span>
        </div>
      </section>

      <section class="test-section" :class="{ running: testing, complete: !!subwooferIntegration }">
        <div class="stage-head">
          <h3>{{ stageTitle }}</h3>
          <span class="stage-count">{{ completedTests }} / 3</span>
        </div>
        <ol class="test-steps" aria-label="三轮测试进度">
          <li
            v-for="(item, index) in testSteps"
            :key="item"
            :class="{
              done: index < completedTests,
              current: index === completedTests && stage !== 'complete',
            }"
          >
            <span class="step-mark" aria-hidden="true"></span>{{ item }}
          </li>
        </ol>
        <p class="stage-instruction">{{ stageInstruction }}</p>

        <dl v-if="!subwooferIntegration" class="control-strip">
          <div v-for="item in physicalSettings" :key="item.label">
            <dt>{{ item.label }}</dt>
            <dd>{{ item.value }}</dd>
          </div>
        </dl>
        <label v-if="stage === 'baseline'" class="test-confirm">
          <input v-model="centerConfirmed" type="checkbox" @change="publishMobileWorkflow">
          <span>{{ baselineConfirmation }}</span>
        </label>


        <AudioWaveform
          v-if="testing"
          class="test-waveform"
          title="低音炮整合测试实时输入"
          compact
        />

        <template v-if="subwooferIntegration">
          <dl class="result-grid">
            <div>
              <dt>分频旋钮建议</dt>
              <dd>{{ formatCrossover(subwooferIntegration.recommended_crossover_hz) }}</dd>
            </div>
            <div>
              <dt>相位按钮建议</dt>
              <dd>{{ formatPhase(subwooferIntegration.recommended_phase_deg) }}</dd>
            </div>
            <div>
              <dt>相位优势</dt>
              <dd>{{ formatDb(subwooferIntegration.phase_advantage_db) }}</dd>
            </div>
            <div>
              <dt>低音炮音量</dt>
              <dd>{{ levelRecommendation }}</dd>
            </div>
          </dl>

          <div class="result-note">
            <strong>{{ confidenceTitle }}</strong>
            <p>{{ confidenceMessage }}</p>
            <p v-if="!verificationComplete" class="verification-required">
              请按建议实际调整低音炮旋钮，再运行一次完整三轮测试；验证通过后才会进入后续校正。
            </p>
            <p v-else-if="!subwooferHardwareValidated" class="verification-required">
              第二轮实测已完成。请把测试中切换过的相位恢复到最终建议值，并确认旋钮已经固定。
            </p>
          </div>
        </template>
        <p
          v-if="config.deviceType === '2.1' && hasFormalMeasurements && !measurementsInvalidated"
          class="remeasure-note"
          role="status"
        >
          调整并开始低音炮测试后，当前正式测量记录会失效，后续需要重新完成正式测量。
        </p>
        <p
          v-if="measurementsInvalidated"
          class="remeasure-note cleared"
          role="status"
        >
          低音炮设置已调整：此前的正式测量记录已清空，完成本步骤后需要重新测量。
        </p>

        <label v-if="subwooferIntegration && verificationComplete" class="test-confirm final">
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
          :class="subwooferHardwareValidated ? 'btn btn-secondary' : 'btn btn-primary'"
          :disabled="
            testing
            || clearingFormalMeasurements
            || (stage === 'baseline' && !centerConfirmed)
          "
          @click="subwooferIntegration ? startVerification() : runCurrentTest()"
        >
          {{
            testing
              ? phaseText
              : clearingFormalMeasurements
                ? '正在清理旧正式测量记录…'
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
import { useSpeakerScene } from '../stores/speakerScene'
import WizardLayout from '../components/WizardLayout.vue'
import {
  routeAfterSubwoofer,
  routeBeforeSubwoofer,
  subwooferStep,
  wizardTotalSteps,
} from '../models/workflow'
import {
  analyzeSubwooferIntegration,
  clearFormalMeasurements,
  estimateSubwooferCrossover,
  playSubwooferTestSignal,
  submitAuxiliaryMeasurementRecording,
  type MeasurementResult,
  type SubwooferIntegrationResult,
} from '../services/backend'
import { measurementPeer } from '../services/webrtc'
import {
  config,
  failedMeasurements,
  measurementRecordResults,
  measurementSession,
  resetFormalMeasurements,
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
const measurementsInvalidated = ref(false)
const clearingFormalMeasurements = ref(false)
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
const hasFormalMeasurements = computed(() => (
  Object.keys(measurementRecordResults.value).length > 0
  || failedMeasurements.value.length > 0
))
const testSteps = ['主音箱基线', '相位 0°', '相位 180°']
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
  config.listeningMode === 'whole-room'
    ? '继续全屋覆盖扫描'
    : measurementsInvalidated.value
      ? '继续重新测量'
      : '继续正式测量'
))
const levelRecommendation = computed(() => {
  const adjustment = subwooferIntegration.value?.level_adjustment_db
  if (adjustment === undefined || !Number.isFinite(adjustment)) return '—'
  if (Math.abs(adjustment) < 1) return '保持当前'
  return adjustment > 0
    ? `小幅调高（约 +${adjustment.toFixed(1)} dB）`
    : `小幅调低（约 ${adjustment.toFixed(1)} dB）`
})
const formatCrossover = (value: number) => (
  Number.isFinite(value) ? `约 ${Math.round(value)} Hz` : '—'
)
const formatPhase = (value: number) => (
  Number.isFinite(value) ? `${value}°` : '—'
)
const formatDb = (value: number) => (
  Number.isFinite(value) ? `${value.toFixed(1)} dB` : '—'
)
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

async function invalidateFormalMeasurementsForSetupChange() {
  if (!hasFormalMeasurements.value) return
  await clearFormalMeasurements()
  resetFormalMeasurements()
  measurementsInvalidated.value = true
}

async function runCurrentTest() {
  if (testing.value || clearingFormalMeasurements.value) return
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
    await invalidateFormalMeasurementsForSetupChange()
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

async function startVerification() {
  if (testing.value || clearingFormalMeasurements.value) return
  errorMessage.value = ''
  const needsClearing = hasFormalMeasurements.value
  if (needsClearing) {
    clearingFormalMeasurements.value = true
    publishMobileWorkflow()
  }
  try {
    await invalidateFormalMeasurementsForSetupChange()
  } catch (error) {
    errorMessage.value = error instanceof Error ? error.message : String(error)
    clearingFormalMeasurements.value = false
    publishMobileWorkflow()
    return
  }
  clearingFormalMeasurements.value = false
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
  const busy = testing.value || clearingFormalMeasurements.value
  measurementPeer.publishWorkflow({
    stage: 'subwoofer',
    eyebrow: `步骤 ${subwooferStep(config.deviceType, config.listeningMode)} · 模拟 2.1 低音炮`,
    title: testing.value ? phaseText.value : stageTitle.value,
    instruction: stageInstruction.value,
    placementHint: subwooferIntegration.value
      ? verificationComplete.value
        ? `第二轮实测完成：请恢复分频约 ${Math.round(subwooferIntegration.value.recommended_crossover_hz)} Hz、相位 ${subwooferIntegration.value.recommended_phase_deg}°；${levelRecommendation.value}，然后确认。`
        : `先按建议调整分频约 ${Math.round(subwooferIntegration.value.recommended_crossover_hz)} Hz、相位 ${subwooferIntegration.value.recommended_phase_deg}°，${levelRecommendation.value}，然后重新验证。`
      : measurementsInvalidated.value
        ? '低音炮设置已调整，原有正式测量记录已失效；完成本步骤后需要重新测量。'
        : centerConfirmed.value
          ? '基线测试前关闭低音炮；其他旋钮保持页面要求的值。'
          : baselineConfirmation.value,
    levelMode: 'signal',
    busy,
    progress: {
      current: completedTests.value,
      total: 3,
      label: '低音炮整合测试',
    },
    actions: [
      {
        id: 'primary',
        label: subwooferIntegration.value ? '重新验证低音炮' : stageButtonLabel.value,
        enabled: !busy && (stage.value !== 'baseline' || centerConfirmed.value),
      },
      {
        id: 'next',
        label: canSkip.value ? '暂时跳过此步骤' : nextLabel.value,
        enabled: !busy && (canSkip.value || subwooferHardwareValidated.value),
      },
      {
        id: 'back',
        label: config.listeningMode === 'whole-room' ? '返回音量测试' : '返回摆位与距离',
        enabled: !busy,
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
    if (action === 'primary' && !testing.value && !clearingFormalMeasurements.value) {
      if (subwooferIntegration.value) void startVerification()
      else void runCurrentTest()
    }
    if (
      action === 'next'
      && !testing.value
      && !clearingFormalMeasurements.value
      && (canSkip.value || subwooferHardwareValidated.value)
    ) next()
    if (action === 'back' && !testing.value && !clearingFormalMeasurements.value) back()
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
useSpeakerScene(() => ({ layout: '2.1', activeChannels: activeChannels.value }))
</script>

<style scoped>
.subwoofer-page {
  width: 720px;
  max-width: 100%;
  display: grid;
  gap: 14px;
  color: var(--metro-text, #102a43);
}
.intro-section {
  display: grid;
  grid-template-columns: minmax(0, 1fr) 210px;
  gap: 18px;
  align-items: start;
}
.intro-copy h2 {
  margin: 0 0 6px;
  color: var(--metro-text, #102a43);
  font-size: 17px;
  font-weight: 650;
  line-height: 1.35;
}
.intro-copy p,
.stage-instruction {
  margin: 0;
  color: var(--metro-muted, #526a82);
  font-size: 12px;
  line-height: 1.55;
}
.fixed-note {
  padding: 2px 0 2px 12px;
  border-left: 2px solid #9fc5e8;
  color: var(--metro-muted, #526a82);
  font-size: 11px;
  line-height: 1.5;
}
.fixed-note strong,
.fixed-note span {
  display: block;
}
.fixed-note strong {
  margin-bottom: 2px;
  color: var(--metro-text, #102a43);
  font-weight: 650;
}
.test-section {
  display: grid;
  gap: 12px;
  padding: 15px;
  border: 1px solid #d5e2f0;
  border-radius: 8px;
  background: #f5faff;
}
.test-section.running {
  border-left-color: #0a64c8;
}
.test-section.complete {
  border-left-color: #4b9a68;
}
.stage-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 12px;
}
.stage-head h3 {
  margin: 0;
  color: var(--metro-text, #102a43);
  font-size: 16px;
  font-weight: 650;
  line-height: 1.4;
}
.stage-count {
  flex: none;
  padding-top: 3px;
  color: #0a64c8;
  font-size: 11px;
  font-weight: 650;
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}
.test-steps {
  display: flex;
  flex-wrap: wrap;
  gap: 8px 18px;
  margin: 0;
  padding: 0;
  list-style: none;
  color: #60788f;
  font-size: 11px;
}
.test-steps li {
  display: flex;
  align-items: center;
  gap: 6px;
}
.step-mark {
  width: 16px;
  height: 4px;
  border-radius: 4px;
  background: #cbdbe9;
}
.test-steps li.done {
  color: #36566f;
}
.test-steps li.current {
  color: var(--metro-text, #102a43);
  font-weight: 650;
}
.test-steps li.done .step-mark,
.test-steps li.current .step-mark {
  background: #0a64c8;
}
.control-strip,
.result-grid {
  display: grid;
  margin: 0;
  padding: 10px 0;
  border-top: 1px solid #d9e6f2;
  border-bottom: 1px solid #d9e6f2;
}
.control-strip {
  grid-template-columns: repeat(3, minmax(0, 1fr));
}
.result-grid {
  grid-template-columns: repeat(4, minmax(0, 1fr));
}
.control-strip > div,
.result-grid > div {
  min-width: 0;
  padding: 0 10px;
  border-left: 1px solid #d9e6f2;
}
.control-strip > div:first-child,
.result-grid > div:first-child {
  padding-left: 0;
  border-left: 0;
}
.control-strip dt,
.control-strip dd,
.result-grid dt,
.result-grid dd {
  margin: 0;
}
.control-strip dt,
.result-grid dt {
  color: #60788f;
  font-size: 10px;
  line-height: 1.35;
}
.control-strip dd,
.result-grid dd {
  margin-top: 3px;
  color: var(--metro-text, #102a43);
  font-size: 13px;
  font-weight: 650;
  line-height: 1.4;
  font-variant-numeric: tabular-nums;
}
.test-confirm {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  color: #27455e;
  font-size: 11px;
  line-height: 1.5;
  cursor: pointer;
}
.test-confirm.final {
  padding-top: 2px;
}
.test-confirm input {
  flex: none;
  margin-top: 2px;
  accent-color: #0a64c8;
}
.test-section :deep(.test-waveform) {
  margin: 0;
  padding: 0;
  border: 0;
  border-radius: 0;
  background: transparent;
  box-shadow: none;
}
.test-section :deep(.test-waveform canvas) {
  border: 1px solid #d9e6f2;
  border-radius: 6px;
  background: #f9fcff;
}
.result-note {
  display: grid;
  gap: 5px;
  padding: 2px 0 2px 11px;
  border-left: 3px solid #0a64c8;
}
.result-note strong {
  color: var(--metro-text, #102a43);
  font-size: 12px;
  font-weight: 650;
}
.result-note p {
  margin: 0;
  color: var(--metro-muted, #526a82);
  font-size: 11px;
  line-height: 1.5;
}
.result-note .verification-required {
  color: #7a5200;
}
.remeasure-note {
  margin: 0;
  padding: 9px 11px;
  border-left: 3px solid #c27a08;
  border-radius: 0 6px 6px 0;
  background: #fff8ec;
  color: #6e4a00;
  font-size: 11px;
  line-height: 1.5;
}
.remeasure-note.cleared {
  border-left-color: #0a64c8;
  background: #eef6fd;
  color: #245273;
}
.subwoofer-page .btn {
  width: 100%;
  border-radius: 6px;
}
.error {
  margin: 0;
  color: var(--metro-error, #b42318);
  font-size: 11px;
  line-height: 1.45;
}
.subwoofer-page :is(button, input):focus-visible {
  outline: 2px solid #0a64c8;
  outline-offset: 2px;
}
@media (max-width: 680px) {
  .intro-section,
  .control-strip,
  .result-grid {
    grid-template-columns: 1fr;
  }
  .control-strip > div,
  .result-grid > div {
    padding: 8px 0;
    border-top: 1px solid #d9e6f2;
    border-left: 0;
  }
  .control-strip > div:first-child,
  .result-grid > div:first-child {
    padding-top: 0;
    border-top: 0;
  }
  .control-strip > div:last-child,
  .result-grid > div:last-child {
    padding-bottom: 0;
  }
}
</style>
