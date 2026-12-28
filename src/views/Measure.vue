<template>
  <WizardLayout
    title="声学测量"
    :current-step="measurementStep(config.deviceType, config.listeningMode)"
    :total-steps="wizardTotalSteps(config.deviceType, config.listeningMode)"
    :can-proceed="allComplete"
    next-text="选择目标曲线"
    @next="next"
    @back="back"
  >
    <div class="measure-page">
      <section v-if="rawRecordingDirectory" class="recovery-banner">
        <div>
          <span class="eyebrow">自动恢复已开启</span>
          <strong>原始录音自动保存为 Float32 WAV</strong>
          <small>{{ rawRecordingDirectory }}</small>
        </div>
        <span v-if="failedMeasurements.length" class="failure-count">
          {{ failedMeasurements.length }} 个声道待单独重测
        </span>
      </section>

      <section
        v-if="hasMeasuredResponse"
        class="panel measurement-feedback"
        :class="{ complete: allComplete }"
      >
        <div class="feedback-heading">
          <div>
            <span class="eyebrow">{{ allComplete ? '空间测量总结' : '实时测量反馈' }}</span>
            <h3>
              {{
                wholeRoom
                  ? '全屋空间响应已生成'
                  : allComplete
                    ? `${measurementPoints.length} 个三维位置已汇总`
                    : `${completedCount} 条位置曲线已加入`
              }}
            </h3>
          </div>
          <div class="feedback-count" aria-live="polite">
            <strong>{{ completedCount }}</strong>
            <span>/ {{ totalMeasurements }} {{ wholeRoom ? '声道' : '位置' }}</span>
          </div>
        </div>
        <p class="feedback-copy">
          {{
            allComplete
              ? wholeRoom
                ? '全屋空间平均已生成，可继续设置目标曲线。'
                : '可继续设置目标曲线。'
              : latestCompletedPoint === null
                ? '已载入历史测量结果，继续测量会叠加新曲线。'
                : `${measurementPoints[latestCompletedPoint]?.label ?? '当前位置'}已完成，新曲线和空间平均已更新。`
          }}
        </p>
        <canvas
          ref="chartCanvas"
          width="720"
          height="276"
          role="img"
          :aria-label="chartAriaLabel"
        ></canvas>
        <div class="result-legend">
          <span
            v-for="entry in completedPointResults"
            :key="entry.point.id"
            :class="{ latest: entry.index === latestCompletedPoint }"
          >
            <i :style="{ background: pointColor(entry.index) }"></i>{{ entry.point.label }}
          </span>
          <span class="average-label">
            <i class="average"></i>{{ wholeRoom ? '全屋空间平均' : '加权空间平均' }}
          </span>
        </div>
      </section>

      <section class="panel">
        <div class="progress-row">
          <span class="eyebrow">测量进度</span>
          <strong>{{ completedCount }} / {{ totalMeasurements }}</strong>
        </div>
        <div
          class="progress-track"
          role="progressbar"
          aria-label="测量进度"
          aria-valuemin="0"
          :aria-valuemax="totalMeasurements"
          :aria-valuenow="completedCount"
        >
          <span :style="{ width: `${progressPercent}%` }"></span>
        </div>
        <div v-if="!wholeRoom" class="points">
          <button
            v-for="(point, index) in measurementPoints"
            :key="point.id"
            class="point"
            :class="{
              active: currentPoint === index + 1,
              done: measurementResults[index],
              failed: pointFailures(index + 1).length,
            }"
            :disabled="measuring"
            @click="selectPoint(index + 1)"
          >
            <span>{{ index + 1 }}</span>
            <div>
              <strong>{{ point.label }}</strong>
              <small>{{ pointOffsetLabel(point) }} · {{ pointStatus(index + 1) }}</small>
            </div>
          </button>
        </div>
        <div v-else class="points">
          <button
            v-for="(channel, index) in roomChannels"
            :key="channel.label"
            class="point"
            :class="{
              active: currentRoomChannel === index,
              done: roomScanResults[index],
              failed: roomFailure(index),
            }"
            :disabled="measuring"
            @click="selectRoomChannel(index)"
          >
            <span>{{ index + 1 }}</span>
            <div>
              <strong>{{ channel.label }}</strong>
              <small>
                {{ roomFailure(index) ? '扫描失败，待单独重测' : roomScanResults[index] ? '已完成空间扫描' : '待扫描' }}
              </small>
            </div>
          </button>
        </div>
      </section>

      <section class="panel work-area">
        <div v-if="!allComplete && !wholeRoom" class="instruction">
          <span class="eyebrow">{{ currentPointName }}</span>
          <h3>{{ measuring ? phaseText : '把手机移动到该位置' }}</h3>
          <p>
            麦克风朝上并保持姿态一致，点击开始后保持安静。系统会依次播放
            {{ channelSequenceDescription }}扫频。
          </p>
          <p class="position-hint">{{ currentPointHint }}</p>
          <AudioWaveform
            v-if="measuring"
            class="measurement-waveform"
            title="当前扫频实时输入"
            compact
          />
          <div v-if="currentPointFailures.length" class="failed-channel-list">
            <button
              v-for="failure in currentPointFailures"
              :key="failure.measurement_key"
              type="button"
              :disabled="measuring"
              @click="retryFailedMeasurement(failure)"
            >
              <span>{{ failure.channel_label }}</span>
              <small>{{ failure.error }}</small>
              <strong>只重测此声道</strong>
            </button>
          </div>
          <button class="btn btn-primary" :disabled="measuring" @click="measurePoint">
            {{
              measuring
                ? '正在测量…'
                : currentPointFailures.length
                  ? '重测失败和缺失声道'
                  : measurementResults[currentPoint - 1]
                    ? '重新测量此位置'
                    : '开始测量'
            }}
          </button>
          <p v-if="nextPointNotice" class="next-point-notice" aria-live="polite">
            {{ nextPointNotice }}
          </p>
          <p v-if="errorMessage" class="error" role="alert">{{ errorMessage }}</p>
        </div>

        <div v-else-if="!allComplete" class="instruction">
          <span class="eyebrow">全屋覆盖 · {{ currentRoomChannelLabel }}</span>
          <h3>{{ measuring ? phaseText : '拿起手机，准备缓慢走遍常用区域' }}</h3>
          <p>播放时不要靠近音箱、遮挡麦克风或调整音量。</p>
          <div class="scan-guidance">
            <span><strong>12 秒</strong>每个声道</span>
            <span><strong>头部 ↕ 腰部</strong>缓慢移动</span>
            <span><strong>全屋常用区</strong>空间平均</span>
          </div>
          <AudioWaveform
            v-if="measuring"
            class="measurement-waveform"
            title="移动麦克风实时输入"
            compact
          />
          <div v-if="currentRoomFailure" class="failed-channel-list">
            <button
              type="button"
              :disabled="measuring"
              @click="retryFailedMeasurement(currentRoomFailure)"
            >
              <span>{{ currentRoomFailure.channel_label }}</span>
              <small>{{ currentRoomFailure.error }}</small>
              <strong>只重测此声道</strong>
            </button>
          </div>
          <button class="btn btn-primary" :disabled="measuring" @click="measureWholeRoomChannel">
            {{ measuring ? '正在扫描房间…' : roomScanResults[currentRoomChannel] ? '重新扫描此声道' : '开始扫描此声道' }}
          </button>
          <p v-if="errorMessage" class="error" role="alert">{{ errorMessage }}</p>
        </div>

        <div v-else class="result-area">
          <h3>{{ wholeRoom ? '全屋覆盖扫描已完成' : '定点测量完成' }}</h3>
          <p>
            {{
              wholeRoom
                ? '所有声道已完成空间扫描。'
                : `已完成 ${measurementPoints.length} 个位置、共 ${measurementPoints.length * roomChannels.length} 次逐声道扫频。`
            }}
          </p>
        </div>
      </section>
    </div>
  </WizardLayout>
