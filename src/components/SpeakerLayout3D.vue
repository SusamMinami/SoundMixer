<template>
  <section
    class="speaker-layout"
    :class="{ compact, embedded }"
    :aria-label="sceneDescription"
  >
    <header v-if="!embedded">
      <div>
        <span class="eyebrow">空间布局模型</span>
        <strong>{{ sceneLayoutData.label }}</strong>
        <p>{{ sceneLayoutData.description }}</p>
      </div>
      <span class="view-hint">拖动旋转视角</span>
    </header>

    <div ref="stage" class="stage">
      <canvas
        ref="canvas"
        v-show="!renderError"
        role="img"
        :aria-label="sceneDescription"
        @pointerdown="beginInspection"
        @pointerup="inspectSpeaker"
      ></canvas>

      <div
        v-if="embedded && !renderError"
        class="scene-hotspots"
        role="group"
        :aria-label="verificationMode ? '选择音箱试听' : '选择音箱'"
      >
        <button
          v-for="speaker in renderedSpeakers"
          :key="speaker.id"
          type="button"
          class="scene-hotspot"
          :class="{ verified: verificationMode && isVerificationVerified(speaker.id) }"
          :style="hotspotPositions[speaker.id] ?? fallbackPosition(speaker.position)"
          :disabled="!canActivateSpeaker"
          :aria-label="speakerAccessibleLabel(speaker)"
          @click="activateSpeaker(speaker.id)"
        >
          {{ speaker.shortLabel }}
        </button>
      </div>

      <div
        v-if="verificationMode && !renderError"
        class="verification-markers"
        aria-hidden="true"
      >
        <div
          v-if="selectedVerificationSpeaker"
          class="verification-bubble"
          :style="bubblePositions[selectedVerificationSpeaker.id] ?? fallbackPosition(selectedVerificationSpeaker.position)"
        >
          <span>{{ verificationDisplayName(selectedVerificationSpeaker) }}</span>
        </div>
        <span
          v-for="speaker in verifiedVerificationSpeakers"
          :key="speaker.id"
          class="verification-check"
          :style="checkPositions[speaker.id] ?? fallbackPosition(speaker.position)"
        >
          <svg viewBox="0 0 20 20" aria-hidden="true">
            <path d="m5.2 10.4 3.1 3.1 6.5-7" />
          </svg>
        </span>
      </div>

      <div v-if="waveformActive" class="waveform-ring" aria-hidden="true">
        <i v-for="index in 36" :key="index" :style="waveformBarStyle(index)"></i>
      </div>

      <div v-if="!renderError && roomScan" class="scan-meta">
        <span>实测场景 · 耳高 {{ formatMeters(roomScan.earHeight) }}</span>
        <span v-if="showTargets && targets.length" class="target-legend">
          <i aria-hidden="true"></i>建议摆位
        </span>
      </div>

      <div
        v-if="!renderError && selectedReadout"
        class="scan-readout"
        :class="{ target: selectedReadout.kind === 'target' }"
        aria-live="polite"
        :style="readoutPositions[selectedReadout.key] ?? fallbackReadoutPosition(selectedReadout.speaker)"
      >
        <strong>{{ selectedReadout.shortLabel }} · {{ selectedReadout.kind === 'target' ? '建议' : '实测' }}</strong>
        <small>{{ formatScanReadout(selectedReadout.speaker) }}</small>
        <small v-if="selectedReadout.target" class="target-reading">
          建议 {{ formatScanReadout(selectedReadout.target) }}
        </small>
      </div>

      <div v-if="renderError" class="fallback" role="group" :aria-label="sceneDescription">
        <span class="listener-dot">主听音位</span>
        <button
          v-for="speaker in renderedSpeakers"
          :key="speaker.id"
          type="button"
          class="fallback-speaker"
          :class="{
            scan: speaker.scan && inspectionChannel === speaker.id,
            active: effectiveActiveChannels.includes(speaker.id),
            inactive: inactiveChannelSet.has(speaker.id),
            inspected: inspectionChannel === speaker.id,
            'verification-selected': verificationMode && props.verificationSpeakerId === speaker.id,
            verified: verificationMode && isVerificationVerified(speaker.id),
          }"
          :style="fallbackPosition(speaker.position)"
          :disabled="!canActivateSpeaker"
          :aria-label="speakerAccessibleLabel(speaker)"
          @click="activateSpeaker(speaker.id)"
        >
          {{ speaker.shortLabel }}
          <span
            v-if="verificationMode && props.verificationSpeakerId === speaker.id"
            class="fallback-bubble"
          >
            {{ verificationDisplayName(speaker) }}
          </span>
          <i v-if="verificationMode && isVerificationVerified(speaker.id)" class="fallback-check" aria-hidden="true">
            <svg viewBox="0 0 20 20">
              <path d="m5.2 10.4 3.1 3.1 6.5-7" />
            </svg>
          </i>
          <small v-if="speaker.scan && inspectionChannel === speaker.id">
            {{ formatFallbackReadout(speaker.scan) }}
          </small>
        </button>
      </div>

      <button
        v-for="speaker in suggestedSpeakers"
        :key="speaker.id"
        type="button"
        class="placement-pin"
        :style="pinPositions[speaker.id] ?? fallbackPosition(speaker.position)"
        :aria-label="speaker.label + '摆位建议'"
        :aria-expanded="inspectionChannel === speaker.id"
        @click="selectInspection(speaker.id, true)"
      >
        <svg v-for="action in actionsFor(speaker.id)" :key="action" width="18" height="18"
          viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true">
          <path v-if="action === 'rotate'" d="M20 10a8 8 0 1 0-1 7M20 4v6h-6"/>
          <path v-else d="M2 12h20M7 7l-5 5 5 5M17 7l5 5-5 5"/>
        </svg>
      </button>
      <aside v-if="inspectedSpeaker && selectedHints.length" class="placement-note" aria-live="polite">
        <button type="button" aria-label="关闭摆位建议" @click="selectInspection(inspectedSpeaker.id)">×</button>
        <strong>{{ inspectedSpeaker.label }} · 摆位建议</strong>
        <p v-for="item in selectedHints" :key="item.text">{{ item.text }}</p>
      </aside>
      <div v-else
        v-show="!verificationMode && (!embedded || activeSpeakers.length > 0 || inspectedSpeaker)"
        class="active-callout"
        aria-live="polite"
      >
        <span>{{ activeTitle }}</span>
        <strong>{{ activeDescription }}</strong>
      </div>
      <p v-if="!verificationMode && auditionError" class="audition-feedback audition-error" role="alert">{{ auditionError }}</p>
      <p v-else-if="!verificationMode && auditionBusy" class="audition-feedback" role="status">正在准备或播放独立声道短音…</p>
    </div>

    <div v-if="!embedded" class="speaker-list">
      <button
        v-for="speaker in renderedSpeakers"
        :key="speaker.id"
        type="button"
        :class="{
          active: effectiveActiveChannels.includes(speaker.id),
          inactive: inactiveChannelSet.has(speaker.id),
          inspected: inspectionChannel === speaker.id,
        }"
        :aria-pressed="effectiveActiveChannels.includes(speaker.id)"
        :disabled="activeChannels.length > 0 || auditionBusy"
        @click="selectInspection(speaker.id, true)"
      >
        <span>{{ speaker.shortLabel }}</span>
        <strong>{{ speaker.label }}</strong>
        <small>{{ speaker.scan ? formatScanReadout(speaker.scan) : formatAngle(speaker) }}</small>
      </button>
    </div>
  </section>
</template>

<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import type { PlacementHint } from '../models/placementAdvice'
import * as THREE from 'three'
import { OrbitControls } from 'three/examples/jsm/controls/OrbitControls.js'
import { RoundedBoxGeometry } from 'three/examples/jsm/geometries/RoundedBoxGeometry.js'
import {
  speakerLayouts,
  type SpeakerChannelId,
  type SpeakerLayoutId,
  type SpeakerPlacement,
} from '../models/speakerLayouts'
import {
  playChannelVerificationSignal,
} from '../services/backend'
import { isAudioActive } from '../stores/audioActivity'
import type { RoomScan, ScannedSpeaker } from '../stores/roomScan'
import {
  createMeasurementMarkers,
  type MeasurementMarker,
} from '../models/measurementMarkers'

const props = withDefaults(defineProps<{
  layout: SpeakerLayoutId
  auditionOutputDeviceId?: string | null
  activeChannels?: SpeakerChannelId[]
  inactiveChannels?: SpeakerChannelId[]
  placementHints?: PlacementHint[]
  measurementMarkers?: MeasurementMarker[]
  compact?: boolean
  embedded?: boolean
  showAngles?: boolean
  roomScan?: RoomScan | null
  showTargets?: boolean
  targets?: ScannedSpeaker[]
  verificationMode?: boolean
  verificationSpeakerId?: SpeakerChannelId | null
  verifiedSpeakerIds?: SpeakerChannelId[]
  verificationBusy?: boolean
}>(), {
  auditionOutputDeviceId: null,
  activeChannels: () => [],
  inactiveChannels: () => [],
  placementHints: () => [],
  measurementMarkers: () => [],
  compact: false,
  embedded: false,
  showAngles: false,
  roomScan: null,
  showTargets: false,
  targets: () => [],
  verificationMode: false,
  verificationSpeakerId: null,
  verifiedSpeakerIds: () => [],
  verificationBusy: false,
})

const emit = defineEmits<{
  (event: 'speaker-activate', channelId: SpeakerChannelId): void
}>()

interface MaterialOpacityBinding {
  material: THREE.Material
  opacity: number
  depthWrite: boolean
}

interface SpeakerVisual {
  group: THREE.Group
  model: THREE.Group
  cabinetMaterials: THREE.MeshStandardMaterial[]
  baffleMaterials: THREE.MeshStandardMaterial[]
  coneMaterials: THREE.MeshStandardMaterial[]
  trimMaterials: THREE.MeshStandardMaterial[]
  opacityBindings: MaterialOpacityBinding[]
  halo: THREE.Mesh<THREE.RingGeometry, THREE.MeshBasicMaterial>
  beacon: THREE.Mesh<THREE.RingGeometry, THREE.MeshBasicMaterial>
  inspectRing: THREE.Mesh<THREE.RingGeometry, THREE.MeshBasicMaterial>
  order: number
  opacityTransition?: { from: number, to: number, start: number }
  stateOpacity: number
}

interface ListenerVisual {
  body: THREE.Group
  material: THREE.MeshStandardMaterial
  shadowMaterial: THREE.MeshBasicMaterial
  heightScale: number
}

interface LayoutTransition {
  startedAt: number
  duration: number
  stagger: number
}

interface DisplaySpeaker extends SpeakerPlacement {
  scan?: ScannedSpeaker
}

interface ScanReadoutItem {
  key: string
  id: SpeakerChannelId
  shortLabel: string
  speaker: ScannedSpeaker
}

