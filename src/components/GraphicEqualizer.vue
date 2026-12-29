<template>
  <section class="graphic-eq" aria-label="32 段图示均衡器">
    <div ref="frameRef" class="eq-frame" :style="frameStyle">
      <canvas ref="canvasRef" class="eq-canvas" aria-hidden="true"></canvas>

      <div class="y-axis" aria-hidden="true">
        <span
          class="axis-unit"
          :style="{
            left: `${Math.max(8, layout.left - 10)}px`,
            top: `${Math.max(7, layout.top - 21)}px`,
          }"
        >dB</span>
        <span
          v-for="tick in yTicks"
          :key="tick.db"
          class="y-tick"
          :class="{ zero: tick.db === 0 }"
          :style="{
            left: `${Math.max(8, layout.left - 10)}px`,
            top: `${tick.y}px`,
            opacity: tick.opacity,
          }"
        >{{ tick.label }}</span>
      </div>

      <div
        ref="plotSurfaceRef"
        class="plot-surface"
        :class="{ dragging: isDragging }"
        :style="plotSurfaceStyle"
        role="slider"
        tabindex="0"
        aria-orientation="vertical"
        :aria-label="`32 段均衡器，当前 ${frequencyLabel}`"
        :aria-valuemin="GRAPHIC_EQ_MIN_GAIN"
        :aria-valuemax="GRAPHIC_EQ_MAX_GAIN"
        :aria-valuenow="gain"
        :aria-valuetext="`${frequencyLabel}，${formatGraphicEqGain(gain)} dB`"
        :aria-describedby="keyboardHelpId"
        @pointerdown="handlePointerDown"
        @pointermove="handlePointerMove"
        @pointerup="handlePointerUp"
        @pointercancel="handlePointerCancel"
        @lostpointercapture="handleLostPointerCapture"
        @pointerleave="handlePlotPointerLeave"
        @keydown="handlePlotKeydown"
        @keyup="handlePlotKeyup"
        @blur="handlePlotBlur"
      ></div>

      <span
        class="selected-axis-tick"
        aria-hidden="true"
        :style="{
          left: `${selectedPoint.x}px`,
          top: `${layout.bottom + 3}px`,
        }"
      ></span>

      <div class="x-axis" aria-hidden="true">
        <span
          v-for="tick in xTicks"
          :key="tick.frequency"
          class="x-tick"
          :class="{ selected: tick.frequency === selectedFrequency }"
          :style="{
            left: `${tick.x}px`,
            top: `${layout.bottom + 11}px`,
          }"
        >{{ tick.label }}</span>
      </div>

      <div ref="legendRef" class="eq-legend" aria-hidden="true">
        <span><i class="legend-swatch user"></i>个人微调</span>
        <span><i class="legend-swatch auto"></i>自动校正</span>
      </div>

      <div
        v-if="bubblePlacement"
        class="value-bubble"
        :class="bubblePlacement.arrowSide === 'bottom' ? 'arrow-bottom' : 'arrow-top'"
        :style="{
          left: `${bubblePlacement.left}px`,
          top: `${bubblePlacement.top}px`,
          '--arrow-x': `${bubblePlacement.arrowX}px`,
        }"
        aria-hidden="true"
      >
        <span class="value-frequency">{{ frequencyLabel }}</span>
        <strong>{{ formatGraphicEqGain(gain) }} dB</strong>
      </div>

      <div ref="presetDockRef" class="preset-dock" role="group" aria-label="音色预设">
        <button
          v-for="preset in presets"
          :key="preset.id"
          type="button"
          :class="{ active: activePreset === preset.id }"
          :aria-pressed="activePreset === preset.id"
          @click="applyPreset(preset.id)"
        >
          {{ preset.name }}
        </button>
      </div>

      <p :id="keyboardHelpId" class="sr-only">
        左右方向键切换频点，上下方向键每次调整 0.5 dB，Page Up 和 Page Down 每次调整 1 dB，
        Home、Delete 或 0 将当前频点归零，Command 或 Control 加 Z 撤销。
      </p>
      <div class="sr-only" role="status" aria-live="polite" aria-atomic="true">
        {{ liveMessage }}
      </div>
    </div>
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
import type { CalibrationResult } from '../services/backend'
import { GRAPHIC_EQ_FREQUENCIES } from '../stores/tuning'
import {
  GRAPHIC_EQ_GAIN_STEP,
  GRAPHIC_EQ_MAX_GAIN,
  GRAPHIC_EQ_MIN_GAIN,
  clampGraphicEqGain,
  formatGraphicEqFrequency,
  formatGraphicEqGain,
  formatGraphicEqTick,
  graphicEqAxisOpacity,
  graphicEqFrequencyRatio,
  graphicEqValuesEqual,
  interpolateGraphicEqValue,
  logFrequencySamples,
  monotoneCubicGraphicEqCurve,
  nearestGraphicEqPoint,
  normalizeGraphicEqValues,
  placeGraphicEqBubble,
  quantizeGraphicEqGain,
  type GraphicEqPoint,
  type GraphicEqRect,
} from './graphicEqualizerUtils'

type PresetId = 'neutral' | 'warm' | 'vocal' | 'air'

interface EqualizerLayout {
  width: number
  height: number
  left: number
  top: number
  right: number
  bottom: number
  plotWidth: number
  plotHeight: number
  compact: boolean
}