</template>

<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref } from 'vue'
import { useRouter } from 'vue-router'
import AudioWaveform from '../components/AudioWaveform.vue'
import { useSpeakerScene } from '../stores/speakerScene'
import WizardLayout from '../components/WizardLayout.vue'
import {
  activeChannelsForSweep,
  channelLayoutForDeviceType,
  layoutForDeviceType,
  type SpeakerChannelId,
} from '../models/speakerLayouts'
import type { MeasurementMarker } from '../models/measurementMarkers'
import {
  measurementStep,
  routeBeforeMeasurement,
  usesSubwooferSetup,
  wizardTotalSteps,
} from '../models/workflow'
import {
  createMeasurementSession,
  markMeasurementFailed,
  playMeasurementSweep,
  playRoomScanSignal,
  submitMeasurementRecording,
  submitRoomScanRecording,
  type FailedMeasurementInfo,
  type MeasurementChannel,
  type MeasurementPoint,
} from '../services/backend'
import { measurementPeer } from '../services/webrtc'
import {
  config,
  currentMeasurementContext,
  failedMeasurements,
  measurementRecordResults,
  measurementResults,
  measurementSession,
  rawRecordingDirectory,
  restoreMeasurementSession,
  roomScanResults,
  setMeasurementSession,
  updateMeasurementRecord,
  usbMicrophoneCalibration,
} from '../stores/tuning'

