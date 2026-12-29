import type { MeasurementResult, DistanceChannelCompensation } from '../services/backend'
import type { SpeakerChannelId } from './speakerLayouts'

export type AdviceConfidence = 'low' | 'medium' | 'high'
export type PlacementEvidenceSource = 'visual' | 'arrival' | 'level' | 'shape' | 'manual'

export interface PlacementHint {
  channel: SpeakerChannelId
  action: 'rotate' | 'move'
  text: string
  confidence?: AdviceConfidence
  sources?: PlacementEvidenceSource[]
  delay?: { other: SpeakerChannelId, ms: number, uncertaintyMs: number }
  response?: {
    kind: 'level' | 'shape'
    levelDifferenceDb: number
    shapeDifferenceDb: number
  }
}

type Response = Pick<MeasurementResult, 'frequencies_hz' | 'magnitude_db'>
export function compareResponses(left: Response, right: Response) {
  let delta = 0
  let squares = 0
  let count = 0
  left.frequencies_hz.forEach((hz, i) => {
    if (hz < 200 || hz > 4000 || hz !== right.frequencies_hz[i]) return
    const difference = left.magnitude_db[i] - right.magnitude_db[i]
    if (!Number.isFinite(difference)) return
    delta += difference
    squares += difference * difference
    count++
  })
  if (count < 8) return null
  const levelDifferenceDb = delta / count
  return {
    levelDifferenceDb,
    shapeDifferenceDb: Math.sqrt(Math.max(0, squares / count - levelDifferenceDb ** 2)),
  }
}

function responseConfidence(
  value: number,
  mediumThreshold: number,
  highThreshold: number,
): AdviceConfidence {
  if (value >= highThreshold) return 'high'
  if (value >= mediumThreshold) return 'medium'
  return 'low'
}

export function pairHints(
  left: SpeakerChannelId, right: SpeakerChannelId,
  comparison: ReturnType<typeof compareResponses>,
  timing?: [DistanceChannelCompensation, DistanceChannelCompensation],
): PlacementHint[] {
  const hints: PlacementHint[] = []
  if (timing) {
    const [a, b] = timing
    if (
      Number.isFinite(a.arrival_offset_ms)
      && Number.isFinite(b.arrival_offset_ms)
      && Number.isFinite(a.repeatability_ms)
      && Number.isFinite(b.repeatability_ms)
    ) {
      const delta = a.arrival_offset_ms - b.arrival_offset_ms
      const uncertainty = Math.max(0, a.repeatability_ms) + Math.max(0, b.repeatability_ms)
      const threshold = Math.max(0.5, uncertainty)
      // A relative arrival difference can also be caused by processing in the playback chain.
      if (Math.abs(delta) > threshold) {
        const margin = Math.abs(delta) - threshold
        const confidence: AdviceConfidence = margin >= Math.max(0.5, threshold)
          ? 'high'
          : margin >= Math.max(0.15, threshold * 0.25)
            ? 'medium'
            : 'low'
        hints.push({
          channel: delta > 0 ? left : right,
          action: 'move',
          confidence,
          sources: ['arrival'],
          delay: {
            other: delta > 0 ? right : left,
            ms: Math.abs(delta),
            uncertaintyMs: uncertainty,
          },
          text: `依据：到达时间差；可信度：${confidence === 'high' ? '高' : confidence === 'medium' ? '中' : '低'}。比另一侧晚到 ${Math.abs(delta).toFixed(2)} ms，重复性合计约 ${uncertainty.toFixed(2)} ms。先核对功放延时、声道设置和两侧到听音位的距离；若确认这只更远，可向听音位小幅移近后复测。`,
        })
      }
    }
  }
  if (!comparison) return hints
  const { levelDifferenceDb, shapeDifferenceDb } = comparison
  if (Math.abs(levelDifferenceDb) > 3) {
    const confidence = responseConfidence(Math.abs(levelDifferenceDb), 4.5, 6)
    hints.push({
      channel: levelDifferenceDb < 0 ? left : right,
      action: 'move',
      confidence,
      sources: ['level'],
      response: { kind: 'level', levelDifferenceDb, shapeDifferenceDb },
      text: `依据：主位 200 Hz–4 kHz 平均电平；可信度：${confidence === 'high' ? '高' : confidence === 'medium' ? '中' : '低'}。比另一侧低 ${Math.abs(levelDifferenceDb).toFixed(1)} dB。先检查增益、遮挡和朝向，再结合扫描距离或到达差判断是否向听音位小幅移近。`,
    })
  }
  if (shapeDifferenceDb > 5.5) {
    const confidence = responseConfidence(shapeDifferenceDb, 7, 10)
    for (const channel of [left, right]) {
      hints.push({
        channel,
        action: 'rotate',
        confidence,
        sources: ['shape'],
        response: { kind: 'shape', levelDifferenceDb, shapeDifferenceDb },
        text: `依据：主位 200 Hz–4 kHz 归一化频响形状；可信度：${confidence === 'high' ? '高' : confidence === 'medium' ? '中' : '低'}。两侧频响形状差 ${shapeDifferenceDb.toFixed(1)} dB。仅凭频响不能判断哪一侧角度异常，先核对距墙、桌面反射、高音高度和朝向是否对称。`,
      })
    }
  }
  return hints
}
