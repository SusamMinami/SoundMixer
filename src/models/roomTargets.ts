import type { RoomScan, ScannedSpeaker } from '../stores/roomScan'
import type {
  AdviceConfidence,
  PlacementEvidenceSource,
  PlacementHint,
} from './placementAdvice'
import type { SpeakerChannelId } from './speakerLayouts'

const degrees = 180 / Math.PI
const wrap = (angle: number) => ((angle + 540) % 360 + 360) % 360 - 180

const SPEED_OF_SOUND_M_PER_MS = 0.343
const ARRIVAL_BASE_TOLERANCE_M = 0.25
const ARRIVAL_SIGN_TOLERANCE_M = 0.05
const VISUAL_MOVE_TOLERANCE_M = 0.15
const EVIDENCE_MOVE_TOLERANCE_M = 0.08
const VERTICAL_TOLERANCE_M = 0.08
const HEIGHT_SYMMETRY_TOLERANCE_M = 0.08
const VISUAL_ROTATION_TOLERANCE_DEG = 15
const EVIDENCE_ROTATION_TOLERANCE_DEG = 8
const DISTANCE_DIRECTION_TOLERANCE_M = 0.06

export interface SuggestedSpeaker extends ScannedSpeaker {
  confidence: AdviceConfidence
  sources: PlacementEvidenceSource[]
}

export interface AcousticFusionResult {
  targets: SuggestedSpeaker[]
  hints: PlacementHint[]
  checked: PlacementHint[]
}

interface TargetPlan {
  speaker: ScannedSpeaker
  x: number
  y: number
  z: number
  yaw: number
  dx: number
  dy: number
  dz: number
  horizontalShift: number
  verticalShift: number
  towardDistance: number
  turn: number
}

interface PlannedMove extends TargetPlan {
  horizontalMove: boolean
  verticalMove: boolean
  rotate: boolean
  moveSources: PlacementEvidenceSource[]
  rotateSources: PlacementEvidenceSource[]
  moveConfidence: AdviceConfidence
  rotateConfidence: AdviceConfidence
}

interface DelaySupport {
  index: number
  confidence: AdviceConfidence
}

const confidenceRank: Record<AdviceConfidence, number> = {
  low: 0,
  medium: 1,
  high: 2,
}

function higherConfidence(
  left: AdviceConfidence,
  right: AdviceConfidence,
): AdviceConfidence {
  return confidenceRank[left] >= confidenceRank[right] ? left : right
}

function confidenceLabel(value: AdviceConfidence): string {
  return value === 'high' ? '高' : value === 'medium' ? '中' : '低'
}

function addSources(
  current: PlacementEvidenceSource[] | undefined,
  additions: PlacementEvidenceSource[],
): PlacementEvidenceSource[] {
  const result = [...(current ?? [])]
  for (const source of additions) {
    if (!result.includes(source)) result.push(source)
  }
  return result
}

function inferSources(hint: PlacementHint): PlacementEvidenceSource[] {
  if (hint.sources?.length) return [...hint.sources]
  if (hint.delay) return ['arrival']
  if (hint.response?.kind === 'level') return ['level']
  if (hint.response?.kind === 'shape') return ['shape']
  return ['manual']
}

function sourceLabel(source: PlacementEvidenceSource): string {
  switch (source) {
    case 'visual':
      return '视觉扫描'
    case 'arrival':
      return '到达时间差'
    case 'level':
      return '左右电平差'
    case 'shape':
      return '频响形状'
    case 'manual':
      return '补充证据'
  }
}

function describeSources(sources: PlacementEvidenceSource[]): string {
  return sources.map(sourceLabel).join('、')
}

function roundedCentimeters(meters: number): number {
  return Math.max(5, Math.round(Math.abs(meters) / 0.05) * 5)
}

function roundedDegrees(angle: number): number {
  return Math.max(5, Math.round(Math.abs(angle) / 5) * 5)
}

