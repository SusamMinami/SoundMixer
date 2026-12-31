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
      <section v-if="measurementSummary" class="measurement-overview">
        <div class="section-heading">
          <h2>校正前测量</h2>
          <span>{{ measurementSummary.pointCount }} 个位置 · 相对 300–1,000 Hz 中频</span>
        </div>
        <dl class="summary-strip">
          <div>
            <dt>低频 20–200 Hz</dt>
            <dd>{{ formatSignedDb(measurementSummary.lowDb) }}</dd>
          </div>
          <div>
            <dt>中频 200–2,000 Hz</dt>
            <dd>{{ formatSignedDb(measurementSummary.midDb) }}</dd>
          </div>
          <div>
            <dt>高频 2–8 kHz</dt>
            <dd>{{ formatSignedDb(measurementSummary.highDb) }}</dd>
          </div>
          <div>
            <dt>位置差异 200–8,000 Hz</dt>
            <dd>{{ formatSpreadDb(measurementSummary.spatialSpreadDb) }}</dd>
          </div>
        </dl>
        <p class="finding-line" :class="{ attention: hasMeasurementFinding }">
          <span>听感提示</span>{{ measurementHypothesis }} 不构成故障诊断。
        </p>
      </section>

      <section
        v-if="config.hasKnobs"
        class="hardware-advisory"
        :class="{ attention: hardwareAdjustmentSuggested }"
      >
        <div>
          <p><strong>硬件旋钮</strong>{{ hardwareAdvice }}</p>
          <small>旋钮仅改变宽带倾向，无法修复窄带峰谷。</small>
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

      <section class="target-section">
        <div class="section-heading">
          <h2>目标听感</h2>
          <span>名称表示听感方向，并非认证标准</span>
        </div>
        <div class="curve-presets" role="radiogroup" aria-label="目标听感">
          <button
            v-for="preset in presets"
            :key="preset.id"
            type="button"
            role="radio"
            :aria-checked="config.targetCurve === preset.id"
            :class="{ active: config.targetCurve === preset.id }"
            @click="selectPreset(preset.id)"
          >
            <i class="choice-dot" aria-hidden="true"></i>
            <span>
              <strong>{{ preset.name }}</strong>
              <small>{{ preset.desc }}</small>
            </span>
          </button>
        </div>
      </section>

      <section class="curve-stage">
        <canvas
          ref="curveCanvas"
          width="760"
          height="300"
          aria-label="实测频响与目标曲线对比"
        ></canvas>
        <div class="legend">
          <span><i class="measured"></i>{{ wholeRoom ? '全屋空间平均' : '三维多点平均' }}</span>
          <span><i class="target"></i>目标曲线</span>
        </div>

        <div class="curve-controls">
          <label>
            <span>低频偏好 <strong>{{ formatDb(config.bassAdjust) }}</strong></span>
            <input v-model.number="config.bassAdjust" type="range" min="-3" max="3" step="0.5">
          </label>
          <label>
            <span>高频偏好 <strong>{{ formatDb(config.trebleAdjust) }}</strong></span>
            <input v-model.number="config.trebleAdjust" type="range" min="-3" max="3" step="0.5">
          </label>
        </div>

        <div class="curve-modes" role="group" aria-label="校正方式">
          <button
            type="button"
            :class="{ active: config.useMixedPhase, locked: !isPro || wholeRoom }"
            :aria-pressed="config.useMixedPhase"
            :aria-disabled="!isPro || wholeRoom"
            @click="selectMixedPhase"
          >
            <i class="choice-dot" aria-hidden="true"></i>
            <span>
              <strong>混合相位 FIR</strong>
              <small>{{ wholeRoom ? '全屋移动测量没有固定相位参考' : isPro ? '幅度与群延迟校正，约 15 ms 预延迟' : '专业版功能' }}</small>
            </span>
          </button>
          <button
            type="button"
            :class="{ active: !config.useMixedPhase }"
            :aria-pressed="!config.useMixedPhase"
            @click="config.useMixedPhase = false"
          >
            <i class="choice-dot" aria-hidden="true"></i>
            <span>
              <strong>低延迟 PEQ</strong>
              <small>只校正幅度，适合游戏与实时监听</small>
            </span>
          </button>
        </div>
        <p v-if="!isPro || wholeRoom" class="plan-note">
          {{ wholeRoom ? '全屋模式只用空间平均 PEQ，避免过度校正随位置变化的相位。' : '免费版仅生成结果预览，不保存或应用配置。' }}
        </p>
        <p v-if="errorMessage" class="error" role="alert">{{ errorMessage }}</p>
      </section>
    </div>
  </WizardLayout>
