export const GRAPHIC_EQ_MIN_GAIN = -6
export const GRAPHIC_EQ_MAX_GAIN = 6
export const GRAPHIC_EQ_GAIN_STEP = 0.5
export const GRAPHIC_EQ_FILTER_Q = 4.32
export const GRAPHIC_EQ_SAMPLE_RATE = 48_000

export function clampGraphicEqGain(value: number): number {
  if (!Number.isFinite(value)) return 0
  const clamped = Math.max(GRAPHIC_EQ_MIN_GAIN, Math.min(GRAPHIC_EQ_MAX_GAIN, value))
  return Math.round(clamped * 10) / 10
}

export function snapGraphicEqGain(value: number): number {
  if (!Number.isFinite(value)) return 0
  const clamped = Math.max(GRAPHIC_EQ_MIN_GAIN, Math.min(GRAPHIC_EQ_MAX_GAIN, value))
  const snapped = Math.round(clamped / GRAPHIC_EQ_GAIN_STEP) * GRAPHIC_EQ_GAIN_STEP
  return clampGraphicEqGain(snapped)
}

export function quantizeGraphicEqGain(value: number, step = 0.1): number {
  if (!Number.isFinite(value) || !Number.isFinite(step) || step <= 0) return 0
  const clamped = Math.max(GRAPHIC_EQ_MIN_GAIN, Math.min(GRAPHIC_EQ_MAX_GAIN, value))
  const tolerance = 1e-9 * Math.sign(clamped || 1)
  const snapped = Math.round(clamped / step + tolerance) * step
  return clampGraphicEqGain(snapped)
}

export function normalizeGraphicEqValues(
  values: readonly number[] | null | undefined,
  count = 32,
): number[] {
  return Array.from({ length: count }, (_, index) => clampGraphicEqGain(values?.[index] ?? 0))
}

export function graphicEqValuesEqual(
  left: readonly number[],
  right: readonly number[],
): boolean {
  return left.length === right.length
    && left.every((value, index) => Math.abs(value - right[index]) < 0.001)
}

export function formatGraphicEqGain(value: number): string {
  const rounded = Math.round(clampGraphicEqGain(value) * 10) / 10
  return `${rounded > 0 ? '+' : ''}${rounded.toFixed(1)}`
}

export function formatGraphicEqFrequency(frequency: number): string {
  if (!Number.isFinite(frequency)) return '— Hz'
  if (frequency >= 1_000) {
    return `${Number((frequency / 1_000).toFixed(3))} kHz`
  }
  return `${Number(frequency.toFixed(1))} Hz`
}

export function formatGraphicEqTick(frequency: number): string {
  if (frequency >= 1_000) {
    return `${Number((frequency / 1_000).toFixed(2))}k`
  }
  return `${Math.round(frequency)}`
}

export function graphicEqAxisOpacity(db: number): number {
  const distance = Math.min(6, Math.abs(clampGraphicEqGain(db)))
  const values = [1, 0.9, 0.82, 0.76, 0.72, 0.68, 0.6]
  const lower = Math.floor(distance)
  const fraction = distance - lower
  if (lower >= 6) return values[6]
  return values[lower] + (values[lower + 1] - values[lower]) * fraction
}

export function graphicEqFrequencyRatio(
  frequency: number,
  minimum = 20,
  maximum = 20_000,
): number {
  const clamped = Math.max(minimum, Math.min(maximum, frequency))
  return Math.log(clamped / minimum) / Math.log(maximum / minimum)
}

export function logFrequencySamples(
  count: number,
  minimum = 20,
  maximum = 20_000,
): number[] {
  if (count <= 1) return [minimum]
  const ratio = maximum / minimum
  return Array.from(
    { length: count },
    (_, index) => minimum * ratio ** (index / (count - 1)),
  )
}

