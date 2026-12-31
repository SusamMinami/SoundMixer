<template>
  <section class="signal-monitor" :class="{ compact, pairing }">
    <template v-if="pairing">
      <header class="pairing-header">
        <div class="pairing-title">
          <span class="pairing-dot" aria-hidden="true"></span>
          <strong>手机已连接</strong>
        </div>
        <span v-if="connectionLabel" class="connection-label">{{ connectionLabel }}</span>
      </header>

      <canvas
        ref="canvas"
        class="pairing-canvas"
        width="760"
        height="220"
        role="img"
        :aria-label="pairingCanvasLabel"
      ></canvas>

      <dl class="pairing-metrics">
        <div>
          <dt>采样率</dt>
          <dd>{{ formatPairingSampleRate(sampleRate) }}</dd>
        </div>
        <div>
          <dt>平均电平</dt>
          <dd>{{ formatPairingDb(rmsDb) }}</dd>
        </div>
        <div>
          <dt>峰值</dt>
          <dd>{{ formatPairingDb(peakDb) }}</dd>
        </div>
      </dl>
    </template>

    <template v-else>
      <header>
        <div>
          <strong>{{ title }}</strong>
        </div>
        <span v-if="signalState !== 'waiting'" class="signal-state" :class="signalState" aria-live="polite">
          {{ signalLabel }}
        </span>
      </header>

      <canvas
        ref="canvas"
        width="640"
        height="150"
        role="img"
        :aria-label="`${title}，${signalLabel}，RMS ${formatDb(rmsDb)}`"
      ></canvas>

      <div class="metrics">
        <span><strong>{{ sampleRate || '—' }}</strong> Hz</span>
        <span><strong>{{ formatDb(rmsDb) }}</strong> RMS</span>
        <span><strong>{{ formatDb(peakDb) }}</strong> 峰值</span>
      </div>
    </template>
  </section>
</template>

<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue'
import { measurementPeer } from '../services/webrtc'

interface SignalLevel {
  rmsDb: number
  peakDb: number
  sampleRate: number
  receivedAt: number
}

const props = withDefaults(defineProps<{
  title?: string
  compact?: boolean
  minimumGoodRmsDb?: number
  pairing?: boolean
  connectionLabel?: string
}>(), {
  title: '手机麦克风输入',
  compact: false,
  minimumGoodRmsDb: -36,
  pairing: false,
  connectionLabel: '',
})

const emit = defineEmits<{
  level: [value: SignalLevel]
  stale: []
}>()

const PAIRING_WINDOW_SECONDS = 2
const PAIRING_WAVEFORM_GAIN = 5.5
const PAIRING_GRID_COLUMNS = 16
const PAIRING_GRID_ROWS = 9
const PAIRING_GRID_COLOR = 'rgba(106, 143, 207, .18)'
const PAIRING_CENTERLINE_COLOR = 'rgba(65, 118, 207, .28)'
const PAIRING_WAVEFORM_COLOR = '#0060f8'

const canvas = ref<HTMLCanvasElement | null>(null)
const rmsDb = ref(-96)
const peakDb = ref(-96)
const sampleRate = ref(0)
const lastFrameAt = ref(0)
let latestSamples = new Float32Array()
let pairingRing = new Float32Array()
let pairingWriteIndex = 0
let pairingSampleCount = 0
let disposeAudio: (() => void) | null = null
let animationFrame = 0
let staleTimer = 0
let reducedMotion: MediaQueryList | null = null
let lastDrawAt = 0

const signalState = computed(() => {
  if (!lastFrameAt.value || Date.now() - lastFrameAt.value > 1500) return 'waiting'
  if (peakDb.value >= -1 || rmsDb.value > -10) return 'hot'
  if (rmsDb.value >= props.minimumGoodRmsDb) return 'good'
  if (rmsDb.value >= -58) return 'low'
  return 'silent'
})

const signalLabel = computed(() => ({
  waiting: '等待音频',
  silent: '接近静音',
  low: '信号偏低',
  good: '信号正常',
  hot: '信号过高',
}[signalState.value]))

const pairingCanvasLabel = computed(() => {
  const connection = props.connectionLabel ? `，${props.connectionLabel}` : ''
  return `手机已连接${connection}，${signalLabel.value}，平均电平 ${formatPairingDb(rmsDb.value)}`
})