const router = useRouter()
const currentPoint = ref(1)
const currentRoomChannel = ref(0)
const measuring = ref(false)
const phaseText = ref('')
const errorMessage = ref('')
const nextPointNotice = ref('')
const chartCanvas = ref<HTMLCanvasElement | null>(null)
const latestCompletedPoint = ref<number | null>(null)
const activeChannels = ref<SpeakerChannelId[]>([])
const captured: number[] = []
let capturedSampleRate = 48000
let disposeAudio: (() => void) | null = null
let disposeStatus: (() => void) | null = null
let disposeRemoteAction: (() => void) | null = null
let captureSequence = 0
let activeCaptureId: number | null = null
let forcedRetryChannelIndex: number | null = null

const fallbackMeasurementPoints: MeasurementPoint[] = [
  { id: 'center', label: '主听音位', offset_cm: [0, 0, 0], weight: 0.30 },
  { id: 'front', label: '前方 30 cm', offset_cm: [0, 30, 0], weight: 0.11666667 },
  { id: 'back', label: '后方 30 cm', offset_cm: [0, -30, 0], weight: 0.11666667 },
  { id: 'left', label: '左侧 30 cm', offset_cm: [-30, 0, 0], weight: 0.11666667 },
  { id: 'right', label: '右侧 30 cm', offset_cm: [30, 0, 0], weight: 0.11666667 },
  { id: 'above', label: '上方 15 cm', offset_cm: [0, 0, 15], weight: 0.11666667 },
  { id: 'below', label: '下方 15 cm', offset_cm: [0, 0, -15], weight: 0.11666667 },
]
const wholeRoom = computed(() => config.listeningMode === 'whole-room')
const measurementPoints = computed(() => (
  measurementSession.value?.measurement_points.length
    ? measurementSession.value.measurement_points
    : fallbackMeasurementPoints
))
const currentMeasurementPoint = computed(
  () => measurementPoints.value[currentPoint.value - 1] ?? measurementPoints.value[0],
)
const currentPointName = computed(() => currentMeasurementPoint.value?.label ?? '当前位置')
const currentPointHint = computed(() => placementHint(currentMeasurementPoint.value))
const roomChannels = computed(() => (
  measurementSession.value?.channels
  ?? (config.deviceType === '5.1'
    ? [
        { label: '左前置音箱', output_channel: 0 },
        { label: '右前置音箱', output_channel: 1 },
        { label: '中置音箱', output_channel: 2 },
        { label: '低频效果声道', output_channel: 3 },
        { label: '左环绕音箱', output_channel: 4 },
        { label: '右环绕音箱', output_channel: 5 },
      ]
    : config.deviceType === '4.0'
      ? [
          { label: '左前置音箱', output_channel: 0 },
          { label: '右前置音箱', output_channel: 1 },
          { label: '左后环绕音箱', output_channel: 2 },
          { label: '右后环绕音箱', output_channel: 3 },
        ]
    : [
        { label: '左声道', output_channel: 0 },
        { label: '右声道', output_channel: 1 },
      ])
))
const channelSequenceDescription = computed(() => {
  const channels = measurementSession.value?.channels ?? roomChannels.value
  return `${channels.map((channel) => channel.label).join(' / ')} ${channels.length} 个离散声道`
})
const currentRoomChannelLabel = computed(
  () => roomChannels.value[currentRoomChannel.value]?.label ?? '当前声道',
)
const totalMeasurements = computed(() => (
  wholeRoom.value ? roomChannels.value.length : measurementPoints.value.length
))
const completedCount = computed(() => (
  wholeRoom.value
    ? roomScanResults.value.filter(Boolean).length
    : measurementResults.value.filter(Boolean).length
))
const progressPercent = computed(() => (
  Math.min(100, completedCount.value / Math.max(1, totalMeasurements.value) * 100)
))
const allComplete = computed(() => (
  completedCount.value === totalMeasurements.value
  && failedMeasurements.value.length === 0
))
const completedPointResults = computed(() => (
  wholeRoom.value
    ? []
    : measurementPoints.value.flatMap((point, index) => {
        const result = measurementResults.value[index]
        return result ? [{ point, index, result }] : []
      })
))
const hasMeasuredResponse = computed(() => (
  wholeRoom.value
    ? allComplete.value && measurementResults.value.some(Boolean)
    : completedPointResults.value.length > 0
))
const measurementMarkers = computed<MeasurementMarker[]>(() => {
  if (wholeRoom.value) return []
  return measurementPoints.value.map((point, index): MeasurementMarker => {
    const pointNumber = index + 1
    const failures = pointFailures(pointNumber)
    const active = !allComplete.value && currentPoint.value === pointNumber
    const completed = Boolean(measurementResults.value[index])
    const status = failures.length
      ? 'failed' as const
      : active
        ? 'current' as const
        : completed
          ? 'complete' as const
          : 'pending' as const
    return {
      id: point.id,
      index: pointNumber,
      label: point.label,
      offsetCm: [point.offset_cm[0], point.offset_cm[1], point.offset_cm[2]],
      status,
      active,
      completed,
      failedChannels: failures.length,
    }
  })
})
const chartAriaLabel = computed(() => (
  wholeRoom.value
    ? '全屋移动麦克风空间平均频率响应'
    : `${completedPointResults.value.map(({ point }) => point.label).join('、')}的频率响应，以及当前加权空间平均曲线`
))
const layoutId = computed(() => layoutForDeviceType(config.deviceType))
const currentPointFailures = computed(() => pointFailures(currentPoint.value))
const currentRoomFailure = computed(
  () => failedMeasurements.value.find(
    (failure) => failure.point_index === null
      && failure.channel_index === currentRoomChannel.value,
  ) ?? null,
)

