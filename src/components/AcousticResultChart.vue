<template>
  <section v-if="compact" class="analysis-panel is-compact">
    <div v-if="activeView === 'response'" class="compact-toolbar">
      <div
        class="compact-source-switch"
        role="tablist"
        aria-label="频率响应数据来源"
        @keydown="handleCompactSourceKeydown"
      >
        <button
          ref="predictionTab"
          type="button"
          role="tab"
          :tabindex="responseMode === 'prediction' ? 0 : -1"
          :aria-selected="responseMode === 'prediction'"
          :class="{ active: responseMode === 'prediction' }"
          @click="responseMode = 'prediction'"
        >
          设计预测
        </button>
        <button
          ref="verificationTab"
          type="button"
          role="tab"
          :tabindex="responseMode === 'verification' ? 0 : -1"
          :aria-selected="responseMode === 'verification'"
          :class="{ active: responseMode === 'verification' }"
          :disabled="!selectedChannelVerificationAvailable"
          :title="selectedChannelVerificationAvailable ? undefined : '当前声道暂无真实复测数据'"
          @click="selectedChannelVerificationAvailable && (responseMode = 'verification')"
        >
          <svg v-if="!selectedChannelVerificationAvailable" viewBox="0 0 16 16" aria-hidden="true">
            <path d="M5 6V4.5a3 3 0 0 1 6 0V6M4 6h8a1 1 0 0 1 1 1v6a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1ZM8 9v2" />
          </svg>
          真实复测
        </button>
      </div>
    </div>
    <div
      v-if="activeView === 'response'"
      class="compact-comparison"
      role="group"
      aria-label="校正误差对比（越低越好）"
      :class="{ 'is-verified': verificationMetricsActive }"
    >
      <div class="comparison-bars" :title="`两条柱形使用相同的 0–${compactBarMaximum} dB 刻度`">
        <div class="comparison-row">
          <span>{{ verificationMetricsActive ? '主位校正前误差' : '校正前误差' }}</span>
          <strong>{{ formatCompactMetric(compactMetrics.before) }}</strong>
          <span class="comparison-track" :class="{ 'is-unavailable': !Number.isFinite(compactMetrics.before) }" aria-hidden="true">
            <i
              v-if="Number.isFinite(compactMetrics.before)"
              class="comparison-fill comparison-before"
              :style="{ width: `${compactBarWidth(compactMetrics.before)}%` }"
            ></i>
          </span>
        </div>
        <div class="comparison-row">
          <span>{{ verificationMetricsActive ? '主位实测后误差' : '预测后误差' }}</span>
          <strong>{{ formatCompactMetric(compactMetrics.after) }}</strong>
          <span class="comparison-track" :class="{ 'is-unavailable': !Number.isFinite(compactMetrics.after) }" aria-hidden="true">
            <i
              v-if="Number.isFinite(compactMetrics.after)"
              class="comparison-fill comparison-after"
              :style="{ width: `${compactBarWidth(compactMetrics.after)}%` }"
            ></i>
          </span>
        </div>
      </div>
      <div class="comparison-improvement">
        <span>{{ verificationMetricsActive ? '真实改善' : '预测改善' }}</span>
        <strong
          :class="{ 'has-increased-error': compactMetrics.improvement < 0 }"
        >{{ formatCompactSigned(compactMetrics.improvement) }}</strong>
      </div>
    </div>
    <div
      v-if="activeView === 'response'"
      class="compact-legend compact-plot-legend"
      aria-label="频率响应图例"
    >
      <span><i class="compact-line measured"></i>{{ beforeSeriesLabel }}</span>
      <span><i class="compact-line target"></i>目标</span>
      <span>
        <i :class="['compact-line', responseMode === 'verification' ? 'verified' : 'predicted']"></i>
        {{ afterSeriesLabel }}
      </span>
    </div>
    <div v-else class="compact-legend compact-waterfall-legend compact-plot-legend" aria-label="时间衰减图例">
      <span><i class="compact-line early"></i>早期响应</span>
      <span><i class="compact-line late"></i>后期衰减</span>
      <span class="compact-range">30 Hz–12 kHz / 0–300 ms</span>
    </div>

    <div class="chart-stage compact-stage">
      <canvas
        ref="canvas"
        role="img"
        :aria-label="chartDescription"
        @pointermove="handlePointerMove"
        @pointerleave="hoverIndex = null"
      ></canvas>
      <div
        v-if="hoverData && activeView === 'response'"
        class="tooltip compact-tooltip"
        :style="compactTooltipStyle"
      >
        <strong>{{ formatFrequency(hoverData.frequency) }} Hz</strong>
        <span class="tooltip-row">
          <span><i class="tooltip-swatch measured"></i>{{ beforeSeriesLabel }}</span>
          <b>{{ formatDb(hoverData.before) }}</b>
        </span>
        <span class="tooltip-row">
          <span><i class="tooltip-swatch target"></i>目标</span>
          <b>{{ formatDb(hoverData.target) }}</b>
        </span>
        <span class="tooltip-row">
          <span>
            <i :class="['tooltip-swatch', responseMode === 'verification' ? 'verified' : 'predicted']"></i>
            {{ afterSeriesLabel }}
          </span>
          <b>{{ formatDb(hoverData.after) }}</b>
        </span>
      </div>
    </div>

    <p class="method-note compact-note">{{ methodNote }}</p>
  </section>

  <section v-else class="analysis-panel">
    <header>
      <div class="chart-controls">
        <div class="tabs" role="tablist" aria-label="结果图类型">
          <button
            type="button"
            role="tab"
            :aria-selected="activeView === 'response'"
            :class="{ active: activeView === 'response' }"
            @click="activeView = 'response'"
          >
            频率响应
          </button>
          <button
            type="button"
            role="tab"
            :aria-selected="activeView === 'waterfall'"
            :class="{ active: activeView === 'waterfall' }"
            @click="activeView = 'waterfall'"
          >
            时间衰减
          </button>
        </div>
        <div
          v-if="activeView === 'response' && hasVerification"
          class="tabs comparison-tabs"
          role="tablist"
          aria-label="频率响应数据来源"
        >
          <button
            type="button"
            role="tab"
            :aria-selected="responseMode === 'prediction'"
            :class="{ active: responseMode === 'prediction' }"
            @click="responseMode = 'prediction'"
          >
            设计预测
          </button>
          <button
            type="button"
            role="tab"
            :aria-selected="responseMode === 'verification'"
            :class="{ active: responseMode === 'verification' }"
            @click="responseMode = 'verification'"
          >
            真实复测
          </button>
        </div>
        <label v-if="activeView === 'response' && result.channel_results.length > 1">
          <span>查看声道</span>
          <select v-model="selectedChannelId">
            <option value="all">非 LFE 声道平均</option>
            <option
              v-for="channel in result.channel_results"
              :key="channel.id"
              :value="channel.id"
              :disabled="
                responseMode === 'verification'
                && !verificationResults.some((result) => result.id === channel.id)
              "
            >
              {{ channel.label }}
            </option>
          </select>
        </label>
      </div>
    </header>

    <div class="chart-stage">
      <canvas
        ref="canvas"
        width="920"
        height="380"
        role="img"
        :aria-label="chartDescription"
        @pointermove="handlePointerMove"
        @pointerleave="hoverIndex = null"
      ></canvas>
      <div
        v-if="hoverData && activeView === 'response'"
        class="tooltip"
        :style="{ left: `${hoverLeft}%` }"
      >
        <strong>{{ formatFrequency(hoverData.frequency) }}</strong>
        <span>{{ beforeSeriesLabel }} {{ formatDb(hoverData.before) }}</span>
        <span>目标 {{ formatDb(hoverData.target) }}</span>
        <span>{{ afterSeriesLabel }} {{ formatDb(hoverData.after) }}</span>
      </div>
    </div>

    <div v-if="activeView === 'response'" class="legend" aria-label="频率响应图例">
      <span><i class="measured"></i>{{ beforeSeriesLabel }}</span>
      <span><i class="target"></i>目标</span>
      <span>
        <i :class="responseMode === 'verification' ? 'verified' : 'predicted'"></i>
        {{ afterSeriesLabel }}
      </span>
    </div>
    <div v-else class="legend" aria-label="时间衰减图例">
      <span><i class="early"></i>早期响应</span>
      <span><i class="late"></i>后期衰减</span>
      <span>显示范围 30 Hz–12 kHz / 0–300 ms</span>
    </div>

    <div class="analysis-metrics">
      <div>
        <span>{{ verificationMetricsActive ? '主位校正前误差' : '校正前 RMS 误差' }}</span>
        <strong>{{ formatDbValue(metricBeforeError) }}</strong>
      </div>
      <div class="highlight">
        <span>{{ verificationMetricsActive ? '主位实测后误差' : '预测后 RMS 误差' }}</span>
        <strong>{{ formatDbValue(metricAfterError) }}</strong>
      </div>
      <div>
        <span>{{ verificationMetricsActive ? '真实改善' : '预测改善' }}</span>
        <strong>{{ formatSigned(metricImprovement) }}</strong>
      </div>
      <div>
        <span>{{ verificationMetricsActive ? '复测声道' : '脉冲分析' }}</span>
        <strong>
          {{
            verificationMetricsActive
              ? verificationRows.length ? `${verificationRows.length} 个` : '—'
              : waterfallSlices.length ? `${waterfallSlices.length} 层` : '—'
          }}
        </strong>
      </div>
    </div>

    <p class="method-note">{{ methodNote }}</p>
  </section>