export function peakingFilterMagnitudeDb(
  evaluationFrequency: number,
  centerFrequency: number,
  gainDb: number,
  q = GRAPHIC_EQ_FILTER_Q,
  sampleRate = GRAPHIC_EQ_SAMPLE_RATE,
): number {
  if (
    !Number.isFinite(evaluationFrequency)
    || !Number.isFinite(centerFrequency)
    || !Number.isFinite(gainDb)
    || !Number.isFinite(q)
    || !Number.isFinite(sampleRate)
    || evaluationFrequency <= 0
    || centerFrequency <= 0
    || sampleRate <= 0
    || q <= 0
    || Math.abs(gainDb) < 0.05
  ) {
    return 0
  }

  const amplitude = 10 ** (gainDb / 40)
  const omega = (2 * Math.PI * centerFrequency) / sampleRate
  const alpha = Math.sin(omega) / (2 * q)
  const cosine = Math.cos(omega)
  const b0 = 1 + alpha * amplitude
  const b1 = -2 * cosine
  const b2 = 1 - alpha * amplitude
  const a0 = 1 + alpha / amplitude
  const a1 = -2 * cosine
  const a2 = 1 - alpha / amplitude

  const evaluationOmega = (2 * Math.PI * evaluationFrequency) / sampleRate
  const cosine1 = Math.cos(evaluationOmega)
  const sine1 = Math.sin(evaluationOmega)
  const cosine2 = Math.cos(2 * evaluationOmega)
  const sine2 = Math.sin(2 * evaluationOmega)
  const numeratorReal = b0 + b1 * cosine1 + b2 * cosine2
  const numeratorImaginary = -(b1 * sine1 + b2 * sine2)
  const denominatorReal = a0 + a1 * cosine1 + a2 * cosine2
  const denominatorImaginary = -(a1 * sine1 + a2 * sine2)
  const magnitude = Math.hypot(numeratorReal, numeratorImaginary)
    / Math.max(Math.hypot(denominatorReal, denominatorImaginary), 1e-18)
  return 20 * Math.log10(Math.max(magnitude, 1e-12))
}

export function graphicEqResponseDb(
  gains: readonly number[],
  evaluationFrequencies: readonly number[],
  bandFrequencies: readonly number[],
  sampleRate = GRAPHIC_EQ_SAMPLE_RATE,
  q = GRAPHIC_EQ_FILTER_Q,
): number[] {
  const activeBands = bandFrequencies
    .map((frequency, index) => ({
      frequency,
      gain: clampGraphicEqGain(gains[index] ?? 0),
    }))
    .filter((band) => Math.abs(band.gain) >= 0.05)

  return evaluationFrequencies.map((frequency) => {
    if (!activeBands.length) return 0
    const magnitude = activeBands.reduce(
      (product, band) => product * 10 ** (
        peakingFilterMagnitudeDb(
          frequency,
          band.frequency,
          band.gain,
          q,
          sampleRate,
        ) / 20
      ),
      1,
    )
    return 20 * Math.log10(Math.max(magnitude, 1e-12))
  })
}