function handleAudio(frame: { samples: Float32Array; sampleRate: number }) {
  if (!frame.samples.length) return
  let squareSum = 0
  let peak = 0
  for (const sample of frame.samples) {
    squareSum += sample * sample
    peak = Math.max(peak, Math.abs(sample))
  }
  rmsDb.value = amplitudeToDb(Math.sqrt(squareSum / frame.samples.length))
  peakDb.value = amplitudeToDb(peak)
  sampleRate.value = frame.sampleRate
  lastFrameAt.value = Date.now()
  latestSamples = new Float32Array(frame.samples)
  if (props.pairing) {
    appendPairingSamples(frame.samples, frame.sampleRate)
  }
  emit('level', {
    rmsDb: rmsDb.value,
    peakDb: peakDb.value,
    sampleRate: frame.sampleRate,
    receivedAt: lastFrameAt.value,
  })
  scheduleDraw()
}

function scheduleDraw(force = false) {
  if (animationFrame) return
  const now = window.performance.now()
  if (!force && reducedMotion?.matches && now - lastDrawAt < 250) return
  animationFrame = window.requestAnimationFrame(() => {
    animationFrame = 0
    lastDrawAt = window.performance.now()
    draw()
  })
}

function draw() {
  const target = canvas.value
  if (!target) return
  const context = target.getContext('2d')
  if (!context) return
  const { width, height } = target
  const center = height / 2
  context.clearRect(0, 0, width, height)
  if (props.pairing) {
    drawPairingWaveform(context, width, height)
    return
  }
  context.fillStyle = '#fafafc'
  context.fillRect(0, 0, width, height)
  context.strokeStyle = '#e5e5e7'
  context.lineWidth = 1
  for (const ratio of [0.25, 0.5, 0.75]) {
    const y = height * ratio
    context.beginPath()
    context.moveTo(0, y)
    context.lineTo(width, y)
    context.stroke()
  }
  if (!latestSamples.length) return

  context.beginPath()
  context.strokeStyle = signalState.value === 'hot'
    ? '#b42318'
    : signalState.value === 'good'
      ? '#187a31'
      : '#0066cc'
  context.lineWidth = 2
  for (let x = 0; x < width; x++) {
    const sampleIndex = Math.min(
      latestSamples.length - 1,
      Math.floor(x / width * latestSamples.length),
    )
    const y = center - clamp(latestSamples[sampleIndex] * 3.5, -1, 1) * center * 0.86
    if (x === 0) context.moveTo(x, y)
    else context.lineTo(x, y)
  }
  context.stroke()
}

function ensurePairingRing(sampleRate: number) {
  const capacity = Math.max(1, Math.round(sampleRate * PAIRING_WINDOW_SECONDS))
  if (pairingRing.length === capacity) return pairingRing

  const previous = pairingRing
  const next = new Float32Array(capacity)
  const keep = Math.min(pairingSampleCount, capacity)
  if (previous.length && keep) {
    const previousStart = (
      pairingWriteIndex - pairingSampleCount + previous.length
    ) % previous.length
    const sourceStart = (previousStart + pairingSampleCount - keep) % previous.length
    const firstCopy = Math.min(keep, previous.length - sourceStart)
    next.set(previous.subarray(sourceStart, sourceStart + firstCopy), 0)
    if (keep > firstCopy) next.set(previous.subarray(0, keep - firstCopy), firstCopy)
  }
  pairingRing = next
  pairingWriteIndex = keep % capacity
  pairingSampleCount = keep
  return pairingRing
}

function appendPairingSamples(samples: Float32Array, sampleRate: number) {
  if (!samples.length || !Number.isFinite(sampleRate) || sampleRate <= 0) return
  const ring = ensurePairingRing(sampleRate)
  const capacity = ring.length
  if (samples.length >= capacity) {
    ring.set(samples.subarray(samples.length - capacity), 0)
    pairingWriteIndex = 0
    pairingSampleCount = capacity
    return
  }

  let sourceIndex = 0
  let remaining = samples.length
  while (remaining > 0) {
    const chunkSize = Math.min(remaining, capacity - pairingWriteIndex)
    ring.set(
      samples.subarray(sourceIndex, sourceIndex + chunkSize),
      pairingWriteIndex,
    )
    pairingWriteIndex = (pairingWriteIndex + chunkSize) % capacity
    sourceIndex += chunkSize
    remaining -= chunkSize
  }
  pairingSampleCount = Math.min(capacity, pairingSampleCount + samples.length)
}