</template>

<script setup lang="ts">
import {
  computed,
  nextTick,
  onBeforeUnmount,
  onMounted,
  reactive,
  ref,
  watch,
} from 'vue'
import type {
  CalibrationResult,
  MeasurementResult,
  VerificationChannelResult,
} from '../services/backend'

const props = withDefaults(defineProps<{
  result: CalibrationResult
  measurements: MeasurementResult[]
  verificationResults: VerificationChannelResult[]
  compact?: boolean
  channelId?: string
  view?: 'response' | 'waterfall'
}>(), {
  compact: false,
})

interface WaterfallSlice {
  timeMs: number
  valuesDb: number[]
}

interface PlotRect {
  left: number
  right: number
  top: number
  bottom: number
}

const canvas = ref<HTMLCanvasElement | null>(null)
const internalView = ref<'response' | 'waterfall'>('response')
const activeView = computed<'response' | 'waterfall'>({
  get: () => (props.compact ? props.view ?? 'response' : internalView.value),
  set: (value) => {
    if (!props.compact) internalView.value = value
  },
})
const responseMode = ref<'prediction' | 'verification'>('prediction')
const predictionTab = ref<HTMLButtonElement | null>(null)
const verificationTab = ref<HTMLButtonElement | null>(null)
const internalChannelId = ref('all')
const selectedChannelId = computed<string>({
  get: () => {
    if (!props.compact) return internalChannelId.value
    const requested = props.channelId?.trim()
    if (!requested || requested === 'all') return 'all'
    return props.result.channel_results.some((channel) => channel.id === requested)
      ? requested
      : 'all'
  },
  set: (value) => {
    if (!props.compact) internalChannelId.value = value
  },
})
const hoverIndex = ref<number | null>(null)
const waterfallFrequencies = ref<number[]>([])
const waterfallSlices = ref<WaterfallSlice[]>([])
const compactStageSize = reactive({ width: 0, height: 0 })
let compactResizeObserver: ResizeObserver | null = null
const hasVerification = computed(() => props.verificationResults.length > 0)
const selectedChannelVerificationAvailable = computed(() => (
  selectedChannelId.value === 'all'
    ? hasVerification.value
    : props.verificationResults.some((item) => item.id === selectedChannelId.value)
))
const selectedChannel = computed(() => props.result.channel_results.find(
  (channel) => channel.id === selectedChannelId.value,
))
const sourceMeasured = computed(() => (
  selectedChannel.value?.measured_magnitude_db ?? props.result.measured_magnitude_db
))
const sourceTarget = computed(() => (
  selectedChannel.value?.target_magnitude_db ?? props.result.target_magnitude_db
))
const sourcePredicted = computed(() => (
  selectedChannel.value?.predicted_magnitude_db ?? props.result.predicted_magnitude_db
))
const referenceRange = computed<[number, number]>(() => (
  selectedChannel.value?.is_lfe ? [40, 100] : [300, 1_000]
))
const errorMaximumHz = computed(() => selectedChannel.value?.is_lfe ? 160 : 12_000)
const measuredValues = computed(() => normalizeMeasured(
  sourceMeasured.value,
  props.result.frequencies_hz,
  referenceRange.value[0],
  referenceRange.value[1],
))
const predictedValues = computed(() => {
  const reference = referenceLevel(
    sourceMeasured.value,
    props.result.frequencies_hz,
    referenceRange.value[0],
    referenceRange.value[1],
  )
  return sourcePredicted.value.map((value) => value - reference)
})
const targetValues = computed(() => sourceTarget.value)
const predictedBeforeError = computed(() => rmsError(
  measuredValues.value,
  targetValues.value,
  props.result.frequencies_hz,
  errorMaximumHz.value,
))
const predictedAfterError = computed(() => rmsError(
  predictedValues.value,
  targetValues.value,
  props.result.frequencies_hz,
  errorMaximumHz.value,
))
const verificationRows = computed(() => {
  if (selectedChannelId.value !== 'all') {
    return props.verificationResults.filter(
      (result) => result.id === selectedChannelId.value,
    )
  }
  const nonLfe = props.verificationResults.filter((result) => !result.is_lfe)
  return nonLfe.length ? nonLfe : props.verificationResults
})
const verificationFrequencies = computed(() => (
  verificationRows.value[0]?.frequencies_hz ?? props.result.frequencies_hz
))
const verifiedBeforeValues = computed(() => averageDbCurves(
  verificationRows.value.map((result) => result.before_magnitude_db),
))
const verifiedAfterValues = computed(() => averageDbCurves(
  verificationRows.value.map((result) => result.verified_magnitude_db),
))
const verifiedTargetValues = computed(() => averageDbCurves(
  verificationRows.value.map((result) => result.target_magnitude_db),
))
const verifiedBeforeError = computed(() => average(
  verificationRows.value.map((result) => result.before_error_db),
))
const verifiedAfterError = computed(() => average(
  verificationRows.value.map((result) => result.verified_error_db),
))
const displayFrequencies = computed(() => (
  responseMode.value === 'verification'
    ? verificationFrequencies.value
    : props.result.frequencies_hz
))
const displayBeforeValues = computed(() => (
  responseMode.value === 'verification' ? verifiedBeforeValues.value : measuredValues.value
))
const displayTargetValues = computed(() => (
  responseMode.value === 'verification' ? verifiedTargetValues.value : targetValues.value
))
const displayAfterValues = computed(() => (
  responseMode.value === 'verification' ? verifiedAfterValues.value : predictedValues.value
))
const displayBeforeError = computed(() => (
  responseMode.value === 'verification'
    ? verifiedBeforeError.value
    : predictedBeforeError.value
))
const displayAfterError = computed(() => (
  responseMode.value === 'verification'
    ? verifiedAfterError.value
    : predictedAfterError.value
))
const verificationMetricsActive = computed(() => (
  activeView.value === 'response'
  && responseMode.value === 'verification'
  && selectedChannelVerificationAvailable.value
))
const metricBeforeError = computed(() => (
  verificationMetricsActive.value ? verifiedBeforeError.value : predictedBeforeError.value
))
const metricAfterError = computed(() => (
  verificationMetricsActive.value ? verifiedAfterError.value : predictedAfterError.value
))
const metricImprovement = computed(
  () => metricBeforeError.value - metricAfterError.value,
)
const compactMetrics = computed(() => {
  // Errors are RMS magnitudes; do not treat missing or invalid data as zeros.
  const before = validError(metricBeforeError.value)
  const after = validError(metricAfterError.value)
  return {
    before,
    after,
    // Keep the established display precision: the visible difference equals
    // the subtraction of the two displayed RMS values.
    improvement: roundMetric(roundMetric(before) - roundMetric(after)),
  }
})
const compactBarMaximum = computed(() => Math.max(
  1,
  ...[compactMetrics.value.before, compactMetrics.value.after]
    .filter(Number.isFinite)
    .map(Math.ceil),
))

function validError(value: number) {
  return Number.isFinite(value) && value >= 0 ? value : Number.NaN
}

function compactBarWidth(value: number) {
  return Number.isFinite(value)
    ? clamp(value / compactBarMaximum.value * 100, 0, 100)
    : 0
}