interface SelectedReadout extends ScanReadoutItem {
  kind: 'scan' | 'target'
  target?: ScannedSpeaker
}

const stage = ref<HTMLElement | null>(null)
const canvas = ref<HTMLCanvasElement | null>(null)
const renderError = ref(false)
const inspectionChannel = ref<SpeakerChannelId | null>(null)
const auditionBusy = ref(false)
const auditionError = ref('')
const waveformActive = ref(false)
const hotspotPositions = ref<Record<string, { left: string, top: string }>>({})
const bubblePositions = ref<Record<string, { left: string, top: string }>>({})
const checkPositions = ref<Record<string, { left: string, top: string }>>({})
let waveformTimer: number | null = null
const layoutData = computed(() => speakerLayouts[props.layout])
const scanData = computed(() => props.roomScan ?? null)
const sceneLayoutData = computed(() => {
  const scanLayout = scanData.value?.layout
  return scanLayout && scanLayout in speakerLayouts
    ? speakerLayouts[scanLayout as SpeakerLayoutId]
    : layoutData.value
})
const listenerPosition = computed<[number, number, number]>(() => (
  scanData.value ? [0, 0, 0] : sceneLayoutData.value.listenerPosition
))
function speakerMetadata(id: SpeakerChannelId): SpeakerPlacement {
  const direct = sceneLayoutData.value.speakers.find(speaker => speaker.id === id)
  if (direct) return direct
  for (const layout of Object.values(speakerLayouts)) {
    const match = layout.speakers.find(speaker => speaker.id === id)
    if (match) return match
  }
  return {
    id,
    label: id,
    shortLabel: id.slice(0, 2).toUpperCase(),
    kind: 'tower',
    position: [0, 0, 0],
    azimuthDeg: 0,
    toeInDeg: 0,
    outputChannel: null,
  }
}
const renderedSpeakers = computed<DisplaySpeaker[]>(() => {
  const scan = scanData.value
  if (!scan) return sceneLayoutData.value.speakers.map(speaker => ({ ...speaker }))
  const seen = new Set<SpeakerChannelId>()
  return scan.speakers.flatMap((speaker) => {
    if (seen.has(speaker.id)) return []
    seen.add(speaker.id)
    const metadata = speakerMetadata(speaker.id)
    return [{
      ...metadata,
      position: [speaker.x, 0, speaker.z] as [number, number, number],
      scan: speaker,
    }]
  })
})
const selectedVerificationSpeaker = computed(() => (
  props.verificationMode
    ? sceneLayoutData.value.speakers.find(
        (speaker) => speaker.id === props.verificationSpeakerId,
      ) ?? null
    : null
))
const verifiedVerificationSpeakers = computed(() => (
  props.verificationMode
    ? sceneLayoutData.value.speakers.filter(
        (speaker) => props.verifiedSpeakerIds.includes(speaker.id),
      )
    : []
))
const scanReadouts = computed<ScanReadoutItem[]>(() => (
  renderedSpeakers.value.flatMap((speaker) => {
    if (!speaker.scan) return []
    return [{
      key: `scan:${speaker.id}`,
      id: speaker.id,
      shortLabel: speaker.shortLabel,
      speaker: speaker.scan,
    }]
  })
))
const targetReadouts = computed<ScanReadoutItem[]>(() => {
  if (!props.showTargets) return []
  return props.targets.flatMap((speaker, index) => {
    const metadata = speakerMetadata(speaker.id)
    return [{
      key: `target:${speaker.id}:${index}`,
      id: speaker.id,
      shortLabel: metadata.shortLabel,
      speaker,
    }]
  })
})
const selectedReadout = computed<SelectedReadout | null>(() => {
  const id = inspectionChannel.value
  if (!id) return null
  const actual = scanReadouts.value.find(item => item.id === id)
  const target = targetReadouts.value.find(item => item.id === id)
  if (actual) return { ...actual, kind: 'scan', target: target?.speaker }
  if (target) return { ...target, kind: 'target' }
  return null
})
const suggestedSpeakers = computed(() => sceneLayoutData.value.speakers.filter(s =>
  props.placementHints.some(hint => hint.channel === s.id)))
const selectedHints = computed(() => props.placementHints.filter(h => h.channel === inspectionChannel.value))
function actionsFor(id: SpeakerChannelId) {
  return new Set(props.placementHints.filter(h => h.channel === id).map(h => h.action))
}
function isVerificationVerified(id: SpeakerChannelId) {
  return props.verificationMode && props.verifiedSpeakerIds.includes(id)
}
function verificationDisplayName(speaker: Pick<SpeakerPlacement, 'label'>) {
  return speaker.label.replace(/音箱$/, '')
}
function speakerAccessibleLabel(speaker: DisplaySpeaker) {
  if (!props.verificationMode) return speaker.label
  const status = isVerificationVerified(speaker.id) ? '，已确认' : ''
  return `${verificationDisplayName(speaker)}${status}，按回车或空格试听`
}
const pinPositions = ref<Record<string, { left: string, top: string }>>({})
function projectPins(view: THREE.Camera) {
  if (!suggestedSpeakers.value.length) {
    if (Object.keys(pinPositions.value).length) pinPositions.value = {}
    return
  }
  const positions: typeof pinPositions.value = {}
  for (const speaker of suggestedSpeakers.value) {
    const scan = scanData.value?.speakers.find(item => item.id === speaker.id)
    const point = scan
      ? new THREE.Vector3(scan.x, scan.y + 0.42, scan.z)
      : new THREE.Vector3(speaker.position[0], speaker.position[1] + 1.65, speaker.position[2])
    point.project(view)
    positions[speaker.id] = {
      left: Math.max(8, Math.min(92, 50 + 50 * point.x)) + '%',
      top: Math.max(5, Math.min(90, 50 - 50 * point.y)) + '%',
    }
  }
  pinPositions.value = positions
}
const readoutPositions = ref<Record<string, { left: string, top: string }>>({})
function projectReadouts(view: THREE.Camera) {
  const stageElement = stage.value
  const readout = selectedReadout.value
  if (!readout || !stageElement) {
    if (Object.keys(readoutPositions.value).length) readoutPositions.value = {}
    return
  }
  const width = Math.max(1, stageElement.clientWidth)
  const height = Math.max(1, stageElement.clientHeight)
  const point = new THREE.Vector3(
    readout.speaker.x,
    readout.speaker.y + 0.18,
    readout.speaker.z,
  ).project(view)
  readoutPositions.value = {
    [readout.key]: {
      left: `${Math.max(132, Math.min(width - 132, (point.x * 0.5 + 0.5) * width)) / width * 100}%`,
      top: `${Math.max(36, Math.min(height - 34, (0.5 - point.y * 0.5) * height - 64)) / height * 100}%`,
    },
  }
}
function projectVerificationMarkers(view: THREE.Camera) {
  if (!stage.value) return
  const projectPoint = (point: THREE.Vector3) => {
    point.project(view)
    return {
      left: `${Math.max(0, Math.min(100, (point.x * 0.5 + 0.5) * 100))}%`,
      top: `${Math.max(0, Math.min(100, (0.5 - point.y * 0.5) * 100))}%`,
    }
  }
  const hotspots: typeof hotspotPositions.value = {}
  for (const speaker of renderedSpeakers.value) {
    const dimensions = dimensionsForSpeaker(speaker.kind)
    const x = speaker.scan?.x ?? speaker.position[0]
    const z = speaker.scan?.z ?? speaker.position[2]
    const centerY = speaker.scan
      ? speaker.scan.y * 0.52
      : SPEAKER_BODY_BOTTOM + dimensions.height * 0.52
    hotspots[speaker.id] = projectPoint(new THREE.Vector3(x, centerY, z))
  }
  hotspotPositions.value = hotspots

  if (!props.verificationMode) {
    if (Object.keys(bubblePositions.value).length) bubblePositions.value = {}
    if (Object.keys(checkPositions.value).length) checkPositions.value = {}
    return
  }

  const topPointFor = (speaker: SpeakerPlacement) => {
    const scan = scanData.value?.speakers.find(item => item.id === speaker.id)
    const dimensions = dimensionsForSpeaker(speaker.kind)
    return new THREE.Vector3(
      scan?.x ?? speaker.position[0],
      scan?.y ?? SPEAKER_BODY_BOTTOM + dimensions.height,
      scan?.z ?? speaker.position[2],
    )
  }

  const bubbles: typeof bubblePositions.value = {}
  if (selectedVerificationSpeaker.value) {
    bubbles[selectedVerificationSpeaker.value.id] = projectPoint(
      topPointFor(selectedVerificationSpeaker.value),
    )
  }
  bubblePositions.value = bubbles

  const checks: typeof checkPositions.value = {}
  for (const speaker of verifiedVerificationSpeakers.value) {
    checks[speaker.id] = projectPoint(topPointFor(speaker))
  }
  checkPositions.value = checks
}
watch(suggestedSpeakers, () => requestRender())
const inactiveChannelSet = computed(() => new Set(props.inactiveChannels))
const effectiveActiveChannels = computed<SpeakerChannelId[]>(() => (
  props.activeChannels.filter(
    (channel, index, channels) => (
      channels.indexOf(channel) === index && !inactiveChannelSet.value.has(channel)
    ),
  )
))
const canActivateSpeaker = computed(() => (
  !auditionBusy.value
  && !props.verificationBusy
  && props.activeChannels.length === 0
))
const activeSpeakers = computed(() => sceneLayoutData.value.speakers.filter(
  (speaker) => effectiveActiveChannels.value.includes(speaker.id),
))
const inspectedSpeaker = computed(() => (
  sceneLayoutData.value.speakers.find((speaker) => speaker.id === inspectionChannel.value) ?? null
))
const activeTitle = computed(() => (
  props.activeChannels.length ? '当前测试' : inspectedSpeaker.value ? '模型检查' : '等待开始'
))
const activeDescription = computed(() => {
  if (activeSpeakers.value.length) {
    return activeSpeakers.value.map((speaker) => speaker.label).join(' + ')
  }
  if (inspectedSpeaker.value) return `${inspectedSpeaker.value.label} · 仅检查`
  return '等待开始测试'
})
const sceneDescription = computed(() => {
  const scanSummary = scanData.value
    ? `实测扫描，耳高 ${formatMeters(scanData.value.earHeight)}，${scanData.value.speakers.length} 个实测音箱。`
    : ''
  return `${sceneLayoutData.value.label}三维布局。${scanSummary}${activeDescription.value}。${sceneLayoutData.value.description}`
})

