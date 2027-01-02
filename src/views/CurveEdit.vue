<template>
  <WizardLayout
    class="curve-layout"
    variant="device-first"
    title="新建测量"
    :current-step="curveStep(config.deviceType, config.listeningMode)"
    :total-steps="wizardTotalSteps(config.deviceType, config.listeningMode)"
    :can-proceed="!generating && !hardwareAdjusting"
    :next-text="generating ? '正在生成…' : isPro ? '生成校正' : '生成结果预览'"
    @next="next"
    @back="back"
  >
    <div class="curve-page">
      <h1>目标曲线</h1>
      <div class="curve-presets" role="radiogroup" aria-label="目标听感（名称表示听感方向，并非认证标准）">
        <button v-for="preset in presets" :key="preset.id" type="button" role="radio"
          :aria-checked="config.targetCurve === preset.id" :class="{ active: config.targetCurve === preset.id }"
          :title="`${preset.desc}；听感方向，并非认证标准`" :disabled="generating || hardwareAdjusting"
          @click="selectPreset(preset.id)">
          <span class="preset-name"><i class="choice-dot" aria-hidden="true"></i><strong>{{ preset.name }}</strong></span>
          <svg viewBox="0 0 220 36" preserveAspectRatio="none" aria-hidden="true" class="preset-preview">
            <path :d="`${previewPath(preset.id)} L220,36 L0,36 Z`" class="preset-fill" />
            <path :d="previewPath(preset.id)" class="preset-line" />
          </svg>
        </button>
      </div>
      <section class="curve-stage">
        <div class="graph-toolbar">
          <span class="drag-hint">拖动蓝色控制点调整听感</span>
          <div class="legend" aria-label="曲线图例">
            <span v-if="measuredPath"><i class="measured"></i>{{ measuredLabel }}</span>
            <span v-else class="unavailable">暂无校正前测量</span>
            <span><i class="target"></i>目标曲线</span>
            <button type="button" class="reset-preferences" :disabled="generating || hardwareAdjusting" @click="resetPreferences">重置偏好</button>
          </div>
        </div>
        <svg ref="curveSvg" class="target-graph" :viewBox="`0 0 ${chartSize.width} ${chartSize.height}`"
          aria-label="目标曲线，可拖动低频和高频节点，方向键调整，每次 0.5 dB">
          <defs><clipPath id="curve-edit-plot-clip"><rect :x="plot.left" :y="plot.top" :width="plot.right-plot.left" :height="plot.bottom-plot.top" /></clipPath></defs>
          <rect class="graph-border" :x="plot.left" :y="plot.top" :width="plot.right-plot.left" :height="plot.bottom-plot.top" rx="4" />
          <text x="8" y="10" class="axis-unit">dB</text>
          <g v-for="db in dbTicks" :key="db">
            <line :x1="plot.left" :x2="plot.right" :y1="yForDb(db)" :y2="yForDb(db)" :class="['gridline', { zero: db === 0 }]" />
            <text :x="plot.left-7" :y="yForDb(db)+4" text-anchor="end" class="axis-label">{{ db > 0 ? '+' : '' }}{{ db }}</text>
          </g>
          <g v-for="frequency in frequencyTicks" :key="frequency">
            <line :x1="xForFrequency(frequency)" :x2="xForFrequency(frequency)" :y1="plot.top" :y2="plot.bottom" class="gridline" />
            <text :x="xForFrequency(frequency)" :y="chartSize.height-6" :text-anchor="frequency === 20 ? 'start' : frequency === 20000 ? 'middle' : 'middle'" class="axis-label">{{ frequency === 20000 ? '20k Hz' : frequencyLabel(frequency) }}</text>
          </g>
          <g clip-path="url(#curve-edit-plot-clip)">
            <path v-if="targetPath" :d="`${targetPath} L${plot.right},${plot.bottom} L${plot.left},${plot.bottom} Z`" class="target-fill" />
            <path v-if="measuredPath" :d="measuredPath" class="measured-line" />
            <path :d="targetPath" class="target-line" />
          </g>
          <g v-for="band in handleBands" :key="band" class="curve-node" :class="{ dragging: dragBand === band }"
            role="slider" tabindex="0" :aria-label="preferenceLabel(band)" aria-orientation="vertical"
            :aria-valuemin="-3" :aria-valuemax="3" :aria-valuenow="preferenceValue(band)"
            :aria-valuetext="formatDb(preferenceValue(band)) + '（相对预设）'" :aria-disabled="generating || hardwareAdjusting"
            :transform="`translate(${xForFrequency(handleFrequency(band))} ${yForDb(handleGain(band))})`"
            @pointerdown="startDrag(band,$event)" @pointermove="moveDrag" @pointerup="endDrag"
            @pointercancel="endDrag" @lostpointercapture="endDrag" @keydown="keyPreference(band,$event)">
            <circle r="19" class="node-hit" />
            <circle r="6" class="node-dot" />
            <path :d="band === 'bass' ? 'M5,-7 L17,-24' : 'M-5,-7 L-17,-24'" class="node-leader" />
            <rect :x="band === 'bass' ? 16 : -110" y="-42" width="94" height="21" rx="4" class="node-label-bg" />
            <text :x="band === 'bass' ? 63 : -63" y="-27.5" class="node-label" text-anchor="middle">{{ band === 'bass' ? '低频' : '高频' }} {{ formatDb(preferenceValue(band)) }}</text>
          </g>
        </svg>
      </section>
        <div class="curve-mode-row">
        <strong>校正模式</strong>
        <div class="curve-modes" role="group" aria-label="校正方式">
          <button
            type="button"
            :class="{ active: config.useMixedPhase, locked: !isPro || wholeRoom }"
            :aria-pressed="config.useMixedPhase"
            :aria-disabled="!isPro || wholeRoom"
            :disabled="generating || hardwareAdjusting"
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
            :disabled="generating || hardwareAdjusting"
            @click="config.useMixedPhase = false"
          >
            <i class="choice-dot" aria-hidden="true"></i>
            <span>
              <strong>低延迟 PEQ</strong>
              <small>只校正幅度，适合游戏与实时监听</small>
            </span>
          </button>
        </div>
        </div>
        <p v-if="!isPro || wholeRoom" class="plan-note">
          {{ wholeRoom ? '全屋模式只用空间平均 PEQ，避免过度校正随位置变化的相位。' : '免费版仅生成结果预览，不保存或应用配置。' }}
        </p>
        <p v-if="errorMessage" class="error" role="alert">{{ errorMessage }}</p>
      <details v-if="measurementSummary" class="measurement-overview" :open="hasMeasurementFinding || undefined">
        <summary>校正前测量详情</summary>
        <div class="section-heading">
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
      </details>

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

    </div>
    <template #footer-leading>
      <span class="measurement-state" :class="{ ready: measurementComplete }">{{ measurementComplete ? '测量已完成' : measuredPath ? '测量数据可用' : '暂无可用测量曲线' }}</span>
    </template>
  </WizardLayout>