interface PointerGesture {
  pointerId: number
  index: number
  startClientY: number
  startGain: number
  before: number[]
  changed: boolean
}

interface KeyboardGesture {
  key: string
  before: number[]
  changed: boolean
}

const props = withDefaults(defineProps<{
  result: CalibrationResult
  modelValue: number[]
  channelId?: string
}>(), {
  channelId: 'all',
})

const emit = defineEmits<{
  'update:modelValue': [value: number[]]
}>()

const frequencies = GRAPHIC_EQ_FREQUENCIES
const presets: ReadonlyArray<{ id: PresetId; name: string }> = [
  { id: 'neutral', name: '原声' },
  { id: 'warm', name: '温暖' },
  { id: 'vocal', name: '人声' },
  { id: 'air', name: '通透' },
]
const majorTickFrequencies = [20, 40, 80, 160, 315, 630, 1_000, 2_000, 4_000, 8_000, 16_000, 20_000] as const
const curveSampleFrequencies = Array.from(new Set([
  ...logFrequencySamples(385),
  ...frequencies,
])).sort((left, right) => left - right)
const keyboardHelpId = 'graphic-eq-keyboard-help'
const bubbleWidth = 150
const bubbleHeight = 40

const frameRef = ref<HTMLDivElement | null>(null)
const canvasRef = ref<HTMLCanvasElement | null>(null)
const plotSurfaceRef = ref<HTMLDivElement | null>(null)
const presetDockRef = ref<HTMLDivElement | null>(null)
const legendRef = ref<HTMLDivElement | null>(null)

const values = ref<number[]>(normalizeGraphicEqValues(props.modelValue))
const selectedIndex = ref(8)
const hoverIndex = ref(-1)
const activePointerId = ref<number | null>(null)
const undoStack = ref<number[][]>([])
const liveMessage = ref('')
const overlayRects = reactive<{
  presets: GraphicEqRect | null
  legend: GraphicEqRect | null
}>({
  presets: null,
  legend: null,
})
const viewport = reactive({
  width: 800,
  height: 430,
  dpr: 1,
})
const pointScales = new Float32Array(frequencies.length).fill(1)

let pointerGesture: PointerGesture | null = null
let keyboardGesture: KeyboardGesture | null = null
let resizeObserver: ResizeObserver | null = null
let motionFrame = 0
let lastFrameTime = 0
let prefersReducedMotion = false
let motionMedia: MediaQueryList | null = null

const isDragging = computed(() => activePointerId.value !== null)
const frequencyLabel = computed(() => formatGraphicEqFrequency(frequencies[selectedIndex.value] ?? 20))
const selectedFrequency = computed(() => frequencies[selectedIndex.value] ?? 20)
const gain = computed(() => values.value[selectedIndex.value] ?? 0)
const canUndo = computed(() => undoStack.value.length > 0)
const pointHitRadius = computed(() => {
  const spacing = layout.value.plotWidth / frequencies.length
  return Math.max(22, Math.min(38, spacing * 1.25))
})

const activePreset = computed<PresetId | null>(() => {
  for (const preset of presets) {
    if (graphicEqValuesEqual(values.value, presetValues(preset.id))) return preset.id
  }
  return null
})

const selectedResponse = computed(() => {
  const fallback = {
    frequencies: props.result.frequencies_hz,
    measured: props.result.measured_magnitude_db,
    predicted: props.result.predicted_magnitude_db,
  }
  if (props.channelId === 'all') return fallback
  const channel = props.result.channel_results.find((candidate) => candidate.id === props.channelId)
  if (!channel) return fallback
  return {
    frequencies: props.result.frequencies_hz,
    measured: channel.measured_magnitude_db,
    predicted: channel.predicted_magnitude_db,
  }
})

const autoResponseDb = computed(() => {
  const response = selectedResponse.value
  const pointCount = Math.min(response.frequencies.length, response.measured.length, response.predicted.length)
  if (pointCount === 0) return curveSampleFrequencies.map(() => 0)
  const correction = response.predicted.slice(0, pointCount).map(
    (value, index) => value - response.measured[index],
  )
  const xValues = response.frequencies.slice(0, pointCount)
  return curveSampleFrequencies.map((frequency) => (
    interpolateGraphicEqValue(xValues, correction, frequency)
  ))
})

const userResponseDb = computed(() => (
  monotoneCubicGraphicEqCurve(values.value, curveSampleFrequencies, frequencies)
))

const layout = computed<EqualizerLayout>(() => {
  const width = Math.max(260, viewport.width)
  const height = Math.max(180, viewport.height)
  const compact = width < 640 || height < 340
  const left = compact ? 48 : 64
  const right = width - (compact ? 14 : 20)
  const top = 30
  const bottom = height - (compact ? 40 : 46)
  return {
    width,
    height,
    left,
    top,
    right,
    bottom,
    plotWidth: Math.max(80, right - left),
    plotHeight: Math.max(70, bottom - top),
    compact,
  }
})

const frameStyle = computed<Record<string, string>>(() => {
  const current = layout.value
  return {
    '--plot-left': `${current.left}px`,
    '--plot-right': `${current.width - current.right}px`,
    '--plot-top': `${current.top}px`,
    '--plot-bottom': `${current.height - current.bottom}px`,
    '--plot-width': `${current.plotWidth}px`,
  }
})