let renderer: THREE.WebGLRenderer | null = null
let scene: THREE.Scene | null = null
let camera: THREE.PerspectiveCamera | null = null
let controls: OrbitControls | null = null
let layoutRoot: THREE.Group | null = null
let targetRoot: THREE.Group | null = null
let angleGuides: THREE.Group | null = null
let listenerVisual: ListenerVisual | null = null
let measurementLayer: ReturnType<typeof createMeasurementMarkers> | null = null
let resizeObserver: ResizeObserver | null = null
let animationFrame = 0
let frameRunning = false
let reducedMotion = false
let pulseStartedAt = 0
let pulseUntil = 0
let layoutTransition: LayoutTransition | null = null
let woodTexture: THREE.CanvasTexture | null = null
let contactShadowTexture: THREE.CanvasTexture | null = null
let cameraUserMoved = false
const visuals = new Map<SpeakerChannelId, SpeakerVisual>()
const pickTargets: THREE.Object3D[] = []
const raycaster = new THREE.Raycaster()
const pointer = new THREE.Vector2()
const HIGHLIGHT_PULSE_DURATION = 820
const LAYOUT_TRANSITION_DURATION = 560
const LAYOUT_TRANSITION_STAGGER = 54
const SPEAKER_ENTER_OFFSET = 0.11
const SPEAKER_ENTER_SCALE = 0.9
const SPEAKER_BODY_BOTTOM = 0.06
const TARGET_COLOR = 0x1677ff

function dimensionsForSpeaker(kind: SpeakerPlacement['kind']) {
  if (kind === 'center') return { width: 1.12, height: 0.42, depth: 0.42 }
  if (kind === 'subwoofer') return { width: 0.82, height: 0.74, depth: 0.72 }
  return { width: 0.5, height: 1.2, depth: 0.45 }
}

function applyInitialCameraPose() {
  if (!camera || !controls) return
  const surroundLayout = ['4.0', '5.0', '5.1'].includes(sceneLayoutData.value.id)
  camera.position.set(
    surroundLayout ? 7.6 : 6.8,
    surroundLayout ? 7.1 : 6.4,
    surroundLayout ? 8.7 : 7.8,
  )
  controls.target.set(0, 0.45, surroundLayout ? 0 : -0.2)
  controls.minDistance = 6.4
  controls.maxDistance = 13
  if (camera) {
    camera.near = 0.1
    camera.far = 120
    camera.updateProjectionMatrix()
  }
  if (scene?.fog instanceof THREE.Fog) {
    scene.fog.near = 10.5
    scene.fog.far = 20
  }
  cameraUserMoved = false
  controls.update()
}

function expandBoxForSpeaker(
  box: THREE.Box3,
  speaker: SpeakerPlacement,
  scan?: ScannedSpeaker,
) {
  const dimensions = dimensionsForSpeaker(speaker.kind)
  const topY = scan ? scan.y : SPEAKER_BODY_BOTTOM + dimensions.height
  const x = scan ? scan.x : speaker.position[0]
  const z = scan ? scan.z : speaker.position[2]
  const centerY = topY - dimensions.height / 2
  const radius = Math.hypot(
    dimensions.width / 2,
    dimensions.height / 2,
    dimensions.depth / 2,
  )
  box.expandByPoint(new THREE.Vector3(x - radius, centerY - radius, z - radius))
  box.expandByPoint(new THREE.Vector3(x + radius, centerY + radius, z + radius))
}

function fitCameraToScene() {
  if (!camera || !controls) return
  const hasTargets = props.showTargets && props.targets.length > 0
  if (!scanData.value && !hasTargets) return

  const box = new THREE.Box3()
  const earHeight = scanData.value?.earHeight ?? sceneLayoutData.value.listenerPosition[1]
  box.expandByPoint(new THREE.Vector3(0, 0, 0))
  box.expandByPoint(new THREE.Vector3(0, Math.max(0.8, earHeight), 0))
  renderedSpeakers.value.forEach(speaker => expandBoxForSpeaker(box, speaker, speaker.scan))
  if (hasTargets) {
    props.targets.forEach(target => {
      expandBoxForSpeaker(box, speakerMetadata(target.id), target)
    })
  }
  if (box.isEmpty()) box.set(new THREE.Vector3(-3, 0, -3), new THREE.Vector3(3, 2.5, 3))

  const sphere = box.getBoundingSphere(new THREE.Sphere())
  const radius = Math.max(1.35, sphere.radius * 1.08)
  const direction = camera.position.clone().sub(controls.target)
  if (direction.lengthSq() < 0.001) direction.set(0.72, 0.58, 0.82)
  direction.normalize()

  const zoom = Math.max(0.1, camera.zoom)
  const tanVertical = Math.tan(THREE.MathUtils.degToRad(camera.fov) / 2) / zoom
  const tanHorizontal = tanVertical * Math.max(0.1, camera.aspect)
  const limitingHalfAngle = Math.atan(Math.min(tanVertical, tanHorizontal))
  const distance = Math.max(
    2.4,
    radius / Math.sin(Math.max(0.08, limitingHalfAngle)) * 1.16,
  )

  controls.target.copy(sphere.center)
  controls.target.y = Math.max(0.35, controls.target.y)
  camera.position.copy(controls.target).addScaledVector(direction, distance)
  camera.near = Math.max(0.05, distance / 120)
  camera.far = Math.max(120, distance * 12)
  camera.updateProjectionMatrix()
  controls.minDistance = Math.max(1.2, radius * 0.45)
  controls.maxDistance = Math.max(distance * 1.75, radius * 4.2)
  controls.update()
  cameraUserMoved = false

  if (scene?.fog instanceof THREE.Fog) {
    scene.fog.near = Math.max(10.5, distance * 1.15)
    scene.fog.far = Math.max(20, distance * 2.6)
  }
  requestRender()
}

function handleControlStart() {
  cameraUserMoved = true
}

function getWoodTexture() {
  if (woodTexture) return woodTexture
  const textureCanvas = document.createElement('canvas')
  textureCanvas.width = 512
  textureCanvas.height = 512
  const context = textureCanvas.getContext('2d')
  if (!context) return null

  const base = context.createLinearGradient(0, 0, textureCanvas.width, 0)
  base.addColorStop(0, '#8b5e3f')
  base.addColorStop(0.34, '#b07b53')
  base.addColorStop(0.68, '#9f6d48')
  base.addColorStop(1, '#855a3c')
  context.fillStyle = base
  context.fillRect(0, 0, textureCanvas.width, textureCanvas.height)

  for (let index = 0; index < 32; index += 1) {
    const x = (index * 67) % textureCanvas.width
    const width = 4 + (index % 5) * 3
    context.fillStyle = index % 2 === 0
      ? 'rgba(48, 27, 16, 0.035)'
      : 'rgba(255, 226, 193, 0.03)'
    context.fillRect(x, 0, width, textureCanvas.height)
  }

  for (let index = 0; index < 150; index += 1) {
    const baseX = (index * 97 + (index % 7) * 13) % textureCanvas.width
    const phase = index * 1.73
    const amplitude = 2.2 + (index % 5) * 1.2
    const frequency = 0.006 + (index % 9) * 0.0011
    const alpha = 0.028 + (index % 6) * 0.009
    context.beginPath()
    for (let y = -8; y <= textureCanvas.height + 8; y += 8) {
      const drift = Math.sin(y * frequency + phase) * amplitude
        + Math.sin(y * 0.0021 + index) * 1.6
      const x = baseX + drift
      if (y === -8) context.moveTo(x, y)
      else context.lineTo(x, y)
    }
    context.strokeStyle = index % 5 === 0
      ? `rgba(255, 231, 203, ${alpha * 0.55})`
      : `rgba(57, 33, 20, ${alpha})`
    context.lineWidth = 0.65 + (index % 4) * 0.42
    context.stroke()
  }

  for (let knot = 0; knot < 3; knot += 1) {
    const centerX = 110 + knot * 151
    const centerY = 125 + knot * 137
    for (let ring = 1; ring <= 4; ring += 1) {
      context.beginPath()
      context.ellipse(centerX, centerY, ring * 8, ring * 4.5, -0.12, 0, Math.PI * 2)
      context.strokeStyle = `rgba(58, 34, 21, ${0.055 - ring * 0.008})`
      context.lineWidth = 1.1
      context.stroke()
    }
  }

  woodTexture = new THREE.CanvasTexture(textureCanvas)
  woodTexture.colorSpace = THREE.SRGBColorSpace
  woodTexture.wrapS = THREE.RepeatWrapping
  woodTexture.wrapT = THREE.RepeatWrapping
  woodTexture.repeat.set(1.05, 1.55)
  woodTexture.anisotropy = Math.min(8, renderer?.capabilities.getMaxAnisotropy() ?? 4)
  woodTexture.needsUpdate = true
  return woodTexture
}

function getContactShadowTexture() {
  if (contactShadowTexture) return contactShadowTexture
  const textureCanvas = document.createElement('canvas')
  textureCanvas.width = 128
  textureCanvas.height = 128
  const context = textureCanvas.getContext('2d')
  if (!context) return null

  const gradient = context.createRadialGradient(64, 64, 3, 64, 64, 62)
  gradient.addColorStop(0, 'rgba(21, 40, 49, 0.56)')
  gradient.addColorStop(0.34, 'rgba(21, 40, 49, 0.34)')
  gradient.addColorStop(0.7, 'rgba(21, 40, 49, 0.1)')
  gradient.addColorStop(1, 'rgba(21, 40, 49, 0)')
  context.fillStyle = gradient
  context.fillRect(0, 0, 128, 128)

  contactShadowTexture = new THREE.CanvasTexture(textureCanvas)
  contactShadowTexture.colorSpace = THREE.SRGBColorSpace
  contactShadowTexture.minFilter = THREE.LinearFilter
  contactShadowTexture.generateMipmaps = false
  contactShadowTexture.needsUpdate = true
  return contactShadowTexture
}

function createContactShadow(width: number, depth: number, opacity: number) {
  const material = new THREE.MeshBasicMaterial({
    color: 0xffffff,
    map: getContactShadowTexture(),
    transparent: true,
    opacity,
    depthWrite: false,
    toneMapped: false,
  })
  const shadow = new THREE.Mesh(new THREE.PlaneGeometry(width, depth), material)
  shadow.rotation.x = -Math.PI / 2
  shadow.position.y = -0.025
  shadow.renderOrder = 2
  return shadow
}

function initializeMeasurementLayer() {
  if (!scene) return
  try {
    measurementLayer = createMeasurementMarkers()
    scene.add(measurementLayer.group)
    syncMeasurementMarkers()
  } catch (error) {
    console.error('Unable to initialize measurement markers', error)
    measurementLayer = null
  }
}

