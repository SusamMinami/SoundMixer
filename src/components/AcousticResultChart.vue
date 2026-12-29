<template>
  <section v-if="compact" class="analysis-panel is-compact">
    <div class="compact-toolbar">
      <div
        v-if="activeView === 'response'"
        class="compact-source-switch"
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
          :disabled="!selectedChannelVerificationAvailable"
          :title="selectedChannelVerificationAvailable ? undefined : '当前声道暂无真实复测数据'"
          @click="selectedChannelVerificationAvailable && (responseMode = 'verification')"
        >
          真实复测
        </button>
      </div>
      <div v-else class="compact-view-title">
        <strong>时间衰减</strong>
        <span>脉冲响应</span>
      </div>

      <div
        v-if="activeView === 'response'"
        class="compact-legend"
        aria-label="频率响应图例"
      >
        <span><i class="compact-line measured"></i>{{ beforeSeriesLabel }}</span>
        <span><i class="compact-line target"></i>目标</span>
        <span>
          <i :class="['compact-line', responseMode === 'verification' ? 'verified' : 'predicted']"></i>
          {{ afterSeriesLabel }}
        </span>
      </div>
      <div v-else class="compact-legend compact-waterfall-legend" aria-label="时间衰减图例">
        <span><i class="compact-line early"></i>早期响应</span>
        <span><i class="compact-line late"></i>后期衰减</span>
        <span class="compact-range">30 Hz–12 kHz / 0–300 ms</span>
      </div>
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
    <div class="compact-rule" aria-hidden="true"></div>

    <div class="analysis-metrics compact-metrics">
      <div class="compact-metric">
        <span>{{ verificationMetricsActive ? '主位校正前误差' : '校正前误差' }}</span>
        <strong>{{ formatCompactMetric(compactMetrics.before) }}</strong>
      </div>
      <div class="compact-metric">
        <span>{{ verificationMetricsActive ? '主位实测后误差' : '预测后误差' }}</span>
        <strong>{{ formatCompactMetric(compactMetrics.after) }}</strong>
      </div>
      <div class="compact-metric">
        <span>{{ verificationMetricsActive ? '真实改善' : '预测改善' }}</span>
        <strong>{{ formatCompactSigned(compactMetrics.improvement) }}</strong>
      </div>
      <span class="compact-save-slot" aria-hidden="true"></span>
    </div>
  </section>

  <section v-else class="analysis-panel">
    <header>
      <div>
        <span class="eyebrow">声学分析</span>
        <h2>频率与时间域结果</h2>
        <p>{{ chartSubtitle }}</p>
      </div>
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
        <strong>{{ metricBeforeError.toFixed(1) }} dB</strong>
      </div>
      <div class="highlight">
        <span>{{ verificationMetricsActive ? '主位实测后误差' : '预测后 RMS 误差' }}</span>
        <strong>{{ metricAfterError.toFixed(1) }} dB</strong>
      </div>
      <div>
        <span>{{ verificationMetricsActive ? '真实改善' : '预测改善' }}</span>
        <strong>{{ formatSigned(metricImprovement) }} dB</strong>
      </div>
      <div>
        <span>{{ verificationMetricsActive ? '复测声道' : '脉冲分析' }}</span>
        <strong>
          {{
            verificationMetricsActive
              ? `${verificationRows.length} 个`
              : waterfallSlices.length ? `${waterfallSlices.length} 层` : '无数据'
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
  && hasVerification.value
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
  const before = roundMetric(metricBeforeError.value)
  const after = roundMetric(metricAfterError.value)
  return {
    before,
    after,
    improvement: roundMetric(before - after),
  }
})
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
const chartSubtitle = computed(() => (
  verificationMetricsActive.value
    ? '真实复测使用同一主听音位和目标曲线，不以预测结果代替实测。'
    : '以实际测量和滤波器响应生成；校正后曲线在复测前仅为预测值。'
))
const methodNote = computed(() => {
  if (activeView.value === 'waterfall') {
    if (props.compact) {
      return '瀑布图由主听音位保存的 0.5 秒脉冲响应计算，用于观察不同频段随时间衰减的趋势。'
    }
    return '瀑布图由主听音位保存的 0.5 秒脉冲响应计算，不是装饰动画；它用于观察不同频段随时间衰减的趋势。'
  }
  if (props.compact) {
    return responseMode.value === 'verification'
      ? '真实复测使用同一主听音位和目标曲线；实际校正后曲线来自实测，与设计预测分开显示。'
      : '校正后曲线为预测结果，实际效果以复测为准。'
  }
  if (responseMode.value === 'verification') {
    return '真实复测的校正前与校正后曲线分别按各自 200–1,000 Hz 参考电平归一化，用于比较音色形状；左右绝对电平差请查看复测面板。'
  }
  return '设计预测来自三维多点平均与滤波器响应；它用于预览校正方向，最终结论以同位置真实复测为准。'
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
  ? `频率响应图。${beforeSeriesLabel.value} RMS 误差 ${displayBeforeError.value.toFixed(1)} dB，${afterSeriesLabel.value} ${displayAfterError.value.toFixed(1)} dB。`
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
    context.strokeStyle = db === 0 ? '#315a70' : '#17364a'
    context.lineWidth = db === 0 ? 1.2 : 1
    context.beginPath()
    context.moveTo(plot.left, y)
    context.lineTo(plot.right, y)
    context.stroke()
    context.fillStyle = '#7fa4b5'
    context.textAlign = 'right'
    context.fillText(`${db > 0 ? '+' : ''}${db} dB`, plot.left - 9, y)
  }

  const ticks = [20, 50, 100, 200, 500, 1000, 2000, 5000, 10000, 20000]
  for (const frequency of ticks) {
    const x = responseX(frequency, plot)
    context.strokeStyle = '#17364a'
    context.lineWidth = 1
    context.beginPath()
    context.moveTo(x, plot.top)
    context.lineTo(x, plot.bottom)
    context.stroke()
    context.fillStyle = '#7fa4b5'
    context.textAlign = frequency === 20 ? 'left' : frequency === 20000 ? 'right' : 'center'
    context.fillText(formatFrequency(frequency), x, plot.bottom + 22)
  }

  const afterColor = responseMode.value === 'verification' ? '#55e08a' : '#2dd4ff'
  const afterGlow = responseMode.value === 'verification'
    ? 'rgba(85, 224, 138, .66)'
    : 'rgba(45, 212, 255, .72)'
  const afterGradient = context.createLinearGradient(0, plot.top, 0, plot.bottom)
  afterGradient.addColorStop(
    0,
    responseMode.value === 'verification'
      ? 'rgba(85, 224, 138, .20)'
      : 'rgba(45, 212, 255, .24)',
  )
  afterGradient.addColorStop(1, 'rgba(45, 212, 255, 0)')
  fillUnderLine(
    context,
    displayFrequencies.value,
    displayAfterValues.value,
    plot,
    afterGradient,
  )
  drawResponseLine(
    context,
    displayFrequencies.value,
    displayBeforeValues.value,
    plot,
    '#ff9f43',
    1.8,
  )
  drawResponseLine(
    context,
    displayFrequencies.value,
    displayTargetValues.value,
    plot,
    '#e7edf1',
    1.5,
    [7, 6],
  )
  context.save()
  context.shadowColor = afterGlow
  context.shadowBlur = 13
  drawResponseLine(
    context,
    displayFrequencies.value,
    displayAfterValues.value,
    plot,
    afterColor,
    3,
  )
  context.restore()

  if (hoverIndex.value !== null) {
    const index = hoverIndex.value
    const x = responseX(displayFrequencies.value[index], plot)
    context.strokeStyle = 'rgba(255, 255, 255, .52)'
    context.setLineDash([3, 4])
    context.beginPath()
    context.moveTo(x, plot.top)
    context.lineTo(x, plot.bottom)
    context.stroke()
    context.setLineDash([])
    for (const [value, color] of [
      [displayBeforeValues.value[index], '#ff9f43'],
      [displayTargetValues.value[index], '#e7edf1'],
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
    context.strokeStyle = '#17364a'
    context.beginPath()
    context.moveTo(x, baseline + 2)
    context.lineTo(
      x + Math.max(0, waterfallSlices.value.length - 1) * depthX,
      baseline - Math.max(0, waterfallSlices.value.length - 1) * depthY - amplitudeHeight,
    )
    context.stroke()
    context.fillStyle = '#7fa4b5'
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
    const fill = context.createLinearGradient(0, sliceBaseline - amplitudeHeight, 0, sliceBaseline)
    fill.addColorStop(0, `hsla(${hue}, 90%, 64%, ${alpha})`)
    fill.addColorStop(1, `hsla(${hue}, 88%, 44%, .03)`)
    context.fillStyle = fill
    context.fill()

    context.beginPath()
    waterfallFrequencies.value.forEach((frequency, index) => {
      const x = left + waterfallFrequencyRatio(frequency) * (right - left) + offsetX
      const normalized = clamp((slice.valuesDb[index] + 52) / 52, 0, 1)
      const y = sliceBaseline - normalized * amplitudeHeight
      if (index === 0) context.moveTo(x, y)
      else context.lineTo(x, y)
    })
    context.strokeStyle = `hsla(${hue}, 92%, 70%, ${0.48 + alpha})`
    context.lineWidth = sliceIndex === 0 ? 2.2 : 1.1
    context.stroke()

    if (sliceIndex % 4 === 0 || sliceIndex === waterfallSlices.value.length - 1) {
      context.fillStyle = '#8fb1bf'
      context.textAlign = 'left'
      context.fillText(
        `${slice.timeMs.toFixed(0)} ms`,
        right + offsetX + 10,
        sliceBaseline,
      )
    }
  }

  context.fillStyle = '#7fa4b5'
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
  const radius = height < 150 ? 9 : 13
  context.save()
  traceRoundedRect(context, plot.left, plot.top, width, height, radius)
  context.clip()
  const background = context.createLinearGradient(0, plot.top, 0, plot.bottom)
  background.addColorStop(0, '#d0ddf3')
  background.addColorStop(0.012, '#e4ecfa')
  background.addColorStop(0.055, '#f8fbff')
  background.addColorStop(0.42, '#fcfdff')
  background.addColorStop(0.72, '#f6faff')
  background.addColorStop(0.94, '#f0f6fd')
  background.addColorStop(1, '#c9d8ee')
  context.fillStyle = background
  context.fillRect(plot.left, plot.top, width, height)

  const sheen = context.createRadialGradient(
    plot.left + width * 0.5,
    plot.top + 10,
    0,
    plot.left + width * 0.5,
    plot.top + 14,
    width * 0.62,
  )
  sheen.addColorStop(0, 'rgba(255, 255, 255, .86)')
  sheen.addColorStop(0.52, 'rgba(255, 255, 255, .28)')
  sheen.addColorStop(1, 'rgba(255, 255, 255, 0)')
  context.fillStyle = sheen
  context.fillRect(plot.left, plot.top, width, height)
  context.restore()
}

function strokeCompactPlotBorder(context: CanvasRenderingContext2D, plot: PlotRect) {
  const width = plot.right - plot.left
  const height = plot.bottom - plot.top
  const radius = height < 150 ? 9 : 13
  const border = context.createLinearGradient(0, plot.top, 0, plot.bottom)
  border.addColorStop(0, 'rgba(131, 157, 197, .68)')
  border.addColorStop(0.5, 'rgba(158, 180, 212, .38)')
  border.addColorStop(1, 'rgba(124, 151, 192, .58)')
  context.save()
  traceRoundedRect(context, plot.left + 0.5, plot.top + 0.5, width - 1, height - 1, radius)
  context.strokeStyle = border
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
  const gradient = context.createLinearGradient(plot.left, 0, plot.right, 0)
  gradient.addColorStop(0, `rgba(${rgb}, 0)`)
  gradient.addColorStop(0.055, `rgba(${rgb}, ${alpha * 0.65})`)
  gradient.addColorStop(0.14, `rgba(${rgb}, ${alpha})`)
  gradient.addColorStop(0.86, `rgba(${rgb}, ${alpha})`)
  gradient.addColorStop(0.945, `rgba(${rgb}, ${alpha * 0.65})`)
  gradient.addColorStop(1, `rgba(${rgb}, 0)`)
  context.strokeStyle = gradient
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
    const gradient = context.createLinearGradient(0, plot.top, 0, plot.bottom)
    gradient.addColorStop(0, `rgba(91, 126, 172, ${alpha * 0.62})`)
    gradient.addColorStop(0.12, `rgba(91, 126, 172, ${alpha})`)
    gradient.addColorStop(0.88, `rgba(91, 126, 172, ${alpha})`)
    gradient.addColorStop(1, `rgba(91, 126, 172, ${alpha * 0.62})`)
    context.strokeStyle = gradient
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
  const afterGlow = verified ? 'rgba(12, 155, 110, .26)' : 'rgba(0, 99, 255, .30)'
  const targetColor = '#00b7aa'
  const measuredColor = '#ff9912'

  context.save()
  traceRoundedRect(
    context,
    plot.left + 1,
    plot.top + 1,
    plot.right - plot.left - 2,
    plot.bottom - plot.top - 2,
    height < 180 ? 8 : 12,
  )
  context.clip()
  drawCompactResponseGrid(context, plot)

  const afterGradient = context.createLinearGradient(0, plot.top, 0, plot.bottom)
  afterGradient.addColorStop(
    0,
    verified ? 'rgba(12, 155, 110, .13)' : 'rgba(0, 99, 255, .12)',
  )
  afterGradient.addColorStop(
    0.55,
    verified ? 'rgba(12, 155, 110, .035)' : 'rgba(0, 99, 255, .032)',
  )
  afterGradient.addColorStop(
    1,
    verified ? 'rgba(12, 155, 110, 0)' : 'rgba(0, 99, 255, 0)',
  )
  fillUnderLine(
    context,
    displayFrequencies.value,
    displayAfterValues.value,
    plot,
    afterGradient,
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
  context.save()
  context.shadowColor = afterGlow
  context.shadowBlur = 5
  drawResponseLine(
    context,
    displayFrequencies.value,
    displayAfterValues.value,
    plot,
    afterColor,
    2.25,
  )
  context.restore()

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
    height < 180 ? 8 : 12,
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
      const fill = context.createLinearGradient(
        0,
        sliceBaseline - amplitudeHeight,
        0,
        sliceBaseline,
      )
      fill.addColorStop(0, `rgba(${red}, ${green}, ${blue}, ${fillAlpha})`)
      fill.addColorStop(1, `rgba(${red}, ${green}, ${blue}, .02)`)
      context.fillStyle = fill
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
  const background = context.createLinearGradient(0, 0, width, height)
  background.addColorStop(0, '#0b1f2e')
  background.addColorStop(0.58, '#071521')
  background.addColorStop(1, '#050d16')
  context.fillStyle = background
  context.fillRect(0, 0, width, height)

  const glow = context.createRadialGradient(
    width * 0.72,
    height * 0.12,
    0,
    width * 0.72,
    height * 0.12,
    width * 0.62,
  )
  glow.addColorStop(0, 'rgba(24, 132, 167, .16)')
  glow.addColorStop(1, 'rgba(5, 13, 22, 0)')
  context.fillStyle = glow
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
  fill: CanvasGradient,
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
    : 0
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
  if (!errors.length) return 0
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
    : 0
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
const formatDb = (value: number) => `${value > 0 ? '+' : ''}${value.toFixed(1)} dB`
const formatSigned = (value: number) => `${value > 0 ? '+' : ''}${value.toFixed(1)}`
const formatCompactMetric = (value: number) => `${value.toFixed(2)} dB`
const formatCompactSigned = (value: number) => (
  `${value > 0 ? '+' : ''}${value.toFixed(2)} dB`
)
function roundMetric(value: number) {
  if (!Number.isFinite(value)) return 0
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
  border: 1px solid #17364a;
  border-radius: 18px;
  background: #07111d;
  color: #e9f7fb;
}
header {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 20px;
  padding: 18px 20px 12px;
}
.eyebrow { color: #47d7ff; font-size: 9px; font-weight: 700; letter-spacing: .8px; text-transform: uppercase; }
h2 { margin: 5px 0 3px; color: #f5fbfd; font-size: 18px; }
header p { margin: 0; color: #9eb8c5; font-size: 10px; line-height: 1.5; }
.chart-controls { display: grid; justify-items: end; gap: 8px; }
.tabs { display: flex; padding: 3px; border: 1px solid #21465b; border-radius: 10px; background: #0a1926; }
.tabs button { padding: 7px 10px; border: 0; border-radius: 7px; background: transparent; color: #8fb0bf; font-size: 10px; cursor: pointer; transition: background-color .2s ease, color .2s ease; }
.tabs button.active { background: #14445b; color: #effcff; }
.comparison-tabs button.active { background: #155b3d; color: #effff5; }
.tabs button:focus-visible { outline: 2px solid #47d7ff; outline-offset: 2px; }
.tabs button:disabled { color: #547181; cursor: not-allowed; opacity: .55; }
.chart-controls label { display: flex; align-items: center; gap: 7px; color: #8fb0bf; font-size: 9px; }
.chart-controls select { padding: 5px 7px; border: 1px solid #21465b; border-radius: 7px; background: #0a1926; color: #effcff; font-size: 9px; }
.chart-stage { position: relative; margin: 0 12px; overflow: hidden; border: 1px solid #153448; border-radius: 13px; box-shadow: inset 0 0 40px rgba(0, 0, 0, .24); }
canvas { display: block; width: 100%; height: auto; background: #071521; cursor: crosshair; }
.tooltip { position: absolute; top: 18px; z-index: 2; display: grid; gap: 2px; min-width: 122px; padding: 9px 10px; transform: translateX(-50%); border: 1px solid rgba(71, 215, 255, .38); border-radius: 9px; background: rgba(5, 16, 25, .9); box-shadow: 0 10px 28px rgba(0, 0, 0, .28); color: #b9d3df; font-size: 9px; pointer-events: none; backdrop-filter: blur(9px); }
.tooltip strong { margin-bottom: 2px; color: #fff; font-size: 11px; }
.legend { display: flex; flex-wrap: wrap; justify-content: center; gap: 18px; min-height: 34px; padding: 10px 16px; color: #91adba; font-size: 9px; }
.legend i { display: inline-block; width: 18px; height: 3px; margin-right: 6px; vertical-align: middle; }
.legend .measured { background: #ff9f43; }
.legend .target { background: #e7edf1; }
.legend .predicted { background: #2dd4ff; box-shadow: 0 0 8px rgba(45, 212, 255, .64); }
.legend .verified { background: #55e08a; box-shadow: 0 0 8px rgba(85, 224, 138, .58); }
.legend .early { background: #8cecff; }
.legend .late { background: #2186a8; }
.analysis-metrics { display: grid; grid-template-columns: repeat(4, 1fr); gap: 1px; border-top: 1px solid #17364a; border-bottom: 1px solid #17364a; background: #17364a; }
.analysis-metrics div { padding: 13px 15px; background: #0a1825; }
.analysis-metrics div.highlight { background: #0e2b3c; }
.analysis-metrics span, .analysis-metrics strong { display: block; }
.analysis-metrics span { color: #8faab7; font-size: 8px; text-transform: uppercase; letter-spacing: .45px; }
.analysis-metrics strong { margin-top: 5px; color: #f5fbfd; font-size: 17px; font-variant-numeric: tabular-nums; }
.analysis-metrics .highlight strong { color: #55ddff; }
.method-note { margin: 0; padding: 10px 15px 12px; color: #819ba8; font-size: 9px; line-height: 1.45; }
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
  padding-top: 14px;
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
  gap: 2px;
}

.compact-source-switch button {
  appearance: none;
  -webkit-appearance: none;
  box-sizing: border-box;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-width: 96px;
  height: 28px;
  padding: 0 17px;
  border: 1px solid rgba(191, 206, 227, .74);
  border-radius: 8px;
  background: linear-gradient(
    180deg,
    rgba(249, 251, 254, .84) 0%,
    rgba(239, 244, 251, .88) 100%
  );
  box-shadow: inset 0 1px 0 rgba(255, 255, 255, .74);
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
    box-shadow .16s ease,
    color .16s ease,
    filter .16s ease;
}

.compact-source-switch button:hover:not(:disabled):not(.active) {
  border-color: #a8bad2;
  background: linear-gradient(180deg, #ffffff 0%, #f3f7fd 100%);
  color: #1e3c62;
}

.compact-source-switch button.active {
  border-color: #0458eb;
  background: linear-gradient(180deg, #0b66ff 0%, #055dfb 57%, #034ff2 100%);
  box-shadow:
    0 4px 10px rgba(3, 82, 239, .22),
    inset 0 1px 0 rgba(255, 255, 255, .24);
  color: #fff;
}

.compact-source-switch button.active:hover:not(:disabled) {
  filter: brightness(1.035);
}

.compact-source-switch button:focus-visible {
  outline: 2px solid #075cff;
  outline-offset: 2px;
}

.compact-source-switch button:disabled {
  cursor: not-allowed;
  filter: saturate(.45);
  opacity: .43;
}

.compact-view-title {
  display: inline-flex;
  flex: none;
  align-items: baseline;
  gap: 10px;
  min-width: 0;
  white-space: nowrap;
}

.compact-view-title strong {
  color: #263a53;
  font-size: 15px;
  font-weight: 650;
}

.compact-view-title span {
  color: #7a899d;
  font-size: 12px;
  font-weight: 500;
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
  background: repeating-linear-gradient(
    90deg,
    #00b7aa 0,
    #00b7aa 5px,
    transparent 5px,
    transparent 9px
  );
}

.compact-line.predicted {
  background: #0063ff;
  box-shadow: 0 0 4px rgba(0, 99, 255, .18);
}

.compact-line.verified {
  background: #0c9b6e;
  box-shadow: 0 0 4px rgba(12, 155, 110, .16);
}

.compact-line.early {
  background: linear-gradient(90deg, #6dceeb 0%, #39b9e5 100%);
}

.compact-line.late {
  background: linear-gradient(90deg, #2478d7 0%, #1451bd 100%);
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
  margin: 14px 0 0;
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
  border: 1px solid rgba(188, 204, 227, .82);
  border-radius: 11px;
  background: linear-gradient(
    180deg,
    rgba(255, 255, 255, .965) 0%,
    rgba(247, 250, 255, .94) 100%
  );
  box-shadow:
    0 10px 28px rgba(32, 60, 103, .14),
    inset 0 1px 0 rgba(255, 255, 255, .92);
  color: #526176;
  font: inherit;
  font-size: 12px;
  line-height: 1.35;
  pointer-events: none;
  backdrop-filter: blur(12px);
  -webkit-backdrop-filter: blur(12px);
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
  background: repeating-linear-gradient(
    90deg,
    #00b7aa 0,
    #00b7aa 5px,
    transparent 5px,
    transparent 9px
  );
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
  margin: 8px 24px 0;
  padding: 0;
  color: #596e85;
  font-size: 13.5px;
  font-weight: 500;
  line-height: 22px;
  letter-spacing: 0;
  text-align: center;
}

.compact-rule {
  flex: none;
  width: 100%;
  height: 1px;
  margin: 19px 0 0;
  background: linear-gradient(
    90deg,
    rgba(180, 198, 222, .2) 0%,
    rgba(180, 198, 222, .54) 8%,
    rgba(178, 197, 222, .6) 50%,
    rgba(180, 198, 222, .54) 92%,
    rgba(180, 198, 222, .2) 100%
  );
}

.analysis-metrics.compact-metrics {
  box-sizing: border-box;
  display: grid;
  flex: none;
  grid-template-columns: minmax(0, 244fr) minmax(0, 228fr) minmax(0, 260fr) 120px;
  align-items: center;
  gap: 0;
  width: 100%;
  height: 60px;
  min-height: 60px;
  margin: 2px 0 10px;
  padding: 0 24px;
  border: 0;
  background: transparent;
}

.compact-metrics .compact-metric {
  display: flex;
  align-items: baseline;
  justify-content: flex-start;
  gap: 14px;
  min-width: 0;
  padding: 0;
  overflow: hidden;
  background: transparent;
  white-space: nowrap;
}

.compact-metrics .compact-metric > span {
  display: inline-block;
  flex: none;
  padding: 0;
  color: #607087;
  font-size: 15px;
  font-weight: 500;
  letter-spacing: 0;
  line-height: 1.3;
  text-transform: none;
}

.compact-metrics .compact-metric > strong {
  display: inline-block;
  flex: none;
  margin: 0;
  color: #192c44;
  font-size: 18px;
  font-weight: 700;
  letter-spacing: -.15px;
  line-height: 1.2;
  font-variant-numeric: tabular-nums;
}

.compact-metrics .compact-save-slot {
  display: block;
  justify-self: end;
  width: 120px;
  height: 60px;
  margin: 0;
  padding: 0;
  background: transparent;
}

@media (max-width: 820px) {
  .compact-metrics .compact-metric {
    gap: 10px;
  }

  .compact-metrics .compact-metric > span {
    font-size: 14px;
  }

  .compact-metrics .compact-metric > strong {
    font-size: 17px;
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

  .compact-line {
    width: 26px;
    margin-right: 8px;
  }

  .method-note.compact-note {
    margin-right: 18px;
    margin-left: 18px;
    font-size: 13px;
  }

  .analysis-metrics.compact-metrics {
    gap: 0;
    padding: 0 18px;
  }

  .compact-metrics .compact-metric {
    gap: 7px;
  }

  .compact-metrics .compact-metric > span {
    font-size: 12px;
  }

  .compact-metrics .compact-metric > strong {
    font-size: 16px;
  }
}

@media (max-width: 640px) {
  .compact-metrics .compact-metric {
    flex-direction: column;
    align-items: flex-start;
    justify-content: center;
    gap: 1px;
  }
}

@media (prefers-reduced-motion: reduce) {
  .compact-source-switch button {
    transition: none;
  }
}
</style>
