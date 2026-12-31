import type { DistanceChannelCompensation } from '../services/backend'
import type {
  JointPair,
  JointReading,
  JointResult,
  JointSpeaker,
} from './jointPlacement'
import { compareResponses, pairHints } from './placementAdvice.ts'
import type { SpeakerChannelId } from './speakerLayouts'

const LEVEL_LIMIT_DB = 3
const SHAPE_LIMIT_DB = 5.5
const ARRIVAL_BASE_LIMIT_MS = 0.5
const MAX_REPEATABILITY_MS = 0.75
const TRIM_MIN_DIFFERENCE_DB = 0.5
const TRIM_MAX_DB = 6
const MIN_RESPONSE_BINS = 8

interface PairDefinition {
  label: JointPair['label']
  left: SpeakerChannelId
  right: SpeakerChannelId
}

const PAIR_DEFINITIONS: PairDefinition[] = [
  { label: '前置', left: 'front-left', right: 'front-right' },
  { label: '环绕', left: 'surround-left', right: 'surround-right' },
]

const CHANNEL_NAMES: Record<SpeakerChannelId, string> = {
  'front-left': '左前置',
  'front-right': '右前置',
  center: '中置',
  subwoofer: '低音声道',
  'surround-left': '左环绕',
  'surround-right': '右环绕',
}

interface SpeakerDraft {
  trimDb: number
  needsCheck: boolean
  details: string[]
}

function hasValidTimingData(timing: DistanceChannelCompensation): boolean {
  return (
    Number.isFinite(timing.arrival_offset_ms)
    && Number.isFinite(timing.repeatability_ms)
    && timing.repeatability_ms >= 0
  )
}

function hasStableRepeatability(timing: DistanceChannelCompensation): boolean {
  return (
    hasValidTimingData(timing)
    && timing.repeatability_ms <= MAX_REPEATABILITY_MS
  )
}

function arrivalUncertainty(
  first: DistanceChannelCompensation,
  second: DistanceChannelCompensation,
): number {
  return (
    Math.max(0, first.repeatability_ms)
    + Math.max(0, second.repeatability_ms)
  )
}

function conciseTime(value: number): string {
  return Math.abs(value).toFixed(2)
}

function isValidResponse(reading: JointReading): boolean {
  // compareResponses enforces the shared 200-4000 Hz grid and eight-bin floor.
  return compareResponses(reading.response, reading.response) !== null
}

