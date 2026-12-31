<template>
  <WizardLayout
    class="formal-measurement"
    :class="{
      'is-running': measuring,
      'is-review': showResponse,
      'has-selector': hasSelector,
      'has-failures': Boolean(errorMessage || visibleFailures.length),
    }"
    title="新建测量"
    variant="device-first"
    :current-step="measurementStep(config.deviceType, config.listeningMode)"
    :total-steps="wizardTotalSteps(config.deviceType, config.listeningMode)"
    :can-proceed="allComplete && !measuring"
    next-text="选择目标曲线"
    @next="next"
    @back="back"
  >
    <template #footer-leading>
      <span class="mic-status" :class="{ ready: microphoneReady }" role="status">
        <i aria-hidden="true"></i>{{ microphoneStatus }}
      </span>
      <button
        v-if="rawRecordingDirectory"
        class="recording-info"
        type="button"
        :aria-expanded="showRecordingDetails"
        @click="showRecordingDetails = !showRecordingDetails"
      >原始录音 {{ showRecordingDetails ? '收起' : '详情' }}</button>
    </template>

    <div class="measure-page">
      <header class="measure-intro">
        <h1>正式测量</h1>
        <p role="status" aria-live="polite">{{ introText }}</p>
      </header>

      <section v-if="hasSelector && !showResponse" class="points" aria-label="选择测量位置或声道">
        <template v-if="!wholeRoom">
          <button
            v-for="(point, index) in measurementPoints"
            :key="point.id"
            type="button"
            class="point"
            :class="{
              active: currentPoint === index + 1,
              done: pointIsComplete(index + 1),
              partial: pointIsPartial(index + 1),
              failed: pointFailures(index + 1).length,
            }"
            :aria-pressed="currentPoint === index + 1"
            :title="`${pointOffsetLabel(point)} · ${pointStatus(index + 1)}`"
            :disabled="measuring"
            @click="selectPoint(index + 1)"
          >
            <span>{{ point.label }}</span>
            <small>{{ pointFailures(index + 1).length ? '待重测' : pointIsComplete(index + 1) ? '已完成' : pointIsPartial(index + 1) ? '待补测' : '待测量' }}</small>
          </button>
        </template>
        <template v-else>
          <button
            v-for="(channel, index) in roomChannels"
            :key="channel.output_channel"
            type="button"
            class="point"
            :class="{
              active: currentRoomChannel === index,
              done: roomScanResults[index],
              failed: roomFailure(index),
            }"
            :aria-pressed="currentRoomChannel === index"
            :disabled="measuring"
            @click="selectRoomChannel(index)"
          >
            <span>{{ channel.label }}</span>
            <small>{{ roomFailure(index) ? '待重测' : roomScanResults[index] ? '已完成' : '待扫描' }}</small>
          </button>
        </template>
      </section>

      <section v-if="showResponse" class="measurement-feedback" aria-label="测量结果">
        <div class="feedback-heading">
          <h2>{{ wholeRoom ? '全屋空间响应' : '位置曲线与空间平均' }}</h2>
          <button
            v-if="!allComplete"
            type="button"
            class="text-action"
            @click="reviewingResponse = false"
          >返回测量</button>
        </div>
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

      <p v-else-if="allComplete && !measuring" class="position-hint">所有声道测量完成。</p>
      <template v-else>
        <div class="scene-space" aria-hidden="true"></div>
        <!-- These labels provide the same measured/pending information as the scene's
             projected speaker markers, including the non-WebGL fallback. -->
        <ul class="sr-only" aria-label="当前测量声道状态">
          <li v-for="channel in channelStatuses" :key="channel.output">
            {{ channel.label }}：{{ channel.failed ? '待重测' : channel.done ? '已完成' : '待测量' }}
          </li>
        </ul>
        <section class="measure-controls" aria-label="测量操作">
          <template v-if="measuring">
            <AudioWaveform
              class="measurement-waveform"
              :title="wholeRoom ? '移动麦克风实时输入' : '当前扫频实时输入'"
              compact
            />
            <div v-if="runTotal > 0" class="measure-progress">
              <div class="progress-row">
                <span>本次已完成声道</span>
                <strong>{{ runCompleted }} / {{ runTotal }}</strong>
              </div>
              <div
                class="progress-track"
                role="progressbar"
                aria-label="本次测量进度"
                aria-valuemin="0"
                :aria-valuemax="runTotal"
                :aria-valuenow="runCompleted"
              >
                <span :style="{ width: `${runProgressPercent}%` }"></span>
              </div>
            </div>
            <p class="safety-hint">{{ safetyHint }}</p>
          </template>
          <template v-else>
            <div v-if="visibleFailures.length" class="failed-channel-list" aria-label="待重测声道">
              <button
                v-for="failure in visibleFailures"
                :key="failure.measurement_key"
                type="button"
                @click="retryFailedMeasurement(failure)"
              >
                <span>{{ failure.channel_label }}</span>
                <small>{{ failure.error }}</small>
                <strong>只重测此声道</strong>
              </button>
            </div>
            <p v-if="errorMessage" class="error" role="alert">{{ errorMessage }}</p>
            <p v-if="!wholeRoom && currentPointIsPartial" class="pending-summary">
              {{ currentPointFailures.length ? '待完成' : '待补测' }} {{ currentMissingChannels.length }} 个声道
              <small>已有测量记录将保留</small>
            </p>
            <p v-if="!wholeRoom && !currentLfeOnlySupplement" class="position-hint">{{ currentPointHint }}</p>
            <p v-if="wholeRoom" class="scan-guidance">
              <span><strong>12 秒</strong>每个声道</span>
              <span><strong>头部到腰部</strong>缓慢移动</span>
              <span><strong>常用区域</strong>覆盖全屋</span>
            </p>
            <button
              type="button"
              class="btn btn-primary measure-start"
              @click="wholeRoom ? measureWholeRoomChannel() : measurePoint()"
            >{{ wholeRoom ? roomScanResults[currentRoomChannel] ? '重新扫描此声道' : '开始扫描此声道' : measureButtonLabel }}</button>
            <p class="safety-hint">{{ safetyHint }}</p>
            <button
              v-if="hasMeasuredResponse"
              type="button"
              class="text-action"
              @click="reviewingResponse = true"
            >查看已测曲线</button>
            <p v-if="nextPointNotice" class="next-point-notice" aria-live="polite">{{ nextPointNotice }}</p>
          </template>
        </section>
      </template>
      <p v-if="rawRecordingDirectory && showRecordingDetails" class="recovery-banner">
        <span>原始录音自动保存（Float32 WAV）</span>
        <small>{{ rawRecordingDirectory }}</small>
        <span v-if="failedMeasurements.length" class="failure-count">{{ failedMeasurements.length }} 个声道待单独重测</span>
      </p>
    </div>
  </WizardLayout>
