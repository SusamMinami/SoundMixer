<template>
  <section
    class="speaker-layout"
    :class="{ compact }"
    :aria-label="sceneDescription"
  >
    <header>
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
        @pointerdown="inspectSpeaker"
      ></canvas>

      <div v-if="renderError" class="fallback" role="img" :aria-label="sceneDescription">
        <span class="listener-dot">主听音位</span>
        <span
          v-for="speaker in layoutData.speakers"
          :key="speaker.id"
          class="fallback-speaker"
          :class="{ active: effectiveActiveChannels.includes(speaker.id) }"
          :style="fallbackPosition(speaker.position)"
        >
          {{ speaker.shortLabel }}
        </span>
      </div>

      <div class="active-callout" aria-live="polite">
        <span>{{ activeTitle }}</span>
        <strong>{{ activeDescription }}</strong>
      </div>
    </div>

    <div class="speaker-list">
      <button
        v-for="speaker in layoutData.speakers"
        :key="speaker.id"
        type="button"
        :class="{ active: effectiveActiveChannels.includes(speaker.id) }"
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
import * as THREE from 'three'
import { OrbitControls } from 'three/examples/jsm/controls/OrbitControls.js'
import {
  speakerLayouts,
  type SpeakerChannelId,
  type SpeakerLayoutId,
  type SpeakerPlacement,
} from '../models/speakerLayouts'

const props = withDefaults(defineProps<{
  layout: SpeakerLayoutId
  activeChannels?: SpeakerChannelId[]
  compact?: boolean
  showAngles?: boolean
}>(), {
  activeChannels: () => [],
  compact: false,
  showAngles: false,
})

interface SpeakerVisual {
  group: THREE.Group
  cabinetMaterials: THREE.MeshStandardMaterial[]
  coneMaterials: THREE.MeshStandardMaterial[]
  halo: THREE.Mesh<THREE.RingGeometry, THREE.MeshBasicMaterial>
  beacon: THREE.Mesh<THREE.RingGeometry, THREE.MeshBasicMaterial>
}

const stage = ref<HTMLElement | null>(null)
const canvas = ref<HTMLCanvasElement | null>(null)
const renderError = ref(false)
const inspectionChannel = ref<SpeakerChannelId | null>(null)
const layoutData = computed(() => speakerLayouts[props.layout])
const effectiveActiveChannels = computed<SpeakerChannelId[]>(() => (
  props.activeChannels.length
    ? props.activeChannels
    : inspectionChannel.value
      ? [inspectionChannel.value]
      : []
))
const activeSpeakers = computed(() => layoutData.value.speakers.filter(
  (speaker) => effectiveActiveChannels.value.includes(speaker.id),
))
const activeTitle = computed(() => (
  props.activeChannels.length ? '当前测试' : '模型检查'
))
const activeDescription = computed(() => {
  if (!activeSpeakers.value.length) return '等待开始测试'
  return activeSpeakers.value.map((speaker) => speaker.label).join(' + ')
})
const sceneDescription = computed(() => (
  `${layoutData.value.label}三维布局。${activeDescription.value}。${layoutData.value.description}`
))

let renderer: THREE.WebGLRenderer | null = null
let scene: THREE.Scene | null = null
let camera: THREE.PerspectiveCamera | null = null
let controls: OrbitControls | null = null
let layoutRoot: THREE.Group | null = null
let resizeObserver: ResizeObserver | null = null
let animationFrame = 0
let reducedMotion = false
let startedAt = 0
const visuals = new Map<SpeakerChannelId, SpeakerVisual>()
const pickTargets: THREE.Object3D[] = []
const raycaster = new THREE.Raycaster()
const pointer = new THREE.Vector2()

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
    renderer.toneMappingExposure = 1.3

    scene = new THREE.Scene()
    scene.fog = new THREE.Fog(0x0a1b2a, 9, 17)
    camera = new THREE.PerspectiveCamera(34, 1, 0.1, 50)
    camera.position.set(6.8, 6.4, 7.8)

    controls = new OrbitControls(camera, canvas.value)
    controls.enableDamping = true
    controls.dampingFactor = 0.07
    controls.enablePan = false
    controls.minDistance = 6.4
    controls.maxDistance = 13
    controls.maxPolarAngle = Math.PI * 0.47
    controls.target.set(0, 0.45, 0)

    scene.add(new THREE.HemisphereLight(0xdaf6ff, 0x173448, 3))
    const keyLight = new THREE.DirectionalLight(0xffffff, 3.7)
    keyLight.position.set(3.5, 7, 4)
    scene.add(keyLight)
    const rimLight = new THREE.PointLight(0x2dd4ff, 21, 13)
    rimLight.position.set(-4, 2.8, -2)
    scene.add(rimLight)
    const fillLight = new THREE.PointLight(0xb5edff, 12, 12)
    fillLight.position.set(4, 3.2, 3)
    scene.add(fillLight)

    reducedMotion = window.matchMedia('(prefers-reduced-motion: reduce)').matches
    resizeObserver = new ResizeObserver(resize)
    resizeObserver.observe(stage.value)
    rebuildLayout()
    resize()
    startedAt = window.performance.now()
    animate()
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

  layoutRoot = new THREE.Group()
  scene.add(layoutRoot)
  addFloor(layoutRoot)
  addListener(layoutRoot)
  if (props.showAngles) addAngleGuides(layoutRoot)
  layoutData.value.speakers.forEach((speaker) => addSpeaker(layoutRoot!, speaker))
  updateVisualStates()

  if (camera && controls) {
    const surroundLayout = props.layout === '4.0' || props.layout === '5.1'
    camera.position.set(
      surroundLayout ? 7.6 : 6.8,
      surroundLayout ? 7.1 : 6.4,
      surroundLayout ? 8.7 : 7.8,
    )
    controls.target.set(0, 0.45, surroundLayout ? 0 : -0.2)
    controls.update()
  }
}