function initializeScene() {
  if (!canvas.value || !stage.value) return
  try {
    renderer = new THREE.WebGLRenderer({
      canvas: canvas.value,
      alpha: true,
      antialias: true,
      powerPreference: 'high-performance',
    })
    renderer.setPixelRatio(Math.min(window.devicePixelRatio, 2))
    renderer.outputColorSpace = THREE.SRGBColorSpace
    renderer.toneMapping = THREE.ACESFilmicToneMapping
    renderer.toneMappingExposure = props.embedded ? 1.1 : 1.08
    renderer.setClearColor(0xffffff, 0)
    renderer.shadowMap.enabled = true
    renderer.shadowMap.type = THREE.PCFShadowMap

    scene = new THREE.Scene()
    if (!props.embedded) scene.fog = new THREE.Fog(0xedf4f7, 10.5, 20)
    camera = new THREE.PerspectiveCamera(34, 1, 0.1, 120)

    controls = new OrbitControls(camera, canvas.value)
    controls.enableDamping = true
    controls.dampingFactor = 0.07
    controls.enablePan = false
    controls.minDistance = 6.4
    controls.maxDistance = 13
    controls.maxPolarAngle = Math.PI * 0.47
    controls.target.set(0, 0.45, 0)
    applyInitialCameraPose()

    scene.add(new THREE.HemisphereLight(0xffffff, 0xc6d8df, 2.2))
    const keyLight = new THREE.DirectionalLight(0xfff8ef, 3.25)
    keyLight.position.set(4.2, 8.2, 4.6)
    keyLight.castShadow = true
    keyLight.shadow.mapSize.set(1024, 1024)
    keyLight.shadow.camera.left = -5.6
    keyLight.shadow.camera.right = 5.6
    keyLight.shadow.camera.top = 5.6
    keyLight.shadow.camera.bottom = -5.6
    keyLight.shadow.camera.near = 0.5
    keyLight.shadow.camera.far = 20
    keyLight.shadow.bias = -0.00025
    keyLight.shadow.normalBias = 0.03
    keyLight.shadow.radius = 3.5
    scene.add(keyLight)
    const rimLight = new THREE.DirectionalLight(0xc5edf5, 1.05)
    rimLight.position.set(-3.8, 4.4, -4.2)
    scene.add(rimLight)
    const fillLight = new THREE.DirectionalLight(0xd6eaf2, 1.15)
    fillLight.position.set(-4.2, 3.6, 3.4)
    scene.add(fillLight)

    reducedMotion = window.matchMedia('(prefers-reduced-motion: reduce)').matches
    resizeObserver = new ResizeObserver(resize)
    resizeObserver.observe(stage.value)
    controls.addEventListener('change', requestRender)
    controls.addEventListener('start', handleControlStart)
    initializeMeasurementLayer()
    resize()
    rebuildLayout()
    requestRender()
  } catch (error) {
    console.error('Unable to initialize speaker layout WebGL scene', error)
    renderError.value = true
  }
}

function rebuildLayout() {
  if (!scene) return
  if (layoutRoot) {
    scene.remove(layoutRoot)
    disposeObject(layoutRoot)
  }
  visuals.clear()
  pickTargets.length = 0
  inspectionChannel.value = null
  angleGuides = null
  listenerVisual = null
  layoutTransition = null
  targetRoot = null

  layoutRoot = new THREE.Group()
  scene.add(layoutRoot)
  addFloor(layoutRoot)
  listenerVisual = addListener(layoutRoot)
  angleGuides = createAngleGuides()
  angleGuides.visible = props.showAngles
  layoutRoot.add(angleGuides)
  renderedSpeakers.value.forEach((speaker, index) => addSpeaker(layoutRoot!, speaker, index))
  syncTargetOverlay()
  startLayoutTransition()
  updateVisualStates(false)
  syncMeasurementMarkers()
  if (scanData.value || (props.showTargets && props.targets.length)) {
    fitCameraToScene()
  } else {
    applyInitialCameraPose()
  }
}

function addFloor(root: THREE.Group) {
  const reach = Math.max(
    0,
    ...renderedSpeakers.value.map(speaker => Math.hypot(speaker.position[0], speaker.position[2])),
    ...(props.showTargets
      ? props.targets.map(target => Math.hypot(target.x, target.z))
      : []),
  )
  const floorRadius = Math.max(4.65, reach + 1.05)
  const gridDivisions = Math.min(72, Math.max(16, Math.ceil(floorRadius * 2 / 0.52)))
  const floorMaterial = new THREE.MeshStandardMaterial({
    color: props.embedded ? 0xeaf3f6 : 0xe5eef2,
    metalness: 0.03,
    roughness: 0.9,
    transparent: true,
    opacity: props.embedded ? 0.52 : 0.94,
    depthWrite: false,
  })
  const floor = new THREE.Mesh(new THREE.CircleGeometry(floorRadius, 96), floorMaterial)
  floor.rotation.x = -Math.PI / 2
  floor.position.y = -0.04
  floor.receiveShadow = true
  floor.renderOrder = 0
  root.add(floor)

  const floorEdge = new THREE.Mesh(
    new THREE.RingGeometry(floorRadius - 0.14, floorRadius - 0.11, 96),
    new THREE.MeshBasicMaterial({
      color: 0xa8c7d1,
      transparent: true,
      opacity: props.embedded ? 0.4 : 0.56,
      side: THREE.DoubleSide,
      depthWrite: false,
    }),
  )
  floorEdge.rotation.x = -Math.PI / 2
  floorEdge.position.y = -0.034
  floorEdge.renderOrder = 1
  root.add(floorEdge)

  const grid = new THREE.GridHelper(floorRadius * 2, gridDivisions, 0x87b4c1, 0xb5cbd3)
  const materials = Array.isArray(grid.material) ? grid.material : [grid.material]
  materials.forEach((material) => {
    material.transparent = true
    material.opacity = props.embedded ? 0.16 : 0.24
    material.depthWrite = false
  })
  grid.position.y = -0.032
  grid.renderOrder = 1
  root.add(grid)

  const listeningRing = new THREE.Mesh(
    new THREE.RingGeometry(0.35, 0.39, 64),
    new THREE.MeshBasicMaterial({
      color: props.embedded ? 0x147f9c : 0x147f9c,
      transparent: true,
      opacity: props.embedded ? 0.52 : 0.62,
      side: THREE.DoubleSide,
      depthWrite: false,
    }),
  )
  listeningRing.rotation.x = -Math.PI / 2
  listeningRing.position.set(
    listenerPosition.value[0],
    -0.021,
    listenerPosition.value[2],
  )
  listeningRing.renderOrder = 3
  root.add(listeningRing)
}

function addListener(root: THREE.Group) {
  const [x, , z] = listenerPosition.value
  const listener = new THREE.Group()
  listener.position.set(x, 0, z)
  const body = new THREE.Group()
  const measuredEarHeight = scanData.value?.earHeight
  const heightScale = measuredEarHeight && measuredEarHeight > 0.4
    ? THREE.MathUtils.clamp(measuredEarHeight / 0.88, 0.75, 1.4)
    : 1

  const bodyMaterial = new THREE.MeshStandardMaterial({
    color: 0x4d91a3,
    emissive: 0x0a4050,
    emissiveIntensity: 0.1,
    metalness: 0.05,
    roughness: 0.56,
    transparent: true,
    opacity: 0.88,
    depthWrite: true,
  })
  const torso = new THREE.Mesh(new THREE.CapsuleGeometry(0.16, 0.42, 6, 14), bodyMaterial)
  torso.position.y = 0.44
  torso.castShadow = true
  const head = new THREE.Mesh(new THREE.SphereGeometry(0.145, 24, 18), bodyMaterial)
  head.position.y = 0.88
  head.castShadow = true
  body.add(torso, head)

  const shadow = createContactShadow(1.15, 0.95, 0.28)
  listener.add(shadow, body)
  root.add(listener)
  return {
    body,
    material: bodyMaterial,
    shadowMaterial: shadow.material as THREE.MeshBasicMaterial,
    heightScale,
  }
}

function createAngleGuides() {
  const root = new THREE.Group()
  const [listenerX, , listenerZ] = listenerPosition.value
  const listener = new THREE.Vector3(listenerX, 0.025, listenerZ)
  for (const speaker of renderedSpeakers.value) {
    if (speaker.id === 'subwoofer') continue
    const target = new THREE.Vector3(speaker.position[0], 0.025, speaker.position[2])
    const geometry = new THREE.BufferGeometry().setFromPoints([listener, target])
    const material = new THREE.LineDashedMaterial({
      color: 0x4b899b,
      dashSize: 0.12,
      gapSize: 0.1,
      transparent: true,
      opacity: props.embedded ? 0.26 : 0.36,
      depthWrite: false,
    })
    const line = new THREE.Line(geometry, material)
    line.computeLineDistances()
    root.add(line)
  }
  return root
}

function markPickTarget(object: THREE.Object3D, channelId: SpeakerChannelId) {
  object.userData.channelId = channelId
  pickTargets.push(object)
}