function clearPairingRing() {
  pairingRing = new Float32Array()
  pairingWriteIndex = 0
  pairingSampleCount = 0
}

function drawPairingGrid(
  context: CanvasRenderingContext2D,
  width: number,
  height: number,
) {
  context.save()
  context.strokeStyle = PAIRING_GRID_COLOR
  context.lineWidth = 1
  context.beginPath()
  for (let column = 0; column <= PAIRING_GRID_COLUMNS; column++) {
    const x = Math.min(
      width - 0.5,
      Math.round(column * width / PAIRING_GRID_COLUMNS) + 0.5,
    )
    context.moveTo(x, 0)
    context.lineTo(x, height)
  }
  for (let row = 0; row <= PAIRING_GRID_ROWS; row++) {
    const y = Math.min(
      height - 0.5,
      Math.round(row * height / PAIRING_GRID_ROWS) + 0.5,
    )
    context.moveTo(0, y)
    context.lineTo(width, y)
  }
  context.stroke()

  context.strokeStyle = PAIRING_CENTERLINE_COLOR
  context.lineWidth = 1.25
  context.beginPath()
  context.moveTo(0, height / 2)
  context.lineTo(width, height / 2)
  context.stroke()
  context.restore()
}

function drawPairingWaveform(
  context: CanvasRenderingContext2D,
  width: number,
  height: number,
) {
  drawPairingGrid(context, width, height)
  const capacity = pairingRing.length
  if (!capacity || !pairingSampleCount) return

  const windowWidth = pairingSampleCount / capacity * width
  const startX = width - windowWidth
  const columns = Math.max(
    1,
    Math.min(width, pairingSampleCount, Math.ceil(windowWidth)),
  )
  const readStart = (
    pairingWriteIndex - pairingSampleCount + capacity
  ) % capacity
  const peaks = new Float32Array(columns)
  for (let column = 0; column < columns; column++) {
    const start = Math.floor(column * pairingSampleCount / columns)
    const end = Math.floor((column + 1) * pairingSampleCount / columns)
    let ringIndex = (readStart + start) % capacity
    let peak = 0
    for (let offset = start; offset < end; offset++) {
      peak = Math.max(peak, Math.abs(pairingRing[ringIndex]))
      ringIndex += 1
      if (ringIndex === capacity) ringIndex = 0
    }
    peaks[column] = clamp(peak * PAIRING_WAVEFORM_GAIN, 0, 1)
  }

  const center = height / 2
  const maxHeight = center * 0.9

  if (columns === 1) {
    const halfHeight = peaks[0] * maxHeight
    context.fillStyle = PAIRING_WAVEFORM_COLOR
    context.fillRect(startX, center - halfHeight, windowWidth, halfHeight * 2)
    return
  }

  context.beginPath()
  for (let column = 0; column < columns; column++) {
    const x = startX + column / (columns - 1) * windowWidth
    const y = center - peaks[column] * maxHeight
    if (column === 0) context.moveTo(x, y)
    else context.lineTo(x, y)
  }
  for (let column = columns - 1; column >= 0; column--) {
    const x = startX + column / (columns - 1) * windowWidth
    const y = center + peaks[column] * maxHeight
    context.lineTo(x, y)
  }
  context.closePath()
  context.fillStyle = PAIRING_WAVEFORM_COLOR
  context.fill()
}

const amplitudeToDb = (value: number) => Math.max(-96, 20 * Math.log10(Math.max(value, 1e-8)))
const clamp = (value: number, minimum: number, maximum: number) => (
  Math.max(minimum, Math.min(maximum, value))
)
const formatDb = (value: number) => value <= -95 ? '—' : `${value.toFixed(1)} dBFS`
const formatPairingDb = (value: number) => value <= -95 ? '—' : `${Math.round(value)} dBFS`
const formatPairingSampleRate = (value: number) => {
  if (!value) return '—'
  if (value < 1000) return `${Math.round(value)} Hz`
  const kHz = value / 1000
  return `${Number.isInteger(kHz) ? kHz : kHz.toFixed(1)} kHz`
}

