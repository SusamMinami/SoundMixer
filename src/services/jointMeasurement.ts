import type {
  JointProgress,
  JointReading,
  JointResult,
} from '../models/jointPlacement'
import { analyzePlacement } from '../models/placementAnalysis'
import {
  activeChannelsForSweep,
  channelLayoutForDeviceType,
  layoutForDeviceType,
  type SpeakerChannelId,
} from '../models/speakerLayouts'
import {
  config,
  currentMeasurementContext,
  distanceCompensation,
  markMeasurementRecordFailed,
  measurementRecordResults,
  measurementSession,
  setMeasurementSession,
  updateMeasurementRecord,
  usbMicrophoneCalibration,
} from '../stores/tuning'
import {
  createMeasurementSession,
  markMeasurementFailed,
  playDistanceTestSignal,
  playMeasurementSweep,
  prepareDistanceTest,
  submitDistanceRecording,
  submitMeasurementRecording,
  type DistanceChannelCompensation,
  type DistanceCompensationResult,
  type MeasurementChannel,
  type MeasurementResult,
} from './backend'
import { measurementPeer } from './webrtc'

const CAPTURE_START_DELAY_MS = 300
const CAPTURE_TAIL_DELAY_MS = 400
const SWEEP_NOISE_DELAY_MS = 650
const SWEEP_TAIL_DELAY_MS = 850
const DISTANCE_PROGRESS_INTERVAL_MS = 100
const OLD_RESULT_INVALIDATED = '联合测量重测中，旧结果已失效'

const SPEAKER_CHANNEL_IDS: ReadonlySet<string> = new Set<SpeakerChannelId>([
  'front-left',
  'front-right',
  'center',
  'subwoofer',
  'surround-left',
  'surround-right',
])

interface TargetChannel {
  channel: MeasurementChannel
  channelIndex: number
  key: number
  id: SpeakerChannelId
}

interface CapturedAudio {
  sampleRate: number
  samples: number[]
}

let captureSequence = 800_000

