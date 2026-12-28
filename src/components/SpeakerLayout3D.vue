<template>
  <section
    class="speaker-layout"
    :class="{ compact, embedded }"
    :aria-label="sceneDescription"
  >
    <header v-if="!embedded">
      <div>
        <span class="eyebrow">空间布局模型</span>
        <strong>{{ layoutData.label }}</strong>
        <p>{{ layoutData.description }}</p>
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

      <div v-if="renderError" class="fallback" role="img" :aria-label="sceneDescription">
        <span class="listener-dot">主听音位</span>
        <span
          v-for="speaker in layoutData.speakers"
          :key="speaker.id"
          class="fallback-speaker"
          :class="{
            active: effectiveActiveChannels.includes(speaker.id),
            inactive: inactiveChannelSet.has(speaker.id),
            inspected: inspectionChannel === speaker.id,
          }"
          :style="fallbackPosition(speaker.position)"
        >
          {{ speaker.shortLabel }}
        </span>
      </div>

      <button
        v-for="speaker in suggestedSpeakers"
        :key="speaker.id"
        type="button"
        class="placement-pin"
        :style="pinPositions[speaker.id] ?? fallbackPosition(speaker.position)"
        :aria-label="speaker.label + '摆位建议'"
        :aria-expanded="inspectionChannel === speaker.id"
        @click="selectInspection(speaker.id)"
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
        v-show="!embedded || activeSpeakers.length > 0 || inspectedSpeaker"
        class="active-callout"
        aria-live="polite"
      >
        <span>{{ activeTitle }}</span>
        <strong>{{ activeDescription }}</strong>
      </div>
    </div>

    <div v-if="!embedded" class="speaker-list">
      <button
        v-for="speaker in layoutData.speakers"
        :key="speaker.id"
        type="button"
        :class="{
          active: effectiveActiveChannels.includes(speaker.id),
          inactive: inactiveChannelSet.has(speaker.id),
          inspected: inspectionChannel === speaker.id,
        }"
        :aria-pressed="effectiveActiveChannels.includes(speaker.id)"
        :disabled="activeChannels.length > 0"
        @click="selectInspection(speaker.id)"
      >
        <span>{{ speaker.shortLabel }}</span>
        <strong>{{ speaker.label }}</strong>
        <small>{{ formatAngle(speaker) }}</small>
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
  createMeasurementMarkers,
  type MeasurementMarker,
} from '../models/measurementMarkers'

const props = withDefaults(defineProps<{
  layout: SpeakerLayoutId
  activeChannels?: SpeakerChannelId[]
  inactiveChannels?: SpeakerChannelId[]
  placementHints?: PlacementHint[]
  measurementMarkers?: MeasurementMarker[]
  compact?: boolean
  embedded?: boolean
  showAngles?: boolean
}>(), {
  activeChannels: () => [],
  inactiveChannels: () => [],
  placementHints: () => [],
  measurementMarkers: () => [],
  compact: false,
  embedded: false,
  showAngles: false,
})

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
}

interface LayoutTransition {
  startedAt: number
  duration: number
  stagger: number
}

const stage = ref<HTMLElement | null>(null)
const canvas = ref<HTMLCanvasElement | null>(null)
const renderError = ref(false)
const inspectionChannel = ref<SpeakerChannelId | null>(null)
const layoutData = computed(() => speakerLayouts[props.layout])
const suggestedSpeakers = computed(() => layoutData.value.speakers.filter(s =>
  props.placementHints.some(hint => hint.channel === s.id)))