const plotSurfaceStyle = computed<Record<string, string>>(() => {
  const current = layout.value
  return {
    left: `${current.left}px`,
    top: `${current.top}px`,
    width: `${current.plotWidth}px`,
    height: `${current.plotHeight}px`,
  }
})

const yTicks = computed(() => {
  const current = layout.value
  return Array.from({ length: 13 }, (_, index) => {
    const db = GRAPHIC_EQ_MAX_GAIN - index
    return {
      db,
      label: formatGraphicEqGain(db),
      opacity: graphicEqAxisOpacity(db),
      y: yForDb(db, current),
    }
  })
})

const xTicks = computed(() => (
  majorTickFrequencies.map((frequency) => ({
    frequency,
    label: formatGraphicEqTick(frequency),
    x: xForFrequency(frequency, layout.value),
  }))
))

const bandPoints = computed<GraphicEqPoint[]>(() => {
  const current = layout.value
  return frequencies.map((frequency, index) => ({
    index,
    x: xForFrequency(frequency, current),
    y: yForDb(values.value[index] ?? 0, current),
  }))
})

const selectedPoint = computed<GraphicEqPoint>(() => (
  bandPoints.value[selectedIndex.value] ?? { index: 0, x: layout.value.left, y: yForDb(0, layout.value) }
))

const bubblePlacement = computed(() => {
  const current = layout.value
  const anchor = selectedPoint.value
  const fallbackPresetRect: GraphicEqRect = {
    left: current.left + current.plotWidth / 2 - 134,
    right: current.left + current.plotWidth / 2 + 134,
    top: current.bottom - 12 - 34,
    bottom: current.bottom - 12,
  }
  const fallbackLegendRect: GraphicEqRect = {
    left: current.right - 12 - 180,
    right: current.right - 12,
    top: current.top + 12,
    bottom: current.top + 12 + 27,
  }
  return placeGraphicEqBubble({
    anchorX: anchor.x,
    anchorY: anchor.y,
    bounds: {
      left: current.left,
      top: current.top,
      right: current.right,
      bottom: current.bottom,
    },
    obstacles: [
      overlayRects.presets ?? fallbackPresetRect,
      overlayRects.legend ?? fallbackLegendRect,
    ],
    width: bubbleWidth,
    height: bubbleHeight,
  })
})

watch(() => props.modelValue, (nextValues) => {
  const normalized = normalizeGraphicEqValues(nextValues)
  if (graphicEqValuesEqual(normalized, values.value)) return
  pointerGesture = null
  activePointerId.value = null
  keyboardGesture = null
  values.value = normalized
  undoStack.value = []
}, { deep: true })

watch([frequencyLabel, gain], () => {
  liveMessage.value = `${frequencyLabel.value}，${formatGraphicEqGain(gain.value)} dB`
}, { immediate: true })

watch(
  [
    layout,
    values,
    userResponseDb,
    autoResponseDb,
    selectedIndex,
    hoverIndex,
    activePointerId,
  ],
  scheduleDraw,
  { flush: 'post' },
)

function presetValues(id: PresetId): number[] {
  return frequencies.map((frequency) => {
    if (id === 'neutral') return 0
    if (id === 'warm') {
      if (frequency <= 80) return 2
      if (frequency <= 200) return 1
      if (frequency >= 8_000) return -0.5
      return 0
    }
    if (id === 'vocal') {
      if (frequency <= 125) return -0.5
      if (frequency >= 1_000 && frequency <= 4_000) return 1.5
      if (frequency > 4_000 && frequency <= 8_000) return 0.5
      return 0
    }
    if (frequency >= 8_000) return 1.5
    if (frequency >= 4_000) return 0.5
    return 0
  })
}

function xForFrequency(frequency: number, current: EqualizerLayout): number {
  return current.left + graphicEqFrequencyRatio(frequency) * current.plotWidth
}

function yForDb(db: number, current: EqualizerLayout): number {
  const range = GRAPHIC_EQ_MAX_GAIN - GRAPHIC_EQ_MIN_GAIN
  return current.top + ((GRAPHIC_EQ_MAX_GAIN - db) / range) * current.plotHeight
}

function recordHistory(before: readonly number[]) {
  undoStack.value = [...undoStack.value, [...before]]
}

function commitValues(nextValues: number[]) {
  values.value = nextValues
  emit('update:modelValue', nextValues.slice())
}

function finishPointerGesture(releaseCapture: boolean, pointerId?: number) {
  const gesture = pointerGesture
  if (!gesture || (pointerId !== undefined && gesture.pointerId !== pointerId)) return
  pointerGesture = null
  activePointerId.value = null
  if (releaseCapture) {
    const surface = plotSurfaceRef.value
    try {
      if (surface?.hasPointerCapture(gesture.pointerId)) {
        surface.releasePointerCapture(gesture.pointerId)
      }
    } catch {
      // The browser may already have released capture during cancellation.
    }
  }
  if (gesture.changed && !graphicEqValuesEqual(gesture.before, values.value)) {
    recordHistory(gesture.before)
  }
  scheduleDraw()
}

