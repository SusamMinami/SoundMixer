<template>
  <section class="analysis-panel">
    <header>
      <div>
        <span class="eyebrow">声学分析</span>
        <h2>频率与时间域结果</h2>
        <p>以实际测量和脉冲响应生成，校正后曲线为滤波器预测值。</p>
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
        <label v-if="activeView === 'response' && result.channel_results.length > 1">
          <span>查看声道</span>
          <select v-model="selectedChannelId">
            <option value="all">非 LFE 声道平均</option>
            <option
              v-for="channel in result.channel_results"
              :key="channel.id"
              :value="channel.id"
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
        <span>测量 {{ formatDb(hoverData.measured) }}</span>
        <span>目标 {{ formatDb(hoverData.target) }}</span>
        <span>预测 {{ formatDb(hoverData.predicted) }}</span>
      </div>
    </div>

    <div v-if="activeView === 'response'" class="legend" aria-label="频率响应图例">
      <span><i class="measured"></i>测量</span>
      <span><i class="target"></i>目标</span>
      <span><i class="predicted"></i>预测校正后</span>
    </div>
    <div v-else class="legend" aria-label="时间衰减图例">
      <span><i class="early"></i>早期响应</span>
      <span><i class="late"></i>后期衰减</span>
      <span>显示范围 30 Hz–12 kHz / 0–300 ms</span>
    </div>

    <div class="analysis-metrics">
      <div>
        <span>校正前 RMS 误差</span>
        <strong>{{ beforeError.toFixed(1) }} dB</strong>
      </div>
      <div class="highlight">
        <span>预测后 RMS 误差</span>
        <strong>{{ afterError.toFixed(1) }} dB</strong>
      </div>
      <div>
        <span>预测改善</span>
        <strong>{{ improvement.toFixed(1) }} dB</strong>
      </div>
      <div>
        <span>脉冲分析</span>
        <strong>{{ waterfallSlices.length ? `${waterfallSlices.length} 层` : '无数据' }}</strong>
      </div>
    </div>

    <p class="method-note">
      瀑布图由主听音位保存的 0.5 秒脉冲响应计算，不是装饰动画；它用于观察不同频段随时间衰减的趋势。
    </p>
  </section>
</template>

<script setup lang="ts">
import { computed, nextTick, onMounted, ref, watch } from 'vue'
import type { CalibrationResult, MeasurementResult } from '../services/backend'

const props = defineProps<{
  result: CalibrationResult
  measurements: MeasurementResult[]
}>()

interface WaterfallSlice {
  timeMs: number
  valuesDb: number[]
}

const canvas = ref<HTMLCanvasElement | null>(null)
const activeView = ref<'response' | 'waterfall'>('response')
const selectedChannelId = ref('all')
const hoverIndex = ref<number | null>(null)
const waterfallFrequencies = ref<number[]>([])
const waterfallSlices = ref<WaterfallSlice[]>([])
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
const beforeError = computed(() => rmsError(
  measuredValues.value,
  targetValues.value,
  props.result.frequencies_hz,
  errorMaximumHz.value,
))
const afterError = computed(() => rmsError(
  predictedValues.value,
  targetValues.value,
  props.result.frequencies_hz,
  errorMaximumHz.value,
))
const improvement = computed(() => Math.max(0, beforeError.value - afterError.value))
const hoverData = computed(() => {
  const index = hoverIndex.value
  if (index === null) return null
  return {
    frequency: props.result.frequencies_hz[index],
    measured: measuredValues.value[index],
    target: targetValues.value[index],
    predicted: predictedValues.value[index],
  }
})
const hoverLeft = computed(() => {
  if (!hoverData.value) return 50
  return 7 + frequencyRatio(hoverData.value.frequency) * 86
})
const chartDescription = computed(() => activeView.value === 'response'
  ? `频率响应图。校正前 RMS 误差 ${beforeError.value.toFixed(1)} dB，预测校正后 ${afterError.value.toFixed(1)} dB。`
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

  const predictedGradient = context.createLinearGradient(0, plot.top, 0, plot.bottom)
  predictedGradient.addColorStop(0, 'rgba(45, 212, 255, .24)')
  predictedGradient.addColorStop(1, 'rgba(45, 212, 255, 0)')
  fillUnderLine(
    context,
    props.result.frequencies_hz,
    predictedValues.value,
    plot,
    predictedGradient,
  )
  drawResponseLine(context, measuredValues.value, plot, '#ff9f43', 1.8)
  drawResponseLine(context, targetValues.value, plot, '#e7edf1', 1.5, [7, 6])
  context.save()
  context.shadowColor = 'rgba(45, 212, 255, .72)'
  context.shadowBlur = 13
  drawResponseLine(context, predictedValues.value, plot, '#2dd4ff', 3)
  context.restore()

  if (hoverIndex.value !== null) {
    const index = hoverIndex.value
    const x = responseX(props.result.frequencies_hz[index], plot)
    context.strokeStyle = 'rgba(255, 255, 255, .52)'
    context.setLineDash([3, 4])
    context.beginPath()
    context.moveTo(x, plot.top)
    context.lineTo(x, plot.bottom)
    context.stroke()
    context.setLineDash([])
    for (const [value, color] of [
      [measuredValues.value[index], '#ff9f43'],
      [targetValues.value[index], '#e7edf1'],
      [predictedValues.value[index], '#2dd4ff'],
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
  props.result.frequencies_hz.forEach((frequency, index) => {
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
  frequencies.forEach((frequency, index) => {
    const x = responseX(frequency, plot)
    const y = responseY(values[index], plot)
    if (index === 0) context.moveTo(x, y)
    else context.lineTo(x, y)
  })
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
  props.result.frequencies_hz.forEach((value, index) => {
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

watch(activeView, () => {
  hoverIndex.value = null
  nextTick(draw)
})
watch(selectedChannelId, () => {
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
.tabs button:focus-visible { outline: 2px solid #47d7ff; outline-offset: 2px; }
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
