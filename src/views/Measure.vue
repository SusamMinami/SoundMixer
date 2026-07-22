<template>
  <WizardLayout
    title="声学测量"
    :current-step="4"
    :total-steps="6"
    :can-proceed="allComplete"
    next-text="选择目标曲线"
    @next="next"
    @back="back"
  >
    <div class="measure-page">
      <section class="panel">
        <div class="progress-row">
          <span class="eyebrow">测量进度</span>
          <strong>{{ completedCount }} / {{ pointNames.length }}</strong>
        </div>
        <div class="points">
          <button
            v-for="(name, index) in pointNames"
            :key="name"
            class="point"
            :class="{
              active: currentPoint === index + 1,
              done: measurementResults[index],
            }"
            :disabled="measuring"
            @click="selectPoint(index + 1)"
          >
            <span>{{ index + 1 }}</span>
            <div>
              <strong>{{ name }}</strong>
              <small>{{ measurementResults[index] ? '已完成' : '待测量' }}</small>
            </div>
          </button>
        </div>
      </section>

      <section class="panel work-area">
        <div v-if="!allComplete" class="instruction">
          <span class="eyebrow">{{ currentPointName }}</span>
          <h3>{{ measuring ? phaseText : '把手机移动到该位置' }}</h3>
          <p>
            手机麦克风朝上并保持与耳朵高度一致。点击开始后请保持安静，系统会自动播放左右声道扫频。
          </p>
          <div v-if="measuring" class="activity">
            <span></span><span></span><span></span><span></span>
          </div>
          <button class="btn btn-primary" :disabled="measuring" @click="measurePoint">
            {{ measuring ? '正在测量…' : measurementResults[currentPoint - 1] ? '重新测量此位置' : '开始测量' }}
          </button>
          <p v-if="errorMessage" class="error">{{ errorMessage }}</p>
        </div>

        <div v-else class="result-area">
          <span class="eyebrow">真实测量结果</span>
          <h3>五个位置已完成</h3>
          <p>红线为五点空间平均频响，下一步将基于该数据生成校正。</p>
          <canvas ref="chartCanvas" width="680" height="240"></canvas>
        </div>
      </section>
    </div>
  </WizardLayout>
</template>

<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref } from 'vue'
import { useRouter } from 'vue-router'
import WizardLayout from '../components/WizardLayout.vue'
import {
  createMeasurementSession,
  playMeasurementSweep,
  submitMeasurementRecording,
} from '../services/backend'
import { measurementPeer } from '../services/webrtc'
import {
  config,
  measurementResults,
  measurementSession,
} from '../stores/tuning'

const router = useRouter()
const currentPoint = ref(1)
const measuring = ref(false)
const phaseText = ref('')
const errorMessage = ref('')
const chartCanvas = ref<HTMLCanvasElement | null>(null)
const captured: number[] = []
let capturedSampleRate = 48000
let disposeAudio: (() => void) | null = null
let captureSequence = 0
let activeCaptureId: number | null = null

const pointNames = [
  '主听音位',
  '前方 30 cm',
  '后方 30 cm',
  '左侧 30 cm',
  '右侧 30 cm',
]
const currentPointName = computed(() => pointNames[currentPoint.value - 1])
const completedCount = computed(() => measurementResults.value.filter(Boolean).length)
const allComplete = computed(() => completedCount.value === pointNames.length)

function selectPoint(point: number) {
  currentPoint.value = point
}

async function measurePoint() {
  errorMessage.value = ''
  measuring.value = true
  captured.length = 0
  try {
    if (!measurementSession.value) {
      measurementSession.value = await createMeasurementSession()
    }
    measurementPeer.send({
      type: 'measurement-point',
      point: currentPoint.value,
      total: pointNames.length,
      name: currentPointName.value,
    })
    const left = await captureChannel(0, '播放左声道扫频')
    const right = await captureChannel(1, '播放右声道扫频')
    const result = {
      ...left,
      magnitude_db: left.magnitude_db.map((value, index) => {
        const linear = (10 ** (value / 20) + 10 ** (right.magnitude_db[index] / 20)) / 2
        return 20 * Math.log10(linear)
      }),
    }
    measurementResults.value[currentPoint.value - 1] = result
    measurementResults.value = [...measurementResults.value]
    const nextIncomplete = measurementResults.value.findIndex((value) => !value)
    if (nextIncomplete >= 0) currentPoint.value = nextIncomplete + 1
    await nextTick()
    if (allComplete.value) drawChart()
  } catch (error) {
    if (activeCaptureId !== null) {
      try { await measurementPeer.stopMeasurement(activeCaptureId) } catch {}
      activeCaptureId = null
    }
    errorMessage.value = error instanceof Error ? error.message : String(error)
  } finally {
    measuring.value = false
  }
}

