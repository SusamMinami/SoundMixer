<template>
  <WizardLayout
    title="目标曲线"
    :current-step="curveStep(config.deviceType, config.listeningMode)"
    :total-steps="wizardTotalSteps(config.deviceType, config.listeningMode)"
    :can-proceed="!generating"
    :next-text="generating ? '正在生成…' : isPro ? '生成校正' : '生成结果预览'"
    @next="next"
    @back="back"
  >
    <div class="curve-page">
      <div class="presets">
        <button
          v-for="preset in presets"
          :key="preset.id"
          :class="{ active: config.targetCurve === preset.id }"
          @click="selectPreset(preset.id)"
        >
          <strong>{{ preset.name }}</strong>
          <span>{{ preset.desc }}</span>
        </button>
      </div>
      <p class="preset-note">
        名称表示当前简化目标模型的听感方向，不代表通过标准认证或对某个房间的精确复刻。
      </p>

      <section v-if="measurementSummary" class="pre-correction">
        <div class="summary-heading">
          <div>
            <span class="eyebrow">校正前概览 · {{ measurementSummary.pointCount }} 个位置</span>
            <h2>先看测量，再决定目标</h2>
          </div>
          <span class="summary-reference">相对 300–1,000 Hz 中频归一化</span>
        </div>
        <div class="summary-grid">
          <div>
            <strong>{{ formatSignedDb(measurementSummary.lowDb) }}</strong>
            <span>20–200 Hz 低频</span>
          </div>
          <div>
            <strong>{{ formatSignedDb(measurementSummary.midDb) }}</strong>
            <span>200–2,000 Hz 中频</span>
          </div>
          <div>
            <strong>{{ formatSignedDb(measurementSummary.highDb) }}</strong>
            <span>2–8 kHz 高频</span>
          </div>
          <div>
            <strong>{{ measurementSummary.spatialSpreadDb.toFixed(1) }} dB</strong>
            <span>200–8,000 Hz 位置差异</span>
          </div>
        </div>
        <p class="measurement-hypothesis">
          <strong>测量提示：</strong>{{ measurementHypothesis }}
          这是基于本次频响的听感假设，不是对房间或音箱故障的诊断。
        </p>
        <div class="decision-grid">
          <div>
            <span>当前目标</span>
            <strong>{{ selectedPreset.name }}</strong>
            <small>{{ selectedPreset.desc }}</small>
          </div>
          <div>
            <span>处理方式</span>
            <strong>{{ methodTitle }}</strong>
            <small>{{ methodDescription }}</small>
          </div>
          <div>
            <span>预期取舍</span>
            <strong>{{ expectedTradeoff }}</strong>
            <small>应用后仍建议用真实复测和 A/B 听感确认。</small>
          </div>
        </div>
      </section>

      <section v-if="config.hasKnobs" class="hardware-first">
        <div>
          <span class="eyebrow">硬件优先建议</span>
          <h2>先确认音响本体音调，再生成校正</h2>
          <p>{{ hardwareAdvice }}</p>
          <small>高低音旋钮只能改变宽带倾向，不能修复窄带房间峰值或深零点。</small>
        </div>
        <button
          type="button"
          class="btn btn-secondary"
          :disabled="hardwareAdjusting"
          @click="remeasureAfterHardwareAdjust"
        >
          {{ hardwareAdjusting ? '正在清理旧测量…' : '调整后返回重新测量' }}
        </button>
      </section>

      <section class="panel">
        <canvas ref="curveCanvas" width="760" height="300"></canvas>
        <div class="legend">
          <span><i class="measured"></i>{{ wholeRoom ? '全屋空间平均' : '五点平均' }}</span>
          <span><i class="target"></i>目标曲线</span>
        </div>

        <div class="controls">
          <label>
            <span>低频偏好 <strong>{{ formatDb(config.bassAdjust) }}</strong></span>
            <input v-model.number="config.bassAdjust" type="range" min="-3" max="3" step="0.5">
          </label>
          <label>
            <span>高频偏好 <strong>{{ formatDb(config.trebleAdjust) }}</strong></span>
            <input v-model.number="config.trebleAdjust" type="range" min="-3" max="3" step="0.5">
          </label>
        </div>

        <div class="mode-row">
          <button
            :class="{ active: config.useMixedPhase, locked: !isPro || wholeRoom }"
            @click="selectMixedPhase"
          >
            <strong>混合相位 FIR</strong>
            <span>{{ wholeRoom ? '全屋移动测量没有固定相位参考' : isPro ? '幅度与群延迟校正，约 15 ms 预延迟' : '专业版功能' }}</span>
          </button>
          <button :class="{ active: !config.useMixedPhase }" @click="config.useMixedPhase = false">
            <strong>低延迟 PEQ</strong>
            <span>只校正幅度，适合游戏与实时监听</span>
          </button>
        </div>
        <p v-if="!isPro || wholeRoom" class="plan-note">
          {{ wholeRoom ? '全屋背景音乐模式只使用空间平均 PEQ，避免对随位置变化的相位进行过度校正。' : '免费版使用低延迟 PEQ 生成结果预览，不保存或应用配置。' }}
        </p>
        <p v-if="errorMessage" class="error">{{ errorMessage }}</p>
      </section>
    </div>
  </WizardLayout>
