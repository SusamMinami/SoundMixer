<template>
  <section class="analysis-panel">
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
import { computed, nextTick, onMounted, ref, watch } from 'vue'
import type {
  CalibrationResult,
  MeasurementResult,
  VerificationChannelResult,
} from '../services/backend'

const props = defineProps<{
  result: CalibrationResult
  measurements: MeasurementResult[]
  verificationResults: VerificationChannelResult[]
}>()

interface WaterfallSlice {
  timeMs: number
  valuesDb: number[]
}

const canvas = ref<HTMLCanvasElement | null>(null)
const activeView = ref<'response' | 'waterfall'>('response')
const responseMode = ref<'prediction' | 'verification'>('prediction')
const selectedChannelId = ref('all')
const hoverIndex = ref<number | null>(null)
const waterfallFrequencies = ref<number[]>([])
const waterfallSlices = ref<WaterfallSlice[]>([])
const hasVerification = computed(() => props.verificationResults.length > 0)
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
const beforeSeriesLabel = computed(() => (
  responseMode.value === 'verification' ? '主位校正前' : '三维多点平均'
))
const afterSeriesLabel = computed(() => (
  responseMode.value === 'verification' ? '实际校正后' : '预测校正后'
))
const chartSubtitle = computed(() => (
  verificationMetricsActive.value
    ? '真实复测使用同一主听音位和目标曲线，不以预测结果代替实测。'
    : '以实际测量和滤波器响应生成；校正后曲线在复测前仅为预测值。'
))
const methodNote = computed(() => {
  if (activeView.value === 'waterfall') {
    return '瀑布图由主听音位保存的 0.5 秒脉冲响应计算，不是装饰动画；它用于观察不同频段随时间衰减的趋势。'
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
const chartDescription = computed(() => activeView.value === 'response'
  ? `频率响应图。${beforeSeriesLabel.value} RMS 误差 ${displayBeforeError.value.toFixed(1)} dB，${afterSeriesLabel.value} ${displayAfterError.value.toFixed(1)} dB。`
  : `时间衰减瀑布图，共 ${waterfallSlices.value.length} 个时间切片，显示 30 Hz 到 12 kHz。`
)

function draw() {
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
  frequencies.forEach((frequency, index) => {
    if (!Number.isFinite(values[index])) return
    const x = responseX(frequency, plot)
    const y = responseY(values[index], plot)
    if (index === 0) context.moveTo(x, y)
    else context.lineTo(x, y)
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

watch(activeView, () => {
  hoverIndex.value = null
  nextTick(draw)
})
watch(selectedChannelId, () => {
  hoverIndex.value = null
  nextTick(drawResponse)
})
watch(responseMode, () => {
  hoverIndex.value = null
  nextTick(drawResponse)
})
watch(hoverIndex, () => {
  if (activeView.value === 'response') drawResponse()
})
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
    if (previousLength === 0 && nextLength > 0) {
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
    nextTick(draw)
  },
)

onMounted(() => {
  buildWaterfall()
  draw()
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
</style>
