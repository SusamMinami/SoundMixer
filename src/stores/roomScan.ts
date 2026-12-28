import { shallowReactive } from 'vue'
import {
  speakerLayouts,
  type SpeakerChannelId,
  type SpeakerLayoutId,
} from '../models/speakerLayouts.ts'

export interface ScannedSpeaker {
  id: SpeakerChannelId
  x: number
  y: number
  z: number
  yaw: number
}

export interface RoomScan {
  version: 1
  layout: SpeakerLayoutId
  earHeight: number
  speakers: ScannedSpeaker[]
}

const STORAGE_PREFIX = 'soundmixer.room-scan.'
const ROOM_SCAN_VERSION = 1
const MAX_COORDINATE_METERS = 10
const MIN_EAR_HEIGHT_METERS = 0.3
const MAX_EAR_HEIGHT_METERS = 2.2
const MIN_SPEAKER_TOP_METERS = 0.02
const MAX_SPEAKER_TOP_METERS = 3.2
const MIN_YAW_DEGREES = -180
const MAX_YAW_DEGREES = 180

const storedRoomScans = shallowReactive(new Map<string, RoomScan | null>())

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
}

function isFiniteInRange(
  value: unknown,
  minimum: number,
  maximum: number,
): value is number {
  return (
    typeof value === 'number'
    && Number.isFinite(value)
    && value >= minimum
    && value <= maximum
  )
}

function isSpeakerLayoutId(value: unknown): value is SpeakerLayoutId {
  return (
    value === '2.0'
    || value === '2.1'
    || value === '4.0'
    || value === '5.0'
    || value === '5.1'
  )
}

export function parseRoomScan(
  value: unknown,
  expectedLayout?: SpeakerLayoutId,
): RoomScan | null {
  if (!isRecord(value)) return null
  if (value.version !== ROOM_SCAN_VERSION) return null
  if (!isSpeakerLayoutId(value.layout)) return null
  if (expectedLayout && value.layout !== expectedLayout) return null
  if (!isFiniteInRange(
    value.earHeight,
    MIN_EAR_HEIGHT_METERS,
    MAX_EAR_HEIGHT_METERS,
  )) {
    return null
  }
  if (!Array.isArray(value.speakers)) return null

  const layout = value.layout
  const expectedIds = speakerLayouts[layout].speakers.map((speaker) => speaker.id)
  if (value.speakers.length !== expectedIds.length) return null

  const expectedIdSet = new Set<SpeakerChannelId>(expectedIds)
  const seenIds = new Set<SpeakerChannelId>()
  const speakers: ScannedSpeaker[] = []

  for (const candidate of value.speakers) {
    if (!isRecord(candidate) || typeof candidate.id !== 'string') return null
    if (!expectedIdSet.has(candidate.id as SpeakerChannelId)) return null

    const id = candidate.id as SpeakerChannelId
    if (seenIds.has(id)) return null
    if (!isFiniteInRange(candidate.x, -MAX_COORDINATE_METERS, MAX_COORDINATE_METERS)) {
      return null
    }
    if (!isFiniteInRange(candidate.y, MIN_SPEAKER_TOP_METERS, MAX_SPEAKER_TOP_METERS)) {
      return null
    }
    if (!isFiniteInRange(candidate.z, -MAX_COORDINATE_METERS, MAX_COORDINATE_METERS)) {
      return null
    }
    const range = Math.hypot(candidate.x, candidate.z)
    if (range < 0.15 || range > MAX_COORDINATE_METERS) return null
    if (!isFiniteInRange(candidate.yaw, MIN_YAW_DEGREES, MAX_YAW_DEGREES)) {
      return null
    }

    seenIds.add(id)
    speakers.push({
      id,
      x: candidate.x,
      y: candidate.y,
      z: candidate.z,
      yaw: candidate.yaw,
    })
  }

  if (seenIds.size !== expectedIds.length) return null
  const speakersById = new Map(speakers.map((speaker) => [speaker.id, speaker]))

  return {
    version: ROOM_SCAN_VERSION,
    layout,
    earHeight: value.earHeight,
    speakers: expectedIds.map((id) => ({ ...speakersById.get(id)! })),
  }
}

function storageKey(outputId: string, layout: SpeakerLayoutId): string {
  return `${STORAGE_PREFIX}${outputId}.${layout}`
}

function readStoredRoomScan(
  outputId: string,
  layout: SpeakerLayoutId,
): RoomScan | null {
  const key = storageKey(outputId, layout)
  try {
    if (typeof localStorage === 'undefined') return null
    const raw = localStorage.getItem(key)
    if (!raw) return null
    const parsed = parseRoomScan(JSON.parse(raw), layout)
    if (!parsed) localStorage.removeItem(key)
    return parsed
  } catch {
    return null
  }
}

export function getRoomScan(
  outputId: string,
  layout: SpeakerLayoutId,
): RoomScan | null {
  if (!outputId || !isSpeakerLayoutId(layout)) return null
  const key = storageKey(outputId, layout)
  if (!storedRoomScans.has(key)) storedRoomScans.set(key, readStoredRoomScan(outputId, layout))
  return storedRoomScans.get(key) ?? null
}

export function setRoomScan(
  outputId: string,
  layout: SpeakerLayoutId,
  scan: RoomScan,
): void {
  if (!outputId) return
  const parsed = parseRoomScan(scan, layout)
  if (!parsed) throw new Error('房间扫描数据无效')

  const key = storageKey(outputId, layout)
  storedRoomScans.set(key, parsed)
  try {
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem(key, JSON.stringify(parsed))
    }
  } catch {
    // Keep the validated result available for the current session.
  }
}

export function clearRoomScan(
  outputId: string,
  layout: SpeakerLayoutId,
): void {
  if (!outputId || !isSpeakerLayoutId(layout)) return
  const key = storageKey(outputId, layout)
  storedRoomScans.set(key, null)
  try {
    if (typeof localStorage !== 'undefined') localStorage.removeItem(key)
  } catch {
    // Clearing the in-memory value still takes effect for this session.
  }
}