function placementHint(point?: MeasurementPoint) {
  if (!point) return '手机位于日常听音时的耳朵高度，麦克风朝上。'
  const [x, y, z] = point.offset_cm
  if (x === 0 && y === 0 && z === 0) {
    return '手机位于日常听音时的耳朵高度，麦克风朝上。'
  }
  if (z > 0) return `从主听音位垂直抬高 ${z} cm，保持前后位置不变。`
  if (z < 0) return `从主听音位垂直降低 ${Math.abs(z)} cm，保持前后位置不变。`
  if (y > 0) return `从主听音位向前（朝音箱）移动 ${y} cm，保持耳朵高度。`
  if (y < 0) return `从主听音位向后移动 ${Math.abs(y)} cm，保持耳朵高度。`
  if (x > 0) return `从主听音位向右移动 ${x} cm，保持耳朵高度。`
  return `从主听音位向左移动 ${Math.abs(x)} cm，保持耳朵高度。`
}

function pointOffsetLabel(point: MeasurementPoint) {
  const [x, y, z] = point.offset_cm
  if (x === 0 && y === 0 && z === 0) return '基准位置'
  if (z !== 0) return `垂直 ${z > 0 ? '+' : ''}${z} cm`
  return `水平 ${Math.max(Math.abs(x), Math.abs(y))} cm`
}

function pointColor(index: number, alpha = 1) {
  const hues = [198, 224, 258, 292, 164, 42, 14]
  return `hsla(${hues[index % hues.length]}, 76%, 70%, ${alpha})`
}

function pointFailures(point: number) {
  return failedMeasurements.value.filter((failure) => failure.point_index === point)
}

function roomFailure(channelIndex: number) {
  return failedMeasurements.value.some(
    (failure) => failure.point_index === null && failure.channel_index === channelIndex,
  )
}

function pointStatus(point: number) {
  const failures = pointFailures(point)
  if (failures.length) return `${failures.length} 个声道待重测`
  return measurementResults.value[point - 1] ? '已完成' : '待测量'
}

function selectPoint(point: number) {
  currentPoint.value = point
  publishMobileWorkflow()
}

function selectRoomChannel(index: number) {
  currentRoomChannel.value = index
  publishMobileWorkflow()
}

async function measurePoint() {
  const measuredPointIndex = currentPoint.value - 1
  errorMessage.value = ''
  nextPointNotice.value = ''
  measuring.value = true
  captured.length = 0
  publishMobileWorkflow()
  try {
    if (!measurementSession.value) {
      setMeasurementSession(await createMeasurementSession(
        channelLayoutForDeviceType(config.deviceType),
        config.listeningMode,
        currentMeasurementContext(),
        config.connectionMode === 'usb' ? usbMicrophoneCalibration.value : null,
      ))
    }
    const session = measurementSession.value
    if (!session) throw new Error('测量会话创建失败')
    measurementPeer.send({
      type: 'measurement-point',
      point: currentPoint.value,
      total: measurementPoints.value.length,
      name: currentPointName.value,
    })
    const channels = session.channels
    const keys = channels.map((_, channelIndex) => measurementKey(
      currentPoint.value,
      channelIndex,
      channels.length,
    ))
    const failedKeys = new Set(
      currentPointFailures.value.map((failure) => failure.measurement_key),
    )
    const pointWasComplete = keys.every(
      (key) => measurementRecordResults.value[key] && !failedKeys.has(key),
    )
    const targetChannelIndices = forcedRetryChannelIndex !== null
      ? [forcedRetryChannelIndex]
      : pointWasComplete
        ? channels.map((_, index) => index)
        : channels
            .map((_, index) => index)
            .filter((index) => {
              const key = keys[index]
              return !measurementRecordResults.value[key] || failedKeys.has(key)
            })
    forcedRetryChannelIndex = null
    const failures: string[] = []
    for (const channelIndex of targetChannelIndices) {
      const channel = channels[channelIndex]
      const key = keys[channelIndex]
      try {
        const result = await captureChannel(
          channel,
          key,
          `播放${channel.label}扫频`,
        )
        updateMeasurementRecord(key, result)
      } catch (error) {
        if (activeCaptureId !== null) {
          try { await measurementPeer.stopMeasurement(activeCaptureId) } catch {}
          activeCaptureId = null
        }
        const message = error instanceof Error ? error.message : String(error)
        await markMeasurementFailed(key, false, message)
        failures.push(`${channel.label}：${message}`)
      }
    }
    if (failures.length) {
      await restoreMeasurementSession()
      errorMessage.value = `以下声道未完成，可单独重测：${failures.join('；')}`
    } else if (measurementResults.value[measuredPointIndex]) {
      latestCompletedPoint.value = measuredPointIndex
    }
    const nextIncomplete = measurementPoints.value.findIndex(
      (_, index) => !measurementResults.value[index] || pointFailures(index + 1).length > 0,
    )
    if (!failures.length && nextIncomplete >= 0) {
      currentPoint.value = nextIncomplete + 1
      nextPointNotice.value = `当前位置完成，下一步：${measurementPoints.value[nextIncomplete].label}`
    }
    await nextTick()
    if (hasMeasuredResponse.value) drawChart()
  } catch (error) {
    if (activeCaptureId !== null) {
      try { await measurementPeer.stopMeasurement(activeCaptureId) } catch {}
      activeCaptureId = null
    }
    errorMessage.value = error instanceof Error ? error.message : String(error)
  } finally {
    measuring.value = false
    activeChannels.value = []
    publishMobileWorkflow()
  }
}