function addSpeaker(root: THREE.Group, speaker: DisplaySpeaker, order: number) {
  const scan = speaker.scan
  const dimensions = dimensionsForSpeaker(speaker.kind)
  const bodyBottom = SPEAKER_BODY_BOTTOM
  const bodyCenterY = bodyBottom + dimensions.height / 2
  const bodyTop = bodyBottom + dimensions.height
  // The scan locates the upper front edge. Keep the model above the floor
  // and put its front face at that edge even when the model depth is generic.
  const scaleY = scan ? Math.min(1, scan.y / bodyTop) : 1
  const baseY = scan ? scan.y - bodyTop * scaleY : speaker.position[1]
  const group = new THREE.Group()
  group.position.set(
    scan ? scan.x : speaker.position[0],
    baseY,
    scan ? scan.z : speaker.position[2],
  )
  group.userData.channelId = speaker.id
  if (scan) {
    group.rotation.y = THREE.MathUtils.degToRad(scan.yaw)
    group.translateZ(-dimensions.depth / 2)
    group.scale.y = scaleY
  } else {
    group.lookAt(
      listenerPosition.value[0],
      0,
      listenerPosition.value[2],
    )
  }
  const model = new THREE.Group()
  group.add(model)

  const cabinetMaterials: THREE.MeshStandardMaterial[] = []
  const baffleMaterials: THREE.MeshStandardMaterial[] = []
  const coneMaterials: THREE.MeshStandardMaterial[] = []
  const trimMaterials: THREE.MeshStandardMaterial[] = []

  const cabinetMaterial = new THREE.MeshStandardMaterial({
    map: getWoodTexture(),
    color: 0xffffff,
    metalness: 0.03,
    roughness: 0.48,
    transparent: true,
    opacity: 1,
  })
  cabinetMaterials.push(cabinetMaterial)
  const baffleMaterial = new THREE.MeshStandardMaterial({
    color: 0x30383e,
    metalness: 0.12,
    roughness: 0.78,
    transparent: true,
    opacity: 1,
  })
  baffleMaterials.push(baffleMaterial)
  const coneMaterial = new THREE.MeshStandardMaterial({
    color: 0x3d474d,
    metalness: 0.22,
    roughness: 0.64,
    transparent: true,
    opacity: 1,
  })
  coneMaterials.push(coneMaterial)
  const trimMaterial = new THREE.MeshStandardMaterial({
    color: 0xb0bcc1,
    metalness: 0.7,
    roughness: 0.26,
    transparent: true,
    opacity: 1,
  })
  trimMaterials.push(trimMaterial)

  const shadow = createContactShadow(
    dimensions.width * 1.95,
    dimensions.depth * 2.35,
    0.34,
  )
  shadow.position.y = (-0.025 - baseY) / scaleY
  group.add(shadow)

  const plinth = new THREE.Mesh(
    new RoundedBoxGeometry(
      dimensions.width + 0.1,
      0.06,
      dimensions.depth + 0.08,
      3,
      0.018,
    ),
    baffleMaterial,
  )
  plinth.position.y = 0.03
  plinth.castShadow = true
  plinth.receiveShadow = true
  markPickTarget(plinth, speaker.id)
  model.add(plinth)

  const cabinet = new THREE.Mesh(
    new RoundedBoxGeometry(
      dimensions.width,
      dimensions.height,
      dimensions.depth,
      3,
      0.042,
    ),
    cabinetMaterial,
  )
  cabinet.position.y = bodyCenterY
  cabinet.castShadow = true
  cabinet.receiveShadow = true
  markPickTarget(cabinet, speaker.id)
  model.add(cabinet)

  const baffle = new THREE.Mesh(
    new RoundedBoxGeometry(
      dimensions.width * 0.88,
      dimensions.height * 0.92,
      0.026,
      3,
      0.014,
    ),
    baffleMaterial,
  )
  baffle.position.set(0, bodyCenterY, dimensions.depth / 2 - 0.004)
  baffle.castShadow = true
  markPickTarget(baffle, speaker.id)
  model.add(baffle)

  const coneLayout = speaker.kind === 'center'
    ? [
        { x: -0.31, y: bodyCenterY, radius: 0.105 },
        { x: 0, y: bodyCenterY, radius: 0.068 },
        { x: 0.31, y: bodyCenterY, radius: 0.105 },
      ]
    : speaker.kind === 'subwoofer'
      ? [{ x: 0, y: bodyCenterY, radius: 0.245 }]
      : [
          { x: 0, y: bodyBottom + dimensions.height * 0.72, radius: 0.085 },
          { x: 0, y: bodyBottom + dimensions.height * 0.36, radius: 0.158 },
        ]
  for (const cone of coneLayout) {
    const driver = new THREE.Group()
    driver.position.set(cone.x, cone.y, dimensions.depth / 2 + 0.032)

    const surround = new THREE.Mesh(
      new THREE.TorusGeometry(cone.radius * 0.93, Math.max(0.012, cone.radius * 0.075), 10, 40),
      trimMaterial,
    )
    surround.position.z = 0.006
    surround.castShadow = true
    markPickTarget(surround, speaker.id)
    driver.add(surround)

    const coneDepth = Math.max(0.044, cone.radius * 0.24)
    const diaphragm = new THREE.Mesh(
      new THREE.CylinderGeometry(
        cone.radius * 0.62,
        cone.radius * 0.94,
        coneDepth,
        36,
      ),
      coneMaterial,
    )
    diaphragm.rotation.x = Math.PI / 2
    diaphragm.castShadow = true
    markPickTarget(diaphragm, speaker.id)
    driver.add(diaphragm)

    const dustCap = new THREE.Mesh(
      new THREE.SphereGeometry(cone.radius * 0.36, 20, 14),
      coneMaterial,
    )
    dustCap.position.z = coneDepth / 2 + 0.002
    dustCap.scale.z = 0.36
    markPickTarget(dustCap, speaker.id)
    driver.add(dustCap)
    model.add(driver)
  }

  const footprint = speaker.kind === 'center'
    ? { inner: 0.5, outer: 0.6 }
    : speaker.kind === 'subwoofer'
      ? { inner: 0.42, outer: 0.51 }
      : { inner: 0.4, outer: 0.49 }
  const halo = new THREE.Mesh(
    new THREE.RingGeometry(footprint.inner, footprint.outer, 56),
    new THREE.MeshBasicMaterial({
      color: 0x0d8aa7,
      transparent: true,
      opacity: 0.78,
      side: THREE.DoubleSide,
      depthWrite: false,
    }),
  )
  halo.rotation.x = -Math.PI / 2
  halo.position.y = (-0.018 - baseY) / scaleY
  halo.renderOrder = 4
  halo.visible = false
  group.add(halo)

  const inspectRing = new THREE.Mesh(
    new THREE.RingGeometry(footprint.outer + 0.105, footprint.outer + 0.122, 56),
    new THREE.MeshBasicMaterial({
      color: 0x356b79,
      transparent: true,
      opacity: 0.58,
      side: THREE.DoubleSide,
      depthWrite: false,
    }),
  )
  inspectRing.rotation.x = -Math.PI / 2
  inspectRing.position.y = (-0.016 - baseY) / scaleY
  inspectRing.renderOrder = 4
  inspectRing.visible = false
  group.add(inspectRing)

  const beacon = new THREE.Mesh(
    new THREE.RingGeometry(0.12, 0.2, 48),
    new THREE.MeshBasicMaterial({
      color: 0x0b86a3,
      transparent: true,
      opacity: 0.94,
      side: THREE.DoubleSide,
      depthTest: false,
      depthWrite: false,
    }),
  )
  beacon.position.y = bodyTop + 0.27
  beacon.renderOrder = 20
  beacon.visible = false
  group.add(beacon)

  root.add(group)
  const opacityBindings: MaterialOpacityBinding[] = [
    { material: cabinetMaterial, opacity: 1, depthWrite: true },
    { material: baffleMaterial, opacity: 1, depthWrite: true },
    { material: coneMaterial, opacity: 1, depthWrite: true },
    { material: trimMaterial, opacity: 1, depthWrite: true },
    { material: shadow.material, opacity: 0.34, depthWrite: false },
    { material: halo.material, opacity: 0.78, depthWrite: false },
    { material: inspectRing.material, opacity: 0.58, depthWrite: false },
    { material: beacon.material, opacity: 0.94, depthWrite: false },
  ]
  visuals.set(speaker.id, {
    group,
    model,
    cabinetMaterials,
    baffleMaterials,
    coneMaterials,
    trimMaterials,
    opacityBindings,
    halo,
    beacon,
    inspectRing,
    order,
    stateOpacity: 1,
  })
}

function syncTargetOverlay() {
  if (!layoutRoot) return
  if (targetRoot) {
    layoutRoot.remove(targetRoot)
    disposeObject(targetRoot)
    targetRoot = null
  }
  if (!props.showTargets || !props.targets.length) {
    requestRender()
    return
  }

  const root = new THREE.Group()
  root.name = 'suggested-placements'
  layoutRoot.add(root)
  const actualById = new Map<SpeakerChannelId, ScannedSpeaker>(
    (scanData.value?.speakers ?? []).map(speaker => [speaker.id, speaker]),
  )

  for (const target of props.targets) {
    const metadata = speakerMetadata(target.id)
    const dimensions = dimensionsForSpeaker(metadata.kind)
    const bodyTop = SPEAKER_BODY_BOTTOM + dimensions.height
    const scaleY = Math.min(1, target.y / bodyTop)
    const baseY = target.y - bodyTop * scaleY
    const cabinetCenterY = bodyTop - dimensions.height / 2
    const group = new THREE.Group()
    group.name = `suggested-${target.id}`
    group.position.set(target.x, baseY, target.z)
    group.rotation.y = THREE.MathUtils.degToRad(target.yaw)
    group.translateZ(-dimensions.depth / 2)
    group.scale.y = scaleY

    const boxGeometry = new THREE.BoxGeometry(
      dimensions.width,
      dimensions.height,
      dimensions.depth,
    )
    const edgesGeometry = new THREE.EdgesGeometry(boxGeometry)
    boxGeometry.dispose()
    const edges = new THREE.LineSegments(
      edgesGeometry,
      new THREE.LineBasicMaterial({
        color: TARGET_COLOR,
        transparent: true,
        opacity: 0.94,
        depthTest: false,
        depthWrite: false,
        toneMapped: false,
      }),
    )
    edges.position.y = cabinetCenterY
    edges.renderOrder = 8
    group.add(edges)

    const fill = new THREE.Mesh(
      new THREE.BoxGeometry(dimensions.width, dimensions.height, dimensions.depth),
      new THREE.MeshBasicMaterial({
        color: TARGET_COLOR,
        transparent: true,
        opacity: 0.08,
        depthWrite: false,
        toneMapped: false,
      }),
    )
    fill.position.y = cabinetCenterY
    fill.renderOrder = 7
    group.add(fill)

    const directionArrow = new THREE.ArrowHelper(
      new THREE.Vector3(0, 0, 1),
      new THREE.Vector3(0, cabinetCenterY, dimensions.depth / 2 + 0.02),
      Math.max(0.42, dimensions.depth * 0.9),
      TARGET_COLOR,
      0.13,
      0.085,
    )
    directionArrow.renderOrder = 9
    group.add(directionArrow)

    const dropGeometry = new THREE.BufferGeometry().setFromPoints([
      new THREE.Vector3(0, bodyTop + 0.08, 0),
      new THREE.Vector3(0, -baseY / scaleY, 0),
    ])
    const drop = new THREE.Line(
      dropGeometry,
      new THREE.LineDashedMaterial({
        color: TARGET_COLOR,
        dashSize: 0.08,
        gapSize: 0.06,
        transparent: true,
        opacity: 0.46,
        depthWrite: false,
        toneMapped: false,
      }),
    )
    drop.computeLineDistances()
    drop.renderOrder = 6
    group.add(drop)
    root.add(group)

    const actual = actualById.get(target.id)
    if (!actual) continue
    const actualCenter = new THREE.Vector3(
      actual.x,
      actual.y - dimensions.height * Math.min(1, actual.y / bodyTop) / 2,
      actual.z,
    )
    const targetCenter = new THREE.Vector3(
      target.x,
      target.y - dimensions.height * scaleY / 2,
      target.z,
    )
    const movement = targetCenter.clone().sub(actualCenter)
    const movementLength = movement.length()
    if (movementLength <= 0.04) continue
    const movementArrow = new THREE.ArrowHelper(
      movement.normalize(),
      actualCenter,
      movementLength,
      TARGET_COLOR,
      Math.min(0.2, movementLength * 0.24),
      Math.min(0.12, movementLength * 0.15),
    )
    movementArrow.name = `suggested-move-${target.id}`
    movementArrow.renderOrder = 9
    root.add(movementArrow)
  }
  targetRoot = root
  requestRender()
}

function easeOutCubic(progress: number) {
  const clamped = Math.min(1, Math.max(0, progress))
  return 1 - (1 - clamped) ** 3
}