</template>

<script setup lang="ts">
import { computed, onMounted, onBeforeUnmount, ref } from 'vue'
import { useRouter } from 'vue-router'
import WizardLayout from '../components/WizardLayout.vue'
import { curveStep, wizardTotalSteps } from '../models/workflow'
import { summarizeMeasurements, weightedMeasurementAverage } from '../models/measurementSummary'
import { clearFormalMeasurements, generateCorrection } from '../services/backend'
import { isPro } from '../stores/account'
import {
  calibrationResult,
  config,
  failedMeasurements,
  measurementRecordResults,
  measurementResults,
  measurementSession,
  resetFormalMeasurements,
  subwooferHardwareValidated,
  subwooferIntegration,
  verificationResults,
  type TargetCurve,
} from '../stores/tuning'

const router = useRouter()
const curveSvg = ref<SVGSVGElement | null>(null)
const chartSize = ref({ width: 760, height: 300 })
let chartObserver: ResizeObserver | null = null
const generating = ref(false)
const hardwareAdjusting = ref(false)
const errorMessage = ref('')
const wholeRoom = computed(() => config.listeningMode === 'whole-room')

const presets: Array<{ id: TargetCurve; name: string; desc: string }> = [
  { id: 'harman', name: 'Harman 风格', desc: '温和低频架与高频滚降' },
  { id: 'bk', name: 'B&K 风格', desc: '低频克制，高频柔和' },
  { id: 'flat', name: 'Flat 平直', desc: '尽量不额外改变整体音色' },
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
  resetPreferences()
}