function resetSignal(redraw = true) {
  lastFrameAt.value = 0
  rmsDb.value = -96
  peakDb.value = -96
  sampleRate.value = 0
  latestSamples = new Float32Array()
  clearPairingRing()
  if (redraw) scheduleDraw(true)
}

onMounted(() => {
  reducedMotion = window.matchMedia('(prefers-reduced-motion: reduce)')
  disposeAudio = measurementPeer.onAudio(handleAudio)
  staleTimer = window.setInterval(() => {
    if (lastFrameAt.value && Date.now() - lastFrameAt.value > 1500) {
      resetSignal()
      emit('stale')
    }
  }, 500)
  draw()
})

watch(() => props.pairing, () => {
  resetSignal(false)
  void nextTick(() => scheduleDraw(true))
})

onUnmounted(() => {
  disposeAudio?.()
  clearPairingRing()
  if (animationFrame) window.cancelAnimationFrame(animationFrame)
  if (staleTimer) window.clearInterval(staleTimer)
})
</script>

<style scoped>
.signal-monitor {
  padding: 18px;
  border: 1px solid #e5e5e7;
  border-radius: 6px;
  background: #fff;
  text-align: left;
}
header {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 16px;
  margin-bottom: 12px;
}
header strong { display: block; }
header strong { margin-top: 4px; color: #1d1d1f; font-size: 15px; }
.signal-state { padding: 3px 6px; border-radius: 4px; background: #f2f2f7; color: #6e6e73; font-size: 11px; font-weight: 600; white-space: nowrap; }
.signal-state.good { background: #e3f6e8; color: #187a31; }
.signal-state.low, .signal-state.silent { background: #fff7e8; color: #8a4b08; }
.signal-state.hot { background: #fff0ef; color: #b42318; }
canvas { display: block; width: 100%; height: auto; border-radius: 4px; }
.metrics { display: grid; grid-template-columns: repeat(3, 1fr); gap: 8px; margin-top: 10px; }
.metrics span { color: #6e6e73; font-size: 10px; }
.metrics strong { display: block; margin-bottom: 2px; color: #515154; font-size: 12px; font-variant-numeric: tabular-nums; }
.compact { padding: 13px; }
.compact header { margin-bottom: 8px; }
.compact canvas { max-height: 92px; }
.signal-monitor.pairing {
  width: 100%;
  min-width: 0;
  padding: 0;
  border: 0;
  border-radius: 0;
  background: transparent;
}
.pairing-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
  margin-bottom: 18px;
}
.pairing-title {
  min-width: 0;
  display: flex;
  align-items: center;
  gap: 10px;
  color: #102a43;
}
.pairing-title strong {
  margin: 0;
  color: inherit;
  font-size: 20px;
  font-weight: 650;
  line-height: 1.3;
}
.pairing-dot {
  flex: 0 0 auto;
  width: 10px;
  height: 10px;
  border-radius: 50%;
  background: #2fbf62;
}
.connection-label {
  min-width: 0;
  color: #526a82;
  font-size: 14px;
  font-weight: 500;
  line-height: 1.4;
  text-align: right;
  overflow-wrap: anywhere;
}
.signal-monitor.pairing .pairing-canvas {
  display: block;
  width: 100%;
  max-height: none;
  height: auto;
  aspect-ratio: 760 / 220;
  border-radius: 0;
  background: transparent;
}
.pairing-metrics {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 18px;
  margin: 22px 0 0;
  padding: 0;
  text-align: center;
}
.pairing-metrics div {
  min-width: 0;
}
.pairing-metrics dt {
  margin: 0;
  color: #526a82;
  font-size: 13px;
  font-weight: 500;
  line-height: 1.4;
}
.pairing-metrics dd {
  margin: 7px 0 0;
  color: #102a43;
  font-size: 20px;
  font-weight: 650;
  line-height: 1.25;
  font-variant-numeric: tabular-nums;
  overflow-wrap: anywhere;
}
@media (prefers-reduced-motion: reduce) {
  * { transition: none !important; }
}
@media (max-width: 560px) {
  .pairing-header { align-items: flex-start; }
  .pairing-title strong { font-size: 18px; }
  .pairing-metrics { gap: 8px; }
  .pairing-metrics dt { font-size: 12px; }
  .pairing-metrics dd { font-size: 16px; }
}
</style>