function finishKeyboardGesture() {
  const gesture = keyboardGesture
  if (!gesture) return
  keyboardGesture = null
  if (gesture.changed && !graphicEqValuesEqual(gesture.before, values.value)) {
    recordHistory(gesture.before)
  }
}

function nearestBandFromPointer(event: PointerEvent, maximumDistance = Number.POSITIVE_INFINITY): number {
  const surface = plotSurfaceRef.value
  if (!surface) return -1
  const rect = surface.getBoundingClientRect()
  const current = layout.value
  const x = event.clientX - rect.left + current.left
  const y = event.clientY - rect.top + current.top
  return nearestGraphicEqPoint(bandPoints.value, x, y, maximumDistance)
}

function handlePointerDown(event: PointerEvent) {
  if (event.pointerType === 'mouse' && event.button !== 0) return
  if (pointerGesture) finishPointerGesture(true)
  finishKeyboardGesture()
  const index = nearestBandFromPointer(event, pointHitRadius.value)
  if (index < 0) return

  event.preventDefault()
  pointerGesture = {
    pointerId: event.pointerId,
    index,
    startClientY: event.clientY,
    startGain: values.value[index] ?? 0,
    before: values.value.slice(),
    changed: false,
  }
  activePointerId.value = event.pointerId
  selectedIndex.value = index
  hoverIndex.value = index
  const surface = plotSurfaceRef.value
  try {
    if (surface && !surface.hasPointerCapture(event.pointerId)) {
      surface.setPointerCapture(event.pointerId)
    }
  } catch {
    // Capture is an enhancement; pointerup, cancel and blur still finish the gesture.
  }
  surface?.focus({ preventScroll: true })
  scheduleDraw()
}

function handlePointerMove(event: PointerEvent) {
  const gesture = pointerGesture
  if (gesture && gesture.pointerId === event.pointerId) {
    event.preventDefault()
    const current = layout.value
    const gainDelta = (gesture.startClientY - event.clientY) * (
      (GRAPHIC_EQ_MAX_GAIN - GRAPHIC_EQ_MIN_GAIN) / Math.max(current.plotHeight, 1)
    )
    const nextGain = quantizeGraphicEqGain(gesture.startGain + gainDelta, 0.1)
    if (Math.abs(nextGain - (values.value[gesture.index] ?? 0)) < 0.001) return
    const nextValues = values.value.slice()
    nextValues[gesture.index] = nextGain
    gesture.changed = true
    commitValues(nextValues)
    return
  }
  if (pointerGesture || event.pointerType === 'touch') return
  const nearest = nearestBandFromPointer(event, pointHitRadius.value)
  if (nearest !== hoverIndex.value) hoverIndex.value = nearest
}

function handlePointerUp(event: PointerEvent) {
  if (!pointerGesture || pointerGesture.pointerId !== event.pointerId) return
  event.preventDefault()
  finishPointerGesture(true, event.pointerId)
}

function handlePointerCancel(event: PointerEvent) {
  finishPointerGesture(true, event.pointerId)
}

function handleLostPointerCapture(event: PointerEvent) {
  finishPointerGesture(false, event.pointerId)
}

function handlePlotPointerLeave() {
  if (pointerGesture) return
  if (hoverIndex.value !== -1) hoverIndex.value = -1
}

function handlePlotBlur() {
  finishPointerGesture(true)
  finishKeyboardGesture()
}

function handleWindowBlur() {
  finishPointerGesture(true)
  finishKeyboardGesture()
}

function handleVisibilityChange() {
  if (typeof document !== 'undefined' && document.visibilityState === 'hidden') {
    handleWindowBlur()
  }
}

function handlePlotKeydown(event: KeyboardEvent) {
  const key = event.key
  if ((event.metaKey || event.ctrlKey) && key.toLowerCase() === 'z') {
    event.preventDefault()
    undo()
    return
  }
  if (event.metaKey || event.ctrlKey || event.altKey) return

  if (key === 'ArrowLeft' || key === 'ArrowRight') {
    event.preventDefault()
    finishKeyboardGesture()
    const direction = key === 'ArrowLeft' ? -1 : 1
    selectedIndex.value = Math.max(0, Math.min(frequencies.length - 1, selectedIndex.value + direction))
    hoverIndex.value = -1
    scheduleDraw()
    return
  }

  const adjustmentKeys = new Set(['ArrowUp', 'ArrowDown', 'PageUp', 'PageDown', 'Home', 'Delete', 'Backspace', '0'])
  if (!adjustmentKeys.has(key)) return
  event.preventDefault()
  if (isDragging.value) return
  if (!keyboardGesture) {
    keyboardGesture = {
      key,
      before: values.value.slice(),
      changed: false,
    }
  }

  let nextGain: number
  if (key === 'Home' || key === 'Delete' || key === 'Backspace' || key === '0') {
    nextGain = 0
  } else {
    const step = key === 'PageUp' || key === 'PageDown'
      ? 1
      : GRAPHIC_EQ_GAIN_STEP * (event.shiftKey ? 2 : 1)
    const direction = key === 'ArrowUp' || key === 'PageUp' ? 1 : -1
    nextGain = clampGraphicEqGain((values.value[selectedIndex.value] ?? 0) + step * direction)
  }
  if (Math.abs(nextGain - (values.value[selectedIndex.value] ?? 0)) < 0.001) return
  const nextValues = values.value.slice()
  nextValues[selectedIndex.value] = nextGain
  keyboardGesture.changed = true
  commitValues(nextValues)
}