const selectedHints = computed(() => props.placementHints.filter(h => h.channel === inspectionChannel.value))
function actionsFor(id: SpeakerChannelId) {
  return new Set(props.placementHints.filter(h => h.channel === id).map(h => h.action))
}
const pinPositions = ref<Record<string, { left: string, top: string }>>({})
function projectPins(view: THREE.Camera) {
  if (!suggestedSpeakers.value.length) return
  const positions: typeof pinPositions.value = {}
  for (const speaker of suggestedSpeakers.value) {
    const point = new THREE.Vector3(...speaker.position)
    point.y += 1.65
    point.project(view)
    positions[speaker.id] = {
      left: Math.max(8, Math.min(92, 50 + 50 * point.x)) + '%',
      top: Math.max(5, Math.min(90, 50 - 50 * point.y)) + '%',
    }
  }
  pinPositions.value = positions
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
const activeSpeakers = computed(() => layoutData.value.speakers.filter(
  (speaker) => effectiveActiveChannels.value.includes(speaker.id),
))
const inspectedSpeaker = computed(() => (
  layoutData.value.speakers.find((speaker) => speaker.id === inspectionChannel.value) ?? null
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
const sceneDescription = computed(() => (
  `${layoutData.value.label}三维布局。${activeDescription.value}。${layoutData.value.description}`
))

let renderer: THREE.WebGLRenderer | null = null
let scene: THREE.Scene | null = null
let camera: THREE.PerspectiveCamera | null = null
let controls: OrbitControls | null = null
let layoutRoot: THREE.Group | null = null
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
const visuals = new Map<SpeakerChannelId, SpeakerVisual>()
const pickTargets: THREE.Object3D[] = []
const raycaster = new THREE.Raycaster()
const pointer = new THREE.Vector2()
const HIGHLIGHT_PULSE_DURATION = 820
const LAYOUT_TRANSITION_DURATION = 560
const LAYOUT_TRANSITION_STAGGER = 54
const SPEAKER_ENTER_OFFSET = 0.11
const SPEAKER_ENTER_SCALE = 0.9

function applyInitialCameraPose() {
  if (!camera || !controls) return
  const surroundLayout = props.layout === '4.0' || props.layout === '5.1'
  camera.position.set(
    surroundLayout ? 7.6 : 6.8,
    surroundLayout ? 7.1 : 6.4,
    surroundLayout ? 8.7 : 7.8,
  )
  controls.target.set(0, 0.45, surroundLayout ? 0 : -0.2)
  controls.update()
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
    camera = new THREE.PerspectiveCamera(34, 1, 0.1, 50)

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
    initializeMeasurementLayer()
    rebuildLayout()
    resize()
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

  layoutRoot = new THREE.Group()
  scene.add(layoutRoot)
  addFloor(layoutRoot)
  listenerVisual = addListener(layoutRoot)
  angleGuides = createAngleGuides()
  angleGuides.visible = props.showAngles
  layoutRoot.add(angleGuides)
  layoutData.value.speakers.forEach((speaker, index) => addSpeaker(layoutRoot!, speaker, index))
  startLayoutTransition()
  updateVisualStates(false)
  syncMeasurementMarkers()
}

function addFloor(root: THREE.Group) {
  const floorMaterial = new THREE.MeshStandardMaterial({
    color: props.embedded ? 0xeaf3f6 : 0xe5eef2,
    metalness: 0.03,
    roughness: 0.9,
    transparent: true,
    opacity: props.embedded ? 0.52 : 0.94,
    depthWrite: false,
  })
  const floor = new THREE.Mesh(new THREE.CircleGeometry(4.65, 96), floorMaterial)
  floor.rotation.x = -Math.PI / 2
  floor.position.y = -0.04
  floor.receiveShadow = true
  floor.renderOrder = 0
  root.add(floor)

  const floorEdge = new THREE.Mesh(
    new THREE.RingGeometry(4.51, 4.54, 96),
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

  const grid = new THREE.GridHelper(8.4, 16, 0x87b4c1, 0xb5cbd3)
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
    layoutData.value.listenerPosition[0],
    -0.021,
    layoutData.value.listenerPosition[2],
  )
  listeningRing.renderOrder = 3
  root.add(listeningRing)
}

function addListener(root: THREE.Group) {
  const [x, , z] = layoutData.value.listenerPosition
  const listener = new THREE.Group()
  listener.position.set(x, 0, z)
  const body = new THREE.Group()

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
  }
}

function createAngleGuides() {
  const root = new THREE.Group()
  const [listenerX, , listenerZ] = layoutData.value.listenerPosition
  const listener = new THREE.Vector3(listenerX, 0.025, listenerZ)
  for (const speaker of layoutData.value.speakers) {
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

function addSpeaker(root: THREE.Group, speaker: SpeakerPlacement, order: number) {
  const group = new THREE.Group()
  group.position.set(...speaker.position)
  group.userData.channelId = speaker.id
  group.lookAt(
    layoutData.value.listenerPosition[0],
    0,
    layoutData.value.listenerPosition[2],
  )
  const model = new THREE.Group()
  group.add(model)

  const cabinetMaterials: THREE.MeshStandardMaterial[] = []
  const baffleMaterials: THREE.MeshStandardMaterial[] = []
  const coneMaterials: THREE.MeshStandardMaterial[] = []
  const trimMaterials: THREE.MeshStandardMaterial[] = []
  const dimensions = speaker.kind === 'center'
    ? { width: 1.12, height: 0.42, depth: 0.42 }
    : speaker.kind === 'subwoofer'
      ? { width: 0.82, height: 0.74, depth: 0.72 }
      : { width: 0.5, height: 1.2, depth: 0.45 }
  const bodyBottom = 0.06
  const bodyCenterY = bodyBottom + dimensions.height / 2
  const bodyTop = bodyBottom + dimensions.height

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
  halo.position.y = -0.018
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
  inspectRing.position.y = -0.016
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
  listenerVisual.body.position.y = -0.07 * (1 - presence)
  listenerVisual.body.scale.setScalar(0.92 + 0.08 * presence)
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
  const isInspected = inspectionChannel.value === id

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

  visual.halo.visible = isActive
  visual.beacon.visible = isActive
  visual.inspectRing.visible = isInspected
  const target = isInactive ? 0.32 : 1
  if (layoutTransition || reducedMotion) {
    visual.stateOpacity = target
    visual.opacityTransition = undefined
  } else if (target !== (visual.opacityTransition?.to ?? visual.stateOpacity)) {
    visual.opacityTransition = { from: visual.stateOpacity, to: target, start: now }
  }
  if (!isActive) {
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
  measurementLayer.update(
    props.measurementMarkers ?? [],
    layoutData.value.listenerPosition,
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
  if (!canvas.value || !camera || props.activeChannels.length) return
  const rect = canvas.value.getBoundingClientRect()
  pointer.x = ((event.clientX - rect.left) / rect.width) * 2 - 1
  pointer.y = -((event.clientY - rect.top) / rect.height) * 2 + 1
  raycaster.setFromCamera(pointer, camera)
  const match = raycaster.intersectObjects(pickTargets, true)[0]
  const channelId = match?.object.userData.channelId as SpeakerChannelId | undefined
  if (channelId) selectInspection(channelId)
}

function selectInspection(channelId: SpeakerChannelId) {
  if (props.activeChannels.length) return
  inspectionChannel.value = inspectionChannel.value === channelId ? null : channelId
  updateVisualStates()
}

function fallbackPosition(position: [number, number, number]) {
  return {
    left: `${50 + position[0] * 13}%`,
    top: `${48 + position[2] * 11}%`,
  }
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
    if (child instanceof THREE.Mesh || child instanceof THREE.Line || child instanceof THREE.LineSegments) {
      child.geometry?.dispose()
      const materials = Array.isArray(child.material) ? child.material : [child.material]
      materials.forEach((material) => material?.dispose())
    }
  })
}

watch(() => props.layout, () => rebuildLayout())
watch(
  () => `${props.activeChannels.join(',')}::${props.inactiveChannels.join(',')}`,
  () => {
    inspectionChannel.value = null
    updateVisualStates()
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

onMounted(initializeScene)
onUnmounted(() => {
  if (animationFrame) window.cancelAnimationFrame(animationFrame)
  animationFrame = 0
  frameRunning = false
  resizeObserver?.disconnect()
  controls?.removeEventListener('change', requestRender)
  controls?.dispose()
  measurementLayer?.dispose()
  if (measurementLayer?.group.parent) measurementLayer.group.parent.remove(measurementLayer.group)
  measurementLayer = null
  if (layoutRoot) disposeObject(layoutRoot)
  renderer?.dispose()
  woodTexture?.dispose()
  woodTexture = null
  contactShadowTexture?.dispose()
  contactShadowTexture = null
})
</script>

<style scoped>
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
.fallback-speaker { display: grid; place-items: center; width: 34px; height: 34px; border: 1px solid #b7ccd5; border-radius: 8px; background: rgba(255, 255, 255, .92); color: #1c4655; font-size: 9px; font-weight: 800; box-shadow: 0 4px 14px rgba(30, 73, 90, .12); transition: opacity .2s ease, border-color .2s ease, box-shadow .2s ease; }
.fallback-speaker.inactive { opacity: .36; filter: saturate(.55); }
.fallback-speaker.inspected:not(.active) { border-color: #4b9cb0; box-shadow: 0 0 0 2px rgba(75, 156, 176, .18), 0 4px 14px rgba(30, 73, 90, .12); }
.fallback-speaker.active { border-color: #1287a5; background: #1287a5; color: #fff; box-shadow: 0 5px 16px rgba(18, 135, 165, .28); }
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
  position: absolute; z-index: 3; bottom: 4px; left: 50%; width: min(95%, 470px);
  transform: translateX(-50%); max-height: 36%; overflow: auto; padding: 12px 16px;
  background: white; border-top: 2px solid #0067b8; color: #15334a; font-size: 13px;
}
.placement-note p { margin: 5px 0 0; line-height: 1.5; }
.placement-note button { float: right; border: none; background: none; color: inherit; font-size: 18px; }
</style>