</template>

<script setup lang="ts">
import { computed, nextTick, onMounted, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import WizardLayout from '../components/WizardLayout.vue'
import { curveStep, wizardTotalSteps } from '../models/workflow'
import { summarizeMeasurements, weightedMeasurementAverage } from '../models/measurementSummary'
import { clearFormalMeasurements, generateCorrection } from '../services/backend'
import { isPro } from '../stores/account'
import {
  calibrationResult,
  config,
  measurementResults,
  measurementSession,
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
const measurementSummary = computed(() => summarizeMeasurements(measurementResults.value))
const measurementFindings = computed(() => {
  const summary = measurementSummary.value
  if (!summary) return []
  const findings: string[] = []
  if (summary.lowDb >= 4) findings.push('低频整体偏高，可能有轰鸣或掩蔽')
  if (summary.lowDb <= -4) findings.push('低频整体偏低，可能显得单薄')
  if (summary.highDb >= 4) findings.push('高频整体偏高，可能显得明亮或刺激')
  if (summary.highDb <= -4) findings.push('高频整体偏低，可能显得偏暗')
  if (summary.spatialSpreadDb >= 6) findings.push('不同位置差异较大，移动座位时音色可能变化')
  return findings
})
const hasMeasurementFinding = computed(() => measurementFindings.value.length > 0)
const measurementHypothesis = computed(() => {
  if (!measurementSummary.value) return '暂时没有足够的频响数据。'
  const findings = measurementFindings.value
  return findings.length
    ? `${findings.join('；')}。`
    : '三个频段和位置差异都没有显示出明显偏移。'
})
const hardwareAdjustmentSuggested = computed(() => {
  const summary = measurementSummary.value
  if (!summary) return false
  return summary.lowDb >= 4
    || summary.lowDb <= -4
    || summary.highDb >= 4
    || summary.highDb <= -4
})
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
  context.strokeStyle = '#e1ebf4'
  context.fillStyle = '#60788f'
  context.font = '11px -apple-system'
  context.lineWidth = 1
  for (let db = -12; db <= 12; db += 6) {
    const y = yForDb(db, height)
    context.beginPath()
    context.moveTo(46, y)
    context.lineTo(width - 12, y)
    context.stroke()
    context.fillText(`${db > 0 ? '+' : ''}${db}`, 10, y + 4)
  }
  for (const frequency of [20, 50, 100, 200, 500, 1000, 2000, 5000, 10000, 20000]) {
    const x = xForFrequency(frequency, width)
    context.beginPath()
    context.moveTo(x, yForDb(12, height))
    context.lineTo(x, yForDb(-12, height))
    context.stroke()
  }
  const frequencyLabels: Array<[number, string]> = [
    [20, '20'],
    [100, '100'],
    [1000, '1k'],
    [10000, '10k'],
    [20000, '20k'],
  ]
  for (const [frequency, label] of frequencyLabels) {
    const x = xForFrequency(frequency, width)
    context.textAlign = frequency === 20 ? 'left' : frequency === 20000 ? 'right' : 'center'
    context.fillText(label, x, height - 4)
  }
  context.textAlign = 'left'

  const average = weightedMeasurementAverage(
    measurementResults.value,
    wholeRoom.value ? [] : measurementSession.value?.measurement_points,
  )
  const mid = average.filter((_, index) => {
    const frequency = first.frequencies_hz[index]
    return frequency >= 300 && frequency <= 1000
  })
  const reference = mid.reduce((sum, value) => sum + value, 0) / mid.length
  drawLine(context, first.frequencies_hz, average.map((value) => value - reference), '#c24b5a', 2, width, height)
  drawLine(context, first.frequencies_hz, targetValues(first.frequencies_hz), '#0a64c8', 3, width, height)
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
    const x = xForFrequency(frequency, width)
    const y = yForDb(values[index], height)
    if (index === 0) context.moveTo(x, y)
    else context.lineTo(x, y)
  })
  context.stroke()
}

