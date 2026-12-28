import * as THREE from 'three'

export type MeasurementMarkerStatus = 'pending' | 'current' | 'complete' | 'failed'

export type MeasurementMarker = {
  id: string
  index: number
  label: string
  offsetCm: [number, number, number]
  status: MeasurementMarkerStatus
  active?: boolean
  completed?: boolean
  failedChannels?: number
}

type MarkerEntry = {
  root: THREE.Group
  badge: THREE.Mesh<THREE.PlaneGeometry, THREE.MeshBasicMaterial>
  anchor: THREE.Mesh<THREE.PlaneGeometry, THREE.MeshBasicMaterial>
  stem: THREE.Line<THREE.BufferGeometry, THREE.LineBasicMaterial>
  texture: THREE.CanvasTexture
  canvas: HTMLCanvasElement
  signature: string
  marker: MeasurementMarker | null
}

const BADGE_CANVAS_SIZE = 192
const HORIZONTAL_EXAGGERATION = 2.8
const VERTICAL_EXAGGERATION = 5
const LISTENER_EAR_HEIGHT = 0.92
const BADGE_LIFT = 0.55
const HORIZONTAL_BADGE_PUSH = 0.16
const BADGE_SCREEN_SCALE = 0.035
const DIMMED_BADGE_OPACITY = 0.38
const DIMMED_ANCHOR_OPACITY = 0.24
const DIMMED_STEM_OPACITY = 0.2
const FOCUSED_BADGE_SCALE = 1.24
const DIMMED_BADGE_SCALE = 0.9

const STATUS_PALETTE: Record<MeasurementMarkerStatus, {
  fill: string
  border: string
  text: string
  anchor: number
}> = {
  pending: {
    fill: '#f7fafc',
    border: '#59727f',
    text: '#173240',
    anchor: 0x59727f,
  },
  current: {
    fill: '#0078d4',
    border: '#ffffff',
    text: '#ffffff',
    anchor: 0x36b6ff,
  },
  complete: {
    fill: '#eff9f1',
    border: '#107c10',
    text: '#0a5618',
    anchor: 0x107c10,
  },
  failed: {
    fill: '#fff3f1',
    border: '#c42b1c',
    text: '#981d14',
    anchor: 0xc42b1c,
  },
}