function handlePlotKeyup(event: KeyboardEvent) {
  if (keyboardGesture?.key === event.key) finishKeyboardGesture()
}

function applyPreset(id: PresetId) {
  finishPointerGesture(true)
  finishKeyboardGesture()
  const before = values.value.slice()
  const nextValues = presetValues(id)
  if (graphicEqValuesEqual(before, nextValues)) return
  recordHistory(before)
  commitValues(nextValues)
}

function adjust(delta: number) {
  if (!Number.isFinite(delta) || Math.abs(delta) < 0.001) return
  finishPointerGesture(true)
  finishKeyboardGesture()
  const before = values.value.slice()
  const nextValues = before.slice()
  nextValues[selectedIndex.value] = clampGraphicEqGain((before[selectedIndex.value] ?? 0) + delta)
  if (graphicEqValuesEqual(before, nextValues)) return
  recordHistory(before)
  commitValues(nextValues)
}

function undo() {
  finishPointerGesture(true)
  finishKeyboardGesture()
  if (!undoStack.value.length) return
  const nextStack = undoStack.value.slice()
  const previous = nextStack.pop()
  if (!previous) return
  undoStack.value = nextStack
  commitValues(normalizeGraphicEqValues(previous))
}

function reset() {
  finishPointerGesture(true)
  finishKeyboardGesture()
  const before = values.value.slice()
  if (before.every((value) => Math.abs(value) < 0.001)) return
  recordHistory(before)
  commitValues(frequencies.map(() => 0))
}

function targetPointScale(index: number): number {
  if (pointerGesture?.index === index && activePointerId.value !== null) return 1.58
  if (hoverIndex.value === index) return 1.46
  if (selectedIndex.value === index) return 1.24
  return 1
}

function scheduleDraw() {
  if (typeof window === 'undefined') return
  if (prefersReducedMotion) {
    applyScaleTargetsImmediately()
    drawChart()
    return
  }
  if (motionFrame) return
  lastFrameTime = performance.now()
  motionFrame = window.requestAnimationFrame(animateDraw)
}

function applyScaleTargetsImmediately() {
  for (let index = 0; index < pointScales.length; index++) {
    pointScales[index] = targetPointScale(index)
  }
}

function animateDraw(timestamp: number) {
  motionFrame = 0
  const elapsed = Math.max(1, Math.min(64, timestamp - lastFrameTime))
  lastFrameTime = timestamp
  const blend = 1 - Math.exp(-elapsed / 52)
  let settled = true
  for (let index = 0; index < pointScales.length; index++) {
    const target = targetPointScale(index)
    const current = pointScales[index]
    const next = current + (target - current) * blend
    if (Math.abs(target - next) < 0.002) {
      pointScales[index] = target
    } else {
      pointScales[index] = next
      settled = false
    }
  }
  drawChart()
  if (!settled) motionFrame = window.requestAnimationFrame(animateDraw)
}

function drawChart() {
  const canvas = canvasRef.value
  if (!canvas) return
  const context = canvas.getContext('2d')
  if (!context) return
  const current = layout.value
  const dpr = viewport.dpr
  const pixelWidth = Math.max(1, Math.round(current.width * dpr))
  const pixelHeight = Math.max(1, Math.round(current.height * dpr))
  if (canvas.width !== pixelWidth || canvas.height !== pixelHeight) {
    canvas.width = pixelWidth
    canvas.height = pixelHeight
  }
  context.setTransform(dpr, 0, 0, dpr, 0, 0)
  context.clearRect(0, 0, current.width, current.height)

  drawGrid(context, current)
  drawResponses(context, current)
  drawControlPoints(context)
}

function drawGrid(context: CanvasRenderingContext2D, current: EqualizerLayout) {
  context.save()
  context.lineWidth = 1

  for (let db = GRAPHIC_EQ_MIN_GAIN; db <= GRAPHIC_EQ_MAX_GAIN; db++) {
    const y = yForDb(db, current)
    context.beginPath()
    context.moveTo(current.left, y)
    context.lineTo(current.right, y)
    context.strokeStyle = db === 0
      ? 'rgba(86, 132, 188, 0.30)'
      : 'rgba(102, 144, 194, 0.115)'
    context.lineWidth = db === 0 ? 1.15 : 1
    context.stroke()
  }

  for (const frequency of frequencies) {
    const isMajor = (majorTickFrequencies as readonly number[]).includes(frequency)
    const x = xForFrequency(frequency, current)
    context.beginPath()
    context.moveTo(x, current.top)
    context.lineTo(x, current.bottom)
    context.strokeStyle = isMajor
      ? 'rgba(92, 139, 194, 0.125)'
      : 'rgba(102, 148, 201, 0.055)'
    context.lineWidth = 1
    context.stroke()
  }

  const selectedX = xForFrequency(selectedFrequency.value, current)
  context.beginPath()
  context.moveTo(selectedX, current.top)
  context.lineTo(selectedX, current.bottom)
  context.strokeStyle = 'rgba(7, 92, 255, 0.14)'
  context.lineWidth = 1.25
  context.stroke()
  context.restore()
}