</template>

<script setup lang="ts">
import { computed, nextTick, onMounted, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import WizardLayout from '../components/WizardLayout.vue'
import { curveStep, wizardTotalSteps } from '../models/workflow'
import { summarizeMeasurements } from '../models/measurementSummary'
import { clearFormalMeasurements, generateCorrection } from '../services/backend'
import { isPro } from '../stores/account'
import {
  calibrationResult,
  config,
  measurementResults,
  resetFormalMeasurements,
  subwooferHardwareValidated,
  subwooferIntegration,
  verificationResults,
  type TargetCurve,
} from '../stores/tuning'

const router = useRouter()
const curveCanvas = ref<HTMLCanvasElement | null>(null)
const generating = ref(false)
const hardwareAdjusting = ref(false)
const errorMessage = ref('')
const wholeRoom = computed(() => config.listeningMode === 'whole-room')

const presets: Array<{ id: TargetCurve; name: string; desc: string }> = [
  { id: 'harman', name: 'Harman 风格房间目标', desc: '温和低频架与高频滚降' },
  { id: 'bk', name: 'B&K 风格中性目标', desc: '低频克制，高频柔和' },
  { id: 'flat', name: 'Flat 平直参考', desc: '尽量不额外改变整体音色' },
]
const selectedPreset = computed(
  () => presets.find((preset) => preset.id === config.targetCurve) ?? presets[0],
)
const measurementSummary = computed(() => summarizeMeasurements(measurementResults.value))
const measurementHypothesis = computed(() => {
  const summary = measurementSummary.value
  if (!summary) return '暂时没有足够的频响数据。'
  const findings: string[] = []
  if (summary.lowDb >= 4) findings.push('低频整体偏高，可能有轰鸣或掩蔽')
  if (summary.lowDb <= -4) findings.push('低频整体偏低，可能显得单薄')
  if (summary.highDb >= 4) findings.push('高频整体偏高，可能显得明亮或刺激')
  if (summary.highDb <= -4) findings.push('高频整体偏低，可能显得偏暗')
  if (summary.spatialSpreadDb >= 6) findings.push('不同位置差异较大，移动座位时音色可能变化')
  return findings.length ? `${findings.join('；')}。` : '三个频段和位置差异都没有显示出明显偏移。'
})
const methodTitle = computed(() => (
  config.useMixedPhase && !wholeRoom.value ? '混合相位 FIR' : '低延迟 PEQ'
))
const methodDescription = computed(() => (
  config.useMixedPhase && !wholeRoom.value
    ? '同时处理幅度与群延迟，代价是约 15 ms 预延迟。'
    : '只处理幅度，延迟低；全屋模式固定使用此方法。'
))
const expectedTradeoff = computed(() => ({
  harman: '更温暖、更有低频量感',
  bk: '更克制、更接近中性',
  flat: '音色变化最少、问题暴露更直接',
}[config.targetCurve]))
const hardwareAdvice = computed(() => {
  const summary = measurementSummary.value
  if (!summary) return '请保持高低音旋钮在中点 / 0；完成硬件调整后再开始正式测量。'
  if (summary.lowDb >= 4 && summary.highDb >= 4) {
    return '测量显示低频和高频都偏高，可能让声音偏厚且偏亮；建议先小幅回到中点，再重新测量。'
  }
  if (summary.lowDb >= 4) {
    return '测量显示低频整体偏高，可能带来轰鸣或掩蔽；建议先小幅降低硬件低音，再重新测量。'
  }
  if (summary.lowDb <= -4) {
    return '测量显示低频整体偏低，可能显得单薄；建议先确认硬件低音没有被削减，再重新测量。'
  }
  if (summary.highDb >= 4) {
    return '测量显示高频整体偏高，可能偏亮或刺激；建议先小幅降低硬件高音，再重新测量。'
  }
  if (summary.highDb <= -4) {
    return '测量显示高频整体偏低，可能偏暗；建议先确认硬件高音没有被削减，再重新测量。'
  }
  return '当前没有明显宽带偏移，建议保持硬件旋钮在中点 / 0，让软件处理剩余的房间响应。'
})

function selectMixedPhase() {
  if (!isPro.value || wholeRoom.value) {
    config.useMixedPhase = false
    return
  }
  config.useMixedPhase = true
}

function selectPreset(preset: TargetCurve) {
  config.targetCurve = preset
  config.bassAdjust = 0
  config.trebleAdjust = 0
}

async function remeasureAfterHardwareAdjust() {
  hardwareAdjusting.value = true
  errorMessage.value = ''
  try {
    await clearFormalMeasurements()
    resetFormalMeasurements()
    if (config.deviceType === '2.1') {
      subwooferIntegration.value = null
      subwooferHardwareValidated.value = false
      router.push('/subwoofer')
    } else {
      router.push('/measure')
    }
  } catch (error) {
    errorMessage.value = error instanceof Error ? error.message : String(error)
  } finally {
    hardwareAdjusting.value = false
  }
}

async function next() {
  generating.value = true
  errorMessage.value = ''
  verificationResults.value = []
  try {
    calibrationResult.value = await generateCorrection({
      target_curve: config.targetCurve,
      bass_adjust_db: config.bassAdjust,
      treble_adjust_db: config.trebleAdjust,
      use_mixed_phase: config.useMixedPhase,
      fir_length_ms: 120,
    })
    router.push('/complete')
  } catch (error) {
    errorMessage.value = error instanceof Error ? error.message : String(error)
  } finally {
    generating.value = false
  }
}

function drawCurve() {
  const canvas = curveCanvas.value
  const first = measurementResults.value[0]
  if (!canvas || !first) return
  const context = canvas.getContext('2d')
  if (!context) return
  const width = canvas.width
  const height = canvas.height
  context.clearRect(0, 0, width, height)
  context.strokeStyle = '#e5e5e7'
  context.fillStyle = '#8e8e93'
  context.font = '12px -apple-system'
  for (let db = -12; db <= 12; db += 6) {
    const y = yForDb(db, height)
    context.beginPath()
    context.moveTo(46, y)
    context.lineTo(width - 12, y)
    context.stroke()
    context.fillText(`${db > 0 ? '+' : ''}${db}`, 10, y + 4)
  }

  const average = first.magnitude_db.map((_, index) => {
    const linear = measurementResults.value.reduce(
      (sum, result) => sum + 10 ** (result.magnitude_db[index] / 20),
      0,
    ) / measurementResults.value.length
    return 20 * Math.log10(linear)
  })
  const mid = average.filter((_, index) => {
    const frequency = first.frequencies_hz[index]
    return frequency >= 300 && frequency <= 1000
  })
  const reference = mid.reduce((sum, value) => sum + value, 0) / mid.length
  drawLine(context, first.frequencies_hz, average.map((value) => value - reference), '#d70015', 2, width, height)
  drawLine(context, first.frequencies_hz, targetValues(first.frequencies_hz), '#0066cc', 3, width, height)
}

function targetValues(frequencies: number[]): number[] {
  const base = config.targetCurve === 'harman'
    ? { bass: 3, treble: -2 }
    : config.targetCurve === 'bk'
      ? { bass: 1.5, treble: -4 }
      : { bass: 0, treble: 0 }
  return frequencies.map((frequency) => {
    let gain = 0
    if (frequency <= 200) {
      const t = clamp((Math.log10(Math.max(20, frequency)) - Math.log10(20))
        / (Math.log10(200) - Math.log10(20)))
      gain += (base.bass + config.bassAdjust) * (1 - t ** 1.5)
    }
    if (frequency >= 2000) {
      const t = clamp((Math.log10(Math.min(20000, frequency)) - Math.log10(2000))
        / (Math.log10(20000) - Math.log10(2000)))
      gain += (base.treble + config.trebleAdjust) * t
    }
    return gain
  })
}

function drawLine(
  context: CanvasRenderingContext2D,
  frequencies: number[],
  values: number[],
  color: string,
  lineWidth: number,
  width: number,
  height: number,
) {
  context.beginPath()
  context.strokeStyle = color
  context.lineWidth = lineWidth
  frequencies.forEach((frequency, index) => {
    const x = 46 + (Math.log10(frequency) - Math.log10(20))
      / (Math.log10(20000) - Math.log10(20)) * (width - 58)
    const y = yForDb(values[index], height)
    if (index === 0) context.moveTo(x, y)
    else context.lineTo(x, y)
  })
  context.stroke()
}

const yForDb = (db: number, height: number) => 18 + (12 - db) / 24 * (height - 36)
const clamp = (value: number) => Math.max(0, Math.min(1, value))
const formatDb = (value: number) => `${value > 0 ? '+' : ''}${value.toFixed(1)} dB`
const formatSignedDb = (value: number) => `${value > 0 ? '+' : ''}${value.toFixed(1)} dB`
const back = () => router.push('/measure')

watch(
  () => [config.targetCurve, config.bassAdjust, config.trebleAdjust],
  () => nextTick(drawCurve),
)
onMounted(drawCurve)
onMounted(() => {
  if (!isPro.value || wholeRoom.value) config.useMixedPhase = false
})
</script>

<style scoped>
.curve-page { width: 780px; max-width: 100%; }
.presets { display: grid; grid-template-columns: repeat(3, 1fr); gap: 9px; margin-bottom: 14px; }
.presets button, .mode-row button { padding: 14px; border: 1px solid #e5e5e7; border-radius: 12px; background: #fff; color: #1d1d1f; text-align: left; cursor: pointer; }
.presets button.active, .mode-row button.active { border-color: #0066cc; background: #f2f8ff; }
.preset-note { margin: -5px 0 14px; color: #8e8e93; font-size: 10px; line-height: 1.45; }
.mode-row button.locked { opacity: .62; }
button strong, button span { display: block; }
button span { margin-top: 5px; color: #6e6e73; font-size: 12px; line-height: 1.4; }
.pre-correction { margin-bottom: 14px; padding: 15px; border: 1px solid #d8d8dc; border-radius: 14px; background: #fafafc; }
.summary-heading { display: flex; align-items: flex-start; justify-content: space-between; gap: 12px; }
.summary-heading h2 { margin: 5px 0 0; color: #1d1d1f; font-size: 18px; }
.summary-reference { color: #8e8e93; font-size: 10px; white-space: nowrap; }
.summary-grid, .decision-grid { display: grid; grid-template-columns: repeat(4, 1fr); gap: 7px; margin-top: 12px; }
.summary-grid div, .decision-grid div { padding: 9px; border-radius: 9px; background: #fff; }
.summary-grid strong, .summary-grid span, .decision-grid strong, .decision-grid span, .decision-grid small { display: block; }
.summary-grid strong { color: #1d1d1f; font-size: 15px; font-variant-numeric: tabular-nums; }
.summary-grid span, .decision-grid span, .decision-grid small { color: #6e6e73; font-size: 10px; line-height: 1.4; }
.measurement-hypothesis { margin: 11px 0 0; color: #515154; font-size: 11px; line-height: 1.5; }
.measurement-hypothesis strong { color: #1d1d1f; }
.decision-grid { grid-template-columns: repeat(3, 1fr); }
.decision-grid strong { margin: 3px 0; color: #1d1d1f; font-size: 12px; }
.decision-grid small { margin-top: 4px; }
.hardware-first { display: flex; align-items: center; justify-content: space-between; gap: 16px; margin-bottom: 14px; padding: 13px 15px; border: 1px solid #e9b76e; border-radius: 14px; background: #fffaf2; }
.hardware-first h2 { margin: 5px 0 3px; color: #1d1d1f; font-size: 17px; }
.hardware-first p { margin: 0; color: #515154; font-size: 11px; line-height: 1.45; }
.hardware-first small { display: block; margin-top: 5px; color: #8a4b08; font-size: 10px; line-height: 1.4; }
.hardware-first .btn { flex: none; white-space: nowrap; }
.panel { padding: 20px; border: 1px solid #e5e5e7; border-radius: 18px; background: #fff; }
canvas { width: 100%; height: auto; border-radius: 10px; background: #fafafc; }
.legend { display: flex; justify-content: center; gap: 24px; margin: 10px 0 18px; color: #6e6e73; font-size: 12px; }
.legend i { display: inline-block; width: 18px; height: 3px; margin-right: 7px; vertical-align: middle; }
.legend .measured { background: #d70015; }
.legend .target { background: #0066cc; }
.controls { display: grid; grid-template-columns: 1fr 1fr; gap: 24px; padding: 18px 0; border-top: 1px solid #ececf0; }
.controls label > span { display: flex; justify-content: space-between; margin-bottom: 10px; color: #6e6e73; font-size: 13px; }
.controls strong { color: #1d1d1f; }
input { width: 100%; accent-color: #0066cc; }
.mode-row { display: grid; grid-template-columns: 1fr 1fr; gap: 9px; }
.error { margin-top: 14px; color: #b42318; }
.plan-note { margin: 12px 0 0; color: #6e6e73; font-size: 12px; }
@media (max-width: 640px) {
  .presets, .controls, .mode-row, .summary-grid, .decision-grid { grid-template-columns: 1fr; }
  .summary-heading, .hardware-first { flex-direction: column; align-items: stretch; }
  .summary-reference { white-space: normal; }
  .hardware-first .btn { width: 100%; }
}
</style>