function addFloor(root: THREE.Group) {
  const floor = new THREE.Mesh(
    new THREE.CircleGeometry(4.65, 96),
    new THREE.MeshStandardMaterial({
      color: 0x123047,
      metalness: 0.16,
      roughness: 0.76,
      transparent: true,
      opacity: 0.96,
    }),
  )
  floor.rotation.x = -Math.PI / 2
  floor.position.y = -0.018
  root.add(floor)

  const grid = new THREE.GridHelper(8.4, 16, 0x1a6681, 0x12354a)
  const materials = Array.isArray(grid.material) ? grid.material : [grid.material]
  materials.forEach((material) => {
    material.transparent = true
    material.opacity = 0.46
  })
  root.add(grid)

  const listeningRing = new THREE.Mesh(
    new THREE.RingGeometry(0.35, 0.39, 64),
    new THREE.MeshBasicMaterial({
      color: 0x2dd4ff,
      transparent: true,
      opacity: 0.58,
      side: THREE.DoubleSide,
    }),
  )
  listeningRing.rotation.x = -Math.PI / 2
  listeningRing.position.set(
    layoutData.value.listenerPosition[0],
    0.012,
    layoutData.value.listenerPosition[2],
  )
  root.add(listeningRing)
}

function addListener(root: THREE.Group) {
  const [x, , z] = layoutData.value.listenerPosition
  const listener = new THREE.Group()
  listener.position.set(x, 0, z)

  const bodyMaterial = new THREE.MeshStandardMaterial({
    color: 0x7ddcf5,
    emissive: 0x0b4660,
    emissiveIntensity: 0.45,
    roughness: 0.5,
  })
  const torso = new THREE.Mesh(new THREE.CapsuleGeometry(0.18, 0.45, 6, 12), bodyMaterial)
  torso.position.y = 0.44
  const head = new THREE.Mesh(new THREE.SphereGeometry(0.16, 20, 16), bodyMaterial)
  head.position.y = 0.92
  listener.add(torso, head)
  root.add(listener)
}

function addAngleGuides(root: THREE.Group) {
  const [listenerX, , listenerZ] = layoutData.value.listenerPosition
  const listener = new THREE.Vector3(listenerX, 0.025, listenerZ)
  for (const speaker of layoutData.value.speakers) {
    if (speaker.id === 'subwoofer') continue
    const target = new THREE.Vector3(speaker.position[0], 0.025, speaker.position[2])
    const geometry = new THREE.BufferGeometry().setFromPoints([listener, target])
    const material = new THREE.LineDashedMaterial({
      color: 0x2dd4ff,
      dashSize: 0.13,
      gapSize: 0.09,
      transparent: true,
      opacity: 0.46,
    })
    const line = new THREE.Line(geometry, material)
    line.computeLineDistances()
    root.add(line)
  }
}

