<template>
  <WizardLayout
    title="声学测量"
    :current-step="6"
    :total-steps="8"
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
            手机麦克风朝上并保持与耳朵高度一致。点击开始后请保持安静，系统会依次播放
            {{ measurementSession?.channels.length === 6 ? 'L / R / C / LFE / SL / SR 六个声道' : '左右声道' }}扫频。
          </p>
          <SpeakerLayout3D
            v-if="measuring"
            class="measurement-model"
            :layout="layoutId"
            :active-channels="activeChannels"
            compact
          />
          <AudioWaveform
            v-if="measuring"
            class="measurement-waveform"
            title="当前扫频实时输入"
            compact
          />
          <button class="btn btn-primary" :disabled="measuring" @click="measurePoint">
            {{ measuring ? '正在测量…' : measurementResults[currentPoint - 1] ? '重新测量此位置' : '开始测量' }}
          </button>
          <p v-if="errorMessage" class="error" role="alert">{{ errorMessage }}</p>
        </div>

        <div v-else class="result-area">
          <span class="eyebrow">真实测量结果</span>
          <h3>五个位置已完成</h3>
          <p>细线为五个听音位置，亮蓝线为空间平均频响。下一步将基于该数据生成校正。</p>
          <canvas
            ref="chartCanvas"
            width="680"
            height="280"
            role="img"
            aria-label="五个听音位置的频率响应和空间平均曲线"
          ></canvas>
          <div class="result-legend">
            <span><i class="positions"></i>五个位置</span>
            <span><i class="average"></i>空间平均</span>
          </div>
        </div>
      </section>
    </div>
  </WizardLayout>
</template>

<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref } from 'vue'
import { useRouter } from 'vue-router'
import AudioWaveform from '../components/AudioWaveform.vue'
import SpeakerLayout3D from '../components/SpeakerLayout3D.vue'
import WizardLayout from '../components/WizardLayout.vue'
import {
  activeChannelsForSweep,
  channelLayoutForDeviceType,
  layoutForDeviceType,
  type SpeakerChannelId,
} from '../models/speakerLayouts'
import {
  createMeasurementSession,
  playMeasurementSweep,
  submitMeasurementRecording,
  type MeasurementChannel,
  type MeasurementResult,
} from '../services/backend'
import { measurementPeer } from '../services/webrtc'
import {
  config,
  measurementResults,
  measurementSession,
  usbMicrophoneCalibration,
} from '../stores/tuning'

const router = useRouter()
const currentPoint = ref(1)
const measuring = ref(false)
const phaseText = ref('')
const errorMessage = ref('')
const chartCanvas = ref<HTMLCanvasElement | null>(null)
const activeChannels = ref<SpeakerChannelId[]>([])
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
const layoutId = computed(() => layoutForDeviceType(config.deviceType))

function selectPoint(point: number) {
  currentPoint.value = point
}