async function captureChannel(channel: number, label: string) {
  captured.length = 0
  const captureId = ++captureSequence
  activeCaptureId = captureId
  measurementPeer.send({ type: 'start-measurement', captureId })
  phaseText.value = '校准背景噪声'
  await wait(650)
  phaseText.value = label
  await playMeasurementSweep(channel, config.outputDeviceId)
  phaseText.value = '采集房间尾响'
  await wait(850)
  await measurementPeer.stopMeasurement(captureId)
  activeCaptureId = null
  const measurementKey = (currentPoint.value - 1) * 2 + channel + 1
  return submitMeasurementRecording(
    measurementKey,
    capturedSampleRate,
    [...captured],
  )
}

function drawChart() {
  const canvas = chartCanvas.value
  if (!canvas || measurementResults.value.length === 0) return
  const context = canvas.getContext('2d')
  if (!context) return
  const width = canvas.width
  const height = canvas.height
  context.clearRect(0, 0, width, height)
  context.strokeStyle = '#e5e5e7'
  for (let row = 0; row <= 4; row++) {
    const y = 20 + row * (height - 40) / 4
    context.beginPath()
    context.moveTo(42, y)
    context.lineTo(width - 10, y)
    context.stroke()
  }
  const reference = measurementResults.value[0]
  const average = reference.magnitude_db.map((_, index) => {
    const linear = measurementResults.value.reduce(
      (sum, result) => sum + 10 ** (result.magnitude_db[index] / 20),
      0,
    ) / measurementResults.value.length
    return 20 * Math.log10(linear)
  })
  const center = average.reduce((sum, value) => sum + value, 0) / average.length
  context.strokeStyle = '#d70015'
  context.lineWidth = 2
  context.beginPath()
  reference.frequencies_hz.forEach((frequency, index) => {
    const x = 42 + (Math.log10(frequency) - Math.log10(20))
      / (Math.log10(20000) - Math.log10(20)) * (width - 52)
    const y = height / 2 - (average[index] - center) * 3
    if (index === 0) context.moveTo(x, y)
    else context.lineTo(x, y)
  })
  context.stroke()
}

onMounted(() => {
  disposeAudio = measurementPeer.onAudio((frame) => {
    if (!measuring.value) return
    capturedSampleRate = frame.sampleRate
    captured.push(...frame.samples)
  })
  if (allComplete.value) nextTick(drawChart)
})
onUnmounted(() => disposeAudio?.())

const wait = (ms: number) => new Promise((resolve) => window.setTimeout(resolve, ms))
const next = () => router.push('/curve')
const back = () => router.push('/placement')
</script>

<style scoped>
.measure-page { width: 760px; max-width: 100%; display: grid; grid-template-columns: 240px 1fr; gap: 16px; }
.panel { padding: 22px; border: 1px solid #e5e5e7; border-radius: 18px; background: #fff; }
.progress-row { display: flex; justify-content: space-between; align-items: center; margin-bottom: 18px; }
.eyebrow { color: #0066cc; font-size: 12px; font-weight: 600; text-transform: uppercase; letter-spacing: .6px; }
.points { display: flex; flex-direction: column; gap: 8px; }
.point { display: flex; align-items: center; gap: 11px; width: 100%; padding: 10px; border: 1px solid transparent; border-radius: 10px; background: transparent; color: #1d1d1f; text-align: left; cursor: pointer; }
.point > span { display: grid; place-items: center; width: 28px; height: 28px; border-radius: 50%; background: #e8e8ed; font-size: 12px; }
.point strong, .point small { display: block; }
.point small { margin-top: 2px; color: #8e8e93; }
.point.active { border-color: #0066cc; background: #f2f8ff; }
.point.done > span { background: #dff7e5; color: #187a31; }
.work-area { min-height: 390px; display: grid; place-items: center; }
.instruction, .result-area { width: 100%; text-align: center; }
h3 { margin: 9px 0; color: #1d1d1f; font-size: 24px; }
p { color: #6e6e73; line-height: 1.55; }
.activity { display: flex; justify-content: center; gap: 6px; height: 38px; margin: 28px 0 18px; align-items: center; }
.activity span { width: 5px; height: 12px; border-radius: 3px; background: #0066cc; animation: level .8s ease-in-out infinite alternate; }
.activity span:nth-child(2) { animation-delay: .15s; }
.activity span:nth-child(3) { animation-delay: .3s; }
.activity span:nth-child(4) { animation-delay: .45s; }
@keyframes level { to { height: 34px; } }
.error { margin-top: 14px; color: #b42318; }
canvas { width: 100%; height: auto; margin-top: 20px; border-radius: 10px; background: #fafafc; }
@media (max-width: 700px) { .measure-page { grid-template-columns: 1fr; } }
</style>