function handleCompactSourceKeydown(event: KeyboardEvent) {
  if (!['ArrowLeft', 'ArrowRight', 'Home', 'End'].includes(event.key)) return
  event.preventDefault()
  const next = selectedChannelVerificationAvailable.value
    && (event.key === 'End'
      || (event.key !== 'Home' && responseMode.value === 'prediction'))
    ? 'verification'
    : 'prediction'
  responseMode.value = next
  const activeTab = next === 'prediction' ? predictionTab.value : verificationTab.value
  activeTab?.focus()
}
const beforeSeriesLabel = computed(() => {
  if (props.compact) {
    return responseMode.value === 'verification' ? '主位校正前' : '校正前'
  }
  return responseMode.value === 'verification' ? '主位校正前' : '三维多点平均'
})
const afterSeriesLabel = computed(() => {
  if (props.compact) {
    return responseMode.value === 'verification' ? '实际校正后' : '预测校正后'
  }
  return responseMode.value === 'verification' ? '实际校正后' : '预测校正后'
})
const methodNote = computed(() => {
  if (activeView.value === 'waterfall') {
    return '由主听音位 0.5 秒脉冲响应计算，用于观察各频段随时间的衰减。'
  }
  if (responseMode.value === 'verification') {
    if (props.compact && selectedChannelId.value === 'all') {
      return `实测曲线为 ${verificationRows.value.length} 个已复测声道平均；左右绝对电平差请查看复测面板。`
    }
    return '实际校正后曲线来自真实复测；左右绝对电平差请查看复测面板。'
  }
  return '校正后曲线为设计预测，实际效果以同位置复测为准。'
})
const hoverData = computed(() => {
  const index = hoverIndex.value
  if (
    index === null
    || !Number.isFinite(displayBeforeValues.value[index])
    || !Number.isFinite(displayTargetValues.value[index])
    || !Number.isFinite(displayAfterValues.value[index])
  ) return null
  return {
    frequency: displayFrequencies.value[index],
    before: displayBeforeValues.value[index],
    target: displayTargetValues.value[index],
    after: displayAfterValues.value[index],
  }
})
const hoverLeft = computed(() => {
  if (!hoverData.value) return 50
  return 7 + frequencyRatio(hoverData.value.frequency) * 86
})
const compactTooltipStyle = computed(() => {
  if (!props.compact || !hoverData.value || activeView.value !== 'response') return undefined
  const width = compactStageSize.width || 800
  const height = compactStageSize.height || 420
  const plot = compactPlotRect(width, height)
  const anchorX = responseX(hoverData.value.frequency, plot)
  const cardWidth = Math.min(196, Math.max(120, width - 16))
  const preferredLeft = anchorX + 16
  const proposedLeft = preferredLeft + cardWidth <= width - 8
    ? preferredLeft
    : anchorX - 16 - cardWidth
  const left = Math.max(8, Math.min(width - cardWidth - 8, proposedLeft))
  const top = Math.max(8, Math.min(plot.top + 14, height - 122))
  return {
    left: `${left}px`,
    top: `${top}px`,
  }
})
const chartDescription = computed(() => activeView.value === 'response'
  ? `频率响应图。${beforeSeriesLabel.value} RMS 误差 ${formatDbValue(displayBeforeError.value)}，${afterSeriesLabel.value} ${formatDbValue(displayAfterError.value)}。`
  : `时间衰减瀑布图，共 ${waterfallSlices.value.length} 个时间切片，显示 30 Hz 到 12 kHz。`
)

function draw() {
  if (props.compact) {
    if (activeView.value === 'response') drawCompactResponse()
    else drawCompactWaterfall()
    return
  }
  if (canvas.value && (canvas.value.width !== 920 || canvas.value.height !== 380)) {
    canvas.value.width = 920
    canvas.value.height = 380
  }
  if (activeView.value === 'response') drawResponse()
  else drawWaterfall()
}

function drawResponse() {
  const target = canvas.value
  if (!target) return
  const context = target.getContext('2d')
  if (!context) return
  const width = target.width
  const height = target.height
  const plot = { left: 66, right: width - 24, top: 28, bottom: height - 48 }
  drawBackground(context, width, height)

  context.font = '11px ui-monospace, SFMono-Regular, Menlo, monospace'
  context.textBaseline = 'middle'
  for (let db = -12; db <= 12; db += 3) {
    const y = responseY(db, plot)
    context.strokeStyle = db === 0 ? '#9eb6ce' : '#d7e2ee'
    context.lineWidth = db === 0 ? 1.2 : 1
    context.beginPath()
    context.moveTo(plot.left, y)
    context.lineTo(plot.right, y)
    context.stroke()
    context.fillStyle = '#60768d'
    context.textAlign = 'right'
    context.fillText(`${db > 0 ? '+' : ''}${db} dB`, plot.left - 9, y)
  }

  const ticks = [20, 50, 100, 200, 500, 1000, 2000, 5000, 10000, 20000]
  for (const frequency of ticks) {
    const x = responseX(frequency, plot)
    context.strokeStyle = '#d7e2ee'
    context.lineWidth = 1
    context.beginPath()
    context.moveTo(x, plot.top)
    context.lineTo(x, plot.bottom)
    context.stroke()
    context.fillStyle = '#60768d'
    context.textAlign = frequency === 20 ? 'left' : frequency === 20000 ? 'right' : 'center'
    context.fillText(formatFrequency(frequency), x, plot.bottom + 22)
  }

  const verified = responseMode.value === 'verification'
  const afterColor = verified ? '#0c9b6e' : '#0063ff'
  const afterFill = verified ? 'rgba(12, 155, 110, .12)' : 'rgba(0, 99, 255, .10)'
  fillUnderLine(
    context,
    displayFrequencies.value,
    displayAfterValues.value,
    plot,
    afterFill,
  )
  drawResponseLine(
    context,
    displayFrequencies.value,
    displayBeforeValues.value,
    plot,
    '#e17c05',
    1.8,
  )
  drawResponseLine(
    context,
    displayFrequencies.value,
    displayTargetValues.value,
    plot,
    '#159c94',
    1.5,
    [7, 6],
  )
  drawResponseLine(
    context,
    displayFrequencies.value,
    displayAfterValues.value,
    plot,
    afterColor,
    3,
  )

  if (hoverIndex.value !== null) {
    const index = hoverIndex.value
    const x = responseX(displayFrequencies.value[index], plot)
    context.strokeStyle = 'rgba(63, 91, 124, .42)'
    context.setLineDash([3, 4])
    context.beginPath()
    context.moveTo(x, plot.top)
    context.lineTo(x, plot.bottom)
    context.stroke()
    context.setLineDash([])
    for (const [value, color] of [
      [displayBeforeValues.value[index], '#e17c05'],
      [displayTargetValues.value[index], '#159c94'],
      [displayAfterValues.value[index], afterColor],
    ] as Array<[number, string]>) {
      context.fillStyle = color
      context.beginPath()
      context.arc(x, responseY(value, plot), 4, 0, Math.PI * 2)
      context.fill()
    }
  }
}

function drawWaterfall() {
  const target = canvas.value
  if (!target) return
  const context = target.getContext('2d')
  if (!context) return
  const width = target.width
  const height = target.height
  drawBackground(context, width, height)
  const left = 66
  const right = width - 96
  const baseline = height - 54
  const depthX = 8
  const depthY = 13
  const amplitudeHeight = 112

  context.font = '11px ui-monospace, SFMono-Regular, Menlo, monospace'
  context.textBaseline = 'middle'
  context.textAlign = 'center'
  const ticks = [30, 100, 300, 1000, 3000, 12000]
  for (const frequency of ticks) {
    const ratio = waterfallFrequencyRatio(frequency)
    const x = left + ratio * (right - left)
    context.strokeStyle = '#d7e2ee'
    context.beginPath()
    context.moveTo(x, baseline + 2)
    context.lineTo(
      x + Math.max(0, waterfallSlices.value.length - 1) * depthX,
      baseline - Math.max(0, waterfallSlices.value.length - 1) * depthY - amplitudeHeight,
    )
    context.stroke()
    context.fillStyle = '#60768d'
    context.fillText(formatFrequency(frequency), x, baseline + 24)
  }

  for (let sliceIndex = waterfallSlices.value.length - 1; sliceIndex >= 0; sliceIndex--) {
    const slice = waterfallSlices.value[sliceIndex]
    const offsetX = sliceIndex * depthX
    const sliceBaseline = baseline - sliceIndex * depthY
    const hue = 192 + sliceIndex * 1.8
    const alpha = 0.22 + (1 - sliceIndex / Math.max(1, waterfallSlices.value.length - 1)) * 0.35

    context.beginPath()
    waterfallFrequencies.value.forEach((frequency, index) => {
      const x = left + waterfallFrequencyRatio(frequency) * (right - left) + offsetX
      const normalized = clamp((slice.valuesDb[index] + 52) / 52, 0, 1)
      const y = sliceBaseline - normalized * amplitudeHeight
      if (index === 0) context.moveTo(x, y)
      else context.lineTo(x, y)
    })
    context.lineTo(right + offsetX, sliceBaseline)
    context.lineTo(left + offsetX, sliceBaseline)
    context.closePath()
    context.fillStyle = `hsla(${hue}, 82%, 50%, ${alpha})`
    context.fill()

    context.beginPath()
    waterfallFrequencies.value.forEach((frequency, index) => {
      const x = left + waterfallFrequencyRatio(frequency) * (right - left) + offsetX
      const normalized = clamp((slice.valuesDb[index] + 52) / 52, 0, 1)
      const y = sliceBaseline - normalized * amplitudeHeight
      if (index === 0) context.moveTo(x, y)
      else context.lineTo(x, y)
    })
    context.strokeStyle = `hsla(${hue}, 78%, 38%, ${0.5 + alpha})`
    context.lineWidth = sliceIndex === 0 ? 2.2 : 1.1
    context.stroke()

    if (sliceIndex % 4 === 0 || sliceIndex === waterfallSlices.value.length - 1) {
      context.fillStyle = '#60768d'
      context.textAlign = 'left'
      context.fillText(
        `${slice.timeMs.toFixed(0)} ms`,
        right + offsetX + 10,
        sliceBaseline,
      )
    }
  }

  context.fillStyle = '#60768d'
  context.textAlign = 'right'
  context.fillText('0 dB', left - 10, baseline - amplitudeHeight)
  context.fillText('-52 dB', left - 10, baseline)
}