function traceResponse(
  context: CanvasRenderingContext2D,
  response: readonly number[],
  current: EqualizerLayout,
) {
  if (!response.length) return
  context.beginPath()
  const pointCount = Math.min(response.length, curveSampleFrequencies.length)
  for (let index = 0; index < pointCount; index++) {
    const x = xForFrequency(curveSampleFrequencies[index], current)
    const y = yForDb(response[index], current)
    if (index === 0) context.moveTo(x, y)
    else context.lineTo(x, y)
  }
}

function drawResponses(context: CanvasRenderingContext2D, current: EqualizerLayout) {
  context.save()
  context.beginPath()
  context.rect(current.left, current.top, current.plotWidth, current.plotHeight)
  context.clip()

  traceResponse(context, userResponseDb.value, current)
  const zeroY = yForDb(0, current)
  context.lineTo(current.right, zeroY)
  context.lineTo(current.left, zeroY)
  context.closePath()
  const fill = context.createLinearGradient(0, current.top, 0, current.bottom)
  fill.addColorStop(0, 'rgba(7, 92, 255, 0.22)')
  fill.addColorStop(0.48, 'rgba(7, 92, 255, 0.105)')
  fill.addColorStop(1, 'rgba(7, 92, 255, 0.035)')
  context.fillStyle = fill
  context.fill()

  traceResponse(context, autoResponseDb.value, current)
  context.setLineDash([7, 5])
  context.lineCap = 'round'
  context.lineJoin = 'round'
  context.strokeStyle = 'rgba(8, 151, 190, 0.76)'
  context.lineWidth = 1.65
  context.stroke()

  traceResponse(context, userResponseDb.value, current)
  context.setLineDash([])
  context.lineCap = 'round'
  context.lineJoin = 'round'
  context.strokeStyle = '#075cff'
  context.lineWidth = 2.35
  context.shadowColor = 'rgba(7, 92, 255, 0.18)'
  context.shadowBlur = 7
  context.shadowOffsetY = 2
  context.stroke()
  context.restore()
}

function drawControlPoints(context: CanvasRenderingContext2D) {
  const selected = selectedIndex.value
  const hovered = hoverIndex.value
  for (const point of bandPoints.value) {
    const scale = pointScales[point.index] ?? 1
    const isSelected = point.index === selected
    const isHovered = point.index === hovered
    if (isSelected || isHovered) {
      context.beginPath()
      context.arc(point.x, point.y, (isSelected ? 8.4 : 6.6) * scale, 0, Math.PI * 2)
      context.fillStyle = isSelected
        ? 'rgba(7, 92, 255, 0.105)'
        : 'rgba(7, 92, 255, 0.085)'
      context.fill()
    }

    context.beginPath()
    context.arc(point.x, point.y, (isSelected ? 5.05 : 3.5) * scale, 0, Math.PI * 2)
    context.fillStyle = '#ffffff'
    context.fill()
    context.strokeStyle = isSelected ? '#075cff' : 'rgba(7, 92, 255, 0.88)'
    context.lineWidth = isSelected ? 2.15 : 1.5
    context.stroke()

    if (isSelected) {
      context.beginPath()
      context.arc(point.x, point.y, 1.8 * scale, 0, Math.PI * 2)
      context.fillStyle = '#075cff'
      context.fill()
    }
  }
}

function rectsNearlyEqual(left: GraphicEqRect | null, right: GraphicEqRect | null): boolean {
  if (!left || !right) return left === right
  return Math.abs(left.left - right.left) < 0.25
    && Math.abs(left.top - right.top) < 0.25
    && Math.abs(left.right - right.right) < 0.25
    && Math.abs(left.bottom - right.bottom) < 0.25
}

function relativeRect(element: HTMLElement | null, frame: HTMLDivElement, frameRect: DOMRect): GraphicEqRect | null {
  if (!element) return null
  const rect = element.getBoundingClientRect()
  const originX = frameRect.left + frame.clientLeft
  const originY = frameRect.top + frame.clientTop
  return {
    left: rect.left - originX,
    top: rect.top - originY,
    right: rect.right - originX,
    bottom: rect.bottom - originY,
  }
}

function measureOverlayRects() {
  const frame = frameRef.value
  if (!frame) return
  const frameRect = frame.getBoundingClientRect()
  const presets = relativeRect(presetDockRef.value, frame, frameRect)
  const legend = relativeRect(legendRef.value, frame, frameRect)
  if (presets && !rectsNearlyEqual(presets, overlayRects.presets)) overlayRects.presets = presets
  if (legend && !rectsNearlyEqual(legend, overlayRects.legend)) overlayRects.legend = legend
}

function updateViewport() {
  const frame = frameRef.value
  if (!frame || typeof window === 'undefined') return
  const nextWidth = Math.max(1, frame.clientWidth)
  const nextHeight = Math.max(1, frame.clientHeight)
  const nextDpr = Math.max(1, Math.min(3, window.devicePixelRatio || 1))
  const changed = nextWidth !== viewport.width
    || nextHeight !== viewport.height
    || nextDpr !== viewport.dpr
  if (changed) {
    viewport.width = nextWidth
    viewport.height = nextHeight
    viewport.dpr = nextDpr
  }
  const canvas = canvasRef.value
  if (canvas) {
    const pixelWidth = Math.max(1, Math.round(nextWidth * nextDpr))
    const pixelHeight = Math.max(1, Math.round(nextHeight * nextDpr))
    if (canvas.width !== pixelWidth) canvas.width = pixelWidth
    if (canvas.height !== pixelHeight) canvas.height = pixelHeight
  }
  nextTick(measureOverlayRects)
  if (changed) scheduleDraw()
  else measureOverlayRects()
}