export async function runJointMeasurement(
  signal: AbortSignal,
  onProgress: (p: JointProgress) => void,
): Promise<JointResult> {
  throwIfAborted(signal)
  if (config.listeningMode !== 'fixed-position') {
    throw new Error('全屋测量保持原有流程，不能运行固定听音位联合测量')
  }
  if (!config.outputDeviceId) {
    throw new Error('未选择输出设备')
  }
  const outputDeviceId = config.outputDeviceId

  let disposeAudio: (() => void) | null = null
  let activeCaptureId: number | null = null
  let collecting = false
  let captured: number[] = []
  let capturedSampleRate: number | null = null
  let distanceProgressTimer: ReturnType<typeof setInterval> | null = null
  const clearDistanceProgressTimer = () => {
    if (distanceProgressTimer === null) return
    clearInterval(distanceProgressTimer)
    distanceProgressTimer = null
  }

  try {
    let session = measurementSession.value
    const reusedSession = session !== null
    if (!session) {
      session = await createMeasurementSession(
        channelLayoutForDeviceType(config.deviceType),
        'fixed-position',
        currentMeasurementContext(),
        config.connectionMode === 'usb' ? usbMicrophoneCalibration.value : null,
      )
      setMeasurementSession(session)
      throwIfAborted(signal)
    }
    if (session.listening_mode !== 'fixed-position') {
      throw new Error('现有测量会话不是固定听音位模式')
    }
    const mainPointIndex = session.measurement_points.findIndex((point) => (
      point.offset_cm.length === 3
      && point.offset_cm.every((offset) => offset === 0)
    ))
    if (mainPointIndex < 0) {
      throw new Error('测量会话缺少偏移全为 0 的主听音位')
    }
    const mainPointNumber = mainPointIndex + 1
    const channelCount = session.channels.length

    const targets = session.channels.flatMap((channel, channelIndex): TargetChannel[] => {
      if (channel.is_lfe) return []
      if (!isSpeakerChannelId(channel.id)) {
        throw new Error(`无法识别测量声道：${channel.id}`)
      }
      return [{
        channel,
        channelIndex,
        key: mainPointIndex * channelCount + channelIndex + 1,
        id: channel.id,
      }]
    })
    if (!targets.length) {
      throw new Error('当前测量会话没有可用的非 LFE 声道')
    }
    const layoutId = layoutForDeviceType(config.deviceType)

    disposeAudio = measurementPeer.onAudio((frame) => {
      if (!collecting) return
      capturedSampleRate = frame.sampleRate
      for (let index = 0; index < frame.samples.length; index++) {
        captured.push(frame.samples[index])
      }
    })

    const beginCapture = (): number => {
      const captureId = ++captureSequence
      captured = []
      capturedSampleRate = null
      collecting = true
      try {
        measurementPeer.send({ type: 'start-measurement', captureId })
      } catch (error) {
        collecting = false
        throw error
      }
      activeCaptureId = captureId
      return captureId
    }

    const endCapture = async (): Promise<void> => {
      const captureId = activeCaptureId
      if (captureId === null) {
        collecting = false
        return
      }
      try {
        await measurementPeer.stopMeasurement(captureId)
      } finally {
        if (activeCaptureId === captureId) activeCaptureId = null
        collecting = false
      }
    }

    const stopActiveCapture = async (): Promise<void> => {
      const captureId = activeCaptureId
      activeCaptureId = null
      collecting = false
      if (captureId === null) return
      try { await measurementPeer.stopMeasurement(captureId) } catch {}
    }

    const takeCapturedAudio = (): CapturedAudio => {
      if (!captured.length || capturedSampleRate === null) {
        throw new Error('没有收到手机 PCM，请检查麦克风连接')
      }
      const audio = {
        sampleRate: capturedSampleRate,
        samples: [...captured],
      }
      captured = []
      capturedSampleRate = null
      return audio
    }

    const distanceInfo = await prepareDistanceTest()
    throwIfAborted(signal)
    if (distanceInfo.channel_count !== targets.length) {
      throw new Error(
        `距离测试声道数不一致：需要 ${targets.length}，实际 ${distanceInfo.channel_count}`,
      )
    }

    onProgress({
      stage: 'distance',
      message: `准备 ${distanceInfo.channel_count} 声道 × ${distanceInfo.repeats} 轮距离探测`,
      progress: 0,
      activeChannels: [],
    })
    throwIfAborted(signal)

    measurementPeer.send({
      type: 'measurement-point',
      point: 1,
      total: 1,
      name: `联合测量 · 距离补偿 · ${distanceInfo.channel_count} 声道 × ${distanceInfo.repeats} 轮`,
    })
    const staleTargets = reusedSession
      ? targets.filter((target) => (
          measurementRecordResults.value[target.key] !== undefined
        ))
      : []
    await invalidateOldTargetResults(staleTargets, mainPointNumber)
    throwIfAborted(signal)
    distanceCompensation.value = null

    beginCapture()
    await abortableDelay(CAPTURE_START_DELAY_MS, signal)
    const distanceStartedAt = performance.now()
    const distanceDurationMs = (
      Number.isFinite(distanceInfo.duration_seconds)
      && distanceInfo.duration_seconds > 0
    )
      ? distanceInfo.duration_seconds * 1_000
      : 1
    distanceProgressTimer = setInterval(() => {
      if (signal.aborted) {
        clearDistanceProgressTimer()
        return
      }
      const elapsedMs = Math.max(0, performance.now() - distanceStartedAt)
      onProgress({
        stage: 'distance',
        message: `正在执行 ${distanceInfo.channel_count} 声道 × ${distanceInfo.repeats} 轮距离探测`,
        progress: Math.min(0.99, elapsedMs / distanceDurationMs),
        activeChannels: [],
      })
    }, DISTANCE_PROGRESS_INTERVAL_MS)
    try {
      await playDistanceTestSignal(outputDeviceId)
    } catch (error) {
      if (signal.aborted) throw createAbortError()
      throw error
    } finally {
      clearDistanceProgressTimer()
    }
    throwIfAborted(signal)
    await abortableDelay(CAPTURE_TAIL_DELAY_MS, signal)
    throwIfAborted(signal)
    await endCapture()
    throwIfAborted(signal)
    const distanceAudio = takeCapturedAudio()
    const compensation = await submitDistanceRecording(
      distanceAudio.sampleRate,
      distanceAudio.samples,
    )
    distanceCompensation.value = compensation
    throwIfAborted(signal)
    const timings = validateDistanceCompensation(compensation, targets)

    onProgress({
      stage: 'distance',
      message: '三轮距离探测与时钟拟合已完成',
      progress: 1,
      activeChannels: [],
    })
    throwIfAborted(signal)

    measurementPeer.send({
      type: 'measurement-point',
      point: mainPointNumber,
      total: session.measurement_points.length || 1,
      name: '主听音位 · 摆位与距离联合扫频',
    })

    const responses = new Map<number, MeasurementResult>()
    for (let index = 0; index < targets.length; index++) {
      throwIfAborted(signal)
      const target = targets[index]
      const activeChannels = activeChannelsForSweep(
        layoutId,
        target.channel.output_channel,
      )
      onProgress({
        stage: 'sweep',
        message: `正在采集${target.channel.label}正式扫频（${index + 1}/${targets.length}）`,
        progress: index / targets.length,
        activeChannels: activeChannels.length ? activeChannels : [target.id],
      })
      throwIfAborted(signal)

      let result: MeasurementResult
      try {
        beginCapture()
        await abortableDelay(SWEEP_NOISE_DELAY_MS, signal)
        await playMeasurementSweep(target.channel.output_channel, outputDeviceId)
        throwIfAborted(signal)
        await abortableDelay(SWEEP_TAIL_DELAY_MS, signal)
        throwIfAborted(signal)
        await endCapture()
        throwIfAborted(signal)
        const sweepAudio = takeCapturedAudio()
        result = await submitMeasurementRecording(
          target.key,
          sweepAudio.sampleRate,
          sweepAudio.samples,
        )
      } catch (error) {
        await stopActiveCapture()
        if (signal.aborted || isAbortError(error)) throw createAbortError()
        const message = error instanceof Error ? error.message : String(error)
        await recordMeasurementFailure(target, message, mainPointNumber)
        throw error
      }

      updateMeasurementRecord(target.key, result)
      responses.set(target.key, result)
      throwIfAborted(signal)
      onProgress({
        stage: 'sweep',
        message: `${target.channel.label}正式扫频已完成`,
        progress: (index + 1) / targets.length,
        activeChannels: [],
      })
    }

    const readings: JointReading[] = targets.map((target) => {
      const response = responses.get(target.key)
      const timing = timings.get(target.id)
      if (!response) throw new Error(`缺少 ${target.channel.label} 的正式扫频结果`)
      if (!timing) throw new Error(`缺少 ${target.channel.label} 的距离测试结果`)
      return {
        id: target.id,
        label: target.channel.label,
        response,
        timing,
      }
    })

    onProgress({
      stage: 'analysis',
      message: '正在分析摆位与距离结果',
      progress: 0,
      activeChannels: [],
    })
    throwIfAborted(signal)
    const result = analyzePlacement(readings)
    onProgress({
      stage: 'analysis',
      message: '摆位与距离联合分析已完成',
      progress: 1,
      activeChannels: [],
    })
    return result
  } finally {
    clearDistanceProgressTimer()
    collecting = false
    const captureId = activeCaptureId
    activeCaptureId = null
    if (captureId !== null) {
      try { await measurementPeer.stopMeasurement(captureId) } catch {}
    }
    disposeAudio?.()
    captured = []
    capturedSampleRate = null
  }
}