const compactResponseTicks = [20, 40, 80, 160, 315, 630, 1_000, 2_000, 4_000, 8_000, 16_000, 20_000]
const compactFontFamily = '-apple-system, BlinkMacSystemFont, "SF Pro Text", "PingFang SC", "Microsoft YaHei", system-ui, sans-serif'

function compactPlotRect(width: number, height: number): PlotRect {
  const narrow = width < 560
  const dense = height < 340
  const left = narrow ? 48 : 66
  const right = Math.max(left + 64, width - 30)
  const top = dense ? 22 : 36
  const bottomPadding = dense ? 28 : 36
  const bottom = Math.max(top + 44, height - bottomPadding)
  return { left, right, top, bottom }
}

function prepareCompactCanvas() {
  const target = canvas.value
  if (!target) return null
  const stage = target.parentElement
  const width = Math.round(
    target.clientWidth || stage?.clientWidth || compactStageSize.width || 800,
  )
  const height = Math.round(
    target.clientHeight || stage?.clientHeight || compactStageSize.height || 420,
  )
  if (width < 2 || height < 2) return null
  if (compactStageSize.width !== width) compactStageSize.width = width
  if (compactStageSize.height !== height) compactStageSize.height = height
  const pixelRatio = typeof window === 'undefined'
    ? 1
    : Math.min(2, Math.max(1, window.devicePixelRatio || 1))
  const pixelWidth = Math.max(1, Math.round(width * pixelRatio))
  const pixelHeight = Math.max(1, Math.round(height * pixelRatio))
  if (target.width !== pixelWidth) target.width = pixelWidth
  if (target.height !== pixelHeight) target.height = pixelHeight
  const context = target.getContext('2d')
  if (!context) return null
  context.setTransform(pixelRatio, 0, 0, pixelRatio, 0, 0)
  context.clearRect(0, 0, width, height)
  context.imageSmoothingEnabled = true
  return { context, width, height }
}

function traceRoundedRect(
  context: CanvasRenderingContext2D,
  x: number,
  y: number,
  width: number,
  height: number,
  radius: number,
) {
  const nextRadius = Math.max(0, Math.min(radius, width / 2, height / 2))
  context.beginPath()
  context.moveTo(x + nextRadius, y)
  context.lineTo(x + width - nextRadius, y)
  context.quadraticCurveTo(x + width, y, x + width, y + nextRadius)
  context.lineTo(x + width, y + height - nextRadius)
  context.quadraticCurveTo(x + width, y + height, x + width - nextRadius, y + height)
  context.lineTo(x + nextRadius, y + height)
  context.quadraticCurveTo(x, y + height, x, y + height - nextRadius)
  context.lineTo(x, y + nextRadius)
  context.quadraticCurveTo(x, y, x + nextRadius, y)
  context.closePath()
}

function edgeFadeAlpha(ratio: number, minimum = 0.34, span = 0.22) {
  const normalized = clamp(ratio, 0, 1)
  const distance = Math.min(normalized, 1 - normalized)
  const progress = clamp(distance / span, 0, 1)
  const smooth = progress * progress * (3 - 2 * progress)
  return minimum + (1 - minimum) * smooth
}

function drawCompactPlotSurface(context: CanvasRenderingContext2D, plot: PlotRect) {
  const width = plot.right - plot.left
  const height = plot.bottom - plot.top
  const radius = height < 150 ? 6 : 8
  context.save()
  traceRoundedRect(context, plot.left, plot.top, width, height, radius)
  context.fillStyle = '#f7faff'
  context.fill()
  context.restore()
}

function strokeCompactPlotBorder(context: CanvasRenderingContext2D, plot: PlotRect) {
  const width = plot.right - plot.left
  const height = plot.bottom - plot.top
  const radius = height < 150 ? 6 : 8
  context.save()
  traceRoundedRect(context, plot.left + 0.5, plot.top + 0.5, width - 1, height - 1, radius)
  context.strokeStyle = '#c8d7e9'
  context.lineWidth = 1
  context.stroke()
  context.restore()
}

function drawCompactFadedRule(
  context: CanvasRenderingContext2D,
  plot: PlotRect,
  y: number,
  rgb: string,
  alpha: number,
  width: number,
) {
  context.strokeStyle = `rgba(${rgb}, ${alpha})`
  context.lineWidth = width
  context.beginPath()
  context.moveTo(plot.left, y)
  context.lineTo(plot.right, y)
  context.stroke()
}

function drawCompactResponseGrid(context: CanvasRenderingContext2D, plot: PlotRect) {
  for (const db of [-9, -6, -3, 3, 6, 9]) {
    const strength = Math.abs(db) === 3 ? 0.24 : 0.17
    drawCompactFadedRule(context, plot, responseY(db, plot), '111, 141, 180', strength, 1)
  }
  const ticks = compactXTicks(plot.right - plot.left)
  for (const frequency of ticks) {
    const ratio = frequencyRatio(frequency)
    const x = responseX(frequency, plot)
    const alpha = edgeFadeAlpha(ratio, 0.08, 0.24) * 0.19
    context.strokeStyle = `rgba(91, 126, 172, ${alpha})`
    context.lineWidth = 1
    context.beginPath()
    context.moveTo(x, plot.top)
    context.lineTo(x, plot.bottom)
    context.stroke()
  }
  drawCompactFadedRule(context, plot, responseY(0, plot), '48, 107, 235', 0.7, 1.5)
}

function formatCompactDbTick(db: number) {
  if (db === 0) return '0.0'
  return `${db > 0 ? '+' : ''}${db.toFixed(1)}`
}

function compactXTicks(plotWidth: number) {
  if (plotWidth < 720) {
    return [20, 50, 100, 200, 500, 1_000, 2_000, 5_000, 10_000, 20_000]
  }
  return compactResponseTicks
}

function drawCompactResponseAxes(
  context: CanvasRenderingContext2D,
  plot: PlotRect,
  width: number,
) {
  const plotWidth = plot.right - plot.left
  const labelSize = width < 620 ? 12 : 13
  context.font = `600 ${labelSize}px ${compactFontFamily}`
  context.textBaseline = 'middle'
  context.textAlign = 'right'
  context.fillStyle = '#414c5d'
  for (let db = -12; db <= 12; db += 3) {
    const ratio = (db + 12) / 24
    context.globalAlpha = edgeFadeAlpha(ratio, 0.42, 0.2)
    context.fillText(formatCompactDbTick(db), plot.left - 10, responseY(db, plot))
  }
  context.globalAlpha = 1

  context.font = `600 ${Math.max(11, labelSize - 1)}px ${compactFontFamily}`
  context.fillStyle = '#657186'
  context.textAlign = 'right'
  context.fillText('dB', plot.left - 22, Math.max(10, plot.top - 24))

  const ticks = compactXTicks(plotWidth)
  context.font = `600 ${labelSize}px ${compactFontFamily}`
  context.fillStyle = '#3e4859'
  context.textBaseline = 'top'
  for (const frequency of ticks) {
    const ratio = frequencyRatio(frequency)
    const alpha = edgeFadeAlpha(ratio)
    const x = responseX(frequency, plot)
    context.globalAlpha = alpha
    context.strokeStyle = '#56657d'
    context.lineWidth = 1
    context.beginPath()
    context.moveTo(x, plot.bottom)
    context.lineTo(x, plot.bottom + 5)
    context.stroke()
    context.fillStyle = '#3e4859'
    const isTwentyK = frequency === 20_000
    const isSixteenK = frequency === 16_000
    context.textAlign = isTwentyK || isSixteenK ? 'right' : 'center'
    context.fillText(
      formatFrequency(frequency),
      isTwentyK ? x - 2 : isSixteenK ? x - 16 : x,
      plot.bottom + 13,
    )
  }
  context.globalAlpha = 1
  if (width >= 360) {
    context.globalAlpha = 0.62
    context.font = `500 ${Math.max(10, labelSize - 1)}px ${compactFontFamily}`
    context.fillStyle = '#536176'
    context.textAlign = 'right'
    context.fillText('Hz', width - 9, plot.bottom + 14)
    context.globalAlpha = 1
  }
}