function resetPreferences() {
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
    router.push({ path: '/complete', query: { wizard: '1' } })
  } catch (error) {
    errorMessage.value = error instanceof Error ? error.message : String(error)
  } finally {
    generating.value = false
  }
}

// The preference is a broadband offset, not the absolute value at the handle.
// Keep the same log-frequency taper used by the original targetValues.
const clamp = (value: number) => Math.max(0, Math.min(1, value))
function baseForPreset(preset: TargetCurve) {
  return preset === 'harman' ? { bass: 3, treble: -2 }
    : preset === 'bk' ? { bass: 1.5, treble: -4 }
    : { bass: 0, treble: 0 }
}
function bassWeight(frequency: number) {
  const t = clamp(Math.log10(Math.max(20, frequency) / 20) / Math.log10(200 / 20))
  return frequency <= 200 ? 1 - t ** 1.5 : 0
}
function trebleWeight(frequency: number) {
  const t = clamp(Math.log10(Math.min(20000, frequency) / 2000) / Math.log10(20000 / 2000))
  return frequency >= 2000 ? t : 0
}
function targetValues(frequencies: number[], preset = config.targetCurve, bass = config.bassAdjust, treble = config.trebleAdjust): number[] {
  const base = baseForPreset(preset)
  return frequencies.map(frequency => (base.bass + bass) * bassWeight(frequency) + (base.treble + treble) * trebleWeight(frequency))
}
const dbTicks = [12, 9, 6, 3, 0, -3, -6, -9, -12]
const frequencyTicks = [20, 40, 80, 160, 315, 630, 1000, 2000, 4000, 8000, 20000]
const frequencyLabel = (frequency: number) => frequency >= 1000 ? `${frequency / 1000}k` : String(frequency)
const plot = computed(() => ({ left: 38, right: chartSize.value.width - 24, top: 18, bottom: chartSize.value.height - 24 }))
function xForFrequency(frequency: number) {
  return plot.value.left + Math.log10(frequency / 20) / 3 * (plot.value.right - plot.value.left)
}
function yForDb(db: number) {
  return plot.value.top + (12 - db) / 24 * (plot.value.bottom - plot.value.top)
}
const targetFrequencies = [...new Set([...Array.from({ length: 201 }, (_, i) => 20 * 10 ** (3 * i / 200)), 40, 200, 2000, 10000, 20000])].sort((a,b) => a - b)
function linePath(frequencies: number[], values: number[], x = xForFrequency, y = yForDb) {
  let path = ''
  let started = false
  frequencies.forEach((frequency, index) => {
    const value = values[index]
    if (!Number.isFinite(frequency) || frequency < 20 || frequency > 20000 || !Number.isFinite(value)) {
      started = false
      return
    }
    path += `${started ? 'L' : 'M'}${x(frequency).toFixed(2)},${y(value).toFixed(2)} `
    started = true
  })
  return path.trim()
}
const targetPath = computed(() => linePath(targetFrequencies, targetValues(targetFrequencies)))
const measuredPath = computed(() => {
  const first = measurementResults.value[0]
  if (!first) return ''
  const average = weightedMeasurementAverage(measurementResults.value, wholeRoom.value ? [] : measurementSession.value?.measurement_points)
  const mid = average.filter((value, index) => Number.isFinite(value) && first.frequencies_hz[index] >= 300 && first.frequencies_hz[index] <= 1000)
  if (!mid.length) return ''
  const reference = mid.reduce((sum, value) => sum + value, 0) / mid.length
  return linePath(first.frequencies_hz, average.map(value => value - reference))
})
const measurementComplete = computed(() => {
  const session = measurementSession.value
  if (!session || !measuredPath.value || failedMeasurements.value.length) return false
  const count = session.channels.length * (session.listening_mode === 'whole-room' ? 1 : session.measurement_points.length || config.measurementPoints)
  return count > 0 && Array.from({ length: count }, (_, index) => index + 1).every(key => !!measurementRecordResults.value[key])
})
const measuredLabel = computed(() => wholeRoom.value ? '全屋空间平均' : measurementSummary.value?.pointCount === 1 ? '校正前测量' : '三维多点平均')
function previewPath(preset: TargetCurve) {
  return linePath(targetFrequencies, targetValues(targetFrequencies, preset, 0, 0), f => Math.log10(f / 20) / 3 * 220, db => 18 - db * 2.6)
}