function handleMotionPreferenceChange(event: MediaQueryListEvent | MediaQueryList) {
  prefersReducedMotion = event.matches
  if (prefersReducedMotion) {
    if (motionFrame) {
      window.cancelAnimationFrame(motionFrame)
      motionFrame = 0
    }
    applyScaleTargetsImmediately()
    drawChart()
  } else {
    scheduleDraw()
  }
}

onMounted(() => {
  if (typeof window !== 'undefined') {
    motionMedia = window.matchMedia('(prefers-reduced-motion: reduce)')
    prefersReducedMotion = motionMedia.matches
    motionMedia.addEventListener('change', handleMotionPreferenceChange)
    window.addEventListener('blur', handleWindowBlur)
    window.addEventListener('resize', updateViewport)
    document.addEventListener('visibilitychange', handleVisibilityChange)
  }
  if (typeof ResizeObserver !== 'undefined' && frameRef.value) {
    resizeObserver = new ResizeObserver((entries) => {
      if (entries.some((entry) => entry.target === frameRef.value)) updateViewport()
      else measureOverlayRects()
    })
    resizeObserver.observe(frameRef.value)
    if (presetDockRef.value) resizeObserver.observe(presetDockRef.value)
    if (legendRef.value) resizeObserver.observe(legendRef.value)
  }
  updateViewport()
  applyScaleTargetsImmediately()
  scheduleDraw()
  if (typeof document !== 'undefined' && 'fonts' in document) {
    document.fonts.ready.then(() => {
      measureOverlayRects()
      scheduleDraw()
    }).catch(() => undefined)
  }
})

onBeforeUnmount(() => {
  if (typeof window === 'undefined') return
  if (motionFrame) window.cancelAnimationFrame(motionFrame)
  motionFrame = 0
  resizeObserver?.disconnect()
  resizeObserver = null
  motionMedia?.removeEventListener('change', handleMotionPreferenceChange)
  window.removeEventListener('blur', handleWindowBlur)
  window.removeEventListener('resize', updateViewport)
  document.removeEventListener('visibilitychange', handleVisibilityChange)
  pointerGesture = null
  keyboardGesture = null
  activePointerId.value = null
})

defineExpose({
  frequencyLabel,
  gain,
  canUndo,
  adjust,
  undo,
  reset,
})
</script>

<style scoped>
.graphic-eq {
  position: relative;
  display: flex;
  width: 100%;
  height: 100%;
  min-width: 0;
  min-height: 0;
  padding: 10px 12px 8px;
  color: #16324f;
  font-family: -apple-system, BlinkMacSystemFont, "SF Pro Text", "PingFang SC",
    "Hiragino Sans GB", "Microsoft YaHei UI", sans-serif;
  font-variant-numeric: tabular-nums;
  -webkit-font-smoothing: antialiased;
  user-select: none;
  -webkit-user-select: none;
}