function drawCompactPoint(
  context: CanvasRenderingContext2D,
  x: number,
  y: number,
  color: string,
  radius = 3.5,
) {
  context.save()
  context.beginPath()
  context.arc(x, y, radius + 1.5, 0, Math.PI * 2)
  context.fillStyle = '#ffffff'
  context.fill()
  context.beginPath()
  context.arc(x, y, radius, 0, Math.PI * 2)
  context.fillStyle = color
  context.fill()
  context.restore()
}

function drawCompactResponse() {
  const prepared = prepareCompactCanvas()
  if (!prepared) return
  const { context, width, height } = prepared
  const plot = compactPlotRect(width, height)
  drawCompactPlotSurface(context, plot)

  const verified = responseMode.value === 'verification'
  const afterColor = verified ? '#0c9b6e' : '#0063ff'
  const targetColor = '#00b7aa'
  const measuredColor = '#ff9912'

  context.save()
  traceRoundedRect(
    context,
    plot.left + 1,
    plot.top + 1,
    plot.right - plot.left - 2,
    plot.bottom - plot.top - 2,
    6,
  )
  context.clip()
  drawCompactResponseGrid(context, plot)

  const afterFill = verified ? 'rgba(12, 155, 110, .10)' : 'rgba(0, 99, 255, .09)'
  fillUnderLine(
    context,
    displayFrequencies.value,
    displayAfterValues.value,
    plot,
    afterFill,
  )

  drawResponseLine(
    context,
    displayFrequencies.value,
    displayTargetValues.value,
    plot,
    targetColor,
    1.8,
    [6, 5],
  )
  drawResponseLine(
    context,
    displayFrequencies.value,
    displayBeforeValues.value,
    plot,
    measuredColor,
    1.65,
  )
  drawResponseLine(
    context,
    displayFrequencies.value,
    displayAfterValues.value,
    plot,
    afterColor,
    2.25,
  )

  if (hoverIndex.value !== null && displayFrequencies.value[hoverIndex.value] !== undefined) {
    const index = hoverIndex.value
    const x = responseX(displayFrequencies.value[index], plot)
    context.strokeStyle = 'rgba(76, 108, 156, .52)'
    context.lineWidth = 1
    context.beginPath()
    context.moveTo(x, plot.top)
    context.lineTo(x, plot.bottom)
    context.stroke()
    for (const [value, color] of [
      [displayTargetValues.value[index], targetColor],
      [displayBeforeValues.value[index], measuredColor],
      [displayAfterValues.value[index], afterColor],
    ] as Array<[number, string]>) {
      if (!Number.isFinite(value)) continue
      drawCompactPoint(context, x, responseY(value, plot), color)
    }
  }
  context.restore()

  strokeCompactPlotBorder(context, plot)
  drawCompactResponseAxes(context, plot, width)
}

function drawCompactWaterfall() {
  const prepared = prepareCompactCanvas()
  if (!prepared) return
  const { context, width, height } = prepared
  const plot = compactPlotRect(width, height)
  drawCompactPlotSurface(context, plot)

  const plotWidth = plot.right - plot.left
  const plotHeight = plot.bottom - plot.top
  const depthBudgetX = Math.min(74, Math.max(24, plotWidth * 0.105))
  const timeLabelSpace = width < 620 ? 42 : 50
  const baseLeft = plot.left + 8
  const baseRight = Math.max(baseLeft + 80, plot.right - depthBudgetX - timeLabelSpace)
  const baseline = plot.bottom - 7
  const amplitudeHeight = plotHeight * 0.64
  const depthBudgetY = plotHeight * 0.2
  const ticks = [30, 100, 300, 1_000, 3_000, 12_000]

  context.save()
  traceRoundedRect(
    context,
    plot.left + 1,
    plot.top + 1,
    plot.right - plot.left - 2,
    plot.bottom - plot.top - 2,
    6,
  )
  context.clip()
  for (const db of [0, -26, -52]) {
    const normalized = clamp((db + 52) / 52, 0, 1)
    drawCompactFadedRule(
      context,
      plot,
      baseline - normalized * amplitudeHeight,
      '111, 141, 180',
      db === 0 ? 0.24 : 0.15,
      1,
    )
  }
  for (const frequency of ticks) {
    const ratio = waterfallFrequencyRatio(frequency)
    const x = baseLeft + ratio * (baseRight - baseLeft)
    const alpha = edgeFadeAlpha(ratio) * 0.34
    context.strokeStyle = `rgba(91, 126, 172, ${alpha})`
    context.lineWidth = 1
    context.beginPath()
    context.moveTo(x + depthBudgetX, baseline - depthBudgetY - amplitudeHeight)
    context.lineTo(x, baseline)
    context.stroke()
  }

  const waterfallData = waterfallSlices.value
  for (let sliceIndex = waterfallData.length - 1; sliceIndex >= 0; sliceIndex--) {
    const slice = waterfallData[sliceIndex]
    const ratio = sliceIndex / Math.max(1, waterfallData.length - 1)
    const offsetX = ratio * depthBudgetX
    const offsetY = ratio * depthBudgetY
    const sliceBaseline = baseline - offsetY
    const red = Math.round(55 + (18 - 55) * ratio)
    const green = Math.round(183 + (91 - 183) * ratio)
    const blue = Math.round(230 + (214 - 230) * ratio)
    const fillAlpha = 0.17 + (1 - ratio) * 0.26
    context.beginPath()
    waterfallFrequencies.value.forEach((frequency, index) => {
      const x = baseLeft
        + waterfallFrequencyRatio(frequency) * (baseRight - baseLeft)
        + offsetX
      const normalized = clamp((slice.valuesDb[index] + 52) / 52, 0, 1)
      const y = sliceBaseline - normalized * amplitudeHeight
      if (index === 0) context.moveTo(x, y)
      else context.lineTo(x, y)
    })
    const lastIndex = waterfallFrequencies.value.length - 1
    if (lastIndex >= 0) {
      context.lineTo(
        baseLeft + waterfallFrequencyRatio(waterfallFrequencies.value[lastIndex]) * (baseRight - baseLeft) + offsetX,
        sliceBaseline,
      )
      context.lineTo(baseLeft + offsetX, sliceBaseline)
      context.closePath()
      context.fillStyle = `rgba(${red}, ${green}, ${blue}, ${fillAlpha})`
      context.fill()
    }

    context.beginPath()
    waterfallFrequencies.value.forEach((frequency, index) => {
      const x = baseLeft
        + waterfallFrequencyRatio(frequency) * (baseRight - baseLeft)
        + offsetX
      const normalized = clamp((slice.valuesDb[index] + 52) / 52, 0, 1)
      const y = sliceBaseline - normalized * amplitudeHeight
      if (index === 0) context.moveTo(x, y)
      else context.lineTo(x, y)
    })
    context.strokeStyle = `rgba(${red}, ${green}, ${blue}, ${0.52 + fillAlpha * 0.45})`
    context.lineWidth = sliceIndex === 0 ? 2 : 1.05
    context.stroke()
  }
  context.restore()

  strokeCompactPlotBorder(context, plot)
  const labelSize = width < 620 ? 11 : 12
  context.font = `600 ${labelSize}px ${compactFontFamily}`
  context.fillStyle = '#414c5d'
  context.textBaseline = 'middle'
  context.textAlign = 'right'
  for (const db of [0, -26, -52]) {
    const normalized = clamp((db + 52) / 52, 0, 1)
    context.globalAlpha = edgeFadeAlpha(normalized, 0.45, 0.2)
    context.fillText(
      `${db < 0 ? '' : '+'}${db} dB`,
      plot.left - 10,
      baseline - normalized * amplitudeHeight,
    )
  }
  context.globalAlpha = 0.8
  context.textAlign = 'right'
  context.fillText('dB', plot.left - 18, Math.max(10, plot.top - 20))
  context.globalAlpha = 1

  context.font = `600 ${labelSize}px ${compactFontFamily}`
  context.fillStyle = '#3e4859'
  context.textBaseline = 'top'
  for (const frequency of ticks) {
    const frequencyPosition = waterfallFrequencyRatio(frequency)
    context.globalAlpha = edgeFadeAlpha(frequencyPosition)
    context.textAlign = 'center'
    context.fillText(
      formatFrequency(frequency),
      baseLeft + frequencyPosition * (baseRight - baseLeft),
      plot.bottom + 13,
    )
  }
  context.globalAlpha = 1

  const slices = waterfallSlices.value
  if (!slices.length) {
    context.font = `500 ${labelSize}px ${compactFontFamily}`
    context.fillStyle = 'rgba(71, 85, 106, .66)'
    context.textAlign = 'center'
    context.textBaseline = 'middle'
    context.fillText('暂无脉冲衰减数据', (plot.left + plot.right) / 2, (plot.top + plot.bottom) / 2)
    return
  }

  context.font = `500 ${Math.max(10, labelSize - 1)}px ${compactFontFamily}`
  context.fillStyle = '#58667b'
  context.textAlign = 'left'
  context.textBaseline = 'middle'
  context.globalAlpha = 0.82
  for (let sliceIndex = slices.length - 1; sliceIndex >= 0; sliceIndex--) {
    const slice = slices[sliceIndex]
    if (sliceIndex % 4 !== 0 && sliceIndex !== slices.length - 1) continue
    const offsetY = sliceIndex / Math.max(1, slices.length - 1) * depthBudgetY
    context.fillText(
      `${slice.timeMs.toFixed(0)} ms`,
      baseRight + depthBudgetX + 8,
      baseline - offsetY,
    )
  }
  context.globalAlpha = 1
}