</template>
<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import AudioWaveform from '../components/AudioWaveform.vue'
import { useSpeakerScene } from '../stores/speakerScene'
import WizardLayout from '../components/WizardLayout.vue'
import {
  activeChannelsForSweep,
  channelLayoutForDeviceType,
  layoutForDeviceType,
  speakerLayouts,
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
const reviewingResponse = ref(false)
const showRecordingDetails = ref(false)
const peerConnected = ref(false)
const microphoneReady = ref(false)
const microphoneStatus = computed(() => microphoneReady.value
  ? '麦克风已就绪'
  : peerConnected.value
    ? '请在手机上允许麦克风'
    : '等待麦克风连接')
const runTotal = ref(0)
const runCompleted = ref(0)
const runProgressPercent = computed(() => (
  Math.min(100, runCompleted.value / Math.max(1, runTotal.value) * 100)
))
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
const currentPointState = computed(() => pointChannelState(currentPoint.value))
const currentMissingChannels = computed(() => currentPointState.value.missing)
const currentMissingChannelLabels = computed(() => (
  currentMissingChannels.value.map((channel) => channel.label).join('、')
))
const currentPointIsPartial = computed(() => (
  currentPointState.value.recorded > 0 && !currentPointState.value.complete
))
const currentLfeOnlySupplement = computed(() => (
  !wholeRoom.value
  && currentPoint.value === 1
  && currentPointIsPartial.value
  && currentPointState.value.missing.length > 0
  && currentPointState.value.missing.every(channelIsLfe)
))
const measureButtonLabel = computed(() => {
  if (measuring.value) {
    return wholeRoom.value ? '正在扫描房间…' : '正在测量…'
  }
  if (currentPointFailures.value.length) return '重测失败声道'
  if (currentLfeOnlySupplement.value) return '开始补测'
  if (pointIsComplete(currentPoint.value)) return '重新测量此位置'
  if (currentPointIsPartial.value) {
    return `补测剩余 ${currentMissingChannels.value.length} 个声道`
  }
  return '开始测量'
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
    : measurementPoints.value.filter((_, index) => pointIsComplete(index + 1)).length
))
const allComplete = computed(() => (
  wholeRoom.value
    ? completedCount.value === totalMeasurements.value
      && failedMeasurements.value.length === 0
    : measurementPoints.value.length > 0
      && measurementPoints.value.every((_, index) => pointIsComplete(index + 1))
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
    const completed = pointIsComplete(pointNumber)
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

const hasSelector = computed(() => wholeRoom.value || measurementPoints.value.length > 1)
const showResponse = computed(() => (
  !measuring.value && hasMeasuredResponse.value && (allComplete.value || reviewingResponse.value)
))
const visibleFailures = computed(() => (
  wholeRoom.value ? currentRoomFailure.value ? [currentRoomFailure.value] : [] : currentPointFailures.value
))
const safetyHint = computed(() => (
  wholeRoom.value ? '播放时不要靠近音箱、遮挡麦克风或调整音量。' : '测量时请保持安静，不要移动手机。'
))
const introText = computed(() => {
  if (measuring.value) return phaseText.value || '正在准备测量…'
  if (allComplete.value) return wholeRoom.value
    ? '全屋扫描完成，所有声道已完成空间扫描。'
    : `测量完成 · ${measurementPoints.value.length} 个位置，共 ${measurementPoints.value.length * roomChannels.value.length} 次逐声道扫频。`
  if (showResponse.value) return '已测位置的频率响应与空间平均。'
  if (wholeRoom.value) return currentRoomFailure.value ? `重测${currentRoomChannelLabel.value}` : `扫描${currentRoomChannelLabel.value}`
  if (currentPointFailures.value.length) return `当前音位有 ${currentPointFailures.value.length} 个声道待重测。`
  if (currentLfeOnlySupplement.value) return '主听音位其余声道已完成，只需补测低音炮。'
  if (currentPointIsPartial.value) return `补测${currentPointName.value} · ${currentMissingChannelLabels.value}`
  return currentPoint.value === 1 ? '手机保持在主听音位。' : `将手机移至${currentPointName.value}。`
})
const channelStatuses = computed(() => {
  const channels = roomChannels.value
  const failedKeys = new Set(currentPointFailures.value.map(failure => failure.measurement_key))
  return channels.map((channel, index) => {
    const key = measurementKey(currentPoint.value, index, channels.length)
    const failed = wholeRoom.value ? roomFailure(index) : failedKeys.has(key)
    return {
      output: channel.output_channel,
      label: channel.label,
      failed,
      done: !failed && (wholeRoom.value ? Boolean(roomScanResults.value[index]) : Boolean(measurementRecordResults.value[key])),
    }
  })
})
const measuredSpeakerIds = computed(() => {
  const measuredOutputs = new Set(channelStatuses.value.filter(channel => channel.done).map(channel => channel.output))
  return speakerLayouts[layoutId.value].speakers
    .filter(speaker => speaker.outputChannel !== null && measuredOutputs.has(speaker.outputChannel))
    .map(speaker => speaker.id)
})
const selectedSpeakerId = computed<SpeakerChannelId | null>(() => {
  const speakers = speakerLayouts[layoutId.value].speakers
  if (measuring.value) {
    return activeChannels.value.find(id => speakers.some(speaker => speaker.id === id && speaker.outputChannel !== null)) ?? null
  }
  const pending = channelStatuses.value.filter(channel => !channel.done)
  const output = wholeRoom.value ? roomChannels.value[currentRoomChannel.value]?.output_channel
    : pending.length === 1 ? pending[0].output : undefined
  return speakers.find(speaker => speaker.outputChannel !== null && speaker.outputChannel === output)?.id ?? null
})
watch(showResponse, async (visible) => {
  if (visible) {
    await nextTick()
    drawChart()
  }
}, { flush: 'post' })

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
  return `hsla(${hues[index % hues.length]}, 64%, 43%, ${alpha})`
}

function pointFailures(point: number) {
  return failedMeasurements.value.filter((failure) => failure.point_index === point)
}

function channelIsLfe(channel: unknown) {
  return (
    typeof channel === 'object'
    && channel !== null
    && 'is_lfe' in channel
    && channel.is_lfe === true
  )
}

function pointChannelState(point: number) {
  const channels = measurementSession.value?.channels ?? roomChannels.value
  const channelCount = channels.length
  const failedKeys = new Set(pointFailures(point).map((failure) => failure.measurement_key))
  const missing = channels.filter((_, channelIndex) => {
    const key = measurementKey(point, channelIndex, channelCount)
    return !measurementRecordResults.value[key] || failedKeys.has(key)
  })
  return {
    total: channelCount,
    recorded: channelCount - missing.length,
    missing,
    complete: channelCount > 0 && missing.length === 0,
  }
}

function pointIsComplete(point: number) {
  return pointChannelState(point).complete
}

function pointIsPartial(point: number) {
  const state = pointChannelState(point)
  return state.recorded > 0 && !state.complete
}

function roomFailure(channelIndex: number) {
  return failedMeasurements.value.some(
    (failure) => failure.point_index === null && failure.channel_index === channelIndex,
  )
}

function pointStatus(point: number) {
  const state = pointChannelState(point)
  const failures = pointFailures(point)
  if (failures.length) return `${failures.length} 个声道待重测`
  if (state.complete) return '已完成'
  if (
    point === 1
    && state.recorded > 0
    && state.missing.length > 0
    && state.missing.every(channelIsLfe)
  ) {
    return `待补测 ${state.missing.map((channel) => channel.label).join('、')}`
  }
  if (state.recorded > 0) {
    return `已测 ${state.recorded}/${state.total} 声道 · 待补测 ${state.missing.map((channel) => channel.label).join('、')}`
  }
  return '待测量'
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
  reviewingResponse.value = false
  runTotal.value = 0
  runCompleted.value = 0
  phaseText.value = '正在准备测量…'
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
    const pointWasComplete = pointIsComplete(currentPoint.value)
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
    runTotal.value = targetChannelIndices.length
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
        runCompleted.value += 1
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
      (_, index) => !pointIsComplete(index + 1) || pointFailures(index + 1).length > 0,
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
  reviewingResponse.value = false
  runTotal.value = 0
  runCompleted.value = 0
  phaseText.value = '正在准备测量…'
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
    runTotal.value = 1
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
    runCompleted.value = 1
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
  context.fillStyle = '#f7fbff'
  context.fillRect(0, 0, width, height)
  context.font = '10px ui-monospace, SFMono-Regular, Menlo, monospace'
  context.textBaseline = 'middle'
  context.lineCap = 'round'
  context.lineJoin = 'round'

  for (let db = -12; db <= 12; db += 6) {
    const y = plot.top + (12 - db) / 24 * (plot.bottom - plot.top)
    context.strokeStyle = db === 0 ? '#9bb4ca' : '#dce8f4'
    context.lineWidth = db === 0 ? 1.2 : 1
    context.beginPath()
    context.moveTo(plot.left, y)
    context.lineTo(plot.right, y)
    context.stroke()
    context.fillStyle = '#526a82'
    context.textAlign = 'right'
    context.fillText(`${db > 0 ? '+' : ''}${db}`, plot.left - 8, y)
  }
  for (const frequency of [20, 50, 100, 200, 500, 1000, 2000, 5000, 10000, 20000]) {
    const x = chartX(frequency)
    context.strokeStyle = '#dce8f4'
    context.lineWidth = 1
    context.beginPath()
    context.moveTo(x, plot.top)
    context.lineTo(x, plot.bottom)
    context.stroke()
    context.fillStyle = '#526a82'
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
    drawResultLine(values, pointColor(index, latest ? 0.95 : 0.5), latest ? 1.9 : 1.2)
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
  drawResultLine(average.map((value) => value - center), '#0164fc', 2.4)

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
        : currentLfeOnlySupplement.value
          ? '主听音位已完成'
          : currentPointIsPartial.value
            ? `准备补测${currentPointName.value}剩余声道`
            : `准备测量${currentPointName.value}`
  measurementPeer.publishWorkflow({
    stage: complete ? 'complete' : 'measurement',
    eyebrow: wholeRoom.value ? '全屋移动测量' : '固定听音位测量',
    title,
    instruction: complete
      ? '测量数据已经回传电脑，可以进入目标曲线与校正设置。'
      : wholeRoom.value
        ? '从头部到腰部平稳移动手机，覆盖房间常用聆听区域。'
        : currentLfeOnlySupplement.value
          ? '本次只补测低频效果声道，已有记录会保留。'
          : currentPointIsPartial.value
            ? `已有声道记录会保留，本次只补测${currentMissingChannelLabels.value}。`
            : '开始后逐声道播放扫频。保持手机静止、房间安静。',
    placementHint: wholeRoom.value
      ? '不要靠近音箱、遮挡麦克风或调整音量。'
      : currentPointHint.value,
    levelMode: 'signal',
    busy: measuring.value,
    progress: measuring.value && runTotal.value > 0 ? {
      current: runCompleted.value,
      total: runTotal.value,
      label: '本次已完成声道',
    } : undefined,
    actions: [
      {
        id: 'primary',
        label: wholeRoom.value
          ? roomScanResults.value[currentRoomChannel.value] ? '重新扫描此声道' : '开始扫描此声道'
          : measureButtonLabel.value,
        enabled: !measuring.value && !complete,
      },
      {
        id: 'next',
        label: '进入目标曲线设置',
        enabled: !measuring.value && complete,
      },
      {
        id: 'back',
        label: wholeRoom.value
          ? usesSubwooferSetup(config.deviceType)
            ? '返回低音炮调节'
            : '返回音量测试'
          : usesSubwooferSetup(config.deviceType)
            ? '返回低音炮调节'
            : '返回摆位与距离',
        enabled: !measuring.value,
        kind: 'secondary',
      },
    ],
  })
}

onMounted(() => {
  selectFirstIncompletePoint()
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
    peerConnected.value = status.connected
    microphoneReady.value = status.connected && status.microphoneReady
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
function selectFirstIncompletePoint() {
  if (wholeRoom.value) return
  const index = measurementPoints.value.findIndex((_, pointIndex) => (
    !pointIsComplete(pointIndex + 1)
  ))
  if (index >= 0) currentPoint.value = index + 1
}
const next = () => {
  if (!measuring.value && allComplete.value) void router.push('/curve')
}
const back = () => {
  if (!measuring.value) void router.push(routeBeforeMeasurement(
    config.deviceType,
    config.listeningMode,
  ))
}
useSpeakerScene(() => ({
  layout: layoutId.value,
  activeChannels: measuring.value ? activeChannels.value : [],
  measurementMarkers: allComplete.value ? [] : measurementMarkers.value,
  // Reuse the existing projected status markers without enabling试听: no
  // scene speaker action is allowed to interrupt a formal sweep.
  verificationMode: true,
  verifiedSpeakerIds: measuredSpeakerIds.value,
  verificationSpeakerId: selectedSpeakerId.value,
  verificationBusy: true,
}))
</script>

<style scoped>
.formal-measurement {
  --m-accent: #0164fc;
  --m-text: #102a43;
  --m-muted: #526a82;
  --m-border: #d2deed;
  --m-error: #c42b1c;
  --metro-accent: var(--m-accent);
}
.formal-measurement :deep(.device-first-pane) {
  width: 100%;
  max-width: none;
  height: 100%;
  padding: 0;
  overflow: visible;
  border-right: 0;
  background: transparent;
  pointer-events: none;
}
.formal-measurement :deep(.first-step-footer) {
  border-color: var(--m-border);
  background: #f6f9ff;
}
.formal-measurement :deep(.first-step-footer .next-btn) {
  min-height: 36px;
  border-radius: 6px;
  background: var(--m-accent);
  color: white;
}
.formal-measurement :deep(.first-step-footer .next-btn:disabled) {
  background: #afc5e9;
  opacity: 1;
}
.formal-measurement.is-running :deep(.page-back-button) {
  cursor: default;
  opacity: .55;
  pointer-events: none;
}
/* App.vue positions a shared 3D scene in the docked rail layout. Scope the
   full-scene layout to this page instead of altering the other routes. */
:global(.workspace.scene-wizard:has(.formal-measurement)) {
  background: var(--scene-canvas, #edf3fb);
}
:global(.workspace.scene-wizard:has(.formal-measurement) > .scene.embedded) {
  --callout-bottom: 0px;
  left: 0;
  right: 0;
  top: 54px;
  bottom: 172px;
  transform: none;
  pointer-events: none;
}
:global(.workspace.scene-wizard:has(.formal-measurement.has-selector) > .scene.embedded) {
  top: 136px;
}
:global(.workspace.scene-wizard:has(.formal-measurement.is-running) > .scene.embedded) {
  top: 124px;
  bottom: 230px;
}
:global(.workspace.scene-wizard:has(.formal-measurement.has-failures) > .scene.embedded) {
  bottom: 278px;
}
:global(.workspace.scene-wizard:has(.formal-measurement) > .scene .verification-bubble) {
  padding: 6px 12px;
  transform: translate(-50%, calc(-100% - 7px));
  border-radius: 6px;
  box-shadow: none;
  font-size: 14px;
}
:global(.workspace.scene-wizard:has(.formal-measurement) > .scene .verification-bubble::after) {
  border-top-width: 8px;
  border-left-width: 6px;
  border-right-width: 6px;
}
:global(.workspace.scene-wizard:has(.formal-measurement) > .scene .verification-check) {
  width: 20px;
  height: 20px;
  transform: translate(8px, 14px);
  box-shadow: 0 0 0 1px #fff;
}
:global(.workspace.scene-wizard:has(.formal-measurement) > .scene .verification-check svg) {
  width: 20px;
  height: 20px;
}
:global(.workspace.scene-wizard:has(.formal-measurement) > .scene.embedded:has(.fallback)) {
  top: 147px;
}
:global(.workspace.scene-wizard:has(.formal-measurement.has-selector) > .scene.embedded:has(.fallback)) {
  top: 199px;
}
:global(.workspace.scene-wizard:has(.formal-measurement) > .scene .fallback-bubble) {
  box-shadow: none;
  border-radius: 6px;
}
:global(.workspace.scene-wizard:has(.formal-measurement.is-review) > .scene.embedded) {
  visibility: hidden;
}
:global(.workspace.scene-wizard:has(.formal-measurement) > .scene .scene-hotspots),
:global(.workspace.scene-wizard:has(.formal-measurement) > .scene .scene-caption),
:global(.workspace.scene-wizard:has(.formal-measurement) > .scene .scan-readout),
:global(.workspace.scene-wizard:has(.formal-measurement) > .scene .placement-note) {
  display: none;
}
:global(.workspace.scene-wizard:has(.formal-measurement) > .scan-toggle) {
  top: auto;
  bottom: 65px;
  right: 18px;
  padding: 5px 8px;
  border-radius: 5px;
  font-size: 11px;
}
:global(.workspace.scene-wizard:has(.formal-measurement.is-review) > .scan-toggle) { display: none; }
.measure-page {
  display: flex;
  flex-direction: column;
  align-items: center;
  width: 100%;
  height: 100%;
  min-height: 0;
  padding: 14px 24px 12px;
  overflow-y: auto;
  color: var(--m-text);
  pointer-events: auto;
  scrollbar-width: thin;
}
.measure-intro {
  flex: none;
  width: 100%;
  text-align: center;
}
.measure-intro h1 {
  margin: 0;
  font-size: clamp(26px, 3.05vw, 32px);
  font-weight: 650;
  line-height: 1.2;
}
.measure-intro p {
  margin: 5px 0 0;
  color: var(--m-muted);
  font-size: clamp(14px, 1.75vw, 17px);
  line-height: 1.45;
}
.sr-only {
  position: absolute;
  width: 1px;
  height: 1px;
  padding: 0;
  margin: -1px;
  overflow: hidden;
  clip-path: inset(50%);
  white-space: nowrap;
  border: 0;
}
.scene-space { min-height: 110px; flex: 1; pointer-events: none; }
.measure-controls {
  width: min(610px, 100%);
  flex: none;
  text-align: center;
  pointer-events: auto;
}
.measure-controls .measure-start {
  width: min(244px, 100%);
  min-height: 43px;
  margin-top: 8px;
  padding: 8px 16px;
  border: 1px solid transparent;
  border-radius: 6px;
  background: var(--m-accent);
  color: #fff;
  font-size: 16px;
  font-weight: 650;
}
.measure-controls .measure-start:hover:not(:disabled) { background: #0758df; }
.measure-start:focus-visible, .text-action:focus-visible, .recording-info:focus-visible,
.point:focus-visible, .failed-channel-list button:focus-visible {
  outline: 2px solid var(--m-accent);
  outline-offset: 3px;
}
.pending-summary {
  margin: 0;
  font-size: 18px;
  font-weight: 650;
  line-height: 1.25;
}
.pending-summary small {
  display: block;
  margin-top: 4px;
  color: var(--m-muted);
  font-size: 12px;
  font-weight: 400;
}
.position-hint, .safety-hint, .scan-guidance {
  margin: 0;
  color: var(--m-muted);
  font-size: 12px;
  line-height: 1.5;
}
.safety-hint { margin: 8px 0 0; }
.scan-guidance { display: flex; flex-wrap: wrap; gap: 4px 14px; justify-content: center; }
.scan-guidance strong { margin-right: 4px; color: var(--m-text); }
.text-action, .recording-info {
  display: inline-block;
  padding: 4px 6px;
  border: 0;
  border-radius: 4px;
  background: transparent;
  color: #0758df;
  font-size: 12px;
  font-weight: 600;
  cursor: pointer;
}
.text-action { margin-top: 6px; }
.mic-status {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  margin-right: 12px;
  color: #93600f;
  font-size: 13px;
  font-weight: 600;
}
.mic-status i {
  display: block;
  width: 10px;
  height: 10px;
  border-radius: 50%;
  background: #c38b18;
}
.mic-status.ready { color: #167d35; }
.mic-status.ready i { background: #168f35; }
.points {
  display: flex;
  flex-wrap: wrap;
  justify-content: center;
  gap: 4px 6px;
  width: min(820px, 100%);
  margin-top: 8px;
  flex: none;
}
.points .point {
  display: grid;
  justify-items: center;
  gap: 2px;
  min-width: 0;
  padding: 5px 9px;
  border: 1px solid transparent;
  border-radius: 6px;
  background: transparent;
  color: var(--m-text);
  font-size: 12px;
  cursor: pointer;
  text-align: center;
}
.point span { font-weight: 550; white-space: nowrap; }
.point small { color: var(--m-muted); font-size: 10px; }
.point:hover:not(:disabled), .point.active { background: #e5effe; border-color: #a6c4f5; }
.point.active { color: #0758df; }
.point.done small { color: #167d35; }
.point.partial small { color: #0758df; }
.point.failed { background: #fff4f2; border-color: #efc8c2; }
.point.failed small { color: var(--m-error); }
.point:disabled { cursor: default; }
.measurement-waveform {
  width: min(440px, 100%);
  margin: 0 auto 8px;
}
.measurement-waveform :deep(canvas) { max-height: 64px; }
.measure-progress { display: flex; flex-direction: column; gap: 4px; width: min(460px, 100%); margin: 0 auto; }
.progress-row { display: flex; align-items: baseline; justify-content: space-between; gap: 12px; color: var(--m-muted); font-size: 12px; }
.progress-row strong { color: var(--m-text); font-weight: 650; font-variant-numeric: tabular-nums; }
.progress-track { height: 5px; overflow: hidden; border-radius: 4px; background: #d6e2f0; }
.progress-track span { display: block; height: 100%; border-radius: inherit; background: var(--m-accent); transition: width .15s ease; }
.failed-channel-list {
  display: grid;
  gap: 5px;
  width: 100%;
  max-height: 128px;
  margin-bottom: 8px;
  overflow-y: auto;
}
.failed-channel-list button {
  display: grid;
  grid-template-columns: minmax(96px, auto) minmax(0, 1fr) auto;
  gap: 8px;
  align-items: center;
  width: 100%;
  padding: 7px 10px;
  border: 1px solid #efc8c2;
  border-radius: 6px;
  background: #fff5f3;
  color: var(--m-text);
  text-align: left;
  cursor: pointer;
}
.failed-channel-list button:hover { background: #fcebe8; }
.failed-channel-list small { min-width: 0; color: #8f3028; font-size: 11px; overflow-wrap: anywhere; }
.failed-channel-list strong { color: var(--m-accent); font-size: 11px; font-weight: 600; white-space: nowrap; }
.error {
  margin: 0 0 8px;
  padding: 8px 10px;
  border-left: 3px solid var(--m-error);
  background: #fff4f2;
  color: var(--m-error);
  font-size: 12px;
  line-height: 1.5;
  text-align: left;
  overflow-wrap: anywhere;
}
.next-point-notice { margin: 4px 0 0; color: #255f96; font-size: 11px; }
.measurement-feedback {
  width: min(840px, 100%);
  margin: 14px auto auto;
  min-height: 0;
}
.feedback-heading { display: flex; align-items: center; justify-content: space-between; gap: 12px; margin-bottom: 10px; }
.feedback-heading h2 { margin: 0; color: var(--m-text); font-size: 14px; font-weight: 600; }
.feedback-heading .text-action { margin: 0; }
.measurement-feedback canvas {
  display: block;
  width: 100%;
  height: auto;
  max-height: calc(100vh - 245px);
  border: 1px solid #d3e0ed;
  border-radius: 6px;
  background: #f7fbff;
}
.result-legend { display: flex; flex-wrap: wrap; gap: 6px 14px; margin-top: 8px; color: var(--m-muted); font-size: 11px; line-height: 1.4; }
.result-legend span.latest { color: var(--m-text); font-weight: 600; }
.result-legend i { display: inline-block; width: 16px; height: 3px; margin-right: 6px; border-radius: 2px; vertical-align: middle; }
.result-legend .average { background: #0164fc; }
.recovery-banner {
  display: flex;
  flex-wrap: wrap;
  gap: 4px 10px;
  width: min(840px, 100%);
  flex: none;
  margin: 8px 0 0;
  padding: 6px 10px;
  border-top: 1px solid var(--m-border);
  background: #f6f9ff;
  color: var(--m-muted);
  font-size: 11px;
  line-height: 1.45;
}
.recovery-banner small { min-width: 0; max-width: 100%; overflow-wrap: anywhere; }
.failure-count { color: #8a4b08; font-weight: 600; }
@media (max-height: 680px) {
  .measure-page { padding-top: 10px; padding-bottom: 8px; }
  .measure-intro h1 { font-size: 26px; }
  .measure-intro p { margin-top: 3px; font-size: 14px; }
  .sr-only {
  position: absolute;
  width: 1px;
  height: 1px;
  padding: 0;
  margin: -1px;
  overflow: hidden;
  clip-path: inset(50%);
  white-space: nowrap;
  border: 0;
}
.scene-space { min-height: 70px; }
  .measure-controls .measure-start { min-height: 38px; }
}
@media (prefers-reduced-motion: reduce) {
  .progress-track span { transition: none; }
}
</style>