export function createMeasurementMarkers(): {
  group: THREE.Group
  update(points: MeasurementMarker[], listener: [number, number, number], measured?: boolean): void
  faceCamera(camera: THREE.Camera): void
  dispose(): void
} {
  const group = new THREE.Group()
  group.name = 'measurement-markers'

  const badgeGeometry = new THREE.PlaneGeometry(1, 1)
  const anchorGeometry = new THREE.PlaneGeometry(1, 1)
  const entries = new Map<string, MarkerEntry>()
  let disposed = false

  function update(
    points: MeasurementMarker[],
    listener: [number, number, number],
    measured = false,
  ) {
    if (disposed) return
    const seen = new Set<string>()
    const listenerX = listener[0]
    const listenerZ = listener[2]
    const earHeight = measured || listener[1] >= 0.7 ? listener[1] : LISTENER_EAR_HEIGHT

    for (const marker of points) {
      const key = `${marker.id || 'point'}:${marker.index}`
      seen.add(key)

      let entry = entries.get(key)
      if (!entry) {
        entry = createEntry(key)
        entries.set(key, entry)
      }

      entry.marker = marker
      applyMarkerState(entry, marker)

      const [offsetX, offsetY, offsetZ] = marker.offsetCm
      const anchor = new THREE.Vector3(
        listenerX + offsetX / 100 * (measured ? 1 : HORIZONTAL_EXAGGERATION),
        earHeight + offsetZ / 100 * (measured ? 1 : VERTICAL_EXAGGERATION),
        listenerZ - offsetY / 100 * (measured ? 1 : HORIZONTAL_EXAGGERATION),
      )

      const horizontalDelta = new THREE.Vector2(
        anchor.x - listenerX,
        anchor.z - listenerZ,
      )
      const horizontalDistance = horizontalDelta.length()
      const badge = anchor.clone()
      badge.y += BADGE_LIFT
      if (horizontalDistance > 0.001) {
        badge.x += horizontalDelta.x / horizontalDistance * HORIZONTAL_BADGE_PUSH
        badge.z += horizontalDelta.y / horizontalDistance * HORIZONTAL_BADGE_PUSH
      }

      entry.badge.position.copy(badge)
      entry.anchor.position.copy(anchor)
      const isOrigin = offsetX === 0 && offsetY === 0 && offsetZ === 0
      entry.anchor.visible = !isOrigin
      entry.stem.visible = !isOrigin
      entry.root.position.set(0, 0, 0)

      const stemPositions = entry.stem.geometry.getAttribute('position') as THREE.BufferAttribute
      stemPositions.setXYZ(0, anchor.x, anchor.y, anchor.z)
      stemPositions.setXYZ(1, badge.x, badge.y, badge.z)
      stemPositions.needsUpdate = true
      entry.stem.geometry.computeBoundingSphere()
    }

    for (const [key, entry] of entries) {
      if (seen.has(key)) continue
      disposeEntry(entry)
      entries.delete(key)
    }
  }

  function createEntry(key: string): MarkerEntry {
    const root = new THREE.Group()
    root.name = `measurement-marker-${key}`

    const canvas = document.createElement('canvas')
    canvas.width = BADGE_CANVAS_SIZE
    canvas.height = BADGE_CANVAS_SIZE
    const texture = new THREE.CanvasTexture(canvas)
    texture.colorSpace = THREE.SRGBColorSpace
    texture.minFilter = THREE.LinearFilter
    texture.magFilter = THREE.LinearFilter
    texture.generateMipmaps = false

    const badgeMaterial = new THREE.MeshBasicMaterial({
      map: texture,
      transparent: true,
      opacity: DIMMED_BADGE_OPACITY,
      depthTest: false,
      depthWrite: false,
      toneMapped: false,
      side: THREE.DoubleSide,
    })
    const badge = new THREE.Mesh(badgeGeometry, badgeMaterial)
    badge.renderOrder = 41
    badge.frustumCulled = false
    root.add(badge)

    const anchorMaterial = new THREE.MeshBasicMaterial({
      color: STATUS_PALETTE.pending.anchor,
      transparent: true,
      opacity: DIMMED_ANCHOR_OPACITY,
      depthTest: false,
      depthWrite: false,
      toneMapped: false,
      side: THREE.DoubleSide,
    })
    const anchor = new THREE.Mesh(anchorGeometry, anchorMaterial)
    anchor.renderOrder = 37
    anchor.frustumCulled = false
    root.add(anchor)

    const stemGeometry = new THREE.BufferGeometry().setFromPoints([
      new THREE.Vector3(),
      new THREE.Vector3(),
    ])
    const stemMaterial = new THREE.LineBasicMaterial({
      color: STATUS_PALETTE.pending.anchor,
      transparent: true,
      opacity: DIMMED_STEM_OPACITY,
      depthTest: false,
      depthWrite: false,
      toneMapped: false,
    })
    const stem = new THREE.Line(stemGeometry, stemMaterial)
    stem.renderOrder = 36
    stem.frustumCulled = false
    root.add(stem)

    group.add(root)

    return {
      root,
      badge,
      anchor,
      stem,
      texture,
      canvas,
      signature: '',
      marker: null,
    }
  }

  function applyMarkerState(entry: MarkerEntry, marker: MeasurementMarker) {
    const focused = marker.active === true || marker.status === 'current'
    const palette = STATUS_PALETTE[marker.status] ?? STATUS_PALETTE.pending
    const signature = [
      marker.index,
      marker.label,
      marker.status,
      focused ? 1 : 0,
      marker.completed ? 1 : 0,
      marker.failedChannels ?? 0,
    ].join('|')

    entry.badge.renderOrder = focused ? 43 : marker.status === 'failed' ? 42 : 41
    entry.badge.material.opacity = focused ? 1 : DIMMED_BADGE_OPACITY
    entry.anchor.material.color.setHex(palette.anchor)
    entry.anchor.material.opacity = focused ? 0.95 : DIMMED_ANCHOR_OPACITY
    entry.anchor.renderOrder = focused ? 38 : 37
    entry.stem.material.color.setHex(palette.anchor)
    entry.stem.material.opacity = focused ? 0.9 : DIMMED_STEM_OPACITY
    entry.stem.renderOrder = focused ? 37 : 36
    entry.badge.name = `测量点 ${marker.index} ${marker.label}`.trim()

    if (entry.signature === signature) return
    entry.signature = signature
    drawBadge(entry.canvas, marker, focused)
    entry.texture.needsUpdate = true
  }

  function faceCamera(camera: THREE.Camera) {
    if (disposed) return
    entries.forEach((entry) => {
      const focused = entry.marker?.active === true || entry.marker?.status === 'current'
      const distance = camera.position.distanceTo(entry.badge.position)
      const zoom = camera instanceof THREE.PerspectiveCamera
        ? Math.max(0.45, camera.zoom)
        : 1
      const size = THREE.MathUtils.clamp(
        distance * BADGE_SCREEN_SCALE / zoom,
        0.28,
        0.55,
      ) * (focused ? FOCUSED_BADGE_SCALE : DIMMED_BADGE_SCALE)

      entry.badge.quaternion.copy(camera.quaternion)
      entry.badge.scale.set(size, size, 1)
      entry.anchor.quaternion.copy(camera.quaternion)
      entry.anchor.scale.setScalar(size * (focused ? 0.24 : 0.16))
    })
  }

  function disposeEntry(entry: MarkerEntry) {
    entry.root.removeFromParent()
    entry.badge.material.dispose()
    entry.texture.dispose()
    entry.anchor.material.dispose()
    entry.stem.material.dispose()
    entry.stem.geometry.dispose()
  }

  function dispose() {
    if (disposed) return
    disposed = true
    entries.forEach(disposeEntry)
    entries.clear()
    badgeGeometry.dispose()
    anchorGeometry.dispose()
    group.clear()
  }

  return { group, update, faceCamera, dispose }
}