async function measureWholeRoomChannel() {
  errorMessage.value = ''
  measuring.value = true
  captured.length = 0
  publishMobileWorkflow()
  let attemptedKey: number | null = null
  try {
    if (!measurementSession.value) {
      setMeasurementSession(await createMeasurementSession(
        channelLayoutForDeviceType(config.deviceType),
        config.listeningMode,
        currentMeasurementContext(),
        config.connectionMode === 'usb' ? usbMicrophoneCalibration.value : null,
      ))
    }
    const session = measurementSession.value
    if (!session) throw new Error('测量会话创建失败')
    const channel = session.channels[currentRoomChannel.value]
    if (!channel) throw new Error('找不到要扫描的输出声道')
    attemptedKey = currentRoomChannel.value + 1
    const captureId = ++captureSequence
    activeCaptureId = captureId
    activeChannels.value = activeChannelsForSweep(layoutId.value, channel.output_channel)
    measurementPeer.send({
      type: 'measurement-point',
      point: currentRoomChannel.value + 1,
      total: session.channels.length,
      name: `全屋扫描 · ${channel.label}`,
    })
    measurementPeer.send({ type: 'start-measurement', captureId })
    setPhase(`播放${channel.label}粉红噪声 · 请缓慢走动`)
    await playRoomScanSignal(channel.output_channel, 12, config.outputDeviceId)
    await measurementPeer.stopMeasurement(captureId)
    activeCaptureId = null
    setPhase(`${channel.label}录音已结束 · 正在汇总空间频谱`)
    const result = await submitRoomScanRecording(
      currentRoomChannel.value,
      capturedSampleRate,
      [...captured],
    )
    updateMeasurementRecord(attemptedKey, result)
    const nextIncomplete = session.channels.findIndex(
      (_, index) => !roomScanResults.value[index],
    )
    if (nextIncomplete >= 0) {
      currentRoomChannel.value = nextIncomplete
    } else {
      await nextTick()
      drawChart()
    }
  } catch (error) {
    if (activeCaptureId !== null) {
      try { await measurementPeer.stopMeasurement(activeCaptureId) } catch {}
      activeCaptureId = null
    }
    const message = error instanceof Error ? error.message : String(error)
    if (attemptedKey !== null) {
      await markMeasurementFailed(attemptedKey, true, message)
      await restoreMeasurementSession()
    }
    errorMessage.value = message
  } finally {
    measuring.value = false
    activeChannels.value = []
    publishMobileWorkflow()
  }
}

async function captureChannel(
  channel: MeasurementChannel,
  key: number,
  label: string,
) {
  captured.length = 0
  const captureId = ++captureSequence
  activeCaptureId = captureId
  activeChannels.value = activeChannelsForSweep(layoutId.value, channel.output_channel)
  measurementPeer.send({ type: 'start-measurement', captureId })
  setPhase('校准背景噪声')
  await wait(650)
  setPhase(label)
  await playMeasurementSweep(channel.output_channel, config.outputDeviceId)
  setPhase('采集房间尾响')
  await wait(850)
  await measurementPeer.stopMeasurement(captureId)
  activeCaptureId = null
  setPhase(`${channel.label}录音已结束 · 正在分析频响`)
  if (!captured.length) throw new Error('没有收到手机 PCM，请检查实时波形')
  return submitMeasurementRecording(
    key,
    capturedSampleRate,
    [...captured],
  )
}

function measurementKey(point: number, channelIndex: number, channelCount: number) {
  return (point - 1) * channelCount + channelIndex + 1
}