function drawBackground(
  context: CanvasRenderingContext2D,
  width: number,
  height: number,
) {
  context.fillStyle = '#f6faff'
  context.fillRect(0, 0, width, height)
}

function drawResponseLine(
  context: CanvasRenderingContext2D,
  frequencies: number[],
  values: number[],
  plot: { left: number; right: number; top: number; bottom: number },
  color: string,
  width: number,
  dash: number[] = [],
) {
  context.beginPath()
  context.strokeStyle = color
  context.lineWidth = width
  context.setLineDash(dash)
  let started = false
  frequencies.forEach((frequency, index) => {
    if (!Number.isFinite(values[index])) return
    const x = responseX(frequency, plot)
    const y = responseY(values[index], plot)
    if (!started) {
      context.moveTo(x, y)
      started = true
    } else {
      context.lineTo(x, y)
    }
  })
  context.stroke()
  context.setLineDash([])
}

function fillUnderLine(
  context: CanvasRenderingContext2D,
  frequencies: number[],
  values: number[],
  plot: { left: number; right: number; top: number; bottom: number },
  fill: string,
) {
  context.beginPath()
  let started = false
  frequencies.forEach((frequency, index) => {
    if (!Number.isFinite(values[index])) return
    const x = responseX(frequency, plot)
    const y = responseY(values[index], plot)
    if (!started) {
      context.moveTo(x, y)
      started = true
    }
    else context.lineTo(x, y)
  })
  if (!started) return
  context.lineTo(plot.right, plot.bottom)
  context.lineTo(plot.left, plot.bottom)
  context.closePath()
  context.fillStyle = fill
  context.fill()
}

function buildWaterfall() {
  const usable = props.measurements.filter(
    (measurement) => measurement.impulse_response.length >= 1024,
  )
  if (!usable.length) {
    waterfallFrequencies.value = []
    waterfallSlices.value = []
    return
  }
  const sampleRate = usable[0].sample_rate
  const impulse = Float32Array.from(usable[0].impulse_response)
  const length = impulse.length

  const windowSize = Math.min(2048, 2 ** Math.floor(Math.log2(length)))
  const sliceCount = 16
  const maximumStart = Math.min(
    Math.max(0, length - windowSize),
    Math.floor(sampleRate * 0.3),
  )
  const frequencies = logSpace(30, Math.min(12_000, sampleRate * 0.45), 58)
  const hann = Float32Array.from(
    { length: windowSize },
    (_, index) => 0.5 - 0.5 * Math.cos(Math.PI * 2 * index / (windowSize - 1)),
  )
  const cosine = frequencies.map((frequency) => Float32Array.from(
    { length: windowSize },
    (_, index) => Math.cos(Math.PI * 2 * frequency * index / sampleRate) * hann[index],
  ))
  const sine = frequencies.map((frequency) => Float32Array.from(
    { length: windowSize },
    (_, index) => -Math.sin(Math.PI * 2 * frequency * index / sampleRate) * hann[index],
  ))
  const rawSlices: Array<{ timeMs: number; values: number[] }> = []
  let maximumMagnitude = 1e-12

  for (let sliceIndex = 0; sliceIndex < sliceCount; sliceIndex++) {
    const start = Math.round(maximumStart * sliceIndex / Math.max(1, sliceCount - 1))
    const values = frequencies.map((_, frequencyIndex) => {
      let real = 0
      let imaginary = 0
      for (let index = 0; index < windowSize; index++) {
        const sample = impulse[start + index] ?? 0
        real += sample * cosine[frequencyIndex][index]
        imaginary += sample * sine[frequencyIndex][index]
      }
      const magnitude = Math.hypot(real, imaginary)
      maximumMagnitude = Math.max(maximumMagnitude, magnitude)
      return magnitude
    })
    rawSlices.push({
      timeMs: start / sampleRate * 1000,
      values,
    })
  }

  waterfallFrequencies.value = frequencies
  waterfallSlices.value = rawSlices.map((slice) => ({
    timeMs: slice.timeMs,
    valuesDb: slice.values.map((magnitude) => clamp(
      20 * Math.log10(Math.max(magnitude, 1e-12) / maximumMagnitude),
      -52,
      0,
    )),
  }))
}

function handlePointerMove(event: PointerEvent) {
  if (activeView.value !== 'response' || !canvas.value) return
  const rect = canvas.value.getBoundingClientRect()
  if (props.compact) {
    if (rect.width < 2 || rect.height < 2) return
    const plot = compactPlotRect(rect.width, rect.height)
    const localX = event.clientX - rect.left
    const localY = event.clientY - rect.top
    if (
      localX < plot.left - 10
      || localX > plot.right + 10
      || localY < plot.top - 10
      || localY > plot.bottom + 16
    ) {
      hoverIndex.value = null
      return
    }
    const ratio = clamp((localX - plot.left) / (plot.right - plot.left), 0, 1)
    const frequency = 20 * (20_000 / 20) ** ratio
    let nearest: number | null = null
    let distance = Number.POSITIVE_INFINITY
    displayFrequencies.value.forEach((value, index) => {
      if (!Number.isFinite(value) || value <= 0) return
      const nextDistance = Math.abs(Math.log(value) - Math.log(frequency))
      if (nextDistance < distance) {
        nearest = index
        distance = nextDistance
      }
    })
    hoverIndex.value = nearest
    return
  }
  const normalizedX = clamp((event.clientX - rect.left) / rect.width, 0.072, 0.974)
  const ratio = clamp((normalizedX - 0.072) / 0.902, 0, 1)
  const frequency = 20 * (20_000 / 20) ** ratio
  let nearest = 0
  let distance = Number.POSITIVE_INFINITY
  displayFrequencies.value.forEach((value, index) => {
    const nextDistance = Math.abs(Math.log(value) - Math.log(frequency))
    if (nextDistance < distance) {
      nearest = index
      distance = nextDistance
    }
  })
  hoverIndex.value = nearest
}

function normalizeMeasured(
  values: number[],
  frequencies: number[],
  referenceMinHz: number,
  referenceMaxHz: number,
) {
  const reference = referenceLevel(values, frequencies, referenceMinHz, referenceMaxHz)
  return values.map((value) => value - reference)
}

function referenceLevel(
  values: number[],
  frequencies: number[],
  referenceMinHz: number,
  referenceMaxHz: number,
) {
  const referenceValues = values.filter((_, index) => (
    frequencies[index] >= referenceMinHz && frequencies[index] <= referenceMaxHz
  ))
  return referenceValues.length
    ? referenceValues.reduce((sum, value) => sum + value, 0) / referenceValues.length
    : Number.NaN
}

function rmsError(
  values: number[],
  target: number[],
  frequencies: number[],
  maximumHz: number,
) {
  const errors = values
    .map((value, index) => ({ value: value - target[index], frequency: frequencies[index] }))
    .filter(({ value, frequency }) => (
      Number.isFinite(value) && frequency >= 40 && frequency <= maximumHz
    ))
  if (!errors.length) return Number.NaN
  return Math.sqrt(
    errors.reduce((sum, error) => sum + error.value ** 2, 0) / errors.length,
  )
}

function averageDbCurves(curves: number[][]): number[] {
  const length = curves[0]?.length ?? 0
  const usable = curves.filter((curve) => curve.length === length)
  if (!length || !usable.length) return []
  return Array.from({ length }, (_, index) => {
    const linear = usable.reduce(
      (sum, curve) => sum + 10 ** (curve[index] / 20),
      0,
    ) / usable.length
    return 20 * Math.log10(Math.max(linear, 1e-12))
  })
}

function average(values: number[]): number {
  return values.length
    ? values.reduce((sum, value) => sum + value, 0) / values.length
    : Number.NaN
}

function responseX(
  frequency: number,
  plot: { left: number; right: number },
) {
  return plot.left + frequencyRatio(frequency) * (plot.right - plot.left)
}

function responseY(
  db: number,
  plot: { top: number; bottom: number },
) {
  return plot.top + (12 - clamp(db, -12, 12)) / 24 * (plot.bottom - plot.top)
}

