import type { RoomScan, ScannedSpeaker } from '../stores/roomScan'
import type { PlacementHint } from './placementAdvice'
import type { SpeakerChannelId } from './speakerLayouts'

const degrees = 180 / Math.PI
const wrap = (angle: number) => ((angle + 540) % 360 + 360) % 360 - 180

// Targets are listening trials, never corrections sent to the audio backend.
// Use measured pair radii rather than scaling the reference drawing to the room.
export function suggestTargets(scan: RoomScan, evidence: PlacementHint[]) {
  const targets: ScannedSpeaker[] = []
  const hints: PlacementHint[] = []
  const find = (id: SpeakerChannelId) => scan.speakers.find(s => s.id === id)

  // Compare relative paths only. A box top is a proxy for the acoustic
  // centre, so allow for driver offsets, tracking noise and timing jitter.
  const uncertain = new Set<SpeakerChannelId>()
  const range = (s: ScannedSpeaker) => Math.hypot(s.x, s.y - scan.earHeight, s.z)
  const checked = evidence.map(h => {
    if (!h.delay) return h
    const a = find(h.channel), b = find(h.delay.other)
    if (!a || !b) return h
    const visual = range(a) - range(b)
    const acoustic = h.delay.ms * .343
    if (Math.abs(visual - acoustic) <= .25 + h.delay.uncertaintyMs * .343) return h
    uncertain.add(a.id)
    uncertain.add(b.id)
    return {...h, text: `该声道晚到 ${h.delay.ms.toFixed(2)} ms，折合约 ${Math.round(acoustic*100)} cm，与扫描距离差不符。请核对功放延时、声道和听音位，再重扫或复测。`}
  })

  function suggest(s: ScannedSpeaker, x: number, y: number, z: number) {
    if (uncertain.has(s.id)) return
    const yaw = Math.atan2(-x, -z) * degrees
    const turn = wrap(yaw - s.yaw)
    const dx = x - s.x, dy = y - s.y, dz = z - s.z
    const shift = Math.hypot(dx, dy, dz)
    const related = evidence.filter(h => h.channel === s.id)
    const move = shift > (related.some(h => h.action === 'move') ? 0.08 : 0.15)
    const rotate = Math.abs(turn) > (related.some(h => h.action === 'rotate') ? 8 : 15)
    if (!move && !rotate) return
    if (move) {
      const instructions = [[dx,'右','左'],[dz,'后','前'],[dy,'上','下']] as const
      const text = instructions.filter(([d]) => Math.abs(d) >= 0.04)
        .map(([d, pos, neg]) => '向' + (d > 0 ? pos : neg) + '约 ' + Math.round(Math.abs(d) * 100) + ' cm')
      hints.push({channel: s.id, action:'move', text:'以听音位面向前方为准，可试 ' + text.join('、') + '。先确认有空间，移动后复测。'})
    }
    if (rotate) {
      hints.push({channel: s.id, action:'rotate', text:'从上方看，可试' + (turn > 0 ? '逆时针' : '顺时针') +
        '旋转约 ' + Math.round(Math.abs(turn)) + '°，让正面朝向听音位。'})
    }
    targets.push({ ...s, x: move ? x : s.x, y: move ? y : s.y, z: move ? z : s.z, yaw: rotate ? yaw : s.yaw })
  }

  function pair(leftId: SpeakerChannelId, rightId: SpeakerChannelId, angle: number) {
    const left = find(leftId), right = find(rightId)
    if (!left || !right || left.x >= 0 || right.x <= 0) return
    const radius = (Math.hypot(left.x, left.z) + Math.hypot(right.x, right.z)) / 2
    const x = radius * Math.sin(angle / degrees)
    const z = -radius * Math.cos(angle / degrees)
    const height = (left.y + right.y) / 2
    suggest(left, -x, height, z)
    suggest(right, x, height, z)
  }
  pair('front-left', 'front-right', 30)
  pair('surround-left', 'surround-right', 110)
  const center = find('center')
  if (center && center.z < 0) suggest(center, 0, center.y, center.z)
  // Subwoofer placement depends on room modes, not left/right symmetry.
  return { targets, hints, checked }
}