const yForDb = (db: number, height: number) => 18 + (12 - db) / 24 * (height - 36)
const xForFrequency = (frequency: number, width: number) => (
  46 + (Math.log10(frequency) - Math.log10(20))
    / (Math.log10(20000) - Math.log10(20)) * (width - 58)
)
const clamp = (value: number) => Math.max(0, Math.min(1, value))
const formatDb = (value: number) => (
  Number.isFinite(value) ? `${value > 0 ? '+' : ''}${value.toFixed(1)} dB` : '—'
)
const formatSignedDb = formatDb
const formatSpreadDb = (value: number) => (
  Number.isFinite(value) ? `${value.toFixed(1)} dB` : '—'
)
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
.curve-page {
  width: 780px;
  max-width: 100%;
  display: grid;
  gap: 14px;
  color: var(--metro-text, #102a43);
}
.section-heading {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 12px;
}
.section-heading h2 {
  margin: 0;
  color: var(--metro-text, #102a43);
  font-size: 15px;
  font-weight: 650;
  line-height: 1.4;
}
.section-heading span {
  color: #60788f;
  font-size: 11px;
  line-height: 1.4;
  text-align: right;
}
.measurement-overview {
  display: grid;
  gap: 10px;
}
.summary-strip {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  margin: 0;
  padding: 10px 0;
  border-top: 1px solid #d9e6f2;
  border-bottom: 1px solid #d9e6f2;
}
.summary-strip > div {
  min-width: 0;
  padding: 0 10px;
  border-left: 1px solid #d9e6f2;
}
.summary-strip > div:first-child {
  padding-left: 0;
  border-left: 0;
}
.summary-strip dt,
.summary-strip dd {
  margin: 0;
}
.summary-strip dt {
  color: #60788f;
  font-size: 10px;
  line-height: 1.35;
}
.summary-strip dd {
  margin-top: 3px;
  color: var(--metro-text, #102a43);
  font-size: 15px;
  font-weight: 650;
  line-height: 1.35;
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}
.finding-line {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  margin: 0;
  color: var(--metro-muted, #526a82);
  font-size: 11px;
  line-height: 1.5;
}
.finding-line span {
  flex: none;
  color: #36566f;
  font-weight: 650;
}
.finding-line.attention {
  padding: 8px 10px;
  border-left: 3px solid #c27a08;
  border-radius: 0 6px 6px 0;
  background: #fff8ec;
  color: #6e4a00;
}
.finding-line.attention span {
  color: #7a5200;
}
.hardware-advisory {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
  padding: 2px 0 2px 12px;
  border-left: 2px solid #9fc5e8;
}
.hardware-advisory.attention {
  padding: 10px 12px;
  border-left: 3px solid #c27a08;
  border-radius: 0 6px 6px 0;
  background: #fff8ec;
}
.hardware-advisory p {
  margin: 0;
  color: var(--metro-muted, #526a82);
  font-size: 11px;
  line-height: 1.5;
}
.hardware-advisory strong {
  margin-right: 8px;
  color: var(--metro-text, #102a43);
  font-weight: 650;
}
.hardware-advisory small {
  display: block;
  margin-top: 4px;
  color: #60788f;
  font-size: 10px;
  line-height: 1.4;
}
.hardware-advisory.attention p,
.hardware-advisory.attention small {
  color: #6e4a00;
}
.hardware-advisory.attention strong {
  color: #5d3b00;
}
.hardware-advisory .btn {
  flex: none;
  border-radius: 6px;
  font-size: 12px;
  white-space: nowrap;
}
.target-section {
  display: grid;
  gap: 9px;
}
.curve-presets {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 8px;
}
.curve-presets button,
.curve-modes button {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  padding: 11px 12px;
  border: 1px solid #d5e2f0;
  border-radius: 7px;
  background: #fff;
  color: var(--metro-text, #102a43);
  font: inherit;
  text-align: left;
  cursor: pointer;
  transition: border-color .15s ease, background-color .15s ease;
}
.curve-presets button:hover,
.curve-modes button:hover {
  border-color: #9fc5e8;
  background: #f7fbff;
}
.curve-presets button.active,
.curve-modes button.active {
  border-color: #0a64c8;
  background: #eef6fd;
}
.choice-dot {
  flex: none;
  width: 8px;
  height: 8px;
  margin-top: 4px;
  border: 1.5px solid #9fb8cc;
  border-radius: 50%;
}
button.active .choice-dot {
  border-color: #0a64c8;
  background: #0a64c8;
}
.curve-presets strong,
.curve-presets small,
.curve-modes strong,
.curve-modes small {
  display: block;
}
.curve-presets strong,
.curve-modes strong {
  color: var(--metro-text, #102a43);
  font-size: 12px;
  font-weight: 650;
  line-height: 1.4;
}
.curve-presets small,
.curve-modes small {
  margin-top: 3px;
  color: #60788f;
  font-size: 11px;
  font-weight: 400;
  line-height: 1.4;
}
.curve-modes button.locked {
  opacity: .62;
}
.curve-stage {
  display: grid;
  gap: 12px;
  padding: 15px;
  border: 1px solid #d5e2f0;
  border-radius: 8px;
  background: #f5faff;
}
.curve-stage canvas {
  display: block;
  width: 100%;
  height: auto;
  border: 1px solid #d9e6f2;
  border-radius: 6px;
  background: #f9fcff;
}
.legend {
  display: flex;
  justify-content: flex-start;
  gap: 20px;
  margin: 0;
  color: #60788f;
  font-size: 11px;
}
.legend i {
  display: inline-block;
  width: 18px;
  height: 2px;
  margin-right: 6px;
  vertical-align: middle;
  border-radius: 2px;
}
.legend .measured {
  background: #c24b5a;
}
.legend .target {
  background: #0a64c8;
}
.curve-controls {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 22px;
  padding: 12px 0;
  border-top: 1px solid #d9e6f2;
  border-bottom: 1px solid #d9e6f2;
}
.curve-controls label > span {
  display: flex;
  justify-content: space-between;
  margin-bottom: 8px;
  color: var(--metro-muted, #526a82);
  font-size: 12px;
}
.curve-controls strong {
  color: var(--metro-text, #102a43);
  font-weight: 650;
  font-variant-numeric: tabular-nums;
}
.curve-controls input {
  width: 100%;
  accent-color: #0a64c8;
}
.curve-modes {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 8px;
}
.plan-note {
  margin: 0;
  padding: 2px 0 2px 10px;
  border-left: 2px solid #9fc5e8;
  color: var(--metro-muted, #526a82);
  font-size: 11px;
  line-height: 1.5;
}
.error {
  margin: 0;
  color: var(--metro-error, #b42318);
  font-size: 11px;
  line-height: 1.45;
}
.curve-page :is(button, input):focus-visible {
  outline: 2px solid #0a64c8;
  outline-offset: 2px;
}
@media (max-width: 640px) {
  .curve-presets,
  .curve-controls,
  .curve-modes,
  .summary-strip {
    grid-template-columns: 1fr;
  }
  .section-heading,
  .hardware-advisory {
    flex-direction: column;
    align-items: stretch;
  }
  .section-heading span {
    text-align: left;
  }
  .hardware-advisory .btn {
    width: 100%;
  }
  .summary-strip > div {
    padding: 8px 0;
    border-top: 1px solid #d9e6f2;
    border-left: 0;
  }
  .summary-strip > div:first-child {
    padding-top: 0;
    border-top: 0;
  }
  .summary-strip > div:last-child {
    padding-bottom: 0;
  }
}
</style>