async function measurePoint() {
  errorMessage.value = ''
  measuring.value = true
  captured.length = 0
  try {
    if (!measurementSession.value) {
      measurementSession.value = await createMeasurementSession(
        channelLayoutForDeviceType(config.deviceType),
        config.connectionMode === 'usb' ? usbMicrophoneCalibration.value : null,
      )
    }
    measurementPeer.send({
      type: 'measurement-point',
      point: currentPoint.value,
      total: pointNames.length,
      name: currentPointName.value,
    })
    const channelResults: Array<{
      channel: MeasurementChannel
      result: MeasurementResult
    }> = []
    for (const [channelIndex, channel] of measurementSession.value.channels.entries()) {
      const result = await captureChannel(
        channel,
        channelIndex,
        `播放${channel.label}扫频`,
      )
      channelResults.push({ channel, result })
    }
    const displayedResults = channelResults.filter(({ channel }) => !channel.is_lfe)
    const reference = (displayedResults[0] ?? channelResults[0]).result
    const result = {
      ...reference,
      magnitude_db: reference.magnitude_db.map((_, index) => {
        const linear = displayedResults.reduce(
          (sum, item) => sum + 10 ** (item.result.magnitude_db[index] / 20),
          0,
        ) / displayedResults.length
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
    activeChannels.value = []
  }
}

async function captureChannel(
  channel: MeasurementChannel,
  channelIndex: number,
  label: string,
) {
  captured.length = 0
  const captureId = ++captureSequence
  activeCaptureId = captureId
  activeChannels.value = activeChannelsForSweep(layoutId.value, channel.output_channel)
  measurementPeer.send({ type: 'start-measurement', captureId })
  phaseText.value = '校准背景噪声'
  await wait(650)
  phaseText.value = label
  await playMeasurementSweep(channel.output_channel, config.outputDeviceId)
  phaseText.value = '采集房间尾响'
  await wait(850)
  await measurementPeer.stopMeasurement(captureId)
  activeCaptureId = null
  const measurementKey = (currentPoint.value - 1)
    * measurementSession.value!.channels.length
    + channelIndex
    + 1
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
  const plot = { left: 52, right: width - 18, top: 22, bottom: height - 42 }
  const background = context.createLinearGradient(0, 0, width, height)
  background.addColorStop(0, '#0b1f2e')
  background.addColorStop(1, '#050d16')
  context.fillStyle = background
  context.fillRect(0, 0, width, height)
  context.font = '10px ui-monospace, SFMono-Regular, Menlo, monospace'
  context.textBaseline = 'middle'

  for (let db = -12; db <= 12; db += 6) {
    const y = plot.top + (12 - db) / 24 * (plot.bottom - plot.top)
    context.strokeStyle = db === 0 ? '#315a70' : '#17364a'
    context.lineWidth = db === 0 ? 1.2 : 1
    context.beginPath()
    context.moveTo(plot.left, y)
    context.lineTo(plot.right, y)
    context.stroke()
    context.fillStyle = '#7fa4b5'
    context.textAlign = 'right'
    context.fillText(`${db > 0 ? '+' : ''}${db}`, plot.left - 8, y)
  }
  for (const frequency of [20, 50, 100, 200, 500, 1000, 2000, 5000, 10000, 20000]) {
    const x = chartX(frequency)
    context.strokeStyle = '#17364a'
    context.lineWidth = 1
    context.beginPath()
    context.moveTo(x, plot.top)
    context.lineTo(x, plot.bottom)
    context.stroke()
    context.fillStyle = '#7fa4b5'
    context.textAlign = frequency === 20 ? 'left' : frequency === 20000 ? 'right' : 'center'
    context.fillText(frequency >= 1000 ? `${frequency / 1000}k` : `${frequency}`, x, plot.bottom + 19)
  }

  const reference = measurementResults.value[0]
  const normalizedResults = measurementResults.value.map((result) => {
    const mid = result.magnitude_db.filter((_, index) => {
      const frequency = result.frequencies_hz[index]
      return frequency >= 300 && frequency <= 1000
    })
    const level = mid.reduce((sum, value) => sum + value, 0) / Math.max(1, mid.length)
    return result.magnitude_db.map((value) => value - level)
  })
  normalizedResults.forEach((values, resultIndex) => {
    drawResultLine(values, `hsla(${194 + resultIndex * 8}, 62%, 66%, .28)`, 1)
  })
  const average = reference.magnitude_db.map((_, index) => {
    const linear = measurementResults.value.reduce(
      (sum, result) => sum + 10 ** (result.magnitude_db[index] / 20),
      0,
    ) / measurementResults.value.length
    return 20 * Math.log10(linear)
  })
  const averageMid = average.filter((_, index) => {
    const frequency = reference.frequencies_hz[index]
    return frequency >= 300 && frequency <= 1000
  })
  const center = averageMid.reduce((sum, value) => sum + value, 0)
    / Math.max(1, averageMid.length)
  context.save()
  context.shadowColor = 'rgba(45, 212, 255, .72)'
  context.shadowBlur = 12
  drawResultLine(average.map((value) => value - center), '#2dd4ff', 2.8)
  context.restore()

  function chartX(frequency: number) {
    return plot.left + (Math.log10(frequency) - Math.log10(20))
      / (Math.log10(20000) - Math.log10(20)) * (plot.right - plot.left)
  }

  function drawResultLine(values: number[], color: string, lineWidth: number) {
    context!.beginPath()
    context!.strokeStyle = color
    context!.lineWidth = lineWidth
    reference.frequencies_hz.forEach((frequency, index) => {
      const x = chartX(frequency)
      const value = Math.max(-12, Math.min(12, values[index]))
      const y = plot.top + (12 - value) / 24 * (plot.bottom - plot.top)
      if (index === 0) context!.moveTo(x, y)
      else context!.lineTo(x, y)
    })
    context!.stroke()
  }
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
.measurement-waveform { margin: 18px 0; }
.measurement-model { margin: 18px 0 12px; }
.error { margin-top: 14px; color: #b42318; }
canvas { width: 100%; height: auto; margin-top: 20px; border-radius: 10px; background: #071521; }
.result-legend { display: flex; justify-content: center; gap: 20px; margin-top: 10px; color: #6e6e73; font-size: 10px; }
.result-legend i { display: inline-block; width: 18px; height: 3px; margin-right: 6px; vertical-align: middle; }
.result-legend .positions { background: rgba(45, 170, 210, .45); }
.result-legend .average { background: #2dd4ff; box-shadow: 0 0 8px rgba(45, 212, 255, .5); }
@media (max-width: 700px) { .measure-page { grid-template-columns: 1fr; } }
</style>