const frequencyRatio = (frequency: number) => (
  (Math.log10(clamp(frequency, 20, 20_000)) - Math.log10(20))
  / (Math.log10(20_000) - Math.log10(20))
)
const waterfallFrequencyRatio = (frequency: number) => (
  (Math.log10(clamp(frequency, 30, 12_000)) - Math.log10(30))
  / (Math.log10(12_000) - Math.log10(30))
)
const logSpace = (start: number, end: number, count: number) => Array.from(
  { length: count },
  (_, index) => start * (end / start) ** (index / Math.max(1, count - 1)),
)
const clamp = (value: number, minimum: number, maximum: number) => (
  Math.max(minimum, Math.min(maximum, value))
)
const formatFrequency = (frequency: number) => (
  frequency >= 1000
    ? `${Number((frequency / 1000).toPrecision(2))}k`
    : `${Math.round(frequency)}`
)
const formatDbValue = (value: number, digits = 1) => (
  Number.isFinite(value) ? `${value.toFixed(digits)} dB` : '—'
)
const formatDb = (value: number) => (
  Number.isFinite(value) ? `${value > 0 ? '+' : ''}${value.toFixed(1)} dB` : '—'
)
const formatSigned = (value: number) => (
  Number.isFinite(value) ? `${value > 0 ? '+' : ''}${value.toFixed(1)} dB` : '—'
)
const formatCompactMetric = (value: number) => formatDbValue(roundMetric(value), 2)
const formatCompactSigned = (value: number) => {
  const rounded = roundMetric(value)
  return Number.isFinite(rounded) ? `${rounded > 0 ? '+' : ''}${rounded.toFixed(2)} dB` : '—'
}
function roundMetric(value: number) {
  if (!Number.isFinite(value)) return Number.NaN
  const rounded = Number(value.toFixed(2))
  return rounded === 0 ? 0 : rounded
}

function disconnectCompactResizeObserver() {
  compactResizeObserver?.disconnect()
  compactResizeObserver = null
}

function syncCompactResizeObserver() {
  disconnectCompactResizeObserver()
  if (!props.compact || typeof ResizeObserver === 'undefined') return
  const stage = canvas.value?.parentElement
  if (!stage) return
  compactResizeObserver = new ResizeObserver((entries) => {
    if (!props.compact) return
    const entry = entries[0]
    if (!entry) return
    const width = Math.round(entry.contentRect.width)
    const height = Math.round(entry.contentRect.height)
    if (width > 0) compactStageSize.width = width
    if (height > 0) compactStageSize.height = height
    draw()
  })
  compactResizeObserver.observe(stage)
}

watch(activeView, () => {
  hoverIndex.value = null
  nextTick(draw)
})
watch(selectedChannelId, () => {
  hoverIndex.value = null
  if (!selectedChannelVerificationAvailable.value && responseMode.value === 'verification') {
    responseMode.value = 'prediction'
    return
  }
  nextTick(props.compact ? draw : drawResponse)
})
watch(responseMode, () => {
  hoverIndex.value = null
  nextTick(props.compact ? draw : drawResponse)
})
watch(hoverIndex, () => {
  if (activeView.value !== 'response') return
  if (props.compact) draw()
  else drawResponse()
})
watch(selectedChannelVerificationAvailable, (available) => {
  if (!available && responseMode.value === 'verification') {
    responseMode.value = 'prediction'
  }
})
watch(
  () => props.compact,
  () => {
    hoverIndex.value = null
    nextTick(() => {
      syncCompactResizeObserver()
      draw()
    })
  },
)
watch(
  () => props.result,
  () => {
    buildWaterfall()
    nextTick(draw)
  },
  { deep: true },
)
watch(
  () => props.measurements,
  () => {
    buildWaterfall()
    if (activeView.value === 'waterfall') nextTick(draw)
  },
  { deep: true },
)
watch(
  () => props.verificationResults.length,
  (nextLength, previousLength) => {
    if (!props.compact && previousLength === 0 && nextLength > 0) {
      activeView.value = 'response'
      responseMode.value = 'verification'
    }
    if (nextLength === 0) responseMode.value = 'prediction'
    if (
      selectedChannelId.value !== 'all'
      && !props.verificationResults.some((result) => result.id === selectedChannelId.value)
    ) {
      selectedChannelId.value = 'all'
    }
    if (
      props.compact
      && responseMode.value === 'verification'
      && !selectedChannelVerificationAvailable.value
    ) {
      responseMode.value = 'prediction'
    }
    nextTick(draw)
  },
)

onMounted(() => {
  buildWaterfall()
  if (props.compact) {
    nextTick(() => {
      syncCompactResizeObserver()
      draw()
    })
  } else {
    draw()
  }
})

onBeforeUnmount(() => {
  disconnectCompactResizeObserver()
})
</script>