.eq-frame {
  position: relative;
  flex: 1 1 auto;
  width: 100%;
  height: 100%;
  min-width: 0;
  min-height: 0;
  overflow: hidden;
  border: 1px solid rgba(190, 207, 229, 0.82);
  border-radius: 16px;
  background:
    radial-gradient(ellipse 82% 74% at 54% 43%, rgba(255, 255, 255, 0.96) 0%, rgba(247, 251, 255, 0.7) 61%, transparent 100%),
    linear-gradient(180deg, #fcfdff 0%, #f7faff 47%, #edf5ff 100%);
  box-shadow:
    inset 0 1px 0 rgba(255, 255, 255, 0.94),
    0 1px 2px rgba(27, 58, 98, 0.05);
  isolation: isolate;
}

.eq-canvas {
  position: absolute;
  inset: 0;
  display: block;
  width: 100%;
  height: 100%;
  pointer-events: none;
}

.y-axis,
.x-axis {
  position: absolute;
  inset: 0;
  z-index: 2;
  pointer-events: none;
}

.axis-unit,
.y-tick {
  position: absolute;
  color: #10263f;
  font-variant-numeric: tabular-nums;
  line-height: 1;
  white-space: nowrap;
  transform: translate(-100%, -50%);
}

.axis-unit {
  font-size: 11px;
  font-weight: 650;
  letter-spacing: 0.035em;
  opacity: 0.78;
  transform: translate(-100%, 0);
}

.y-tick {
  font-size: 12px;
  font-weight: 520;
  letter-spacing: -0.01em;
}

.y-tick.zero {
  font-weight: 700;
}

.x-tick {
  position: absolute;
  color: #5b748f;
  font-size: 11.5px;
  font-weight: 520;
  line-height: 1;
  white-space: nowrap;
  transform: translateX(-50%);
}

.x-tick.selected {
  color: #075cff;
  font-weight: 720;
}

.selected-axis-tick {
  position: absolute;
  z-index: 2;
  width: 2.5px;
  height: 4px;
  border-radius: 2px;
  background: #075cff;
  pointer-events: none;
  transform: translateX(-50%);
}

.plot-surface {
  position: absolute;
  z-index: 3;
  border-radius: 7px;
  outline: none;
  cursor: crosshair;
  touch-action: none;
  -webkit-user-drag: none;
}

.plot-surface.dragging {
  cursor: ns-resize;
}

.plot-surface:focus-visible {
  outline: 2px solid rgba(7, 92, 255, 0.68);
  outline-offset: -2px;
}

.eq-legend {
  position: absolute;
  z-index: 4;
  top: calc(var(--plot-top) + 12px);
  right: calc(var(--plot-right) + 12px);
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 6px 10px;
  border: 1px solid rgba(188, 207, 230, 0.62);
  border-radius: 9px;
  background: rgba(249, 252, 255, 0.78);
  box-shadow: 0 1px 1px rgba(29, 62, 104, 0.035);
  color: #405b77;
  font-size: 12.5px;
  font-weight: 560;
  line-height: 1;
  white-space: nowrap;
  pointer-events: none;
  -webkit-backdrop-filter: blur(10px);
  backdrop-filter: blur(10px);
}

.eq-legend span {
  display: inline-flex;
  align-items: center;
}

.legend-swatch {
  display: inline-block;
  width: 19px;
  height: 0;
  margin-right: 6px;
  border-top: 2.5px solid #075cff;
  border-radius: 2px;
}

.legend-swatch.auto {
  border-top-color: #0a9abd;
  border-top-style: dashed;
}

.value-bubble {
  position: absolute;
  z-index: 6;
  display: flex;
  flex-direction: row;
  align-items: center;
  justify-content: center;
  width: 150px;
  height: 40px;
  gap: 8px;
  border: 1px solid rgba(150, 189, 238, 0.78);
  border-radius: 11px;
  background: linear-gradient(180deg, rgba(250, 253, 255, 0.975), rgba(232, 244, 255, 0.955));
  box-shadow:
    0 5px 16px rgba(37, 84, 148, 0.12),
    inset 0 1px 0 rgba(255, 255, 255, 0.96);
  pointer-events: none;
  -webkit-backdrop-filter: blur(12px);
  backdrop-filter: blur(12px);
}

.value-bubble::after {
  position: absolute;
  width: 8px;
  height: 8px;
  background: #e8f4ff;
  border: 1px solid rgba(150, 189, 238, 0.78);
  content: "";
  transform: rotate(45deg);
}

.value-bubble.arrow-bottom::after {
  bottom: -5px;
  left: calc(var(--arrow-x) - 4px);
  border-top: 0;
  border-left: 0;
}

.value-bubble.arrow-top::after {
  top: -5px;
  left: calc(var(--arrow-x) - 4px);
  border-right: 0;
  border-bottom: 0;
}

.value-frequency {
  color: #496b8c;
  font-size: 12px;
  font-weight: 720;
  letter-spacing: 0.055em;
  line-height: 1;
  white-space: nowrap;
  text-transform: uppercase;
}

.value-bubble strong {
  color: #075cff;
  font-size: 14px;
  font-weight: 720;
  line-height: 1.05;
  letter-spacing: -0.01em;
  white-space: nowrap;
}

.preset-dock {
  position: absolute;
  z-index: 7;
  left: calc(var(--plot-left) + var(--plot-width) / 2);
  bottom: calc(var(--plot-bottom) + 12px);
  display: flex;
  align-items: center;
  width: 268px;
  height: 34px;
  gap: 3px;
  padding: 3px;
  border: 1px solid rgba(174, 197, 228, 0.76);
  border-radius: 999px;
  background: rgba(251, 253, 255, 0.79);
  box-shadow:
    0 4px 16px rgba(33, 77, 134, 0.1),
    inset 0 1px 0 rgba(255, 255, 255, 0.9);
  white-space: nowrap;
  transform: translateX(-50%);
  -webkit-backdrop-filter: blur(12px);
  backdrop-filter: blur(12px);
}

.preset-dock button {
  flex: 1 1 0;
  min-width: 0;
  height: 26px;
  padding: 0;
  border: 0;
  border-radius: 999px;
  outline: none;
  background: transparent;
  color: #405d7b;
  font: inherit;
  font-size: 12.5px;
  font-weight: 610;
  line-height: 1;
  cursor: pointer;
  transition:
    background-color 150ms ease,
    color 150ms ease,
    box-shadow 150ms ease;
}

.preset-dock button:hover:not(.active) {
  background: rgba(7, 92, 255, 0.075);
  color: #075cff;
}

.preset-dock button.active {
  background: linear-gradient(180deg, #1267ff, #0757eb);
  box-shadow: 0 2px 7px rgba(7, 84, 226, 0.28);
  color: #ffffff;
}

.preset-dock button:focus-visible {
  outline: 2px solid #075cff;
  outline-offset: 2px;
}

.sr-only {
  position: absolute;
  width: 1px;
  height: 1px;
  overflow: hidden;
  clip-path: inset(50%);
  white-space: nowrap;
}

@media (max-width: 620px), (max-height: 420px) {
  .graphic-eq {
    padding: 6px 8px;
  }

  .eq-frame {
    border-radius: 13px;
  }
}

@media (prefers-reduced-motion: reduce) {
  .preset-dock button {
    transition: none;
  }
}
</style>
