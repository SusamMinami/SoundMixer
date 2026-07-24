<template>
  <section class="signal-monitor" :class="{ compact }">
    <header>
      <div>
        <span class="eyebrow">实时 PCM 调试</span>
        <strong>{{ title }}</strong>
      </div>
      <span class="signal-state" :class="signalState" aria-live="polite">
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
  </section>
</template>

<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from 'vue'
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
}>(), {
  title: '手机麦克风输入',
  compact: false,
  minimumGoodRmsDb: -36,
})

const emit = defineEmits<{
  level: [value: SignalLevel]
}>()

const canvas = ref<HTMLCanvasElement | null>(null)
const rmsDb = ref(-96)
const peakDb = ref(-96)
const sampleRate = ref(0)
const lastFrameAt = ref(0)
let latestSamples = new Float32Array()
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
  waiting: '等待音频包',
  silent: '接近静音',
  low: '信号偏低',
  good: '信号正常',
  hot: '信号过高',
}[signalState.value]))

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
  emit('level', {
    rmsDb: rmsDb.value,
    peakDb: peakDb.value,
    sampleRate: frame.sampleRate,
    receivedAt: lastFrameAt.value,
  })
  scheduleDraw()
}

function scheduleDraw() {
  if (animationFrame) return
  const now = window.performance.now()
  if (reducedMotion?.matches && now - lastDrawAt < 250) return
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

const amplitudeToDb = (value: number) => Math.max(-96, 20 * Math.log10(Math.max(value, 1e-8)))
const clamp = (value: number, minimum: number, maximum: number) => (
  Math.max(minimum, Math.min(maximum, value))
)
const formatDb = (value: number) => value <= -95 ? '—' : `${value.toFixed(1)} dBFS`

onMounted(() => {
  reducedMotion = window.matchMedia('(prefers-reduced-motion: reduce)')
  disposeAudio = measurementPeer.onAudio(handleAudio)
  staleTimer = window.setInterval(() => {
    if (lastFrameAt.value && Date.now() - lastFrameAt.value > 1500) {
      lastFrameAt.value = 0
      rmsDb.value = -96
      peakDb.value = -96
      sampleRate.value = 0
      latestSamples = new Float32Array()
      scheduleDraw()
    }
  }, 500)
  draw()
})

onUnmounted(() => {
  disposeAudio?.()
  if (animationFrame) window.cancelAnimationFrame(animationFrame)
  if (staleTimer) window.clearInterval(staleTimer)
})
</script>

<style scoped>
.signal-monitor {
  padding: 18px;
  border: 1px solid #e5e5e7;
  border-radius: 16px;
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
header strong, .eyebrow { display: block; }
header strong { margin-top: 4px; color: #1d1d1f; font-size: 15px; }
.eyebrow { color: #0066cc; font-size: 10px; font-weight: 700; letter-spacing: .65px; text-transform: uppercase; }
.signal-state { padding: 6px 9px; border-radius: 999px; background: #f2f2f7; color: #6e6e73; font-size: 11px; font-weight: 600; white-space: nowrap; }
.signal-state.good { background: #e3f6e8; color: #187a31; }
.signal-state.low, .signal-state.silent { background: #fff7e8; color: #8a4b08; }
.signal-state.hot { background: #fff0ef; color: #b42318; }
canvas { display: block; width: 100%; height: auto; border-radius: 10px; }
.metrics { display: grid; grid-template-columns: repeat(3, 1fr); gap: 8px; margin-top: 10px; }
.metrics span { color: #6e6e73; font-size: 10px; }
.metrics strong { display: block; margin-bottom: 2px; color: #515154; font-size: 12px; font-variant-numeric: tabular-nums; }
.compact { padding: 13px; }
.compact header { margin-bottom: 8px; }
.compact canvas { max-height: 92px; }
@media (prefers-reduced-motion: reduce) {
  * { transition: none !important; }
}
</style>