function applyVisualPresentation(visual: SpeakerVisual, now: number) {
  let presence = 1
  if (layoutTransition) {
    const elapsed = now - layoutTransition.startedAt - visual.order * layoutTransition.stagger
    presence = easeOutCubic(elapsed / layoutTransition.duration)
  }
  visual.model.position.y = -SPEAKER_ENTER_OFFSET * (1 - presence)
  visual.model.scale.setScalar(SPEAKER_ENTER_SCALE + (1 - SPEAKER_ENTER_SCALE) * presence)
  visual.model.rotation.y = (1 - presence) * (visual.order % 2 === 0 ? -0.045 : 0.045)
  const fade = visual.opacityTransition
  if (fade) {
    const t = easeOutCubic((now - fade.start) / 320)
    visual.stateOpacity = fade.from + (fade.to - fade.from) * t
    if (t >= 1) visual.opacityTransition = undefined
  }
  const effectiveOpacity = visual.stateOpacity * presence
  visual.opacityBindings.forEach((binding) => {
    binding.material.opacity = binding.opacity * effectiveOpacity
    binding.material.depthWrite = binding.depthWrite && effectiveOpacity > 0.96
  })
}

function applyListenerPresentation(now: number) {
  if (!listenerVisual) return
  let presence = 1
  if (layoutTransition) {
    presence = easeOutCubic((now - layoutTransition.startedAt) / layoutTransition.duration)
  }
  const presenceScale = 0.92 + 0.08 * presence
  listenerVisual.body.position.y = -0.07 * (1 - presence)
  listenerVisual.body.scale.set(
    presenceScale,
    presenceScale * listenerVisual.heightScale,
    presenceScale,
  )
  listenerVisual.material.opacity = 0.88 * presence
  listenerVisual.material.depthWrite = presence > 0.97
  listenerVisual.shadowMaterial.opacity = 0.28 * presence
}

function startLayoutTransition() {
  if (reducedMotion) {
    layoutTransition = null
    return
  }
  layoutTransition = {
    startedAt: window.performance.now(),
    duration: LAYOUT_TRANSITION_DURATION,
    stagger: LAYOUT_TRANSITION_STAGGER,
  }
}

function setVisualState(visual: SpeakerVisual, id: SpeakerChannelId, now: number) {
  const isActive = effectiveActiveChannels.value.includes(id)
  const isInactive = inactiveChannelSet.value.has(id)
  const isInspected = !props.verificationMode && inspectionChannel.value === id
  const isVerificationSelected = (
    props.verificationMode
    && props.verificationSpeakerId === id
  )

  visual.cabinetMaterials.forEach((material) => {
    material.color.setHex(isActive ? 0xfff4e4 : isInactive ? 0xc7ccce : 0xffffff)
    material.emissive.setHex(isActive ? 0x0c6074 : 0x000000)
    material.emissiveIntensity = isActive ? 0.18 : 0
    material.roughness = isActive ? 0.42 : isInactive ? 0.7 : 0.48
  })
  visual.baffleMaterials.forEach((material) => {
    material.color.setHex(isActive ? 0x273942 : isInactive ? 0x98a2a7 : 0x30383e)
    material.emissive.setHex(isActive ? 0x0b6d84 : !isInactive && isInspected ? 0x0d4b5b : 0x000000)
    material.emissiveIntensity = isActive ? 0.48 : !isInactive && isInspected ? 0.16 : 0
    material.roughness = isActive ? 0.68 : isInactive ? 0.82 : 0.78
  })
  visual.coneMaterials.forEach((material) => {
    material.color.setHex(isActive ? 0x3f5a65 : isInactive ? 0xb3bcc0 : 0x3d474d)
    material.emissive.setHex(isActive ? 0x0c819c : !isInactive && isInspected ? 0x0b5568 : 0x000000)
    material.emissiveIntensity = isActive ? 0.46 : !isInactive && isInspected ? 0.12 : 0
    material.roughness = isActive ? 0.56 : isInactive ? 0.72 : 0.64
  })
  visual.trimMaterials.forEach((material) => {
    material.color.setHex(isActive ? 0x68bdd0 : isInactive ? 0xbbc3c6 : isInspected ? 0x69b3c3 : 0xb0bcc1)
    material.emissive.setHex(isActive ? 0x0b7892 : !isInactive && isInspected ? 0x0b5d72 : 0x000000)
    material.emissiveIntensity = isActive ? 0.65 : !isInactive && isInspected ? 0.22 : 0
    material.roughness = isActive ? 0.24 : isInactive ? 0.4 : 0.26
  })

  visual.halo.material.color.setHex(isVerificationSelected && !isActive ? 0x0162fe : 0x0d8aa7)
  visual.halo.visible = isActive || isVerificationSelected
  visual.beacon.visible = isActive
  visual.inspectRing.visible = isInspected
  const target = isInactive ? 0.32 : 1
  if (layoutTransition || reducedMotion) {
    visual.stateOpacity = target
    visual.opacityTransition = undefined
  } else if (target !== (visual.opacityTransition?.to ?? visual.stateOpacity)) {
    visual.opacityTransition = { from: visual.stateOpacity, to: target, start: now }
  }
  if (!isActive && !isVerificationSelected) {
    visual.halo.scale.setScalar(1)
    visual.beacon.scale.setScalar(1)
  }
  applyVisualPresentation(visual, now)
}

function updateVisualStates(allowPulse = true) {
  const now = window.performance.now()
  visuals.forEach((visual, id) => setVisualState(visual, id, now))
  applyListenerPresentation(now)
  if (allowPulse) triggerHighlightPulse()
  requestRender()
}

function syncMeasurementMarkers() {
  if (!measurementLayer) return
  const listener = listenerPosition.value
  measurementLayer.update(
    props.measurementMarkers ?? [],
    [
      listener[0],
      scanData.value?.earHeight ?? listener[1],
      listener[2],
    ],
    !!scanData.value,
  )
  requestRender()
}

function resize() {
  if (!renderer || !camera || !stage.value) return
  const width = Math.max(1, stage.value.clientWidth)
  const height = Math.max(1, stage.value.clientHeight)
  renderer.setSize(width, height, false)
  camera.aspect = width / height
  // Fit the full ring in the available area while preserving the orbit and user zoom.
  if (props.embedded) camera.zoom = Math.min(0.8, camera.aspect * 0.72)
  camera.updateProjectionMatrix()
  if (
    !cameraUserMoved
    && (scanData.value || (props.showTargets && props.targets.length))
  ) {
    fitCameraToScene()
  }
  requestRender()
}

function hasActiveVisual() {
  for (const visual of visuals.values()) {
    if (visual.halo.visible) return true
  }
  return false
}

function triggerHighlightPulse() {
  if (reducedMotion || !hasActiveVisual()) return
  pulseStartedAt = window.performance.now()
  pulseUntil = pulseStartedAt + HIGHLIGHT_PULSE_DURATION
}

function requestRender() {
  if (frameRunning || animationFrame || !renderer || !scene || !camera) return
  animationFrame = window.requestAnimationFrame(renderFrame)
}

function updateLayoutTransition(now: number) {
  if (!layoutTransition) return false
  const totalDuration = layoutTransition.duration
    + layoutTransition.stagger * Math.max(0, visuals.size - 1)
  const isActive = now < layoutTransition.startedAt + totalDuration
  visuals.forEach((visual) => applyVisualPresentation(visual, now))
  applyListenerPresentation(now)
  if (!isActive) layoutTransition = null
  return isActive
}

function renderFrame(now = window.performance.now()) {
  animationFrame = 0
  if (!renderer || !scene || !camera) return
  frameRunning = true
  const controlsChanged = controls?.update() ?? false
  let transitionActive = updateLayoutTransition(now)
  visuals.forEach(visual => {
    if (!visual.opacityTransition) return
    applyVisualPresentation(visual, now)
    transitionActive = true
  })
  const pulseActive = !reducedMotion && hasActiveVisual() && now < pulseUntil
  const pulseProgress = pulseActive
    ? Math.min(1, Math.max(0, (now - pulseStartedAt) / HIGHLIGHT_PULSE_DURATION))
    : 1
  const pulseScale = pulseActive ? 1 + Math.sin(pulseProgress * Math.PI) * 0.09 : 1

  visuals.forEach((visual) => {
    if (visual.halo.visible) visual.halo.scale.setScalar(pulseScale)
    if (visual.beacon.visible) visual.beacon.scale.setScalar(pulseScale)
    if (visual.beacon.visible) visual.beacon.lookAt(camera!.position)
  })
  measurementLayer?.faceCamera(camera)
  renderer.render(scene, camera)
  projectPins(camera)
  projectReadouts(camera)
  projectVerificationMarkers(camera)
  frameRunning = false

  if (controlsChanged || pulseActive || transitionActive) requestRender()
}

let press: { x: number, y: number } | null = null
function beginInspection(event: PointerEvent) {
  press = event.isPrimary ? { x: event.clientX, y: event.clientY } : null
}
function inspectSpeaker(event: PointerEvent) {
  const start = press
  press = null
  if (!start || Math.hypot(start.x - event.clientX, start.y - event.clientY) > 5) return
  if (!canvas.value || !camera || !canActivateSpeaker.value) return
  const rect = canvas.value.getBoundingClientRect()
  pointer.x = ((event.clientX - rect.left) / rect.width) * 2 - 1
  pointer.y = -((event.clientY - rect.top) / rect.height) * 2 + 1
  raycaster.setFromCamera(pointer, camera)
  const match = raycaster.intersectObjects(pickTargets, true)[0]
  const channelId = match?.object.userData.channelId as SpeakerChannelId | undefined
  if (channelId) activateSpeaker(channelId)
}

function activateSpeaker(channelId: SpeakerChannelId) {
  if (!canActivateSpeaker.value) return
  if (props.verificationMode) {
    emit('speaker-activate', channelId)
    return
  }
  selectInspection(channelId, true)
}

function selectInspection(channelId: SpeakerChannelId, audition = false) {
  if (!canActivateSpeaker.value) return
  if (props.verificationMode) {
    activateSpeaker(channelId)
    return
  }
  inspectionChannel.value = inspectionChannel.value === channelId ? null : channelId
  updateVisualStates()
  if (audition) auditionSpeaker(channelId)
}

async function auditionSpeaker(channelId: SpeakerChannelId) {
  if (auditionBusy.value) return
  auditionError.value = ''
  const deviceId = props.auditionOutputDeviceId
  if (!deviceId) {
    auditionError.value = '请先明确选择 PCM 输出设备；压缩源码场景不能逐声道直接试听。'
    return
  }
  // Never use metadata from a different layout for sound routing.
  const speaker = sceneLayoutData.value.speakers.find(item => item.id === channelId)
  const channel = speaker?.outputChannel
  if (channel === null || channel === undefined) {
    auditionError.value = '此音箱没有独立输出声道；2.1 低音炮请在分频校准流程中测试。'
    return
  }
  const expectedChannels = sceneLayoutData.value.speakers.filter(item => item.outputChannel !== null).length
  auditionBusy.value = true
  try {
    await playChannelVerificationSignal(channel, deviceId, expectedChannels)
  } catch (error) {
    auditionError.value = error instanceof Error ? error.message : String(error)
  } finally {
    auditionBusy.value = false
  }
}