export function monotoneCubicGraphicEqCurve(
  gains: readonly number[],
  evaluationFrequencies: readonly number[],
  bandFrequencies: readonly number[],
): number[] {
  const count = Math.min(gains.length, bandFrequencies.length)
  if (count === 0) return evaluationFrequencies.map(() => 0)
  if (count === 1) {
    const value = clampGraphicEqGain(gains[0])
    return evaluationFrequencies.map(() => value)
  }

  const x = bandFrequencies.slice(0, count).map((frequency) => Math.log(Math.max(frequency, 1e-6)))
  const y = gains.slice(0, count).map((gain) => clampGraphicEqGain(gain))
  const intervals = Array.from({ length: count - 1 }, (_, index) => x[index + 1] - x[index])
  const slopes = intervals.map((interval, index) => (
    Math.abs(interval) > 1e-12 ? (y[index + 1] - y[index]) / interval : 0
  ))
  const tangents = new Array<number>(count).fill(0)

  for (let index = 1; index < count - 1; index++) {
    const before = slopes[index - 1]
    const after = slopes[index]
    if (before * after <= 0) continue
    const weightBefore = 2 * intervals[index] + intervals[index - 1]
    const weightAfter = intervals[index] + 2 * intervals[index - 1]
    tangents[index] = (weightBefore + weightAfter)
      / (weightBefore / before + weightAfter / after)
  }

  const endpointTangent = (
    firstInterval: number,
    secondInterval: number,
    firstSlope: number,
    secondSlope: number,
  ): number => {
    let tangent = (
      (2 * firstInterval + secondInterval) * firstSlope
      - firstInterval * secondSlope
    ) / Math.max(firstInterval + secondInterval, 1e-12)
    if (tangent * firstSlope <= 0) {
      tangent = 0
    } else if (firstSlope * secondSlope <= 0 && Math.abs(tangent) > 3 * Math.abs(firstSlope)) {
      tangent = 3 * firstSlope
    }
    return tangent
  }

  if (count === 2) {
    tangents[0] = slopes[0]
    tangents[count - 1] = slopes[0]
  } else {
    tangents[0] = endpointTangent(intervals[0], intervals[1], slopes[0], slopes[1])
    tangents[count - 1] = endpointTangent(
      intervals[count - 2],
      intervals[count - 3],
      slopes[count - 2],
      slopes[count - 3],
    )
  }

  return evaluationFrequencies.map((frequency) => {
    if (!Number.isFinite(frequency) || frequency <= bandFrequencies[0]) return y[0]
    if (frequency >= bandFrequencies[count - 1]) return y[count - 1]
    const position = Math.log(Math.max(frequency, 1e-6))
    let upper = 1
    while (upper < count - 1 && x[upper] < position) upper++
    const lower = upper - 1
    const interval = intervals[lower]
    if (Math.abs(position - x[lower]) < 1e-12) return y[lower]
    if (Math.abs(interval) < 1e-12) return y[upper]
    const t = Math.max(0, Math.min(1, (position - x[lower]) / interval))
    const t2 = t * t
    const t3 = t2 * t
    const value = (
      (2 * t3 - 3 * t2 + 1) * y[lower]
      + (t3 - 2 * t2 + t) * interval * tangents[lower]
      + (-2 * t3 + 3 * t2) * y[upper]
      + (t3 - t2) * interval * tangents[upper]
    )
    const minimum = Math.min(y[lower], y[upper])
    const maximum = Math.max(y[lower], y[upper])
    return Math.max(minimum, Math.min(maximum, value))
  })
}

export function interpolateGraphicEqValue(
  x: readonly number[],
  y: readonly number[],
  point: number,
): number {
  if (!x.length || x.length !== y.length) return 0
  if (point <= x[0]) return y[0]
  if (point >= x[x.length - 1]) return y[y.length - 1]
  const upper = x.findIndex((value) => value >= point)
  const lower = Math.max(0, upper - 1)
  const ratio = (point - x[lower]) / Math.max(x[upper] - x[lower], 1e-6)
  return y[lower] + (y[upper] - y[lower]) * ratio
}

export interface GraphicEqPoint {
  index: number
  x: number
  y: number
}

export interface GraphicEqRect {
  left: number
  top: number
  right: number
  bottom: number
}

export function nearestGraphicEqPoint(
  points: readonly GraphicEqPoint[],
  x: number,
  y: number,
  maximumDistance = Number.POSITIVE_INFINITY,
): number {
  let nearest = -1
  let nearestDistanceSquared = maximumDistance * maximumDistance
  for (const point of points) {
    const deltaX = point.x - x
    const deltaY = point.y - y
    const distanceSquared = deltaX * deltaX + deltaY * deltaY
    if (distanceSquared <= nearestDistanceSquared && (nearest < 0 || distanceSquared < nearestDistanceSquared)) {
      nearest = point.index
      nearestDistanceSquared = distanceSquared
    }
  }
  return nearest
}

export interface GraphicEqBubbleOptions {
  anchorX: number
  anchorY: number
  bounds: GraphicEqRect
  obstacles?: readonly GraphicEqRect[]
  width: number
  height: number
  gap?: number
  edgeInset?: number
  obstacleClearance?: number
}

export interface GraphicEqBubblePlacement {
  left: number
  top: number
  arrowX: number
  arrowSide: 'top' | 'bottom'
}