<style scoped>
.analysis-panel {
  overflow: hidden;
  border: 1px solid var(--metro-border, #c5d2e0);
  border-radius: 0;
  background: #f6faff;
  color: #17324e;
}
header {
  display: flex;
  align-items: center;
  justify-content: flex-end;
  gap: 20px;
  padding: 14px 18px 10px;
}
.chart-controls { display: grid; justify-items: end; gap: 8px; }
.tabs { display: flex; padding: 3px; border: 1px solid var(--metro-border, #c5d2e0); border-radius: 0; background: var(--metro-subtle, #edf3f8); }
.tabs button { padding: 7px 10px; border: 0; border-radius: 0; background: transparent; color: #52677f; font-size: 11px; cursor: pointer; transition: background-color .2s ease, color .2s ease; }
.tabs button.active { background: #0063ff; color: #fff; }
.comparison-tabs button.active { background: #0c9b6e; color: #fff; }
.tabs button:focus-visible { outline: 2px solid #0063ff; outline-offset: 2px; }
.tabs button:disabled { color: #8192a6; cursor: not-allowed; opacity: .55; }
.chart-controls label { display: flex; align-items: center; gap: 7px; color: #60758b; font-size: 11px; }
.chart-controls select { padding: 5px 7px; border: 1px solid var(--metro-border, #c5d2e0); border-radius: 0; background: var(--metro-surface, #fff); color: var(--metro-text, #102a43); font-size: 11px; }
.chart-stage { position: relative; margin: 0 12px; overflow: hidden; border: 1px solid var(--metro-border, #c5d2e0); border-radius: 0; }
canvas { display: block; width: 100%; height: auto; background: #f6faff; cursor: crosshair; }
.tooltip { position: absolute; top: 18px; z-index: 2; display: grid; gap: 2px; min-width: 122px; padding: 9px 10px; transform: translateX(-50%); border: 1px solid var(--metro-border-strong, #8ea5bc); border-radius: 0; background: var(--metro-surface, #fff); color: #415a74; font-size: 10px; pointer-events: none; }
.tooltip strong { margin-bottom: 2px; color: #17324e; font-size: 12px; }
.legend { display: flex; flex-wrap: wrap; justify-content: center; gap: 18px; min-height: 34px; padding: 10px 16px; color: #566b82; font-size: 10px; }
.legend i { display: inline-block; width: 18px; height: 3px; margin-right: 6px; vertical-align: middle; }
.legend .measured { background: #e17c05; }
.legend .target { background: #159c94; }
.legend .predicted { background: #0063ff; }
.legend .verified { background: #0c9b6e; }
.legend .early { background: #39b9e5; }
.legend .late { background: #2478d7; }
.analysis-metrics { display: grid; grid-template-columns: repeat(4, 1fr); gap: 1px; border-top: 1px solid #d7e3f0; border-bottom: 1px solid #d7e3f0; background: #d7e3f0; }
.analysis-metrics div { padding: 13px 15px; background: #f9fbff; }
.analysis-metrics div.highlight { background: #edf5ff; }
.analysis-metrics span, .analysis-metrics strong { display: block; }
.analysis-metrics span { color: #65788e; font-size: 10px; letter-spacing: 0; }
.analysis-metrics strong { margin-top: 5px; color: #17324e; font-size: 17px; font-variant-numeric: tabular-nums; }
.analysis-metrics .highlight strong { color: #0057d9; }
.method-note { margin: 0; padding: 10px 15px 12px; color: #65788e; font-size: 10px; line-height: 1.45; }
@media (max-width: 680px) {
  header { display: grid; }
  .chart-controls { justify-items: start; }
  .analysis-metrics { grid-template-columns: repeat(2, 1fr); }
}
@media (prefers-reduced-motion: reduce) {
  .tabs button { transition: none; }
}

/* Compact response workspace */
.analysis-panel.is-compact {
  box-sizing: border-box;
  display: flex;
  flex-direction: column;
  width: 100%;
  height: 100%;
  min-width: 0;
  min-height: 0;
  padding-top: 16px;
  overflow: visible;
  border: 0;
  border-radius: 0;
  background: transparent;
  color: #1d2f46;
  font-family: -apple-system, BlinkMacSystemFont, "SF Pro Text", "PingFang SC",
    "Hiragino Sans GB", "Microsoft YaHei UI", "Microsoft YaHei", sans-serif;
  font-variant-numeric: tabular-nums;
  -webkit-font-smoothing: antialiased;
}

.compact-toolbar {
  position: relative;
  z-index: 3;
  box-sizing: border-box;
  display: flex;
  flex: none;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 8px 18px;
  min-height: 28px;
  padding: 0 24px;
}

.compact-source-switch {
  display: inline-flex;
  flex: none;
  align-items: center;
  gap: 8px;
}

.compact-source-switch button {
  appearance: none;
  -webkit-appearance: none;
  box-sizing: border-box;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-width: 96px;
  height: 30px;
  gap: 5px;
  padding: 0 13px;
  border: 1px solid var(--metro-border, #c5d2e0);
  border-radius: 0;
  background: #f7faff;
  color: #34475e;
  cursor: pointer;
  font: inherit;
  font-size: 15px;
  font-weight: 600;
  line-height: 1;
  white-space: nowrap;
  transition:
    background-color .16s ease,
    border-color .16s ease,
    color .16s ease;
}

.compact-source-switch button svg {
  width: 14px;
  height: 14px;
  fill: none;
  stroke: currentColor;
  stroke-width: 1.4;
  stroke-linecap: round;
  stroke-linejoin: round;
}

.compact-source-switch button:hover:not(:disabled):not(.active) {
  border-color: #a8bad2;
  background: #fff;
  color: #1e3c62;
}

.compact-source-switch button.active {
  border-color: #0458eb;
  background: #005df5;
  color: #fff;
}

.compact-source-switch button.active:hover:not(:disabled) {
  background: #0050d8;
}

.compact-source-switch button:focus-visible {
  outline: 2px solid #075cff;
  outline-offset: 2px;
}

.compact-source-switch button:disabled {
  cursor: not-allowed;
  color: #7c8ca2;
  background: #eff4fa;
}

.compact-legend {
  display: flex;
  flex: 0 1 auto;
  flex-wrap: wrap;
  align-items: center;
  justify-content: flex-end;
  gap: 6px 27px;
  min-width: 0;
  margin-left: auto;
  color: #536379;
  font-size: 14px;
  font-weight: 500;
  line-height: 1.35;
}

.compact-legend > span {
  display: inline-flex;
  align-items: center;
  white-space: nowrap;
}

.compact-plot-legend {
  flex: none;
  min-height: 20px;
  margin: 14px 24px 0;
}

.compact-line {
  display: inline-block;
  flex: none;
  width: 34px;
  height: 2px;
  margin-right: 10px;
  border-radius: 1px;
}

.compact-line.measured {
  background: #ff9912;
}

.compact-line.target {
  height: 0;
  border-top: 2px dashed #00a79c;
  background: transparent;
}

.compact-line.predicted {
  background: #0063ff;
}

.compact-line.verified {
  background: #0c9b6e;
}

.compact-line.early {
  background: #39b9e5;
}

.compact-line.late {
  background: #2478d7;
}

.compact-legend .compact-range {
  color: #7a899d;
  font-size: 12px;
  font-weight: 500;
}

.chart-stage.compact-stage {
  position: relative;
  align-self: stretch;
  box-sizing: border-box;
  flex: 1 1 auto;
  min-width: 0;
  min-height: 150px;
  margin: 0;
  overflow: visible;
  border: 0;
  border-radius: 0;
  background: transparent;
  box-shadow: none;
}

.is-compact .compact-stage canvas {
  position: absolute;
  inset: 0;
  display: block;
  width: 100%;
  height: 100%;
  max-width: none;
  background: transparent;
  cursor: crosshair;
}

.tooltip.compact-tooltip {
  position: absolute;
  z-index: 4;
  display: block;
  box-sizing: border-box;
  width: min(196px, calc(100% - 16px));
  min-width: 0;
  padding: 11px 12px 10px;
  transform: none;
  border: 1px solid var(--metro-border-strong, #8ea5bc);
  border-radius: 0;
  background: #fff;
  color: #526176;
  font: inherit;
  font-size: 12px;
  line-height: 1.35;
  pointer-events: none;
}

.tooltip.compact-tooltip strong {
  display: block;
  margin: 0 0 6px;
  color: #1d3048;
  font-size: 14px;
  font-weight: 700;
  letter-spacing: -.1px;
}

.compact-tooltip .tooltip-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 14px;
  min-height: 19px;
}

.compact-tooltip .tooltip-row > span {
  display: inline-flex;
  align-items: center;
  min-width: 0;
  white-space: nowrap;
}

.compact-tooltip .tooltip-row b {
  flex: none;
  color: #263a52;
  font-size: 12px;
  font-weight: 650;
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}

.tooltip-swatch {
  display: inline-block;
  flex: none;
  width: 22px;
  height: 2px;
  margin-right: 8px;
  border-radius: 1px;
}

.tooltip-swatch.measured {
  background: #ff9912;
}

.tooltip-swatch.target {
  height: 0;
  border-top: 2px dashed #00a79c;
  background: transparent;
}

.tooltip-swatch.predicted {
  background: #0063ff;
}

.tooltip-swatch.verified {
  background: #0c9b6e;
}

.method-note.compact-note {
  box-sizing: border-box;
  flex: none;
  margin: 5px 24px 12px;
  padding: 0;
  color: #596e85;
  font-size: 13.5px;
  font-weight: 500;
  line-height: 22px;
  letter-spacing: 0;
  text-align: center;
}

.compact-comparison {
  box-sizing: border-box;
  display: grid;
  flex: none;
  grid-template-columns: minmax(0, 2.2fr) minmax(165px, 1fr);
  align-items: center;
  gap: 22px;
  margin: 16px 24px 0;
  padding: 12px 16px;
  border: 1px solid var(--metro-border, #c5d2e0);
  border-radius: 0;
}

.comparison-bars {
  display: grid;
  grid-template-columns: minmax(105px, max-content) minmax(72px, max-content) minmax(32px, 1fr);
  align-items: center;
  gap: 9px 10px;
  min-width: 0;
}

/* Both rows share precisely the same grid columns, even with wider values. */
.comparison-row {
  display: contents;
}

.comparison-row > span:first-child,
.comparison-improvement > span {
  color: #405269;
  font-size: 14px;
  font-weight: 600;
  line-height: 1.3;
  white-space: nowrap;
}

.comparison-row > strong,
.comparison-improvement > strong {
  color: #142741;
  font-size: 17px;
  font-weight: 700;
  line-height: 1.15;
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}

.comparison-track {
  display: block;
  height: 11px;
  min-width: 0;
  overflow: hidden;
  border-radius: 0;
  background: #d5dfed;
}

.comparison-track.is-unavailable {
  background: transparent;
  box-shadow: inset 0 0 0 1px #cbd7e5;
}

.comparison-fill {
  display: block;
  height: 100%;
  border-radius: inherit;
  transition-property: none;
}

.comparison-before {
  background: #ea8b09;
}

.comparison-after {
  background: #005df5;
}

.is-verified .comparison-after {
  background: #0c9b6e;
}

.comparison-improvement {
  display: flex;
  align-self: stretch;
  align-items: center;
  justify-content: center;
  gap: 14px;
  min-width: 0;
  padding-left: 18px;
  border-left: 1px solid #c6d5e8;
}

.comparison-improvement > strong.has-increased-error {
  color: #a64a1d;
}

@media (max-width: 820px) {
  .compact-comparison {
    gap: 15px;
    margin: 12px 18px 0;
    padding: 10px 12px;
  }

  .comparison-bars {
    grid-template-columns: minmax(95px, max-content) minmax(72px, max-content) minmax(28px, 1fr);
    gap: 9px 8px;
  }

  .comparison-row > span:first-child,
  .comparison-improvement > span {
    font-size: 13px;
  }

  .comparison-row > strong,
  .comparison-improvement > strong {
    font-size: 16px;
  }

  .comparison-improvement {
    padding-left: 12px;
    gap: 10px;
  }
}

@media (max-width: 700px) {
  .compact-toolbar {
    gap: 8px 14px;
    padding: 0 18px;
  }

  .compact-legend {
    gap: 6px 16px;
    font-size: 13px;
  }

  .compact-plot-legend {
    margin: 12px 18px 0;
  }

  .compact-line {
    width: 26px;
    margin-right: 8px;
  }

  .method-note.compact-note {
    margin-right: 18px;
    margin-left: 18px;
    font-size: 13px;
  }
}

@media (max-width: 590px) {
  .compact-comparison {
    grid-template-columns: minmax(0, 1fr);
    gap: 9px;
  }

  .comparison-improvement {
    justify-content: flex-end;
    padding: 8px 0 0;
    border-top: 1px solid #c6d5e8;
    border-left: 0;
  }
}

@media (prefers-reduced-motion: reduce) {
  .compact-source-switch button {
    transition: none;
  }
}
</style>