watch(() => [props.auditionOutputDeviceId, props.layout], () => {
  auditionError.value = ''
})

function waveformBarStyle(index: number): Record<string, string> {
  return {
    '--angle': `${(index - 1) * 10}deg`,
    '--delay': `${(index % 6) * 0.07}s`,
    '--duration': `${0.8 + (index % 5) * 0.14}s`,
    '--scale': `${(0.45 + ((index * 7) % 11) / 11).toFixed(2)}`,
  }
}

function fallbackPosition(position: [number, number, number]) {
  return {
    left: `${Math.max(8, Math.min(92, 50 + position[0] * 13))}%`,
    top: `${Math.max(8, Math.min(88, 48 + position[2] * 11))}%`,
  }
}

function fallbackReadoutPosition(speaker: ScannedSpeaker) {
  return {
    left: `${Math.max(12, Math.min(88, 50 + speaker.x * 13))}%`,
    top: `${Math.max(16, Math.min(84, 42 + speaker.z * 11))}%`,
  }
}

function formatCoordinate(value: number) {
  const normalized = Math.abs(value) < 0.005 ? 0 : value
  return normalized.toFixed(2)
}

function formatMeters(value: number) {
  const normalized = Math.abs(value) < 0.005 ? 0 : value
  return `${normalized.toFixed(2)}m`
}

function formatDegrees(value: number) {
  const normalized = Math.abs(value) < 0.05 ? 0 : value
  return `${Math.round(normalized)}°`
}

function formatScanReadout(speaker: ScannedSpeaker) {
  return `X ${formatCoordinate(speaker.x)} · Z ${formatCoordinate(speaker.z)} · 箱顶 ${formatMeters(speaker.y)} · 朝向 ${formatDegrees(speaker.yaw)}`
}

function formatFallbackReadout(speaker: ScannedSpeaker) {
  return `${formatCoordinate(speaker.x)},${formatCoordinate(speaker.z)} · ${formatMeters(speaker.y)} · ${formatDegrees(speaker.yaw)}`
}

function formatAngle(speaker: SpeakerPlacement) {
  if (speaker.id === 'subwoofer') return '房间边界实测'
  const side = speaker.azimuthDeg < 0 ? '左' : speaker.azimuthDeg > 0 ? '右' : '正前'
  return speaker.azimuthDeg === 0
    ? `${side} · 0°`
    : `${side} ${Math.abs(speaker.azimuthDeg)}° · 内倾 ${speaker.toeInDeg}°`
}

function disposeObject(object: THREE.Object3D) {
  object.traverse((child) => {
    if (
      child instanceof THREE.Mesh
      || child instanceof THREE.Line
      || child instanceof THREE.LineSegments
      || child instanceof THREE.LineLoop
    ) {
      child.geometry?.dispose()
      const materials = Array.isArray(child.material) ? child.material : [child.material]
      materials.forEach((material) => material?.dispose())
    }
  })
}

watch(
  () => [props.layout, props.roomScan],
  () => rebuildLayout(),
  { deep: true },
)
watch(
  () => [props.showTargets, props.targets],
  () => {
    syncTargetOverlay()
    if (!cameraUserMoved && props.showTargets && props.targets.length) fitCameraToScene()
    requestRender()
  },
  { deep: true },
)
watch(
  () => `${props.activeChannels.join(',')}::${props.inactiveChannels.join(',')}`,
  () => {
    inspectionChannel.value = null
    updateVisualStates()
  },
)
watch(() => props.verificationMode, (mode) => {
  if (mode) {
    inspectionChannel.value = null
    auditionError.value = ''
  }
  updateVisualStates()
  requestRender()
})
watch(
  () => `${props.verificationSpeakerId ?? ''}::${props.verifiedSpeakerIds.join(',')}`,
  () => {
    updateVisualStates()
    requestRender()
  },
)
watch(() => props.showAngles, () => {
  if (angleGuides) angleGuides.visible = props.showAngles
  requestRender()
})
watch(
  () => props.measurementMarkers,
  () => syncMeasurementMarkers(),
  { deep: true },
)

onMounted(() => {
  initializeScene()
  waveformTimer = window.setInterval(() => {
    const active = isAudioActive()
    if (waveformActive.value !== active) waveformActive.value = active
  }, 120)
})
onUnmounted(() => {
  if (waveformTimer !== null) window.clearInterval(waveformTimer)
  waveformTimer = null
  if (animationFrame) window.cancelAnimationFrame(animationFrame)
  animationFrame = 0
  frameRunning = false
  resizeObserver?.disconnect()
  controls?.removeEventListener('change', requestRender)
  controls?.removeEventListener('start', handleControlStart)
  controls?.dispose()
  measurementLayer?.dispose()
  if (measurementLayer?.group.parent) measurementLayer.group.parent.remove(measurementLayer.group)
  measurementLayer = null
  if (layoutRoot) disposeObject(layoutRoot)
  targetRoot = null
  layoutRoot = null
  visuals.clear()
  pickTargets.length = 0
  renderer?.dispose()
  renderer?.forceContextLoss()
  renderer = null
  scene = null
  camera = null
  controls = null
  woodTexture?.dispose()
  woodTexture = null
  contactShadowTexture?.dispose()
  contactShadowTexture = null
  resizeObserver = null
})
</script>