// Targets are listening trials, never corrections sent to the audio backend.
// Use measured pair radii rather than scaling the reference drawing to the room.
export function suggestTargets(
  scan: RoomScan,
  evidence: PlacementHint[] = [],
): AcousticFusionResult {
  const targets: SuggestedSpeaker[] = []
  const hints: PlacementHint[] = []
  const find = (id: SpeakerChannelId) => scan.speakers.find(s => s.id === id)
  const finiteHeights = scan.speakers.map(s => s.y).filter(Number.isFinite)
  const earHeight = Number.isFinite(scan.earHeight)
    ? scan.earHeight
    : finiteHeights.length
      ? finiteHeights.reduce((sum, value) => sum + value, 0) / finiteHeights.length
      : 0

  const range = (speaker: ScannedSpeaker) => (
    Math.hypot(speaker.x, speaker.y - earHeight, speaker.z)
  )
  const horizontalRange = (speaker: ScannedSpeaker) => Math.hypot(speaker.x, speaker.z)
  const uncertain = new Set<SpeakerChannelId>()
  const blockedMove = new Set<SpeakerChannelId>()
  const levelSupported = new Map<SpeakerChannelId, AdviceConfidence>()
  const delaySupport = new Map<SpeakerChannelId, DelaySupport>()
  const conflictingDelay = new Set<number>()
  const processed: PlacementHint[] = evidence.map(hint => ({
    ...hint,
    sources: inferSources(hint),
  }))

  // Relative arrival differences must agree with both the magnitude and the
  // direction of the scanned path difference. A mismatch can come from DSP
  // delay, channel routing or a shifted scan origin, so pause that pair first.
  processed.forEach((hint, index) => {
    if (!hint.delay) return
    const speaker = find(hint.channel)
    const other = find(hint.delay.other)
    if (!speaker || !other || speaker.id === other.id) return
    if (
      !Number.isFinite(hint.delay.ms)
      || hint.delay.ms <= 0
      || !Number.isFinite(hint.delay.uncertaintyMs)
    ) return

    const uncertainty = Math.max(0, hint.delay.uncertaintyMs)
    const visualDifference = range(speaker) - range(other)
    const acousticDifference = hint.delay.ms * SPEED_OF_SOUND_M_PER_MS
    const tolerance = ARRIVAL_BASE_TOLERANCE_M + uncertainty * SPEED_OF_SOUND_M_PER_MS
    const residual = Math.abs(visualDifference - acousticDifference)
    const oppositeDirection = (
      visualDifference < -ARRIVAL_SIGN_TOLERANCE_M
      && acousticDifference > ARRIVAL_SIGN_TOLERANCE_M
    )

    if (residual > tolerance || oppositeDirection) {
      uncertain.add(speaker.id)
      uncertain.add(other.id)
      conflictingDelay.add(index)
      const confidence: AdviceConfidence = residual > tolerance * 2 ? 'high' : 'medium'
      processed[index] = {
        ...hint,
        confidence,
        sources: addSources(hint.sources, ['visual', 'arrival']),
        text: `依据：视觉扫描与到达时间差；可信度：${confidenceLabel(confidence)}。该声道晚到 ${hint.delay.ms.toFixed(2)} ms，按声速折算的相对声程约 ${Math.abs(acousticDifference).toFixed(2)} m，与扫描距离差不符。暂停这一对的位移和旋转建议，先核对功放延时、声道和听音位，再重扫或复测。`,
      }
      return
    }

    delaySupport.set(speaker.id, {
      index,
      confidence: hint.confidence ?? 'medium',
    })
  })

  function pairHeight(left: ScannedSpeaker, right: ScannedSpeaker): number {
    const average = (left.y + right.y) / 2
    if (Math.abs(left.y - right.y) <= HEIGHT_SYMMETRY_TOLERANCE_M) return average
    const leftError = Math.abs(left.y - earHeight)
    const rightError = Math.abs(right.y - earHeight)
    if (Math.abs(leftError - rightError) < 0.02) return average
    // The scanned Y is the cabinet top, so only correct a clear left/right
    // height asymmetry toward the side already closer to ear height.
    return leftError < rightError ? left.y : right.y
  }

  function makePlan(
    speaker: ScannedSpeaker,
    x: number,
    y: number,
    z: number,
  ): TargetPlan {
    const dx = x - speaker.x
    const dy = y - speaker.y
    const dz = z - speaker.z
    const radius = horizontalRange(speaker)
    return {
      speaker,
      x,
      y,
      z,
      yaw: Math.atan2(-x, -z) * degrees,
      dx,
      dy,
      dz,
      horizontalShift: Math.hypot(dx, dz),
      verticalShift: Math.abs(dy),
      towardDistance: radius > 1e-6
        ? (dx * -speaker.x + dz * -speaker.z) / radius
        : 0,
      turn: wrap(Math.atan2(-x, -z) * degrees - speaker.yaw),
    }
  }

  const rawPlans: TargetPlan[] = []
  const shapeEvidence = new Set<SpeakerChannelId>()

  for (const hint of processed) {
    if (hint.response?.kind === 'shape' || hint.sources?.includes('shape')) {
      shapeEvidence.add(hint.channel)
    }
  }

  function planPair(
    leftId: SpeakerChannelId,
    rightId: SpeakerChannelId,
    angle: number,
  ) {
    const left = find(leftId)
    const right = find(rightId)
    if (!left || !right || left.x >= 0 || right.x <= 0) return
    if (uncertain.has(left.id) || uncertain.has(right.id)) return

    const radius = (horizontalRange(left) + horizontalRange(right)) / 2
    const x = radius * Math.sin(angle / degrees)
    const z = -radius * Math.cos(angle / degrees)
    const height = pairHeight(left, right)
    const leftPlan = makePlan(left, -x, height, z)
    const rightPlan = makePlan(right, x, height, z)
    const pairChannels = [left.id, right.id]

    const levelEvidence = processed
      .map((hint, index) => ({ hint, index }))
      .filter(({ hint }) => (
        hint.response?.kind === 'level'
        && Number.isFinite(hint.response.levelDifferenceDb)
        && pairChannels.includes(hint.channel)
      ))
      .sort((a, b) => (
        Math.abs(b.hint.response?.levelDifferenceDb ?? 0)
        - Math.abs(a.hint.response?.levelDifferenceDb ?? 0)
      ))[0]

    if (levelEvidence) {
      const { hint, index } = levelEvidence
      const quieterId = hint.channel
      const otherId = pairChannels.find(id => id !== quieterId)
      const quieter = quieterId === left.id ? left : right
      const other = otherId === left.id ? left : right
      const quieterRadius = horizontalRange(quieter)
      const otherRadius = horizontalRange(other)
      const distanceDifference = quieterRadius - otherRadius
      const levelDb = Math.abs(hint.response?.levelDifferenceDb ?? 0)
      const confidence = hint.confidence ?? 'medium'
      const visualSources = addSources(hint.sources, ['visual'])

      if (
        distanceDifference > DISTANCE_DIRECTION_TOLERANCE_M
        && (quieterRadius - radius) > 0.02
      ) {
        levelSupported.set(left.id, confidence)
        levelSupported.set(right.id, confidence)
        processed[index] = {
          ...hint,
          sources: visualSources,
          text: `依据：主位平均电平与视觉扫描；可信度：${confidenceLabel(confidence)}。比另一侧低 ${levelDb.toFixed(1)} dB，扫描也显示该侧更远。先排除增益、遮挡和朝向差异，再考虑成对校准距离并复测。`,
        }
      } else if (
        distanceDifference < -DISTANCE_DIRECTION_TOLERANCE_M
        && (quieterRadius - radius) < -0.02
      ) {
        blockedMove.add(left.id)
        blockedMove.add(right.id)
        const conflictConfidence = higherConfidence(confidence, 'medium')
        processed[index] = {
          ...hint,
          confidence: conflictConfidence,
          sources: visualSources,
          text: `依据：主位平均电平与视觉扫描；可信度：${confidenceLabel(conflictConfidence)}。比另一侧低 ${levelDb.toFixed(1)} dB，但扫描显示该侧反而更近，距离无法解释这部分电平差。暂停这一对的水平位移建议，先检查增益、遮挡、朝向和房间反射后复测。`,
        }

        for (const channel of pairChannels) {
          const support = delaySupport.get(channel)
          if (!support) continue
          const arrivalHint = processed[support.index]
          processed[support.index] = {
            ...arrivalHint,
            sources: addSources(arrivalHint.sources, ['visual']),
            text: '依据：视觉扫描、到达时间差与左右电平差；可信度：中。到达差方向与扫描距离一致，但左右电平差给出相反线索。暂停这一对的水平位移建议，先核对功放延时、增益、遮挡和朝向后复测。',
          }
        }
      } else {
        processed[index] = {
          ...hint,
          sources: visualSources,
          text: `依据：主位平均电平与视觉扫描；可信度：${confidenceLabel(confidence)}。比另一侧低 ${levelDb.toFixed(1)} dB，扫描显示两侧距离接近。优先检查增益、遮挡、朝向或房间反射，暂不建议据此移动。`,
        }
      }
    }

    rawPlans.push(leftPlan, rightPlan)
  }

  planPair('front-left', 'front-right', 30)
  planPair('surround-left', 'surround-right', 110)
  const center = find('center')
  if (center && center.z < 0 && !uncertain.has(center.id)) {
    rawPlans.push(makePlan(center, 0, center.y, center.z))
  }

  const plans: PlannedMove[] = rawPlans.map((plan) => {
    const { speaker } = plan
    const related = processed.filter(hint => hint.channel === speaker.id)
    const genericMove = related.some(hint => (
      hint.action === 'move' && !hint.delay && !hint.response
    ))
    const genericRotate = related.some(hint => {
      if (hint.action !== 'rotate' || hint.response) return false
      const shapeOnly = hint.sources?.length === 1 && hint.sources[0] === 'shape'
      return !shapeOnly
    })

    const arrival = delaySupport.get(speaker.id)
    const arrivalSupportsHorizontal = Boolean(arrival) && plan.towardDistance > 0.02
    const arrivalSupportsVertical = (
      Boolean(arrival)
      && plan.dy < -0.04
      && speaker.y > earHeight + 0.04
    )
    const levelSupportConfidence = levelSupported.get(speaker.id)
    const levelSupports = Boolean(levelSupportConfidence) && plan.horizontalShift > 0.02
    const acousticMoveSupport = arrivalSupportsHorizontal || levelSupports
    const moveThreshold = acousticMoveSupport || genericMove
      ? EVIDENCE_MOVE_TOLERANCE_M
      : VISUAL_MOVE_TOLERANCE_M
    const isBlocked = blockedMove.has(speaker.id)
    const horizontalMove = !isBlocked && plan.horizontalShift > moveThreshold
    const verticalMove = plan.verticalShift > VERTICAL_TOLERANCE_M

    const moveSources: PlacementEvidenceSource[] = ['visual']
    if (horizontalMove && arrival && arrivalSupportsHorizontal) {
      moveSources.push('arrival')
    }
    if (
      verticalMove
      && arrival
      && arrivalSupportsVertical
      && !moveSources.includes('arrival')
    ) {
      moveSources.push('arrival')
    }
    if (horizontalMove && levelSupports) moveSources.push('level')
    if (genericMove && (horizontalMove || verticalMove)) moveSources.push('manual')

    const acousticConfidences: AdviceConfidence[] = []
    if (moveSources.includes('arrival') && arrival) {
      acousticConfidences.push(arrival.confidence)
    }
    if (moveSources.includes('level') && levelSupportConfidence) {
      acousticConfidences.push(levelSupportConfidence)
    }
    const acousticAgreement = (
      acousticConfidences.length >= 2
      && acousticConfidences.every(value => value !== 'low')
    )
    let moveConfidence: AdviceConfidence = 'low'
    if (horizontalMove) {
      if (plan.horizontalShift > VISUAL_MOVE_TOLERANCE_M) {
        moveConfidence = acousticAgreement ? 'high' : 'medium'
      } else {
        moveConfidence = acousticAgreement ? 'medium' : 'low'
      }
    }

    const rotateThreshold = genericRotate
      ? EVIDENCE_ROTATION_TOLERANCE_DEG
      : VISUAL_ROTATION_TOLERANCE_DEG
    const rotate = Math.abs(plan.turn) > rotateThreshold
    const rotateSources: PlacementEvidenceSource[] = ['visual']
    if (
      rotate
      && shapeEvidence.has(speaker.id)
      && Math.abs(plan.turn) > VISUAL_ROTATION_TOLERANCE_DEG
    ) {
      rotateSources.push('shape')
    }
    if (rotate && genericRotate) rotateSources.push('manual')
    const rotateConfidence: AdviceConfidence = rotate
      ? Math.abs(plan.turn) > VISUAL_ROTATION_TOLERANCE_DEG
        ? 'medium'
        : 'low'
      : 'low'

    return {
      ...plan,
      horizontalMove,
      verticalMove,
      rotate,
      moveSources: addSources([], moveSources),
      rotateSources: addSources([], rotateSources),
      moveConfidence,
      rotateConfidence,
    }
  })

  const planByChannel = new Map(plans.map(plan => [plan.speaker.id, plan]))

  // When the scan and arrival evidence disagree, keep other acoustic evidence
  // visible but remove any actionable move wording for the affected channels.
  processed.forEach((hint, index) => {
    if (!uncertain.has(hint.channel) || hint.response?.kind === 'shape') return
    if (hint.delay) {
      if (conflictingDelay.has(index)) return
      processed[index] = {
        ...hint,
        sources: addSources(hint.sources, ['visual']),
        text: '依据：视觉扫描与到达时间差；可信度：中。同一对声道存在相互冲突的到达差或扫描线索，暂停这一对的位移和旋转建议，先核对功放延时、声道和听音位后复测。',
      }
      return
    }
    const visualSources = addSources(hint.sources, ['visual'])
    if (hint.response?.kind === 'level') {
      processed[index] = {
        ...hint,
        sources: visualSources,
        text: `依据：主位平均电平与视觉扫描；可信度：中。当前到达差与扫描距离冲突，电平差暂不用于位移判断。先核对功放延时、声道、增益和遮挡，再复测。`,
      }
    } else {
      processed[index] = {
        ...hint,
        sources: visualSources,
        text: `依据：视觉扫描与到达时间差；可信度：中。当前证据存在冲突，暂停本声道的位移和旋转建议，先核对功放延时、声道和听音位后复测。`,
      }
    }
  })

  // Shape difference alone cannot identify which speaker is rotated. Only
  // keep a rotate target when the scan independently shows a clear yaw error.
  processed.forEach((hint, index) => {
    if (hint.response?.kind !== 'shape') return
    const plan = planByChannel.get(hint.channel)
    const shapeDb = hint.response.shapeDifferenceDb
    const confidence = hint.confidence ?? 'medium'
    const visualSources = addSources(hint.sources, ['visual'])
    if (!Number.isFinite(shapeDb)) return
    if (uncertain.has(hint.channel)) {
      processed[index] = {
        ...hint,
        sources: visualSources,
        text: `依据：主位频响形状与视觉扫描；可信度：${confidenceLabel(confidence)}。两侧频响形状差 ${shapeDb.toFixed(1)} dB，但当前到达差或扫描存在待复核冲突。先核对距离与声道，暂不据此旋转。`,
      }
    } else if (!plan) {
      processed[index] = {
        ...hint,
        sources: visualSources,
        text: `依据：主位频响形状与视觉扫描；可信度：${confidenceLabel(confidence)}。两侧频响形状差 ${shapeDb.toFixed(1)} dB，但扫描未形成可用的左右配对。先核对声道与扫描位置，暂不据此旋转。`,
      }
    } else if (plan.rotate) {
      processed[index] = {
        ...hint,
        sources: visualSources,
        text: `依据：主位频响形状与视觉扫描；可信度：${confidenceLabel(confidence)}。两侧频响形状差 ${shapeDb.toFixed(1)} dB，扫描也显示本侧朝向偏差约 ${roundedDegrees(plan.turn)}°。可核对内倾角，并保持两侧朝向对称后复测。`,
      }
    } else {
      processed[index] = {
        ...hint,
        sources: visualSources,
        text: `依据：主位频响形状与视觉扫描；可信度：${confidenceLabel(confidence)}。两侧频响形状差 ${shapeDb.toFixed(1)} dB；仅凭频响不能判断哪一侧角度异常，扫描也未显示本侧需要明显旋转。先检查距墙、桌面反射、遮挡和高音高度，暂不旋转本侧。`,
      }
    }
  })

  for (const plan of plans) {
    const { speaker } = plan
    const move = plan.horizontalMove || plan.verticalMove
    if (!move && !plan.rotate) continue

    const targetSources: PlacementEvidenceSource[] = []
    if (move) {
      for (const source of plan.moveSources) {
        if (!targetSources.includes(source)) targetSources.push(source)
      }
    }
    if (plan.rotate) {
      for (const source of plan.rotateSources) {
        if (!targetSources.includes(source)) targetSources.push(source)
      }
    }

    let confidence: AdviceConfidence = 'low'
    if (move) confidence = higherConfidence(confidence, plan.moveConfidence)
    if (plan.rotate) confidence = higherConfidence(confidence, plan.rotateConfidence)

    if (move) {
      const parts: string[] = []
      if (plan.horizontalMove) {
        if (Math.abs(plan.dx) >= 0.04) {
          parts.push(`向${plan.dx > 0 ? '右' : '左'}约 ${roundedCentimeters(plan.dx)} cm`)
        }
        if (Math.abs(plan.dz) >= 0.04) {
          parts.push(`向${plan.dz > 0 ? '后' : '前'}约 ${roundedCentimeters(plan.dz)} cm`)
        }
      }
      if (plan.verticalMove && Math.abs(plan.dy) >= 0.04) {
        parts.push(`向${plan.dy > 0 ? '上' : '下'}约 ${roundedCentimeters(plan.dy)} cm`)
      }
      if (!parts.length) {
        if (plan.horizontalMove) parts.push('沿水平方向小幅调整')
        if (plan.verticalMove) parts.push(`向${plan.dy > 0 ? '上' : '下'}小幅调整`)
      }
      const heightNote = plan.verticalMove
        ? '箱顶高度只是近似值，先确认高音单元高度和有足够空间，移动后复测。'
        : '先确认有足够空间，移动后复测。'
      hints.push({
        channel: speaker.id,
        action: 'move',
        confidence: plan.moveConfidence,
        sources: plan.moveSources,
        text: `依据：${describeSources(plan.moveSources)}；可信度：${confidenceLabel(plan.moveConfidence)}。以听音位面向前方为准，可试${parts.join('、')}。${heightNote}`,
      })
    }

    if (plan.rotate) {
      hints.push({
        channel: speaker.id,
        action: 'rotate',
        confidence: plan.rotateConfidence,
        sources: plan.rotateSources,
        text: `依据：${describeSources(plan.rotateSources)}；可信度：${confidenceLabel(plan.rotateConfidence)}。从上方看，可试${plan.turn > 0 ? '逆时针' : '顺时针'}旋转约 ${roundedDegrees(plan.turn)}°，让正面朝向听音位。调整后复测。`,
      })
    }

    targets.push({
      ...speaker,
      x: plan.horizontalMove ? plan.x : speaker.x,
      y: plan.verticalMove ? plan.y : speaker.y,
      z: plan.horizontalMove ? plan.z : speaker.z,
      yaw: plan.rotate ? plan.yaw : speaker.yaw,
      confidence,
      sources: targetSources,
    })
  }

  // Subwoofer placement depends on room modes, not left/right symmetry.
  return { targets, hints, checked: processed }
}