function drawBadge(
  canvas: HTMLCanvasElement,
  marker: MeasurementMarker,
  focused: boolean,
) {
  const context = canvas.getContext('2d')
  if (!context) return
  const size = canvas.width
  const palette = STATUS_PALETTE[marker.status] ?? STATUS_PALETTE.pending
  const failedChannels = marker.failedChannels ?? 0
  const completed = marker.completed === true || marker.status === 'complete'

  context.clearRect(0, 0, size, size)
  context.save()

  const inset = 14
  const radius = focused ? 18 : 14
  context.shadowColor = focused ? 'rgba(0, 120, 212, .72)' : 'rgba(3, 17, 27, .45)'
  context.shadowBlur = focused ? 24 : 14
  context.shadowOffsetY = focused ? 0 : 5
  roundedRect(context, inset, inset, size - inset * 2, size - inset * 2, radius)
  context.fillStyle = palette.fill
  context.fill()
  context.restore()

  if (focused) {
    roundedRect(context, 8, 8, size - 16, size - 16, radius + 7)
    context.lineWidth = 7
    context.strokeStyle = 'rgba(255, 255, 255, .96)'
    context.stroke()
  }

  roundedRect(context, inset, inset, size - inset * 2, size - inset * 2, radius)
  context.lineWidth = focused ? 13 : 8
  context.strokeStyle = palette.border
  context.stroke()

  if (failedChannels > 0) {
    drawStatusDisc(context, size, '#c42b1c')
    context.strokeStyle = '#ffffff'
    context.lineWidth = 6
    context.lineCap = 'round'
    context.beginPath()
    context.moveTo(size - 46, 35)
    context.lineTo(size - 46, 52)
    context.stroke()
    context.beginPath()
    context.arc(size - 46, 64, 3.6, 0, Math.PI * 2)
    context.fillStyle = '#ffffff'
    context.fill()
  } else if (completed) {
    drawStatusDisc(context, size, marker.status === 'current' ? '#064f8f' : '#107c10')
    context.strokeStyle = '#ffffff'
    context.lineWidth = 5.5
    context.lineCap = 'round'
    context.lineJoin = 'round'
    context.beginPath()
    context.moveTo(size - 57, 45)
    context.lineTo(size - 48, 54)
    context.lineTo(size - 34, 37)
    context.stroke()
  }

  const digits = String(marker.index).length
  const fontSize = digits === 1 ? 88 : digits === 2 ? 70 : 54
  context.fillStyle = palette.text
  context.font = `700 ${fontSize}px "Segoe UI", "Microsoft YaHei UI", system-ui, sans-serif`
  context.textAlign = 'center'
  context.textBaseline = 'middle'
  context.fillText(String(marker.index), size / 2, size / 2 + (digits === 1 ? 5 : 4))
}

function drawStatusDisc(
  context: CanvasRenderingContext2D,
  size: number,
  color: string,
) {
  context.beginPath()
  context.arc(size - 43, 48, 22, 0, Math.PI * 2)
  context.fillStyle = color
  context.fill()
  context.lineWidth = 4
  context.strokeStyle = '#ffffff'
  context.stroke()
}

function roundedRect(
  context: CanvasRenderingContext2D,
  x: number,
  y: number,
  width: number,
  height: number,
  radius: number,
) {
  const r = Math.min(radius, width / 2, height / 2)
  context.beginPath()
  context.moveTo(x + r, y)
  context.lineTo(x + width - r, y)
  context.arcTo(x + width, y, x + width, y + r, r)
  context.lineTo(x + width, y + height - r)
  context.arcTo(x + width, y + height, x + width - r, y + height, r)
  context.lineTo(x + r, y + height)
  context.arcTo(x, y + height, x, y + height - r, r)
  context.lineTo(x, y + r)
  context.arcTo(x, y, x + r, y, r)
  context.closePath()
}
