import type { MeasurementResult, DistanceChannelCompensation } from '../services/backend'
import type { SpeakerChannelId } from './speakerLayouts'

export interface PlacementHint {
  channel: SpeakerChannelId
  action: 'rotate' | 'move'
  text: string
  delay?: { other: SpeakerChannelId, ms: number, uncertaintyMs: number }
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

export function pairHints(
  left: SpeakerChannelId, right: SpeakerChannelId,
  comparison: ReturnType<typeof compareResponses>,
  timing?: [DistanceChannelCompensation, DistanceChannelCompensation],
): PlacementHint[] {
  const hints: PlacementHint[] = []
  if (timing) {
    const [a, b] = timing
    const delta = a.arrival_offset_ms - b.arrival_offset_ms
    // A relative arrival difference can also be caused by processing in the playback chain.
    if (Math.abs(delta) > Math.max(0.5, a.repeatability_ms + b.repeatability_ms)) {
      hints.push({
        channel: delta > 0 ? left : right, action: 'move',
        delay: { other: delta > 0 ? right : left, ms: Math.abs(delta), uncertaintyMs: a.repeatability_ms + b.repeatability_ms },
        text: `比另一侧晚到 ${Math.abs(delta).toFixed(2)} ms。先核对功放延时和两侧到听音位的距离。若这只更远，可向听音位小幅移近，再复测。`,
      })
    }
  }
  if (!comparison) return hints
  const { levelDifferenceDb, shapeDifferenceDb } = comparison
  if (Math.abs(levelDifferenceDb) > 3) {
    hints.push({
      channel: levelDifferenceDb < 0 ? left : right, action: 'move',
      text: `比另一侧低 ${Math.abs(levelDifferenceDb).toFixed(1)} dB。先检查增益和遮挡，再对比两侧距离。`,
    })
  }
  if (shapeDifferenceDb > 5.5) {
    for (const channel of [left, right]) {
      hints.push({
        channel, action: 'rotate',
        text: `两侧频响形状差 ${shapeDifferenceDb.toFixed(1)} dB。核对距墙距离与高音单元高度，尝试让两侧朝向听音位的角度对称。调整后复测。`,
      })
    }
  }
  return hints
}