async function invalidateOldTargetResults(
  targets: TargetChannel[],
  mainPointNumber: number,
): Promise<void> {
  let firstError: unknown = null
  for (const target of targets) {
    try {
      await markMeasurementFailed(target.key, false, OLD_RESULT_INVALIDATED)
      markMeasurementRecordFailed(target.key, {
        measurement_key: target.key,
        point_index: mainPointNumber,
        channel_index: target.channelIndex,
        channel_label: target.channel.label,
        attempt: 1,
        error: OLD_RESULT_INVALIDATED,
        failed_at: Math.floor(Date.now() / 1_000),
      })
    } catch (error) {
      if (firstError === null) firstError = error
    }
  }
  if (firstError !== null) throw firstError
}

async function recordMeasurementFailure(
  target: TargetChannel,
  message: string,
  mainPointNumber: number,
): Promise<void> {
  try {
    await markMeasurementFailed(target.key, false, message)
  } catch {}
  markMeasurementRecordFailed(target.key, {
    measurement_key: target.key,
    point_index: mainPointNumber,
    channel_index: target.channelIndex,
    channel_label: target.channel.label,
    attempt: 1,
    error: message,
    failed_at: Math.floor(Date.now() / 1_000),
  })
}

function validateDistanceCompensation(
  compensation: DistanceCompensationResult,
  targets: TargetChannel[],
): Map<SpeakerChannelId, DistanceChannelCompensation> {
  const timings = new Map<SpeakerChannelId, DistanceChannelCompensation>()
  for (const target of targets) {
    const matches = compensation.channels.filter((channel) => channel.id === target.id)
    if (matches.length !== 1) {
      throw new Error(`距离测试缺少 ${target.channel.label} 的唯一结果`)
    }
    const timing = matches[0]
    if (timing.output_channel !== target.channel.output_channel) {
      throw new Error(`${target.channel.label}的距离结果与输出声道不匹配`)
    }
    timings.set(target.id, timing)
  }
  return timings
}

function isSpeakerChannelId(value: string): value is SpeakerChannelId {
  return SPEAKER_CHANNEL_IDS.has(value)
}

function createAbortError(): Error {
  const error = new Error('联合测量已取消')
  error.name = 'AbortError'
  return error
}

function throwIfAborted(signal: AbortSignal): void {
  if (signal.aborted) throw createAbortError()
}

function isAbortError(error: unknown): boolean {
  return typeof error === 'object'
    && error !== null
    && 'name' in error
    && (error as { name?: unknown }).name === 'AbortError'
}

function abortableDelay(ms: number, signal: AbortSignal): Promise<void> {
  if (signal.aborted) return Promise.reject(createAbortError())
  return new Promise((resolve, reject) => {
    let timer: ReturnType<typeof setTimeout>
    const onAbort = () => {
      clearTimeout(timer)
      reject(createAbortError())
    }
    timer = setTimeout(() => {
      signal.removeEventListener('abort', onAbort)
      resolve()
    }, ms)
    signal.addEventListener('abort', onAbort, { once: true })
  })
}