function addSpeaker(root: THREE.Group, speaker: SpeakerPlacement) {
  const group = new THREE.Group()
  group.position.set(...speaker.position)
  group.userData.channelId = speaker.id
  group.lookAt(
    layoutData.value.listenerPosition[0],
    0.48,
    layoutData.value.listenerPosition[2],
  )

  const cabinetMaterials: THREE.MeshStandardMaterial[] = []
  const coneMaterials: THREE.MeshStandardMaterial[] = []
  const dimensions = speaker.kind === 'center'
    ? { width: 1.06, height: 0.4, depth: 0.4 }
    : speaker.kind === 'subwoofer'
      ? { width: 0.76, height: 0.72, depth: 0.68 }
      : { width: 0.48, height: 1.18, depth: 0.43 }
  const cabinetMaterial = new THREE.MeshStandardMaterial({
    color: 0x3d566a,
    emissive: 0x102536,
    emissiveIntensity: 0.28,
    metalness: 0.28,
    roughness: 0.42,
  })
  cabinetMaterials.push(cabinetMaterial)
  const cabinet = new THREE.Mesh(
    new THREE.BoxGeometry(dimensions.width, dimensions.height, dimensions.depth),
    cabinetMaterial,
  )
  cabinet.position.y = dimensions.height / 2
  cabinet.userData.channelId = speaker.id
  group.add(cabinet)
  pickTargets.push(cabinet)

  const edge = new THREE.LineSegments(
    new THREE.EdgesGeometry(cabinet.geometry),
    new THREE.LineBasicMaterial({
      color: 0xa1b7c7,
      transparent: true,
      opacity: 0.7,
    }),
  )
  edge.position.copy(cabinet.position)
  group.add(edge)

  const coneLayout = speaker.kind === 'center'
    ? [
        { x: -0.28, y: 0.2, radius: 0.12 },
        { x: 0, y: 0.2, radius: 0.07 },
        { x: 0.28, y: 0.2, radius: 0.12 },
      ]
    : speaker.kind === 'subwoofer'
      ? [{ x: 0, y: 0.36, radius: 0.25 }]
      : [
          { x: 0, y: 0.82, radius: 0.09 },
          { x: 0, y: 0.48, radius: 0.17 },
        ]
  for (const cone of coneLayout) {
    const coneMaterial = new THREE.MeshStandardMaterial({
      color: 0xc2d3df,
      emissive: 0x102536,
      emissiveIntensity: 0.28,
      metalness: 0.55,
      roughness: 0.32,
    })
    coneMaterials.push(coneMaterial)
    const driver = new THREE.Mesh(
      new THREE.CylinderGeometry(cone.radius, cone.radius * 0.78, 0.05, 32),
      coneMaterial,
    )
    driver.rotation.x = Math.PI / 2
    driver.position.set(cone.x, cone.y, dimensions.depth / 2 + 0.025)
    driver.userData.channelId = speaker.id
    group.add(driver)
    pickTargets.push(driver)
  }

  const halo = new THREE.Mesh(
    new THREE.RingGeometry(0.38, 0.47, 48),
    new THREE.MeshBasicMaterial({
      color: 0x2dd4ff,
      transparent: true,
      opacity: 0.8,
      side: THREE.DoubleSide,
    }),
  )
  halo.rotation.x = -Math.PI / 2
  halo.position.y = 0.018
  halo.visible = false
  group.add(halo)

  const beacon = new THREE.Mesh(
    new THREE.RingGeometry(0.12, 0.2, 48),
    new THREE.MeshBasicMaterial({
      color: 0x6ee7ff,
      transparent: true,
      opacity: 0.98,
      side: THREE.DoubleSide,
      depthTest: false,
      depthWrite: false,
    }),
  )
  beacon.position.y = dimensions.height + 0.28
  beacon.renderOrder = 20
  beacon.visible = false
  group.add(beacon)

  root.add(group)
  visuals.set(speaker.id, {
    group,
    cabinetMaterials,
    coneMaterials,
    halo,
    beacon,
  })
}

function updateVisualStates() {
  const active = new Set(effectiveActiveChannels.value)
  visuals.forEach((visual, id) => {
    const isActive = active.has(id)
    visual.cabinetMaterials.forEach((material) => {
      material.color.setHex(isActive ? 0x12b7df : 0x3d566a)
      material.emissive.setHex(isActive ? 0x0aaed4 : 0x102536)
      material.emissiveIntensity = isActive ? 1.35 : 0.28
    })
    visual.coneMaterials.forEach((material) => {
      material.color.setHex(isActive ? 0xffffff : 0xc2d3df)
      material.emissive.setHex(isActive ? 0x6ee7ff : 0x102536)
      material.emissiveIntensity = isActive ? 1.75 : 0.28
    })
    visual.halo.visible = isActive
    visual.beacon.visible = isActive
  })
}

function resize() {
  if (!renderer || !camera || !stage.value) return
  const width = Math.max(1, stage.value.clientWidth)
  const height = Math.max(1, stage.value.clientHeight)
  renderer.setSize(width, height, false)
  camera.aspect = width / height
  camera.updateProjectionMatrix()
}

function animate(now = window.performance.now()) {
  if (!renderer || !scene || !camera) return
  animationFrame = window.requestAnimationFrame(animate)
  controls?.update()
  if (!reducedMotion) {
    const pulse = 1 + Math.sin((now - startedAt) / 260) * 0.09
    visuals.forEach((visual) => {
      if (visual.halo.visible) visual.halo.scale.setScalar(pulse)
      if (visual.beacon.visible) visual.beacon.scale.setScalar(pulse)
    })
  }
  visuals.forEach((visual) => {
    if (visual.beacon.visible) visual.beacon.lookAt(camera!.position)
  })
  renderer.render(scene, camera)
}