function retryFailedMeasurement(failure: FailedMeasurementInfo) {
  if (failure.point_index === null) {
    currentRoomChannel.value = failure.channel_index
    void measureWholeRoomChannel()
    return
  }
  currentPoint.value = failure.point_index
  forcedRetryChannelIndex = failure.channel_index
  void measurePoint()
}

function drawChart() {
  const canvas = chartCanvas.value
  if (!canvas) return
  const chartEntries = wholeRoom.value
    ? measurementResults.value.flatMap((result, index) => (
        result ? [{ result, index, weight: 1 }] : []
      ))
    : completedPointResults.value.map(({ result, index, point }) => ({
        result,
        index,
        weight: point.weight,
      }))
  if (!chartEntries.length) return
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

  const reference = chartEntries[0].result
  const normalizedResults = chartEntries.map((entry) => {
    const result = entry.result
    const mid = result.magnitude_db.filter((_, index) => {
      const frequency = result.frequencies_hz[index]
      return frequency >= 300 && frequency <= 1000
    })
    const level = mid.reduce((sum, value) => sum + value, 0) / Math.max(1, mid.length)
    return {
      ...entry,
      values: result.magnitude_db.map((value) => value - level),
    }
  })
  normalizedResults.forEach(({ values, index }) => {
    const latest = index === latestCompletedPoint.value
    context.save()
    if (latest) {
      context.shadowColor = pointColor(index, 0.72)
      context.shadowBlur = 8
    }
    drawResultLine(values, pointColor(index, latest ? 0.94 : 0.42), latest ? 1.9 : 1.1)
    context.restore()
  })
  const weightSum = chartEntries.reduce((sum, entry) => sum + entry.weight, 0)
  const average = reference.magnitude_db.map((_, index) => {
    const linear = chartEntries.reduce(
      (sum, entry) => sum + 10 ** (entry.result.magnitude_db[index] / 20) * entry.weight,
      0,
    ) / Math.max(weightSum, 1e-6)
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

function setPhase(value: string) {
  phaseText.value = value
  publishMobileWorkflow()
}

function publishMobileWorkflow() {
  const complete = allComplete.value
  const title = complete
    ? wholeRoom.value
      ? '全屋覆盖扫描已完成'
      : `${measurementPoints.value.length} 个三维位置测量已完成`
    : measuring.value
      ? phaseText.value || '正在开始测量'
      : wholeRoom.value
        ? `准备扫描${currentRoomChannelLabel.value}`
        : `准备测量${currentPointName.value}`
  measurementPeer.publishWorkflow({
    stage: complete ? 'complete' : 'measurement',
    eyebrow: wholeRoom.value ? '全屋移动测量' : '固定听音位测量',
    title,
    instruction: complete
      ? '测量数据已经回传电脑，可以进入目标曲线与校正设置。'
      : wholeRoom.value
        ? '从头部到腰部平稳移动手机，覆盖房间常用聆听区域。'
        : '开始后逐声道播放扫频。保持手机静止、房间安静。',
    placementHint: wholeRoom.value
      ? '不要靠近音箱、遮挡麦克风或调整音量。'
      : currentPointHint.value,
    levelMode: 'signal',
    busy: measuring.value,
    progress: {
      current: completedCount.value,
      total: totalMeasurements.value,
      label: wholeRoom.value ? '已完成声道' : '已完成位置',
    },
    actions: [
      {
        id: 'primary',
        label: wholeRoom.value
          ? roomScanResults.value[currentRoomChannel.value] ? '重新扫描此声道' : '开始扫描此声道'
          : measurementResults.value[currentPoint.value - 1] ? '重新测量此位置' : '开始测量此位置',
        enabled: !measuring.value && !complete,
      },
      {
        id: 'next',
        label: '进入目标曲线设置',
        enabled: !measuring.value && complete,
      },
      {
        id: 'back',
        label: wholeRoom.value && usesSubwooferSetup(config.deviceType)
          ? '返回低音炮调节'
          : wholeRoom.value
            ? '返回音量测试'
            : '返回距离补偿',
        enabled: !measuring.value,
        kind: 'secondary',
      },
    ],
  })
}

onMounted(() => {
  disposeAudio = measurementPeer.onAudio((frame) => {
    if (!measuring.value) return
    capturedSampleRate = frame.sampleRate
    captured.push(...frame.samples)
  })
  disposeRemoteAction = measurementPeer.onRemoteAction((action) => {
    if (action === 'primary' && !measuring.value && !allComplete.value) {
      if (wholeRoom.value) void measureWholeRoomChannel()
      else void measurePoint()
    }
    if (action === 'next' && !measuring.value && allComplete.value) next()
    if (action === 'back' && !measuring.value) back()
  })
  disposeStatus = measurementPeer.onStatus((status) => {
    if (status.connected) publishMobileWorkflow()
  })
  if (hasMeasuredResponse.value) nextTick(drawChart)
})
onUnmounted(() => {
  if (activeCaptureId !== null) {
    void measurementPeer.stopMeasurement(activeCaptureId).catch(() => {})
  }
  disposeAudio?.()
  disposeStatus?.()
  disposeRemoteAction?.()
})

const wait = (ms: number) => new Promise((resolve) => window.setTimeout(resolve, ms))
const next = () => router.push('/curve')
const back = () => router.push(routeBeforeMeasurement(
  config.deviceType,
  config.listeningMode,
))
useSpeakerScene(() => ({
  layout: layoutId.value,
  activeChannels: measuring.value ? activeChannels.value : [],
  measurementMarkers: allComplete.value ? [] : measurementMarkers.value,
}))
</script>

<style scoped>
.measure-page {
  --m-accent: var(--metro-accent, #0078d4);
  --m-text: var(--metro-text, #1a1a1a);
  --m-muted: var(--metro-muted, #5d5d5d);
  --m-surface: var(--metro-surface, #ffffff);
  --m-subtle: var(--metro-subtle, #f0f2f4);
  --m-border: var(--metro-border, #d2d2d7);
  --m-success: var(--metro-success, #107c10);
  --m-warning: var(--metro-warning, #8a4b08);
  --m-error: var(--metro-error, #c42b1c);
  width: 100%;
  max-width: 760px;
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: 10px;
  color: var(--m-text);
  font-family: "Segoe UI Variable Text", "Segoe UI", "Microsoft YaHei UI", -apple-system, BlinkMacSystemFont, sans-serif;
}
.recovery-banner {
  grid-column: 1 / -1;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 11px 13px;
  border: 1px solid #b7dfc0;
  border-left: 4px solid var(--m-success);
  border-radius: 2px;
  background: #f3faf5;
}
.recovery-banner strong, .recovery-banner small { display: block; }
.recovery-banner strong { margin-top: 3px; color: var(--m-text); font-size: 12px; font-weight: 600; }
.recovery-banner small { max-width: 560px; margin-top: 2px; overflow: hidden; color: var(--m-muted); font-size: 9px; text-overflow: ellipsis; white-space: nowrap; }
.failure-count { flex: none; padding: 3px 6px; border-left: 3px solid var(--m-warning); background: #fff6e8; color: var(--m-warning); font-size: 10px; font-weight: 700; }
.panel {
  min-width: 0;
  padding: 15px 16px;
  border: 1px solid var(--m-border);
  border-radius: 2px;
  background: var(--m-surface);
}
.measurement-feedback {
  grid-column: 1 / -1;
  border-top: 4px solid var(--m-accent);
  background: var(--m-surface);
}
.measurement-feedback.complete { border-top-color: var(--m-success); }
.feedback-heading { display: flex; align-items: flex-start; justify-content: space-between; gap: 12px; }
.feedback-heading h3 { margin: 5px 0 0; color: var(--m-text); font-size: 18px; font-weight: 400; line-height: 1.3; letter-spacing: 0; }
.feedback-count { display: flex; align-items: baseline; gap: 4px; flex: none; color: var(--m-muted); font-variant-numeric: tabular-nums; }
.feedback-count strong { color: var(--m-accent); font-size: 26px; font-weight: 700; line-height: 1; }
.feedback-count span { font-size: 10px; }
.feedback-copy { margin: 7px 0 0; color: var(--m-muted); font-size: 11px; line-height: 1.55; }
.progress-row { display: flex; justify-content: space-between; align-items: baseline; margin-bottom: 7px; }
.progress-row strong { color: var(--m-text); font-size: 12px; font-variant-numeric: tabular-nums; }
.progress-track { height: 4px; margin-bottom: 14px; overflow: hidden; background: var(--m-subtle); }
.progress-track span { display: block; height: 100%; background: var(--m-accent); transition: width .2s ease; }
.eyebrow { color: var(--m-accent); font-size: 10px; font-weight: 700; letter-spacing: .12em; text-transform: uppercase; }
.points { display: flex; flex-direction: column; gap: 6px; }
.point {
  display: flex;
  align-items: center;
  gap: 10px;
  width: 100%;
  min-width: 0;
  padding: 8px 10px;
  border: 1px solid transparent;
  border-left: 3px solid transparent;
  border-radius: 2px;
  background: var(--m-subtle);
  color: var(--m-text);
  text-align: left;
  cursor: pointer;
  transition: background-color .16s ease, border-color .16s ease;
}
.point:hover:not(:disabled) { background: #edf4fa; }
.point:focus-visible { outline: 2px solid var(--m-accent); outline-offset: -2px; }
.point:disabled { cursor: default; opacity: .68; }
.point > span { flex: none; display: grid; place-items: center; width: 27px; height: 27px; border-radius: 2px; background: #d8e1e7; color: #28414f; font-size: 12px; font-weight: 700; font-variant-numeric: tabular-nums; }
.point strong, .point small { display: block; }
.point strong { overflow: hidden; font-size: 12px; font-weight: 600; text-overflow: ellipsis; white-space: nowrap; }
.point small { margin-top: 2px; overflow: hidden; color: #66737c; font-size: 10px; text-overflow: ellipsis; white-space: nowrap; }
.point.active { border-color: var(--m-accent); border-left-color: var(--m-accent); background: #e5f1fb; }
.point.active > span { background: var(--m-accent); color: #fff; }
.point.done:not(.active):not(.failed) { border-left-color: #78b985; background: #f1f8f2; }
.point.done > span { background: #d9efdd; color: #0b5a1a; }
.point.failed,
.point.failed.active { border-color: #e0b6b0; border-left-color: var(--m-error); background: #fff3f1; }
.point.failed > span,
.point.failed.active > span { background: #fbdcd8; color: var(--m-error); }
.work-area { grid-row: 1; min-height: 0; padding: 18px 16px; display: grid; place-items: center; border-top: 4px solid var(--m-accent); }
.instruction, .result-area { width: 100%; text-align: center; }
.instruction h3, .result-area h3 { margin: 7px 0; color: var(--m-text); font-size: 22px; font-weight: 350; line-height: 1.25; letter-spacing: 0; }
.instruction p, .result-area p { color: var(--m-muted); font-size: 12px; line-height: 1.55; }
.instruction > p { margin: 7px 0; }
.position-hint { margin: 10px 0 0; padding: 8px 10px; border-left: 3px solid var(--m-accent); border-radius: 0; background: #eff5fa; color: #294655; font-size: 11px; text-align: left; }
.instruction .btn-primary { width: 100%; max-width: 230px; margin-top: 12px; }
.measurement-waveform { margin: 14px 0; }
.failed-channel-list { display: grid; gap: 5px; margin: 10px 0; }
.failed-channel-list button { display: grid; grid-template-columns: minmax(90px, auto) 1fr auto; gap: 8px; align-items: center; width: 100%; padding: 8px 10px; border: 1px solid #e0b6b0; border-left: 3px solid var(--m-error); border-radius: 2px; background: #fff3f1; color: var(--m-text); text-align: left; cursor: pointer; }
.failed-channel-list button:hover:not(:disabled) { background: #fcebe8; }
.failed-channel-list button:disabled { cursor: default; opacity: .65; }
.failed-channel-list small { overflow: hidden; color: #8f3028; font-size: 9px; text-overflow: ellipsis; white-space: nowrap; }
.failed-channel-list strong { color: var(--m-accent); font-size: 10px; }
.scan-guidance { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 6px; margin: 14px 0; }
.scan-guidance span { min-width: 0; padding: 8px 6px; border-top: 2px solid var(--m-accent); border-radius: 0; background: var(--m-subtle); color: var(--m-muted); font-size: 9px; line-height: 1.35; }
.scan-guidance strong { display: block; margin-bottom: 2px; color: var(--m-text); font-size: 11px; font-weight: 700; }
.next-point-notice { margin-top: 8px; padding: 7px 9px; border-left: 3px solid var(--m-success); border-radius: 0; background: #f1f9f3; color: #0b5d1b; font-size: 11px; font-weight: 600; text-align: left; }
.error { margin-top: 10px; padding: 7px 9px; border-left: 3px solid var(--m-error); border-radius: 0; background: #fff3f1; color: var(--m-error); font-size: 11px; text-align: left; }
.measurement-feedback canvas { display: block; width: 100%; height: auto; margin-top: 12px; border: 1px solid #354f61; border-radius: 0; background: #071521; }
.result-legend { display: flex; flex-wrap: wrap; justify-content: center; gap: 7px 13px; margin-top: 9px; color: var(--m-muted); font-size: 10px; }
.result-legend span { transition: color .2s ease, font-weight .2s ease; }
.result-legend span.latest { color: var(--m-accent); font-weight: 700; animation: curve-arrive .25s ease-out; }
.result-legend i { display: inline-block; width: 18px; height: 3px; margin-right: 6px; vertical-align: middle; }
.result-legend .average { background: #2dd4ff; }
@keyframes curve-arrive {
  from { opacity: .35; transform: translateY(3px); }
  to { opacity: 1; transform: translateY(0); }
}
@container (max-width: 340px) {
  .scan-guidance { grid-template-columns: 1fr; }
  .failed-channel-list button { grid-template-columns: 1fr; }
  .feedback-heading { align-items: center; }
  .feedback-copy { text-align: left; }
}
@media (prefers-reduced-motion: reduce) {
  .point, .progress-track span { transition: none; }
  .result-legend span { transition: none; }
  .result-legend span.latest { animation: none; }
}
</style>