type PreferenceBand = 'bass' | 'treble'
const handleBands = ['bass', 'treble'] as const
const dragBand = ref<PreferenceBand | null>(null)
let activePointer: number | null = null
let dragOffsetY = 0
function preferenceValue(band: PreferenceBand) { return band === 'bass' ? config.bassAdjust : config.trebleAdjust }
function handleFrequency(band: PreferenceBand) { return band === 'bass' ? 40 : 10000 }
function preferenceLabel(band: PreferenceBand) { return band === 'bass' ? '低频偏好' : '高频偏好' }
function handleGain(band: PreferenceBand) { return targetValues([handleFrequency(band)])[0] }
function setPreference(band: PreferenceBand, value: number) {
  if (!Number.isFinite(value)) return
  const rounded = Math.max(-3, Math.min(3, Math.round(value * 2) / 2)) || 0
  if (band === 'bass') config.bassAdjust = rounded
  else config.trebleAdjust = rounded
}
function graphY(event: PointerEvent) {
  const svg = curveSvg.value
  const matrix = svg?.getScreenCTM()
  if (!svg || !matrix) return null
  const point = svg.createSVGPoint()
  point.x = event.clientX
  point.y = event.clientY
  return point.matrixTransform(matrix.inverse()).y
}
function startDrag(band: PreferenceBand, event: PointerEvent) {
  if (generating.value || hardwareAdjusting.value || activePointer !== null || event.button !== 0) return
  const y = graphY(event)
  if (y === null) return
  const element = event.currentTarget as SVGGElement
  element.focus()
  element.setPointerCapture(event.pointerId)
  dragBand.value = band
  activePointer = event.pointerId
  dragOffsetY = y - yForDb(handleGain(band))
  event.preventDefault()
}
function moveDrag(event: PointerEvent) {
  if (activePointer !== event.pointerId || !dragBand.value) return
  const y = graphY(event)
  if (y === null) return
  const band = dragBand.value
  const db = 12 - (y - dragOffsetY - plot.value.top) / (plot.value.bottom - plot.value.top) * 24
  const base = baseForPreset(config.targetCurve)
  const weight = band === 'bass' ? bassWeight(handleFrequency(band)) : trebleWeight(handleFrequency(band))
  setPreference(band, db / weight - base[band])
  event.preventDefault()
}
function endDrag(event: PointerEvent) {
  if (activePointer !== event.pointerId) return
  activePointer = null
  dragBand.value = null
  const element = event.currentTarget as SVGGElement
  if (element.hasPointerCapture(event.pointerId)) element.releasePointerCapture(event.pointerId)
}
function keyPreference(band: PreferenceBand, event: KeyboardEvent) {
  if (generating.value || hardwareAdjusting.value) return
  const value = preferenceValue(band)
  if (['ArrowUp', 'ArrowRight'].includes(event.key)) setPreference(band, value + .5)
  else if (['ArrowDown', 'ArrowLeft'].includes(event.key)) setPreference(band, value - .5)
  else if (event.key === 'Home') setPreference(band, -3)
  else if (event.key === 'End') setPreference(band, 3)
  else if (event.key === 'PageUp') setPreference(band, value + 1)
  else if (event.key === 'PageDown') setPreference(band, value - 1)
  else return
  event.preventDefault()
}
const formatDb = (value: number) => (
  Number.isFinite(value) ? `${value >= 0 ? '+' : ''}${value.toFixed(1)} dB` : '—'
)
const formatSignedDb = formatDb
const formatSpreadDb = (value: number) => (
  Number.isFinite(value) ? `${value.toFixed(1)} dB` : '—'
)
const back = () => router.push('/measure')