<style scoped>
.audition-feedback {
  position: absolute;
  z-index: 8;
  left: 12px;
  right: 12px;
  bottom: 54px;
  margin: 0;
  padding: 8px 10px;
  border: 1px solid rgba(70, 102, 135, 0.3);
  background: rgba(245, 249, 253, 0.96);
  color: #284766;
  font-size: 12px;
  line-height: 1.4;
}
.audition-feedback.audition-error { border-color: #d89d96; color: #981f1f; }
.speaker-layout {
  overflow: hidden;
  border: 1px solid #cfdde3;
  border-radius: 16px;
  background: linear-gradient(180deg, #fbfdfe 0%, #eff5f8 100%);
  box-shadow: 0 16px 42px rgba(28, 73, 91, .1), inset 0 1px 0 rgba(255, 255, 255, .9);
  color: #173d4e;
  text-align: left;
}
header {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 18px;
  padding: 16px 18px 10px;
}
header strong, header p, .eyebrow { display: block; }
header strong { margin-top: 4px; color: #183f50; font-size: 15px; }
header p { margin: 4px 0 0; color: #63808b; font-size: 11px; line-height: 1.45; }
.eyebrow { color: #147e9b; font-size: 9px; font-weight: 700; letter-spacing: 0; text-transform: uppercase; }
.view-hint { padding: 5px 8px; border: 1px solid #c6dbe3; border-radius: 999px; background: rgba(255, 255, 255, .72); color: #416a79; font-size: 9px; white-space: nowrap; }
.stage { position: relative; height: 310px; background: radial-gradient(circle at 50% 36%, #fff 0, #edf5f8 48%, #dfeaf0 100%); }
.scene-hotspots {
  position: absolute;
  inset: 0;
  z-index: 5;
  pointer-events: none;
}
.scene-hotspot {
  position: absolute;
  display: grid;
  place-items: center;
  width: 48px;
  height: 44px;
  padding: 0;
  transform: translate(-50%, -50%);
  border: 2px solid transparent;
  border-radius: 9px;
  background: transparent;
  color: transparent;
  font-size: 11px;
  font-weight: 800;
  opacity: 0;
  pointer-events: none;
  cursor: pointer;
}
.scene-hotspot:focus,
.scene-hotspot:focus-visible {
  z-index: 10;
  border-color: #fff;
  outline: 2px solid #0162fe;
  outline-offset: 2px;
  background: rgba(1, 98, 254, .94);
  box-shadow: 0 5px 16px rgba(1, 98, 254, .28);
  color: #fff;
  opacity: 1;
  pointer-events: auto;
}
.scene-hotspot:active:not(:disabled) {
  transform: translate(-50%, -50%) translateY(1px) scale(.985);
}
.scene-hotspot:disabled {
  visibility: hidden;
}
.verification-markers {
  position: absolute;
  inset: 0;
  z-index: 6;
  overflow: hidden;
  pointer-events: none;
}
.verification-bubble {
  position: absolute;
  min-width: 44px;
  padding: 8px 24px;
  transform: translate(-50%, calc(-100% - 17px));
  border-radius: 12px;
  background: #0162fe;
  box-shadow: 0 5px 16px rgba(1, 98, 254, .24);
  color: #fff;
  font-size: 22px;
  font-weight: 650;
  line-height: 1;
  text-align: center;
  white-space: nowrap;
}
.verification-bubble::after {
  position: absolute;
  top: 100%;
  left: 50%;
  width: 0;
  height: 0;
  transform: translateX(-50%);
  border-top: 16px solid #0162fe;
  border-right: 14px solid transparent;
  border-left: 14px solid transparent;
  content: '';
}
.verification-check {
  position: absolute;
  display: grid;
  place-items: center;
  width: 24px;
  height: 24px;
  transform: translate(55%, -35%);
  border-radius: 50%;
  background: #2eaa50;
  box-shadow: 0 0 0 2px rgba(255, 255, 255, .92), 0 3px 9px rgba(24, 105, 48, .24);
  color: #fff;
}
.verification-check svg,
.fallback-check svg {
  width: 17px;
  height: 17px;
  fill: none;
  stroke: currentColor;
  stroke-width: 2.5;
  stroke-linecap: round;
  stroke-linejoin: round;
}
.waveform-ring {
  position: absolute;
  left: 50%;
  top: 50%;
  width: 92px;
  height: 92px;
  transform: translate(-50%, -50%);
  pointer-events: none;
  z-index: 1;
}
.waveform-ring i {
  position: absolute;
  left: 50%;
  top: 50%;
  width: 2px;
  height: 12px;
  margin: -6px 0 0 -1px;
  border-radius: 2px;
  background: linear-gradient(to bottom, #17a4c4, rgba(23, 164, 196, .16));
  transform: rotate(var(--angle)) translateY(-34px) scaleY(var(--scale));
  animation: waveform-pulse var(--duration) ease-in-out var(--delay) infinite alternate;
}
@keyframes waveform-pulse {
  from { opacity: .32; scale: 1 .55; }
  to { opacity: .95; scale: 1 1.6; }
}
@media (prefers-reduced-motion: reduce) {
  .waveform-ring i { animation: none; }
}
canvas { display: block; width: 100%; height: 100%; cursor: grab; touch-action: none; }
canvas:active { cursor: grabbing; }
.active-callout {
  position: absolute;
  right: 14px;
  bottom: 13px;
  min-width: 138px;
  padding: 9px 11px;
  border: 1px solid rgba(20, 126, 156, .22);
  border-radius: 10px;
  background: rgba(255, 255, 255, .88);
  box-shadow: 0 8px 26px rgba(28, 75, 93, .13);
  backdrop-filter: blur(12px);
  pointer-events: none;
}
.active-callout span, .active-callout strong { display: block; }
.active-callout span { color: #137b99; font-size: 8px; font-weight: 700; letter-spacing: 0; text-transform: uppercase; }
.active-callout strong { margin-top: 4px; color: #183f50; font-size: 11px; }
.speaker-list { display: grid; grid-template-columns: repeat(auto-fit, minmax(110px, 1fr)); gap: 1px; border-top: 1px solid #d3e1e7; background: #d3e1e7; }
.speaker-list button {
  min-width: 0;
  padding: 10px 11px;
  border: 0;
  background: #f8fbfc;
  color: #365d6c;
  text-align: left;
  cursor: pointer;
  transition: background-color .2s ease, color .2s ease, opacity .2s ease, box-shadow .2s ease;
}
.speaker-list button:hover:not(:disabled) { background: #edf7fa; }
.speaker-list button:focus-visible { outline: 2px solid #0b83a1; outline-offset: -3px; }
.speaker-list button:disabled { cursor: default; opacity: 1; }
.speaker-list button.inactive { opacity: .46; }
.speaker-list button.inactive:hover:not(:disabled) { opacity: .72; }
.speaker-list button.active { background: #dff3f8; color: #103f51; box-shadow: inset 3px 0 0 #1287a5; }
.speaker-list button.inspected:not(.active) { background: #f0f9fb; box-shadow: inset 0 0 0 1px rgba(18, 135, 165, .42); }
.speaker-list button span { float: left; display: grid; place-items: center; width: 23px; height: 23px; margin-right: 8px; border-radius: 7px; background: #e1eef2; color: #1c718a; font-size: 9px; font-weight: 800; }
.speaker-list button.active span { background: #1287a5; color: #fff; box-shadow: 0 3px 8px rgba(18, 135, 165, .22); }
.speaker-list strong, .speaker-list small { display: block; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.speaker-list strong { color: inherit; font-size: 10px; }
.speaker-list small { margin-top: 2px; color: #75919d; font-size: 8px; }
.fallback { position: absolute; inset: 0; }
.listener-dot, .fallback-speaker { position: absolute; transform: translate(-50%, -50%); }
.listener-dot { left: 50%; top: 68%; color: #1f748c; font-size: 9px; }
.fallback-speaker { display: grid; place-items: center; width: 34px; height: 34px; padding: 0; border: 1px solid #b7ccd5; border-radius: 8px; background: rgba(255, 255, 255, .92); color: #1c4655; font-size: 9px; font-weight: 800; cursor: pointer; box-shadow: 0 4px 14px rgba(30, 73, 90, .12); transition: opacity .2s ease, border-color .2s ease, box-shadow .2s ease; }
.fallback-speaker:active:not(:disabled) {
  transform: translate(-50%, -50%) translateY(1px) scale(.985);
}
.fallback-speaker:disabled { cursor: default; }
.fallback-speaker.inactive { opacity: .36; filter: saturate(.55); }
.fallback-speaker.inspected:not(.active) { border-color: #4b9cb0; box-shadow: 0 0 0 2px rgba(75, 156, 176, .18), 0 4px 14px rgba(30, 73, 90, .12); }
.fallback-speaker.active { border-color: #1287a5; background: #1287a5; color: #fff; box-shadow: 0 5px 16px rgba(18, 135, 165, .28); }
.fallback-speaker.verification-selected {
  border-color: #0162fe;
  background: #0162fe;
  color: #fff;
  box-shadow: 0 0 0 3px rgba(1, 98, 254, .18), 0 5px 16px rgba(1, 98, 254, .26);
}
.fallback-bubble {
  position: absolute;
  bottom: calc(100% + 12px);
  left: 50%;
  padding: 7px 14px;
  transform: translateX(-50%);
  border-radius: 10px;
  background: #0162fe;
  box-shadow: 0 5px 16px rgba(1, 98, 254, .24);
  color: #fff;
  font-size: 15px;
  font-weight: 650;
  line-height: 1.25;
  white-space: nowrap;
  pointer-events: none;
}
.fallback-bubble::after {
  position: absolute;
  top: 100%;
  left: 50%;
  width: 0;
  height: 0;
  transform: translateX(-50%);
  border-top: 8px solid #0162fe;
  border-right: 6px solid transparent;
  border-left: 6px solid transparent;
  content: '';
}
.fallback-check {
  position: absolute;
  top: -10px;
  right: -10px;
  display: grid;
  place-items: center;
  width: 22px;
  height: 22px;
  border: 2px solid #fff;
  border-radius: 50%;
  background: #2eaa50;
  box-shadow: 0 3px 8px rgba(24, 105, 48, .22);
  color: #fff;
  font-style: normal;
}
.fallback-speaker.scan {
  display: flex;
  flex-direction: column;
  justify-content: center;
  width: 70px;
  height: auto;
  min-height: 38px;
  padding: 3px 4px;
  line-height: 1.1;
}
.fallback-speaker.scan small {
  display: block;
  max-width: 100%;
  margin-top: 2px;
  overflow: hidden;
  font-size: 6px;
  font-weight: 600;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.scan-meta {
  position: absolute;
  z-index: 2;
  top: var(--scan-top, 10px);
  left: 12px;
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
  max-width: calc(100% - 24px);
  pointer-events: none;
}
.scan-meta > span {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 4px 7px;
  border: 1px solid rgba(20, 126, 156, .22);
  border-radius: 0;
  background: rgba(255, 255, 255, .86);
  color: #315c6d;
  font-size: 12px;
  font-weight: 700;
  white-space: nowrap;
  backdrop-filter: blur(8px);
}
.scan-meta .target-legend { border-color: rgba(22, 119, 255, .32); color: #0e55c7; }
.scan-meta i {
  width: 8px;
  height: 8px;
  border: 1px solid #1677ff;
  background: rgba(22, 119, 255, .12);
}
.scan-readout {
  position: absolute;
  z-index: 3;
  max-width: calc(100% - 12px);
  padding: 4px 6px;
  overflow: hidden;
  transform: translate(-50%, -50%);
  border: 1px solid rgba(20, 126, 156, .26);
  border-radius: 0;
  background: rgba(255, 255, 255, .9);

  color: #183f50;
  text-overflow: ellipsis;
  white-space: nowrap;
  pointer-events: none;
  backdrop-filter: blur(8px);
}
.scan-readout strong {
  display: block;
  color: #147e9b;
  font-size: 12px;
  line-height: 1.2;
}
.scan-readout small {
  display: block;
  max-width: 100%;
  margin-top: 1px;
  overflow: hidden;
  color: #4f6f7c;
  font-size: 11px;
  font-variant-numeric: tabular-nums;
  line-height: 1.25;
  text-overflow: ellipsis;
}
.scan-readout.target {
  border-color: rgba(22, 119, 255, .48);
  background: rgba(242, 248, 255, .92);
}
.scan-readout.target strong { color: #0f57cc; }
.scan-readout.target small { color: #3565a8; }
.scan-readout .target-reading {
  margin-top: 2px;
  color: #0f57cc;
}
.compact header { padding: 12px 14px 8px; }
.compact .stage { height: 210px; }
.compact .speaker-list button { padding: 8px; }
.compact .speaker-list small { display: none; }
.speaker-layout.embedded {
  display: flex;
  flex-direction: column;
  width: 100%;
  height: 100%;
  min-height: 0;
  border: 0;
  border-radius: 0;
  background: transparent;
  box-shadow: none;
  color: #193b4c;
}
.speaker-layout.embedded .stage {
  flex: 1 1 auto;
  width: 100%;
  height: 100%;
  min-height: 0;
  background: transparent;
}
.speaker-layout.embedded .active-callout {
  right: auto;
  bottom: var(--callout-bottom, 12px);
  left: 50%;
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
  max-width: calc(100% - 24px);
  padding: 6px 11px;
  transform: translateX(-50%);
  border-color: rgba(31, 126, 156, .24);
  border-radius: 999px;
  background: rgba(255, 255, 255, .9);
  box-shadow: 0 6px 20px rgba(20, 65, 83, .13);
}
.speaker-layout.embedded .active-callout span,
.speaker-layout.embedded .active-callout strong {
  margin: 0;
  white-space: nowrap;
}
.speaker-layout.embedded .active-callout span { flex: none; color: #147e9e; }
.speaker-layout.embedded .active-callout strong {
  min-width: 0;
  overflow: hidden;
  color: #173e50;
  text-overflow: ellipsis;
}
.speaker-layout.embedded .listener-dot { color: #25677d; }
.speaker-layout.embedded .fallback-speaker {
  border-color: #a9c3cf;
  background: rgba(255, 255, 255, .92);
  color: #163b4c;
  box-shadow: 0 2px 10px rgba(28, 68, 84, .1);
}
.speaker-layout.embedded .fallback-speaker.inactive { opacity: .34; }
.speaker-layout.embedded .fallback-speaker.inspected:not(.active) {
  border-color: #4b9cb0;
  box-shadow: 0 0 0 2px rgba(75, 156, 176, .16), 0 2px 10px rgba(28, 68, 84, .1);
}
.speaker-layout.embedded .fallback-speaker.active {
  border-color: #1287a5;
  background: #1287a5;
  color: #fff;
  box-shadow: 0 5px 16px rgba(18, 135, 165, .26);
}
.speaker-layout.embedded .fallback-speaker.verification-selected {
  border-color: #0162fe;
  background: #0162fe;
  color: #fff;
  box-shadow: 0 0 0 3px rgba(1, 98, 254, .18), 0 5px 16px rgba(1, 98, 254, .26);
}
.speaker-layout.embedded .fallback-speaker.verified:not(.verification-selected) {
  border-color: #2eaa50;
}
@media (max-width: 640px) {
  .stage { height: 250px; }
  .view-hint { display: none; }
  .speaker-list { grid-template-columns: repeat(2, 1fr); }
}
@media (prefers-reduced-motion: reduce) {
  .speaker-list button, .fallback-speaker { transition: none; }
}
.placement-pin {
  position: absolute; z-index: 2; display: flex; gap: 4px; padding: 6px;
  translate: -50% -50%; background: #0067b8; color: white; border: 1px solid white;
}
.placement-pin[aria-expanded="true"], .placement-pin:hover { background: #103b62; }
.placement-note {
  position: absolute; z-index: 3; bottom: var(--note-bottom, 4px); left: 50%; width: min(95%, 470px);
  transform: translateX(-50%); max-height: 36%; overflow: auto; padding: 12px 16px;
  background: white; border-top: 2px solid #0067b8; color: #15334a; font-size: 13px;
}
.placement-note p { margin: 5px 0 0; line-height: 1.5; }
.placement-note button { float: right; border: none; background: none; color: inherit; font-size: 18px; }
</style>