function inspectSpeaker(event: PointerEvent) {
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

watch(() => props.layout, rebuildLayout)
watch(
  () => props.activeChannels.join(','),
  () => {
    inspectionChannel.value = null
    updateVisualStates()
  },
)
watch(() => props.showAngles, rebuildLayout)

onMounted(initializeScene)
onUnmounted(() => {
  if (animationFrame) window.cancelAnimationFrame(animationFrame)
  resizeObserver?.disconnect()
  controls?.dispose()
  if (layoutRoot) disposeObject(layoutRoot)
  renderer?.dispose()
})
</script>

<style scoped>
.speaker-layout {
  overflow: hidden;
  border: 1px solid #17364a;
  border-radius: 18px;
  background: #07111d;
  color: #e9f7fb;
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
header strong { margin-top: 4px; color: #f5fbfd; font-size: 15px; }
header p { margin: 4px 0 0; color: #a9c1ce; font-size: 11px; line-height: 1.45; }
.eyebrow { color: #47d7ff; font-size: 9px; font-weight: 700; letter-spacing: .8px; text-transform: uppercase; }
.view-hint { padding: 5px 8px; border: 1px solid #24516a; border-radius: 999px; color: #b8d4df; font-size: 9px; white-space: nowrap; }
.stage { position: relative; height: 310px; background: radial-gradient(circle at 50% 38%, #24516a 0, #102b3d 50%, #091725 84%); }
canvas { display: block; width: 100%; height: 100%; cursor: grab; touch-action: none; }
canvas:active { cursor: grabbing; }
.active-callout {
  position: absolute;
  right: 14px;
  bottom: 13px;
  min-width: 138px;
  padding: 9px 11px;
  border: 1px solid rgba(71, 215, 255, .34);
  border-radius: 10px;
  background: rgba(5, 18, 29, .82);
  box-shadow: 0 10px 28px rgba(0, 0, 0, .24);
  backdrop-filter: blur(10px);
  pointer-events: none;
}
.active-callout span, .active-callout strong { display: block; }
.active-callout span { color: #76dfff; font-size: 8px; font-weight: 700; letter-spacing: .65px; text-transform: uppercase; }
.active-callout strong { margin-top: 4px; color: #f4fbfd; font-size: 11px; }
.speaker-list { display: grid; grid-template-columns: repeat(auto-fit, minmax(110px, 1fr)); gap: 1px; border-top: 1px solid #17364a; background: #17364a; }
.speaker-list button {
  min-width: 0;
  padding: 10px 11px;
  border: 0;
  background: #0a1825;
  color: #b8d4df;
  text-align: left;
  cursor: pointer;
  transition: background-color .2s ease, color .2s ease;
}
.speaker-list button:hover:not(:disabled) { background: #102b3d; }
.speaker-list button:focus-visible { outline: 2px solid #47d7ff; outline-offset: -3px; }
.speaker-list button:disabled { cursor: default; opacity: 1; }
.speaker-list button.active { background: #12506a; color: #fff; box-shadow: inset 3px 0 0 #6ee7ff; }
.speaker-list button span { float: left; display: grid; place-items: center; width: 23px; height: 23px; margin-right: 8px; border-radius: 7px; background: #18384a; color: #8ae8ff; font-size: 9px; font-weight: 800; }
.speaker-list button.active span { background: #2dd4ff; color: #05202b; box-shadow: 0 0 18px rgba(45, 212, 255, .45); }
.speaker-list strong, .speaker-list small { display: block; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.speaker-list strong { color: inherit; font-size: 10px; }
.speaker-list small { margin-top: 2px; color: #7f9caa; font-size: 8px; }
.fallback { position: absolute; inset: 0; }
.listener-dot, .fallback-speaker { position: absolute; transform: translate(-50%, -50%); }
.listener-dot { left: 50%; top: 68%; color: #8ae8ff; font-size: 9px; }
.fallback-speaker { display: grid; place-items: center; width: 34px; height: 34px; border: 1px solid #476678; border-radius: 8px; background: #263747; color: #fff; font-size: 9px; font-weight: 800; }
.fallback-speaker.active { border-color: #2dd4ff; background: #0d8fb8; box-shadow: 0 0 20px rgba(45, 212, 255, .45); }
.compact header { padding: 12px 14px 8px; }
.compact .stage { height: 210px; }
.compact .speaker-list button { padding: 8px; }
.compact .speaker-list small { display: none; }
@media (max-width: 640px) {
  .stage { height: 250px; }
  .view-hint { display: none; }
  .speaker-list { grid-template-columns: repeat(2, 1fr); }
}
@media (prefers-reduced-motion: reduce) {
  .speaker-list button { transition: none; }
}
</style>