export function analyzePlacement(readings: JointReading[]): JointResult {
  const uniqueReadings = new Map<SpeakerChannelId, JointReading>()
  for (const reading of readings) {
    if (!uniqueReadings.has(reading.id)) uniqueReadings.set(reading.id, reading)
  }

  const drafts = new Map<SpeakerChannelId, SpeakerDraft>()
  for (const reading of uniqueReadings.values()) {
    drafts.set(reading.id, { trimDb: 0, needsCheck: false, details: [] })
  }

  function draft(id: SpeakerChannelId): SpeakerDraft | undefined {
    return drafts.get(id)
  }

  function addDetail(id: SpeakerChannelId, text: string) {
    const target = draft(id)
    if (!target || !text || target.details.includes(text)) return
    target.details.push(text)
  }

  function markForCheck(id: SpeakerChannelId) {
    const target = draft(id)
    if (target) target.needsCheck = true
  }

  const pairs: JointPair[] = []

  for (const definition of PAIR_DEFINITIONS) {
    const left = uniqueReadings.get(definition.left)
    const right = uniqueReadings.get(definition.right)
    if (!left && !right) continue

    if (!left || !right) {
      const present = left ?? right
      const missing = left ? definition.right : definition.left
      pairs.push({
        label: definition.label,
        left: definition.left,
        right: definition.right,
        levelDifferenceDb: 0,
        arrivalDifferenceMs: 0,
        shapeDifferenceDb: 0,
        passed: false,
      })
      markForCheck(present!.id)
      addDetail(
        present!.id,
        `${definition.label}成对核查缺少${CHANNEL_NAMES[missing]}的有效读数，无法完成比较。`
        + '请补齐左右两侧读数后重新联合测试。',
      )
      continue
    }

    const comparison = compareResponses(left.response, right.response)
    const responseValid = comparison !== null
    const levelDifferenceDb = comparison?.levelDifferenceDb ?? 0
    const shapeDifferenceDb = comparison?.shapeDifferenceDb ?? 0

    const finiteArrival = (
      Number.isFinite(left.timing.arrival_offset_ms)
      && Number.isFinite(right.timing.arrival_offset_ms)
    )
    const arrivalDifferenceMs = finiteArrival
      ? left.timing.arrival_offset_ms - right.timing.arrival_offset_ms
      : 0
    const finiteTiming = (
      hasValidTimingData(left.timing)
      && hasValidTimingData(right.timing)
    )
    const leftQuality = hasStableRepeatability(left.timing)
    const rightQuality = hasStableRepeatability(right.timing)
    const uncertainty = finiteTiming
      ? arrivalUncertainty(left.timing, right.timing)
      : 0
    const arrivalLimitMs = Math.max(ARRIVAL_BASE_LIMIT_MS, uncertainty)
    const arrivalPassed = (
      finiteArrival
      && leftQuality
      && rightQuality
      && Math.abs(arrivalDifferenceMs) <= arrivalLimitMs
    )
    const passed = (
      responseValid
      && Math.abs(levelDifferenceDb) <= LEVEL_LIMIT_DB
      && shapeDifferenceDb <= SHAPE_LIMIT_DB
      && arrivalPassed
    )

    pairs.push({
      label: definition.label,
      left: definition.left,
      right: definition.right,
      levelDifferenceDb,
      arrivalDifferenceMs,
      shapeDifferenceDb,
      passed,
    })

    const hints = pairHints(
      definition.left,
      definition.right,
      comparison,
      finiteTiming ? [left.timing, right.timing] : undefined,
    )
    for (const hint of hints) {
      markForCheck(hint.channel)
      addDetail(hint.channel, hint.text)
    }

    if (!responseValid) {
      markForCheck(left.id)
      markForCheck(right.id)
      const message = (
        `${definition.label}成对比较未取得足够的有效频响：200 Hz–4 kHz 至少需要 `
        + `${MIN_RESPONSE_BINS} 个共同有效频点。请检查两侧声道输出、音量、`
        + '麦克风拾音与遮挡后重新联合测试。'
      )
      addDetail(left.id, message)
      addDetail(right.id, message)
    }

    if (!finiteTiming) {
      for (const reading of [left, right]) {
        if (hasValidTimingData(reading.timing)) continue
        markForCheck(reading.id)
        addDetail(
          reading.id,
          `${reading.label}的相对到达时间或重复性数据无效，无法核查${definition.label}`
          + '到达质量。请重新完成三轮相对到达测试。',
        )
      }
    } else {
      for (const reading of [left, right]) {
        if (hasStableRepeatability(reading.timing)) continue
        markForCheck(reading.id)
        addDetail(
          reading.id,
          `${reading.label}的三轮相对到达重复性为 ${conciseTime(reading.timing.repeatability_ms)} ms，`
          + `超出 ${MAX_REPEATABILITY_MS.toFixed(2)} ms 的稳定范围。请减少移动与环境噪声后`
          + '重新联合测试；不据此换算距离或方向。',
        )
      }
    }

    if (responseValid && Math.abs(levelDifferenceDb) >= TRIM_MIN_DIFFERENCE_DB) {
      const louder = levelDifferenceDb > 0 ? left : right
      const attenuation = Math.min(Math.abs(levelDifferenceDb), TRIM_MAX_DB)
      const louderDraft = draft(louder.id)
      if (louderDraft) louderDraft.trimDb = -attenuation
      const capped = Math.abs(levelDifferenceDb) > TRIM_MAX_DB
        ? `（差值较大，软件衰减上限为 ${TRIM_MAX_DB.toFixed(1)} dB）`
        : ''
      addDetail(
        louder.id,
        `${louder.label}在主位 200 Hz–4 kHz 的平均电平比${definition.label}对侧高 `
        + `${Math.abs(levelDifferenceDb).toFixed(1)} dB。软件电平配平只衰减较响的本声道约 `
        + `${attenuation.toFixed(1)} dB${capped}，不提升较轻侧；最终衰减值以正式主位测量为准。`,
      )
    }

    if (passed) {
      const summary = (
        `${definition.label}成对核查通过：200 Hz–4 kHz 平均电平差 `
        + `${Math.abs(levelDifferenceDb).toFixed(1)} dB、归一化频响形状差 `
        + `${shapeDifferenceDb.toFixed(1)} dB，到达差 ${conciseTime(arrivalDifferenceMs)} ms `
        + `（合计重复不确定度 ${conciseTime(uncertainty)} ms，阈值 ${conciseTime(arrivalLimitMs)} ms）。`
        + '当前无需调整摆位；移动音箱或改动声道延时后需重新联合测试。'
      )
      addDetail(left.id, summary)
      addDetail(right.id, summary)
    }
  }

  const center = uniqueReadings.get('center')
  if (center) {
    if (isValidResponse(center)) {
      addDetail(
        center.id,
        '中置有效频响覆盖 200 Hz–4 kHz（至少 8 个共同有效频点），可用于本次摆位核查；'
        + '移动中置或改动声道设置后需重新联合测试。',
      )
    } else {
      markForCheck(center.id)
      addDetail(
        center.id,
        `${center.label}的有效频响不足：200 Hz–4 kHz 内有效频点少于 `
        + `${MIN_RESPONSE_BINS} 个。请检查中置声道输出、音量、麦克风拾音与遮挡后重新联合测试。`,
      )
    }

    if (!hasValidTimingData(center.timing)) {
      markForCheck(center.id)
      addDetail(
        center.id,
        `${center.label}的相对到达时间或重复性数据无效，无法核查相对到达质量。`
        + '请重新完成三轮相对到达测试，不据此调整摆位或延时。',
      )
    } else if (!hasStableRepeatability(center.timing)) {
      markForCheck(center.id)
      addDetail(
        center.id,
        `${center.label}的三轮相对到达重复性为 ${conciseTime(center.timing.repeatability_ms)} ms，`
        + `超出 ${MAX_REPEATABILITY_MS.toFixed(2)} ms 的稳定范围。请减少移动与环境噪声后重新`
        + '联合测试；不据此换算距离或方向。',
      )
    } else {
      const frontLeft = uniqueReadings.get('front-left')
      const frontRight = uniqueReadings.get('front-right')
      const frontsReady = (
        frontLeft
        && frontRight
        && hasStableRepeatability(frontLeft.timing)
        && hasStableRepeatability(frontRight.timing)
      )
      if (frontsReady && frontLeft && frontRight) {
        const frontAverage = (
          frontLeft.timing.arrival_offset_ms
          + frontRight.timing.arrival_offset_ms
        ) / 2
        const relativeArrival = (
          center.timing.arrival_offset_ms - frontAverage
        )
        addDetail(
          center.id,
          `${center.label}相对到达测量有效：相对前置平均到达${relativeArrival > 0 ? '偏晚' : '偏早'} `
          + `${conciseTime(relativeArrival)} ms，三轮重复性 ${conciseTime(center.timing.repeatability_ms)} ms，`
          + `处于 ${MAX_REPEATABILITY_MS.toFixed(2)} ms 的稳定范围内。相对到达差交由正式距离补偿`
          + '统一对齐，保持当前中置位置与功放延时；移动或改动延时后需重新联合测试。'
          + '该读数不能换算绝对距离，也不能判断左右方向。',
        )
      } else {
        addDetail(
          center.id,
          `${center.label}相对到达重复性为 ${conciseTime(center.timing.repeatability_ms)} ms，`
          + `处于 ${MAX_REPEATABILITY_MS.toFixed(2)} ms 的稳定范围内，中置相对到达测量有效。`
          + '保持当前中置位置与功放延时，移动或改动延时后需重新联合测试；'
          + '该读数不能换算绝对距离或判断左右方向。',
        )
      }
    }
  }

  const subwoofer = uniqueReadings.get('subwoofer')
  if (subwoofer) {
    addDetail(
      subwoofer.id,
      `${subwoofer.label}不参与联合摆位的左右成对比较，也不生成软件衰减；`
      + '保持由功放低音管理、分频与相位设置处理。',
    )
  }

  for (const definition of PAIR_DEFINITIONS) {
    const left = uniqueReadings.get(definition.left)
    const right = uniqueReadings.get(definition.right)
    if (!left || !right) continue
    const pair = pairs.find((item) => (
      item.label === definition.label
      && item.left === definition.left
      && item.right === definition.right
    ))
    if (!pair || pair.passed) continue
    for (const reading of [left, right]) {
      if (draft(reading.id)?.details.length) continue
      addDetail(
        reading.id,
        `${definition.label}成对核查未通过。请结合另一侧读数和功放声道设置检查本侧摆位，`
        + '调整后重新联合测试；本分析不据此推算绝对几何距离或左右方向。',
      )
    }
  }

  const speakers: JointSpeaker[] = [...uniqueReadings.values()].map((reading) => {
    const state = draft(reading.id)!
    return {
      id: reading.id,
      label: reading.label,
      timing: reading.timing,
      trimDb: state.trimDb,
      needsCheck: state.needsCheck,
      details: state.details,
    }
  })

  const centerNeedsCheck = center ? !!draft(center.id)?.needsCheck : false
  const passed = (
    pairs.length > 0
    && pairs.every((pair) => pair.passed)
    && !centerNeedsCheck
  )

  return { passed, speakers, pairs }
}