onMounted(() => {
  if (!isPro.value || wholeRoom.value) config.useMixedPhase = false
  const svg = curveSvg.value
  if (!svg) return
  const resize = () => {
    const { width, height } = svg.getBoundingClientRect()
    if (width > 100 && height > 80) chartSize.value = { width, height }
  }
  resize()
  chartObserver = new ResizeObserver(resize)
  chartObserver.observe(svg)
})
onBeforeUnmount(() => chartObserver?.disconnect())
</script>

<style scoped>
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
  border-radius: 0;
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
  border-radius: 0;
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
  border-radius: 0;
  font-size: 12px;
  white-space: nowrap;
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
  border: 1px solid var(--metro-border, #c5d2e0);
  border-radius: 0;
  background: var(--metro-surface, #fff);
  color: var(--metro-text, #102a43);
  font: inherit;
  text-align: left;
  cursor: pointer;
  transition: border-color .15s ease, background-color .15s ease;
}
.curve-presets button:hover,
.curve-modes button:hover {
  border-color: var(--metro-border-strong, #8ea5bc);
  background: var(--metro-subtle, #edf3f8);
}
.curve-presets button.active,
.curve-modes button.active {
  border-color: var(--metro-accent, #0a64c8);
  background: var(--metro-accent-soft, #e7f1fb);
}
.choice-dot {
  flex: none;
  width: 8px;
  height: 8px;
  margin-top: 4px;
  border: 1px solid var(--metro-border-strong, #8ea5bc);
  border-radius: 0;
  background: var(--metro-surface, #fff);
}
button.active .choice-dot {
  border-color: var(--metro-accent, #0a64c8);
  background: var(--metro-accent, #0a64c8);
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
/* The chosen design is a full-width chart; the scene remains inspectable. */
.curve-layout.wizard-container { background: var(--scene-canvas, #eff4fc); pointer-events: auto; }
.curve-layout :deep(.device-first-pane) {
  width: 100%; padding: 16px clamp(18px, 4vw, 46px) 16px;
  border: 0; background: transparent;
}
.curve-layout :deep(.device-first-scene-caption) { display: none; }
:global(.workspace.scene-chart:not(.inspecting):has(.curve-layout) .inspect-toggle) { top: 64px; left: 20px; height: 32px; min-height: 32px; border-radius: 0; }
:global(.workspace.scene-chart:not(.inspecting):has(.curve-layout) .scan-toggle) { top: 60px; right: 20px; border-radius: 0; }
.curve-page { width: min(1100px, 100%); margin-inline: auto; display: grid; gap: 13px; color: var(--metro-text, #102a43); }
.curve-page h1 { margin: 0; font-size: 25px; text-align: center; font-weight: 650; line-height: 1.2; }
.curve-presets button { flex-direction: column; gap: 4px; padding: 8px 12px; border-radius: 0; background: transparent; }
.curve-presets button.active { background: #edf5fe; border-color: var(--metro-accent); }
.preset-name { display: flex; align-items: center; gap: 7px; }
.preset-preview { width: 100%; height: 31px; overflow: hidden; }
.preset-fill { fill: #dce9f9; }
.preset-line { stroke: var(--metro-accent); stroke-width: 1.6; fill: none; vector-effect: non-scaling-stroke; }
.curve-stage { display: grid; gap: 5px; }
.graph-toolbar { display: flex; align-items: center; justify-content: space-between; gap: 10px; flex-wrap: wrap; font-size: 12px; color: var(--metro-muted); }
.drag-hint { font-weight: 600; }
.legend { display: flex; align-items: center; gap: 13px; flex-wrap: wrap; }
.legend i { display: inline-block; width: 18px; height: 2px; margin-right: 5px; vertical-align: middle; }
.legend .measured { background: #e98d00; }
.legend .target { background: var(--metro-accent); }
.reset-preferences { border: 0; border-left: 1px solid #c5d2e0; background: none; color: var(--metro-accent); padding: 2px 0 2px 12px; font-size: 12px; font-weight: 650; }
.target-graph { display: block; width: 100%; height: clamp(250px, calc(100vh - 370px), 480px); overflow: visible; }
.graph-border { fill: #f1f6fd; stroke: #afc2d7; stroke-width: 1; }
.gridline { stroke: #cddbeb; stroke-width: .8; }
.gridline.zero { stroke: #97adc6; stroke-width: 1; }
.axis-label, .axis-unit { fill: #526a82; font-size: 11px; font-variant-numeric: tabular-nums; }
.axis-unit { font-weight: 650; font-size: 9px; }
.target-fill { fill: #dce9f9; opacity: .72; }
.measured-line { stroke: #e98d00; stroke-width: 1.8; fill: none; }
.target-line { stroke: var(--metro-accent); stroke-width: 2.5; fill: none; stroke-linejoin: round; stroke-linecap: round; }
.curve-node { cursor: ns-resize; touch-action: none; outline: none; }
.curve-node[aria-disabled="true"] { cursor: default; }
.node-hit { fill: transparent; }
.node-dot { fill: #fff; stroke: var(--metro-accent); stroke-width: 1.8; }
.node-leader { fill: none; stroke: #7892ac; stroke-width: 1; }
.node-label-bg { fill: #f4f8fd; stroke: #b5c7db; }
.node-label { fill: var(--metro-text); font-size: 11.5px; font-weight: 600; font-variant-numeric: tabular-nums; }
.curve-node:is(:focus-visible,.dragging) .node-dot { stroke-width: 3; fill: #e3efff; }
.curve-node:focus-visible .node-label-bg { stroke: var(--metro-accent); stroke-width: 2; }
.curve-mode-row { display: flex; align-items: center; gap: 14px; }
.curve-mode-row > strong { flex: none; font-size: 13px; }
.curve-modes { flex: 1; }
.curve-modes button { padding: 8px 10px; border-radius: 0; background: transparent; }
.curve-modes button.active { background: #edf5fe; }
.measurement-overview { font-size: 12px; }
.measurement-overview > summary { cursor: pointer; color: var(--metro-muted); font-weight: 600; }
.measurement-overview[open] > summary { margin-bottom: 8px; }
.measurement-state { font-size: 12px; color: var(--metro-muted); }
.measurement-state.ready { color: var(--metro-success); font-weight: 650; }
.measurement-state::before { display: inline-block; content: ''; width: 8px; height: 8px; border-radius: 50%; background: currentColor; margin-right: 7px; }
@media (max-width: 820px) {
  .curve-layout :deep(.device-first-pane) { padding-inline: 22px; }
  .curve-page { gap: 10px; }
  .target-graph { height: clamp(245px, calc(100vh - 370px), 410px); }
}
</style>