function clampNumber(value: number, minimum: number, maximum: number): number {
  return Math.max(minimum, Math.min(maximum, value))
}

function rectsOverlap(left: GraphicEqRect, right: GraphicEqRect): boolean {
  return left.left < right.right
    && left.right > right.left
    && left.top < right.bottom
    && left.bottom > right.top
}

function expandedRect(rect: GraphicEqRect, amount: number): GraphicEqRect {
  return {
    left: rect.left - amount,
    top: rect.top - amount,
    right: rect.right + amount,
    bottom: rect.bottom + amount,
  }
}

export function placeGraphicEqBubble(options: GraphicEqBubbleOptions): GraphicEqBubblePlacement {
  const {
    anchorX,
    anchorY,
    bounds,
    obstacles = [],
    width,
    height,
    gap = 12,
    edgeInset = 4,
    obstacleClearance = 6,
  } = options
  const minimumLeft = bounds.left + edgeInset
  const maximumLeft = Math.max(minimumLeft, bounds.right - edgeInset - width)
  const minimumTop = bounds.top + edgeInset
  const maximumTop = Math.max(minimumTop, bounds.bottom - edgeInset - height)
  const idealLeft = clampNumber(anchorX - width / 2, minimumLeft, maximumLeft)
  const xCandidates: number[] = []

  const addXCandidate = (value: number) => {
    const clamped = clampNumber(value, minimumLeft, maximumLeft)
    if (!xCandidates.some((candidate) => Math.abs(candidate - clamped) < 0.5)) {
      xCandidates.push(clamped)
    }
  }

  addXCandidate(idealLeft)
  addXCandidate(minimumLeft)
  addXCandidate(maximumLeft)
  for (const obstacle of obstacles) {
    addXCandidate(obstacle.left - width - obstacleClearance)
    addXCandidate(obstacle.right + obstacleClearance)
  }

  let best: {
    left: number
    top: number
    side: 'top' | 'bottom'
    score: number
  } | null = null
  const expandedObstacles = obstacles.map((obstacle) => expandedRect(obstacle, obstacleClearance))

  for (const placement of ['above', 'below'] as const) {
    const baseTop = placement === 'above'
      ? anchorY - gap - height
      : anchorY + gap
    for (const left of xCandidates) {
      let top = clampNumber(baseTop, minimumTop, maximumTop)
      let settled = false
      for (let pass = 0; pass <= obstacles.length; pass++) {
        const rect = { left, top, right: left + width, bottom: top + height }
        const collision = expandedObstacles.find((obstacle) => rectsOverlap(rect, obstacle))
        if (!collision) {
          settled = true
          break
        }
        const adjustedTop = placement === 'above'
          ? Math.min(top, collision.top - height)
          : Math.max(top, collision.bottom)
        if (Math.abs(adjustedTop - top) < 0.1) break
        top = clampNumber(adjustedTop, minimumTop, maximumTop)
      }

      const rect = { left, top, right: left + width, bottom: top + height }
      if (!settled || expandedObstacles.some((obstacle) => rectsOverlap(rect, obstacle))) continue
      if (placement === 'above' && rect.bottom > anchorY - gap + 0.1) continue
      if (placement === 'below' && rect.top < anchorY + gap - 0.1) continue

      const score = (placement === 'above' ? 0 : 12)
        + Math.abs(top - baseTop) * 0.05
        + Math.abs(left - idealLeft) * 0.03
      if (!best || score < best.score) {
        best = { left, top, side: placement === 'above' ? 'bottom' : 'top', score }
      }
    }
  }

  if (!best) {
    const top = clampNumber(anchorY - gap - height, minimumTop, maximumTop)
    best = { left: idealLeft, top, side: 'bottom', score: Number.POSITIVE_INFINITY }
  }

  return {
    left: best.left,
    top: best.top,
    arrowX: clampNumber(anchorX - best.left, Math.min(14, width / 2), Math.max(width - 14, width / 2)),
    arrowSide: best.side,
  }
}
