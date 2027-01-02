<template>
  <section
    class="speaker-layout"
    :class="{
      compact,
      embedded,
      'placement-mode': placementMode,
      'placement-result-mode': placementResultMode,
      'placement-result-passed': placementPassed,
      'placement-result-warning': placementResultMode && !placementPassed,
    }"
    :aria-label="sceneDescription"
  >
    <header v-if="!embedded">
      <div>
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
        v-if="embedded && !renderError && !placementResultMode"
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
          data-overlay-kind="hotspot"
          :data-overlay-id="speaker.id"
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
          data-overlay-kind="verification-bubble"
          :data-overlay-id="selectedVerificationSpeaker.id"
        >
          <span>{{ verificationDisplayName(selectedVerificationSpeaker) }}</span>
        </div>
        <span
          v-for="speaker in verifiedVerificationSpeakers"
          :key="speaker.id"
          class="verification-check"
          data-overlay-kind="verification-check"
          :data-overlay-id="speaker.id"
        >
          <svg viewBox="0 0 20 20" aria-hidden="true">
            <path d="m5.2 10.4 3.1 3.1 6.5-7" />
          </svg>
        </span>
      </div>

      <div
        v-if="placementResultMode && !renderError && placementLabelSpeakers.length"
        class="placement-result-markers"
        role="group"
        aria-label="音箱摆位结果"
      >
        <button
          v-for="speaker in placementLabelSpeakers"
          :key="speaker.id"
          type="button"
          class="placement-result-marker"
          :class="{
            'has-bubble': inspectionChannel !== speaker.id && !!placementBubbleFor(speaker.id),
            'tone-balance': placementBubbleFor(speaker.id)?.tone === 'balance',
            'tone-placement': placementBubbleFor(speaker.id)?.tone === 'placement',
            expanded: inspectionChannel === speaker.id,
          }"
          data-overlay-kind="placement-marker"
          :data-overlay-id="speaker.id"
          :aria-expanded="inspectionChannel === speaker.id"
          :aria-label="
            placementBubbleFor(speaker.id)?.ariaLabel
              ?? `${placementDisplayName(speaker)}，查看摆位结果详情`
          "
          @click="togglePlacementResultInspection(speaker.id)"
        >
          <span v-if="inspectionChannel === speaker.id" class="placement-marker-label">{{ placementDisplayName(speaker) }}</span>
          <template v-else-if="placementBubbleFor(speaker.id)">
            <span class="placement-marker-caption">{{ placementDisplayName(speaker) }}</span>
            <span class="placement-marker-action">
              <span>{{ placementBubbleFor(speaker.id)?.action }}</span>
              <svg viewBox="0 0 16 16" aria-hidden="true">
                <path d="m6 3.5 4.5 4.5L6 12.5" />
              </svg>
            </span>
          </template>
          <span v-else class="placement-marker-passed">
            <span class="placement-marker-check" aria-hidden="true">
              <svg viewBox="0 0 20 20">
                <circle cx="10" cy="10" r="9" />
                <path d="m5.4 10.2 3.1 3.2 6.1-6.8" />
              </svg>
            </span>
            <span class="placement-marker-label">{{ placementDisplayName(speaker) }}</span>
          </span>
        </button>
      </div>

      <div
        v-else-if="placementMode && !renderError && placementLabelSpeakers.length"
        class="placement-labels"
        aria-hidden="true"
      >
        <span
          v-for="speaker in placementLabelSpeakers"
          :key="speaker.id"
          class="placement-label"
          :class="{
            active: effectiveActiveChannels.includes(speaker.id),
            subdued: effectiveActiveChannels.length > 0 && !effectiveActiveChannels.includes(speaker.id),
          }"
          data-overlay-kind="placement-label"
          :data-overlay-id="speaker.id"
        >
          {{ placementDisplayName(speaker) }}
        </span>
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
        data-overlay-kind="readout"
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
            'placement-hero': placementMode && isPlacementHeroChannel(speaker.id),
            'placement-muted': placementMode
              && !isPlacementHeroChannel(speaker.id)
              && !effectiveActiveChannels.includes(speaker.id),
            'placement-tone-passed': placementToneFor(speaker.id) === 'passed',
            'placement-tone-balance': placementToneFor(speaker.id) === 'balance',
            'placement-tone-placement': placementToneFor(speaker.id) === 'placement',
          }"
          :style="fallbackSpeakerPosition(speaker)"
          :disabled="!canActivateSpeaker"
          :aria-label="speakerAccessibleLabel(speaker)"
          @click="activateSpeaker(speaker.id)"
        >
          <template v-if="placementResultMode && isPlacementHeroChannel(speaker.id)">
            <span
              v-if="placementBubbleFor(speaker.id)"
              class="fallback-result-bubble"
              :class="`tone-${placementBubbleFor(speaker.id)?.tone}`"
            >
              <span>{{ placementDisplayName(speaker) }}</span>
              <strong>{{ placementBubbleFor(speaker.id)?.action }}</strong>
            </span>
            <span v-else class="fallback-placement-name">
              <span class="placement-marker-check" aria-hidden="true">
                <svg viewBox="0 0 20 20">
                  <circle cx="10" cy="10" r="9" />
                  <path d="m5.4 10.2 3.1 3.2 6.1-6.8" />
                </svg>
              </span>
              <span class="fallback-passed-label">{{ placementDisplayName(speaker) }}</span>
            </span>
          </template>
          <template v-else>
            {{ placementMode && isPlacementHeroChannel(speaker.id) ? placementDisplayName(speaker) : speaker.shortLabel }}
          </template>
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

      <template v-if="!placementResultMode">
        <button
          v-for="speaker in suggestedSpeakers"
          :key="speaker.id"
          type="button"
          class="placement-pin"
          data-overlay-kind="pin"
          :data-overlay-id="speaker.id"
          :style="renderError ? fallbackPosition(speaker.position) : undefined"
          :aria-label="speaker.label + '摆位建议'"
          :aria-expanded="inspectionChannel === speaker.id"
          @click="selectInspection(speaker.id, true)"
        >
          <svg v-for="action in actionsFor(speaker.id)" :key="action" width="18" height="18"
            viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"
            stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <path v-if="action === 'rotate'" d="M20 10a8 8 0 1 0-1 7M20 4v6h-6"/>
            <path v-else d="M2 12h20M7 7l-5 5 5 5M17 7l5 5-5 5"/>
          </svg>
        </button>
        <aside v-if="inspectedSpeaker && selectedHints.length" class="placement-note" aria-live="polite">
          <button
            type="button"
            class="placement-note-close"
            aria-label="关闭摆位建议"
            @click="selectInspection(inspectedSpeaker.id)"
          >
            <svg viewBox="0 0 24 24" aria-hidden="true">
              <path d="M6 6l12 12M18 6 6 18" />
            </svg>
          </button>
          <strong>{{ inspectedSpeaker.label }} · 摆位建议</strong>
          <p v-for="item in selectedHints" :key="item.text">{{ item.text }}</p>
        </aside>
      </template>

      <aside
        v-if="placementResultMode && selectedPlacementDetail"
        ref="placementDetailElement"
        class="placement-result-detail"
        :class="`tone-${selectedPlacementDetail.tone}`"
        :style="placementDetailPosition"
        aria-live="polite"
        role="dialog"
        :aria-label="`${selectedPlacementDetail.title}测量结果与调整建议`"
      >
        <button
          type="button"
          class="placement-result-detail-close"
          aria-label="关闭详细建议"
          @click="closePlacementResultDetail"
        >
          <svg viewBox="0 0 20 20" aria-hidden="true">
            <path d="m5 5 10 10M15 5 5 15" />
          </svg>
        </button>
        <div class="placement-result-detail-heading">
          <span class="placement-detail-cabinet" aria-hidden="true">
            <svg viewBox="0 0 24 24" focusable="false">
              <rect x="5" y="2.5" width="14" height="19" rx="3" />
              <circle cx="12" cy="8" r="2.2" />
              <circle cx="12" cy="15.5" r="3.2" />
            </svg>
          </span>
          <strong>{{ selectedPlacementDetail.title }}</strong>
        </div>
        <p class="placement-detail-metric">{{ selectedPlacementDetail.metric }}</p>
        <div
          v-for="(row, index) in selectedPlacementDetail.advice"
          :key="`${selectedPlacementDetail.name}-advice-${index}`"
          class="placement-detail-advice"
        >
          <span class="placement-detail-advice-icon" aria-hidden="true">
            <svg v-if="row.icon === 'knob'" viewBox="0 0 20 20" focusable="false">
              <circle cx="10" cy="10" r="7" />
              <path d="M10 10V5.8" />
              <path d="M10 2.7v1.1M17.3 10h-1.1M10 17.3v-1.1M2.7 10h1.1" />
            </svg>
            <svg v-else viewBox="0 0 20 20" focusable="false">
              <path d="M3.4 13.8 13.8 3.4l2.8 2.8L6.2 16.6Z" />
              <path d="m6.5 11.2 1.3 1.3M9.1 8.6l1.3 1.3M11.7 6l1.3 1.3" />
            </svg>
          </span>
          <span>{{ row.text }}</span>
        </div>
        <div v-if="selectedPlacementDetail.trim" class="placement-detail-trim">
          <span class="placement-detail-trim-label">{{ selectedPlacementDetail.trim.label }}</span>
          <strong class="placement-detail-trim-value">{{ selectedPlacementDetail.trim.value }}</strong>
        </div>
      </aside>

      <div v-if="!placementResultMode && !(inspectedSpeaker && selectedHints.length)"
        v-show="!verificationMode && !placementMode && (!embedded || activeSpeakers.length > 0 || inspectedSpeaker)"
        class="active-callout"
        aria-live="polite"
      >
        <span>{{ activeTitle }}</span>
        <strong>{{ activeDescription }}</strong>
      </div>
      <p v-if="!verificationMode && !hdmiAudition && auditionError" class="audition-feedback audition-error" role="alert">{{ auditionError }}</p>
      <p v-else-if="!verificationMode && !hdmiAudition && auditionBusy" class="audition-feedback" role="status">正在准备或播放独立声道短音…</p>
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

    <HdmiSpeakerAudition
      v-if="hdmiAudition && hdmiAuditionChannel"
      :device-id="auditionOutputDeviceId ?? ''"
      :channel-id="hdmiAuditionChannel"
      @close="closeHdmiAudition"
    />
  </section>
</template>

<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue'
import HdmiSpeakerAudition from './HdmiSpeakerAudition.vue'
import type { PlacementHint } from '../models/placementAdvice'
import type { JointPair, JointResult, JointSpeaker } from '../models/jointPlacement'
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
import { auditionUpmixChannel, readAudioLevels } from '../stores/audioActivity'
import type { RoomScan, ScannedSpeaker } from '../stores/roomScan'
import {
  createMeasurementMarkers,
  type MeasurementMarker,
} from '../models/measurementMarkers'

const props = withDefaults(defineProps<{
  layout: SpeakerLayoutId
  auditionOutputDeviceId?: string | null
  liveAudition?: boolean
  hdmiAudition?: boolean
  activeChannels?: SpeakerChannelId[]
  inactiveChannels?: SpeakerChannelId[]
  placementHints?: PlacementHint[]
  placementSummary?: JointResult
  measurementMarkers?: MeasurementMarker[]
  placementMode?: boolean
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
  hdmiAudition: false,
  activeChannels: () => [],
  inactiveChannels: () => [],
  placementHints: () => [],
  measurementMarkers: () => [],
  placementMode: false,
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
  presence: number
  presenceTransition?: PresenceTransition
  motionTransition?: TransformTransition
  exiting?: boolean
  stateOpacity: number
  appliedPresence: number
  appliedEffectiveOpacity: number
  appliedVisible: boolean
}

interface ListenerVisual {
  group: THREE.Group
  body: THREE.Group
  material: THREE.MeshStandardMaterial
  shadowMaterial: THREE.MeshBasicMaterial
  heightScale: number
  presence: number
  presenceTransition?: PresenceTransition
  motionTransition?: TransformTransition
  appliedPresence: number
  appliedHeightScale: number
  appliedPlacementMode: boolean | null
  appliedVisible: boolean
  appliedPositionX: number
  appliedPositionZ: number
}

interface PresenceTransition {
  startedAt: number
  duration: number
  delay: number
  from: number
  to: number
}

interface TransformTransition {
  startedAt: number
  duration: number
  fromPosition: THREE.Vector3
  toPosition: THREE.Vector3
  fromQuaternion: THREE.Quaternion
  toQuaternion: THREE.Quaternion
  fromScale: THREE.Vector3
  toScale: THREE.Vector3
}

interface SpeakerTransform {
  position: THREE.Vector3
  quaternion: THREE.Quaternion
  scale: THREE.Vector3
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
const hdmiAuditionChannel = ref<SpeakerChannelId | null>(null)
type PlacementTone = 'setup' | 'passed' | 'balance' | 'placement'
interface PlacementBubble {
  tone: 'balance' | 'placement'
  action: string
  ariaLabel: string
}
interface PlacementAdviceRow {
  icon: 'knob' | 'ruler'
  text: string
}
interface PlacementTrimAdvice {
  label: string
  value: string
}
interface PlacementDetail {
  tone: PlacementTone
  name: string
  title: string
  metric: string
  advice: PlacementAdviceRow[]
  trim?: PlacementTrimAdvice
}
const PLACEMENT_BLUE = 0x0092fe
const PLACEMENT_GREEN = 0x2eb89c
const PLACEMENT_AMBER = 0xf8b015
const placementResultMode = computed(() => (
  props.placementMode && !!props.placementSummary
))
const placementPassed = computed(() => !!props.placementSummary?.passed)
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
  if (!scan || props.placementMode) {
    return sceneLayoutData.value.speakers.map(speaker => ({ ...speaker }))
  }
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
function placementDisplayName(speaker: Pick<SpeakerPlacement, 'label'>) {
  return speaker.label.replace(/音箱$/, '')
}
function isJointMeasuredSpeaker(speaker: Pick<SpeakerPlacement, 'id' | 'kind'>) {
  return speaker.kind !== 'subwoofer' && speaker.id !== 'subwoofer'
}
function isJointMeasuredChannel(id: SpeakerChannelId) {
  const speaker = speakerMetadata(id)
  return isJointMeasuredSpeaker(speaker)
}
function isPlacementHeroChannel(id: SpeakerChannelId) {
  return isJointMeasuredChannel(id)
}
function jointSpeakerFor(id: SpeakerChannelId): JointSpeaker | null {
  return props.placementSummary?.speakers.find(speaker => speaker.id === id) ?? null
}
function jointPairFor(id: SpeakerChannelId): JointPair | null {
  return props.placementSummary?.pairs.find(
    pair => pair.left === id || pair.right === id,
  ) ?? null
}
function balanceTrimFor(id: SpeakerChannelId) {
  const trim = jointSpeakerFor(id)?.trimDb ?? 0
  return Number.isFinite(trim) && trim < -0.05 ? Math.abs(trim) : 0
}
function placementNeedsCheck(id: SpeakerChannelId) {
  return !!jointSpeakerFor(id)?.needsCheck
}
function placementToneFor(id: SpeakerChannelId): PlacementTone | null {
  if (!props.placementMode) return null
  if (!props.placementSummary) return 'setup'
  const bubble = placementBubbleFor(id)
  if (bubble) return bubble.tone
  if (placementNeedsCheck(id)) return 'placement'
  return 'passed'
}
function placementBubbleFor(id: SpeakerChannelId): PlacementBubble | null {
  if (!placementResultMode.value || !isPlacementHeroChannel(id)) return null
  const name = placementDisplayName(speakerMetadata(id))
  const trim = balanceTrimFor(id)
  if (trim > 0.05) {
    const action = `建议衰减 ${trim.toFixed(1)} dB`
    return {
      tone: 'balance',
      action,
      ariaLabel: `${name}，${action}，查看详细建议`,
    }
  }
  if (placementNeedsCheck(id)) {
    return {
      tone: 'placement',
      action: '检查摆位',
      ariaLabel: `${name}，检查摆位，查看详细建议`,
    }
  }
  return null
}
function placementColorForTone(tone: PlacementTone | null, active = false) {
  if (tone === 'passed') return PLACEMENT_GREEN
  if (tone === 'placement') return PLACEMENT_AMBER
  return active ? 0x0067ff : PLACEMENT_BLUE
}
function placementGuideColorForTone(tone: PlacementTone | null) {
  if (tone === 'placement') return PLACEMENT_AMBER
  if (tone === 'passed') return PLACEMENT_GREEN
  return PLACEMENT_BLUE
}
function speakerAccessibleLabel(speaker: DisplaySpeaker) {
  if (placementResultMode.value && isPlacementHeroChannel(speaker.id)) {
    return placementBubbleFor(speaker.id)?.ariaLabel ?? `${placementDisplayName(speaker)}，查看摆位结果详情`
  }
  if (!props.verificationMode) return speaker.label
  const status = isVerificationVerified(speaker.id) ? '，已确认' : ''
  return `${verificationDisplayName(speaker)}${status}，按回车或空格试听`
}
const placementDetailElement = ref<HTMLElement | null>(null)
const placementDetailPosition = ref<Record<string, string>>({})
const placementDetailSide = ref<'left' | 'right' | null>(null)
let placementDetailAnchor: { x: number, y: number, width: number, height: number } | null = null
let placementDetailAnchorChannel: SpeakerChannelId | null = null
const overlayElementCache = new Map<string, HTMLElement>()

function getOverlayElement(kind: string, id?: string) {
  const key = id ? `${kind}:${id}` : kind
  const cached = overlayElementCache.get(key)
  if (cached?.isConnected) return cached
  const selector = id
    ? `[data-overlay-kind="${kind}"][data-overlay-id="${id}"]`
    : `[data-overlay-kind="${kind}"]`
  const element = stage.value?.querySelector<HTMLElement>(selector) ?? null
  if (element) overlayElementCache.set(key, element)
  else overlayElementCache.delete(key)
  return element
}

function setOverlayPosition(
  element: HTMLElement | null,
  left: string,
  top: string,
) {
  if (!element) return
  if (element.style.left !== left) element.style.left = left
  if (element.style.top !== top) element.style.top = top
}

function projectPins(view: THREE.Camera) {
  if (!suggestedSpeakers.value.length) return
  for (const speaker of suggestedSpeakers.value) {
    const scan = scanData.value?.speakers.find(item => item.id === speaker.id)
    projectedPoint.set(
      scan ? scan.x : speaker.position[0],
      scan ? scan.y + 0.42 : speaker.position[1] + 1.65,
      scan ? scan.z : speaker.position[2],
    ).project(view)
    setOverlayPosition(
      getOverlayElement('pin', speaker.id),
      `${Math.max(8, Math.min(92, 50 + 50 * projectedPoint.x))}%`,
      `${Math.max(5, Math.min(90, 50 - 50 * projectedPoint.y))}%`,
    )
  }
}
function placementAnchorForSpeaker(
  view: THREE.Camera,
  speaker: DisplaySpeaker,
  knownStageWidth?: number,
  knownStageHeight?: number,
) {
  const layoutHeight = knownStageHeight ?? stageHeight
  const layoutWidth = knownStageWidth ?? stageWidth
  const dimensions = dimensionsForSpeaker(speaker.kind)
  const x = speaker.scan?.x ?? speaker.position[0]
  const z = speaker.scan?.z ?? speaker.position[2]
  const bodyTop = SPEAKER_BODY_BOTTOM + dimensions.height
  placementCenterTopPoint.set(x, bodyTop, z).project(view)
  placementCenterBottomPoint.set(x, SPEAKER_BODY_BOTTOM, z).project(view)
  placementLeftEdgePoint.set(
    x - dimensions.width / 2,
    SPEAKER_BODY_BOTTOM + dimensions.height * 0.55,
    z,
  ).project(view)
  placementRightEdgePoint.set(
    x + dimensions.width / 2,
    SPEAKER_BODY_BOTTOM + dimensions.height * 0.55,
    z,
  ).project(view)
  const speakerCenterX = (placementCenterTopPoint.x * 0.5 + 0.5) * layoutWidth
  const speakerTop = (0.5 - placementCenterTopPoint.y * 0.5) * layoutHeight
  const speakerBottom = (0.5 - placementCenterBottomPoint.y * 0.5) * layoutHeight
  return {
    x: speakerCenterX,
    y: (speakerTop + speakerBottom) / 2,
    width: Math.max(
      24,
      Math.abs(placementRightEdgePoint.x - placementLeftEdgePoint.x) * layoutWidth / 2,
    ),
    height: Math.max(32, Math.abs(speakerBottom - speakerTop)),
    top: speakerTop,
    bottom: speakerBottom,
  }
}
function projectPlacementLabels(view: THREE.Camera) {
  if (!props.placementMode || !placementLabelSpeakers.value.length) {
    placementDetailAnchor = null
    placementDetailAnchorChannel = null
    return
  }
  const minimumTop = placementResultMode.value
    ? Math.min(46, Math.max(18, stageHeight * 0.1))
    : Math.min(28, Math.max(10, stageHeight * 0.04))
  const markerBoxes: Array<{
    id: SpeakerChannelId
    left: number
    right: number
    top: number
    bottom: number
  }> = []
  for (const speaker of placementLabelSpeakers.value) {
    const dimensions = dimensionsForSpeaker(speaker.kind)
    const x = speaker.scan?.x ?? speaker.position[0]
    const z = speaker.scan?.z ?? speaker.position[2]
    const topY = (
      speaker.scan?.y
      ?? SPEAKER_BODY_BOTTOM + dimensions.height
    ) + 0.25
    projectedPoint.set(x, topY, z).project(view)
    const rawTop = (0.5 - projectedPoint.y * 0.5) * stageHeight
    const projectedX = Math.max(
      6,
      Math.min(94, (projectedPoint.x * 0.5 + 0.5) * 100),
    )
    const anchor = placementAnchorForSpeaker(view, speaker, stageWidth, stageHeight)
    const speakerCenterX = anchor.x
    const speakerTop = anchor.top
    const speakerWidth = anchor.width
    const hasBubble = placementResultMode.value && inspectionChannel.value !== speaker.id && !!placementBubbleFor(speaker.id)
    let markerLeft: number
    let markerBottom: number
    let markerWidth: number
    let markerHeight: number
    if (hasBubble) {
      const bubbleWidth = Math.max(140, Math.min(228, stageWidth * 0.166))
      markerWidth = bubbleWidth
      markerHeight = stageWidth < 1000 ? 39 : 72
      if (speaker.id === 'center') {
        markerLeft = speakerCenterX
        markerBottom = Math.max(
          minimumTop,
          Math.min(stageHeight - 5, rawTop),
        )
      } else {
        const gap = stageWidth < 1000 ? 8 : 10
        const margin = 8
        const speakerLeft = speakerCenterX - speakerWidth / 2
        const speakerRight = speakerCenterX + speakerWidth / 2
        const preferLeft = speakerCenterX <= stageWidth / 2
        let bubbleLeft = preferLeft
          ? speakerLeft - gap - bubbleWidth
          : speakerRight + gap
        if (bubbleLeft < margin || bubbleLeft + bubbleWidth > stageWidth - margin) {
          bubbleLeft = preferLeft
            ? speakerRight + gap
            : speakerLeft - gap - bubbleWidth
        }
        bubbleLeft = Math.max(
          margin,
          Math.min(stageWidth - margin - bubbleWidth, bubbleLeft),
        )
        const bubbleBottomOffset = stageWidth < 1000 ? 26 : 64
        markerLeft = bubbleLeft + bubbleWidth / 2
        markerBottom = Math.max(
          12,
          Math.min(stageHeight - 5, speakerTop + bubbleBottomOffset),
        )
      }
    } else {
      markerLeft = projectedX / 100 * stageWidth
      markerBottom = Math.max(minimumTop, Math.min(stageHeight - 5, rawTop))
      if (placementResultMode.value) {
        if (inspectionChannel.value === speaker.id) {
          const fontSize = stageWidth < 1000 ? 16 : 23
          markerWidth = placementDisplayName(speaker).length * fontSize + 16
          markerHeight = fontSize * 1.15 + 8
        } else {
          const checkSize = stageWidth < 1000 ? 16 : 19
          markerWidth = checkSize + 16
          markerHeight = checkSize + 8
        }
      } else {
        markerWidth = 0
        markerHeight = 0
      }
    }
    if (placementResultMode.value) {
      markerBoxes.push({
        id: speaker.id,
        left: markerLeft - markerWidth / 2,
        right: markerLeft + markerWidth / 2,
        top: markerBottom - markerHeight,
        bottom: markerBottom,
      })
    } else {
      setOverlayPosition(
        getOverlayElement('placement-label', speaker.id),
        `${projectedX}%`,
        `${Math.max(minimumTop, Math.min(stageHeight - 5, rawTop))}px`,
      )
    }
    if (speaker.id === inspectionChannel.value && placementResultMode.value) {
      placementDetailAnchor = {
        x: anchor.x,
        y: anchor.y,
        width: anchor.width,
        height: anchor.height,
      }
      placementDetailAnchorChannel = speaker.id
    }
  }
  if (placementResultMode.value) {
    const gap = 2
    for (let pass = 0; pass < 3; pass += 1) {
      for (let i = 0; i < markerBoxes.length; i += 1) {
        for (let j = i + 1; j < markerBoxes.length; j += 1) {
          const first = markerBoxes[i]
          const second = markerBoxes[j]
          const horizontalOverlap = (
            first.left < second.right + gap
            && first.right + gap > second.left
          )
          const verticalOverlap = (
            first.top < second.bottom + gap
            && first.bottom + gap > second.top
          )
          if (!horizontalOverlap || !verticalOverlap) continue
          const lower = first.bottom >= second.bottom ? first : second
          const upper = lower === first ? second : first
          const shiftDown = upper.bottom + gap - lower.top
          if (lower.bottom + shiftDown <= stageHeight - 5) {
            lower.top += shiftDown
            lower.bottom += shiftDown
          } else if (upper.top - shiftDown >= 4) {
            upper.top -= shiftDown
            upper.bottom -= shiftDown
          } else {
            const shiftSide = Math.max(0, lower.right - upper.left + gap)
            lower.left += shiftSide
            lower.right += shiftSide
          }
        }
      }
    }
    for (const box of markerBoxes) {
      setOverlayPosition(
        getOverlayElement('placement-marker', box.id),
        `${Math.round(box.left + (box.right - box.left) / 2)}px`,
        `${Math.round(box.bottom)}px`,
      )
    }
  }
  if (placementResultMode.value && selectedPlacementDetail.value) {
    positionPlacementDetail()
  } else if (Object.keys(placementDetailPosition.value).length) {
    placementDetailPosition.value = {}
  }
}

function positionPlacementDetail() {
  const element = placementDetailElement.value
  if (!element || !stage.value || !props.placementMode) return
  const popoverWidth = element.offsetWidth || Math.min(340, stageWidth * 0.34)
  const popoverHeight = element.offsetHeight || 132
  const margin = 8
  const gap = 12
  const selectedSpeaker = inspectedPlacementSpeaker.value
  let anchor = placementDetailAnchor
  if (
    selectedSpeaker
    && camera
    && placementDetailAnchorChannel !== selectedSpeaker.id
  ) {
    const fresh = placementAnchorForSpeaker(camera, selectedSpeaker)
    anchor = { x: fresh.x, y: fresh.y, width: fresh.width, height: fresh.height }
    placementDetailAnchor = anchor
    placementDetailAnchorChannel = selectedSpeaker.id
  }
  if (!anchor) {
    const speaker = selectedSpeaker
    if (!speaker) return
    const projected = fallbackPlacementLabelPosition(speaker)
    const left = Number.parseFloat(projected.left) / 100 * stageWidth
    const top = Number.parseFloat(projected.top) / 100 * stageHeight
    anchor = { x: left, y: top, width: 44, height: 64 }
  }
  const speakerLeft = anchor.x - anchor.width / 2
  const speakerRight = anchor.x + anchor.width / 2
  const lockedSide = placementDetailSide.value
  const preferLeft = anchor.x <= stageWidth / 2
  const leftSpace = speakerLeft - gap - margin
  const rightSpace = stageWidth - speakerRight - gap - margin
  let side: 'left' | 'right' = lockedSide ?? (preferLeft ? 'left' : 'right')
  if (!lockedSide) {
    if (side === 'left' && leftSpace < popoverWidth && rightSpace >= popoverWidth) {
      side = 'right'
    } else if (side === 'right' && rightSpace < popoverWidth && leftSpace >= popoverWidth) {
      side = 'left'
    } else if (leftSpace < popoverWidth && rightSpace < popoverWidth) {
      side = leftSpace >= rightSpace ? 'left' : 'right'
    }
  }
  const preferredLeft = side === 'left'
    ? speakerLeft - gap - popoverWidth
    : speakerRight + gap
  const left = Math.max(
    margin,
    Math.min(stageWidth - margin - popoverWidth, preferredLeft),
  )
  const minTop = margin
  const maxTop = Math.max(minTop, stageHeight - popoverHeight - margin)
  const top = Math.max(minTop, Math.min(maxTop, anchor.y - popoverHeight / 2))
  const nextLeft = `${Math.round(left)}px`
  const nextTop = `${Math.round(top)}px`
  if (
    placementDetailPosition.value.left !== nextLeft
    || placementDetailPosition.value.top !== nextTop
  ) {
    placementDetailPosition.value = {
      left: nextLeft,
      top: nextTop,
    }
  }
}

function preferredPlacementDetailSide(
  channelId: SpeakerChannelId | null,
): 'left' | 'right' {
  if (!channelId) return 'right'
  const speaker = sceneLayoutData.value.speakers.find(
    item => item.id === channelId,
  )
  if (!speaker) return 'right'
  if (speaker.position[0] < -0.15) return 'left'
  if (speaker.position[0] > 0.15) return 'right'
  return 'right'
}
function projectReadouts(view: THREE.Camera) {
  const readout = selectedReadout.value
  if (!readout || !stage.value) {
    return
  }
  projectedPoint.set(
    readout.speaker.x,
    readout.speaker.y + 0.18,
    readout.speaker.z,
  ).project(view)
  setOverlayPosition(
    getOverlayElement('readout'),
    `${Math.max(132, Math.min(stageWidth - 132, (projectedPoint.x * 0.5 + 0.5) * stageWidth)) / stageWidth * 100}%`,
    `${Math.max(36, Math.min(stageHeight - 34, (0.5 - projectedPoint.y * 0.5) * stageHeight - 64)) / stageHeight * 100}%`,
  )
}
function positionOverlayAtPoint(
  view: THREE.Camera,
  kind: string,
  id: string,
  x: number,
  y: number,
  z: number,
) {
  projectedPoint.set(x, y, z).project(view)
  setOverlayPosition(
    getOverlayElement(kind, id),
    `${Math.max(0, Math.min(100, (projectedPoint.x * 0.5 + 0.5) * 100))}%`,
    `${Math.max(0, Math.min(100, (0.5 - projectedPoint.y * 0.5) * 100))}%`,
  )
}
function positionVerificationTopMarker(
  view: THREE.Camera,
  kind: string,
  speaker: SpeakerPlacement,
) {
  const scan = scanData.value?.speakers.find(item => item.id === speaker.id)
  const dimensions = dimensionsForSpeaker(speaker.kind)
  positionOverlayAtPoint(
    view,
    kind,
    speaker.id,
    scan?.x ?? speaker.position[0],
    scan?.y ?? SPEAKER_BODY_BOTTOM + dimensions.height,
    scan?.z ?? speaker.position[2],
  )
}
function projectVerificationMarkers(view: THREE.Camera) {
  if (!stage.value) return
  if (props.embedded && !placementResultMode.value) {
    for (const speaker of renderedSpeakers.value) {
      const dimensions = dimensionsForSpeaker(speaker.kind)
      const x = speaker.scan?.x ?? speaker.position[0]
      const z = speaker.scan?.z ?? speaker.position[2]
      const centerY = speaker.scan
        ? speaker.scan.y * 0.52
        : SPEAKER_BODY_BOTTOM + dimensions.height * 0.52
      positionOverlayAtPoint(view, 'hotspot', speaker.id, x, centerY, z)
    }
  }

  if (!props.verificationMode) return

  if (selectedVerificationSpeaker.value) {
    positionVerificationTopMarker(
      view,
      'verification-bubble',
      selectedVerificationSpeaker.value,
    )
  }

  for (const speaker of verifiedVerificationSpeakers.value) {
    positionVerificationTopMarker(view, 'verification-check', speaker)
  }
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
const placementLabelSpeakers = computed(() => (
  props.placementMode
    ? renderedSpeakers.value.filter(speaker => isPlacementHeroChannel(speaker.id))
    : []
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
const inspectedPlacementSpeaker = computed(() => (
  placementResultMode.value
  && inspectionChannel.value
  && isPlacementHeroChannel(inspectionChannel.value)
    ? inspectedSpeaker.value
    : null
))
function formatMsValue(value: number) {
  const fixed = Math.abs(value).toFixed(2)
  return fixed.replace(/\.?0+$/, '')
}
function pairOtherId(pair: JointPair, id: SpeakerChannelId) {
  return pair.left === id ? pair.right : pair.left
}
function pairTrimSpeaker(pair: JointPair) {
  return [pair.left, pair.right].find(id => balanceTrimFor(id) > 0.05) ?? null
}
const selectedPlacementDetail = computed<PlacementDetail | null>(() => {
  const summary = props.placementSummary
  const speaker = inspectedPlacementSpeaker.value
  if (!summary || !speaker) return null
  const name = placementDisplayName(speaker)
  const bubble = placementBubbleFor(speaker.id)
  const record = jointSpeakerFor(speaker.id)
  const pair = jointPairFor(speaker.id)
  const trim = balanceTrimFor(speaker.id)
  const needsCheck = !!record?.needsCheck
  const tone: PlacementTone = bubble?.tone ?? (needsCheck ? 'placement' : 'passed')
  let metric = ''
  const advice: PlacementAdviceRow[] = []
  let trimAdvice: PlacementTrimAdvice | undefined

  if (pair) {
    const otherName = placementDisplayName(speakerMetadata(pairOtherId(pair, speaker.id)))
    const levelDelta = Number.isFinite(pair.levelDifferenceDb)
      ? (pair.left === speaker.id ? pair.levelDifferenceDb : -pair.levelDifferenceDb)
      : 0
    const arrivalDelta = Number.isFinite(pair.arrivalDifferenceMs)
      ? (pair.left === speaker.id ? pair.arrivalDifferenceMs : -pair.arrivalDifferenceMs)
      : 0
    const levelText = Math.abs(levelDelta) < 0.05
      ? `与${otherName}电平一致`
      : `比${otherName}${levelDelta > 0 ? '高' : '低'} ${Math.abs(levelDelta).toFixed(1)} dB`
    const arrivalText = Math.abs(arrivalDelta) < 0.05
      ? '同时到达'
      : `${arrivalDelta > 0 ? '晚到' : '早到'} ${formatMsValue(arrivalDelta)} ms`
    metric = `${levelText}，${arrivalText}`
    if (needsCheck) {
      advice.push(
        { icon: 'knob', text: '先核对功放增益和延时，' },
        { icon: 'ruler', text: '再检查遮挡、距离与朝向。' },
      )
    } else if (pair.passed && trim <= 0.05) {
      advice.push({
        icon: 'ruler',
        text: '当前摆位与到达时间均在允许范围，无需调整。',
      })
    } else {
      advice.push({
        icon: 'ruler',
        text: '当前摆位基本平衡，可按配平建议微调较响声道。',
      })
    }
    const trimId = pairTrimSpeaker(pair)
    if (trimId) {
      const trimName = placementDisplayName(speakerMetadata(trimId))
      const trimValue = balanceTrimFor(trimId)
      trimAdvice = {
        label: '软件配平建议',
        value: `${trimName}衰减 ${trimValue.toFixed(1)} dB`,
      }
    }
  } else {
    const repeatability = record?.timing.repeatability_ms
    metric = Number.isFinite(repeatability)
      ? `相对到达重复性 ${formatMsValue(repeatability ?? 0)} ms`
      : '已完成本声道联合检查'
    if (needsCheck) {
      advice.push(
        { icon: 'knob', text: '先核对功放增益和延时，' },
        { icon: 'ruler', text: '再检查遮挡、距离与朝向。' },
      )
    } else {
      advice.push({
        icon: 'ruler',
        text: '当前声道频响与到达质量正常，无需调整。',
      })
    }
    if (trim > 0.05) {
      trimAdvice = {
        label: '软件配平建议',
        value: `${name}衰减 ${trim.toFixed(1)} dB`,
      }
    }
  }

  return {
    tone,
    name,
    title: name,
    metric,
    advice,
    trim: trimAdvice,
  }
})
const activeTitle = computed(() => (
  props.activeChannels.length ? '当前测试' : inspectedSpeaker.value ? (props.liveAudition ? '上混试听' : '模型检查') : '等待开始'
))
const activeDescription = computed(() => {
  if (activeSpeakers.value.length) {
    return activeSpeakers.value.map((speaker) => speaker.label).join(' + ')
  }
  if (inspectedSpeaker.value) return inspectedSpeaker.value.label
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
let listeningRing: THREE.Mesh<THREE.RingGeometry, THREE.MeshBasicMaterial> | null = null
let measurementLayer: ReturnType<typeof createMeasurementMarkers> | null = null
let resizeObserver: ResizeObserver | null = null
let resizePending = false
let stageWidth = 1
let stageHeight = 1
let animationFrame = 0
let frameRunning = false
let controlInteractionActive = false
let dragResolutionActive = false
let resolutionRestoreTimer: number | null = null
let lastControlChangeAt = 0
let reducedMotion = false
let shadowMapDirty = true
let pulseStartedAt = 0
let pulseUntil = 0
let pulseVisualApplied = false
let woodTexture: THREE.CanvasTexture | null = null
let contactShadowTexture: THREE.CanvasTexture | null = null
let cameraUserMoved = false
let audioWaveMesh: THREE.Mesh<THREE.RingGeometry, THREE.ShaderMaterial> | null = null
let audioWaveAnimating = false
let audioWavePollTimer: number | null = null
let audioWaveLastUpdateAt = 0
let audioWaveSilentMs = 0
// Pack 16 recent meter snapshots as two vec3s per time bin.
const waveHistory = new Float32Array(16 * 6)
let historyAt = 0
const audioWaveTargets = new Float32Array(6)
const audioWaveLevels = new Float32Array(6)
interface PlacementCameraPose {
  position: THREE.Vector3
  target: THREE.Vector3
  zoom: number
}
interface PlacementCameraAnimation {
  from: PlacementCameraPose
  to: PlacementCameraPose
  startedAt: number
  duration: number
}
let placementCameraAnimation: PlacementCameraAnimation | null = null
let sceneCameraAnimation: PlacementCameraAnimation | null = null
const visuals = new Map<SpeakerChannelId, SpeakerVisual>()
const pickTargets: THREE.Object3D[] = []
const raycaster = new THREE.Raycaster()
const pointer = new THREE.Vector2()
const projectedPoint = new THREE.Vector3()
const placementCenterTopPoint = new THREE.Vector3()
const placementCenterBottomPoint = new THREE.Vector3()
const placementLeftEdgePoint = new THREE.Vector3()
const placementRightEdgePoint = new THREE.Vector3()
const HIGHLIGHT_PULSE_DURATION = 820
const SPEAKER_ENTER_DURATION = 460
const SPEAKER_ENTER_STAGGER = 52
const SPEAKER_EXIT_DURATION = 240
const LAYOUT_MOTION_DURATION = 520
const SCENE_CAMERA_DURATION = 620
const PLACEMENT_CAMERA_DURATION = 300
const SPEAKER_ENTER_OFFSET = 0.11
const SPEAKER_ENTER_SCALE = 0.9
const SPEAKER_BODY_BOTTOM = 0.06
const TARGET_COLOR = 0x1677ff
const RENDER_PIXEL_RATIO_CAP = 2
const DRAG_PIXEL_RATIO_CAP = 1
const RESOLUTION_SETTLE_DELAY = 160
const AUDIO_WAVE_POLL_MS = 64
const AUDIO_WAVE_SILENCE_THRESHOLD = 0.0002
const AUDIO_WAVE_SILENCE_HOLD_MS = 150
const AUDIO_WAVE_LOCAL_INNER = 0.96
const AUDIO_WAVE_LOCAL_OUTER = 1
const AUDIO_WAVE_ANGULAR_SEGMENTS = 1080
const AUDIO_WAVE_RADIAL_SEGMENTS = 2

// Each speaker fans out into its own recent peak history. The angular
// divisions are fixed in room coordinates, with no free-running oscillator.
const AUDIO_WAVE_VERTEX_SHADER = `
uniform vec2 uDirFL, uDirFR, uDirC, uDirLFE, uDirSL, uDirSR;
uniform vec3 uHistory[32];
uniform vec3 uFront, uBack;
uniform float uEnergy;
varying float vBand;
varying float vDrive;

float amplitude(vec2 dir, vec2 speaker, int channel, float level) {
  float weight = max(0.0, dot(dir, speaker));
  int age = int(clamp((1.0 - weight) * 24.0, 0.0, 15.0));
  float recent = uHistory[age * 2 + channel / 3][channel % 3];
  return weight * weight * weight * (0.38 * level + 0.62 * recent);
}

void main() {
  vec2 dir = normalize(position.xz);
  float band = clamp((length(position.xz) - 0.96) * 25.0, 0.0, 1.0);
  float drive = amplitude(dir, uDirFL, 0, uFront.x)
    + amplitude(dir, uDirFR, 1, uFront.y)
    + amplitude(dir, uDirC, 2, uFront.z)
    + amplitude(dir, uDirLFE, 3, uBack.x)
    + amplitude(dir, uDirSL, 4, uBack.y)
    + amplitude(dir, uDirSR, 5, uBack.z);
  float bar = abs(fract(atan(dir.x, dir.y) * 28.64788976) * 2.0 - 1.0);
  float height = min(1.0, drive) * 0.54 + uEnergy * 0.05;
  float y = band * (0.024 + height * bar * bar);
  vec2 arc = dir * (1.0 - band * 0.008 - y * y * 0.025);
  vBand = band;
  vDrive = min(1.0, drive);
  gl_Position = projectionMatrix * modelViewMatrix * vec4(arc.x, y, arc.y, 1.0);
}
`

const AUDIO_WAVE_FRAGMENT_SHADER = `
varying float vBand;
varying float vDrive;
void main() {
  float rim = smoothstep(0.60, 0.90, vBand);
  vec3 color = mix(vec3(0.16, 0.81, 0.99), vec3(0.0, 0.39, 0.93), vBand);
  gl_FragColor = vec4(color, 0.11 + 0.75 * rim + 0.10 * vDrive);
}
`

function dimensionsForSpeaker(kind: SpeakerPlacement['kind']) {
  if (kind === 'center') return { width: 1.12, height: 0.42, depth: 0.42 }
  if (kind === 'subwoofer') return { width: 0.82, height: 0.74, depth: 0.72 }
  return { width: 0.5, height: 1.2, depth: 0.45 }
}

function placementBaselineCameraPose(): PlacementCameraPose {
  const resultMode = placementResultMode.value
  return {
    position: new THREE.Vector3(0, 30, 50),
    target: new THREE.Vector3(0, resultMode ? 0.25 : 0.4, 0),
    zoom: resultMode ? 5 : 5.5,
  }
}

function placementFocusCameraPose(
  channelId: SpeakerChannelId | null,
): PlacementCameraPose {
  const baseline = placementBaselineCameraPose()
  if (!placementResultMode.value || !channelId) return baseline
  const speaker = sceneLayoutData.value.speakers.find(
    item => item.id === channelId,
  )
  if (!speaker) return baseline
  const panX = speaker.position[0] * 0.2
  const panZ = speaker.position[2] * 0.12
  const target = new THREE.Vector3(panX, baseline.target.y, panZ)
  const position = new THREE.Vector3(
    panX,
    baseline.position.y,
    baseline.position.z,
  ).lerp(target, 0.028)
  return {
    position,
    target,
    zoom: baseline.zoom * 1.055,
  }
}

function setPlacementCameraPose(pose: PlacementCameraPose) {
  if (!camera || !controls) return
  camera.position.copy(pose.position)
  controls.target.copy(pose.target)
  camera.zoom = pose.zoom
  camera.lookAt(pose.target)
  camera.updateProjectionMatrix()
  controls.update()
}

function applyPlacementCameraPose(keepSelection = false) {
  if (!camera || !controls || !props.placementMode) return
  placementCameraAnimation = null
  sceneCameraAnimation = null
  controls.minDistance = 40
  controls.maxDistance = 75
  camera.near = 0.1
  camera.far = 200
  controls.enabled = false
  cameraUserMoved = false
  const selected = keepSelection && placementResultMode.value
    ? inspectionChannel.value
    : null
  setPlacementCameraPose(placementFocusCameraPose(selected))
}

function animatePlacementCamera(channelId: SpeakerChannelId | null) {
  if (!camera || !controls || !props.placementMode || !placementResultMode.value) return
  const to = placementFocusCameraPose(channelId)
  const from: PlacementCameraPose = {
    position: camera.position.clone(),
    target: controls.target.clone(),
    zoom: camera.zoom,
  }
  if (reducedMotion) {
    placementCameraAnimation = null
    setPlacementCameraPose(to)
    requestRender()
    return
  }
  sceneCameraAnimation = null
  placementCameraAnimation = {
    from,
    to,
    startedAt: window.performance.now(),
    duration: PLACEMENT_CAMERA_DURATION,
  }
  requestRender()
}

function easeInOutCubic(raw: number) {
  const clamped = Math.min(1, Math.max(0, raw))
  return clamped < 0.5
    ? 4 * clamped * clamped * clamped
    : 1 - ((-2 * clamped + 2) ** 3) / 2
}

function updateCameraAnimation(
  animation: PlacementCameraAnimation,
  now: number,
): boolean {
  if (!camera || !controls) return false
  const raw = Math.min(
    1,
    Math.max(0, (now - animation.startedAt) / animation.duration),
  )
  const eased = easeInOutCubic(raw)
  camera.position.lerpVectors(animation.from.position, animation.to.position, eased)
  controls.target.lerpVectors(animation.from.target, animation.to.target, eased)
  camera.zoom = animation.from.zoom
    + (animation.to.zoom - animation.from.zoom) * eased
  camera.lookAt(controls.target)
  camera.updateProjectionMatrix()
  return raw < 1
}

function updatePlacementCamera(now: number) {
  if (!placementCameraAnimation) return false
  const active = updateCameraAnimation(placementCameraAnimation, now)
  if (!active) {
    placementCameraAnimation = null
    controls?.update()
  }
  return active
}

function updateSceneCamera(now: number) {
  if (!sceneCameraAnimation) return false
  const active = updateCameraAnimation(sceneCameraAnimation, now)
  if (!active) {
    sceneCameraAnimation = null
    controls?.update()
  }
  return active
}

function defaultSceneCameraPose(): PlacementCameraPose {
  const surroundLayout = ['4.0', '5.0', '5.1'].includes(sceneLayoutData.value.id)
  return {
    position: new THREE.Vector3(
      surroundLayout ? 7.6 : 6.8,
      surroundLayout ? 7.1 : 6.4,
      surroundLayout ? 8.7 : 7.8,
    ),
    target: new THREE.Vector3(0, 0.45, surroundLayout ? 0 : -0.2),
    zoom: camera && props.embedded
      ? Math.min(0.8, camera.aspect * 0.72)
      : 1,
  }
}

function animateSceneCamera(pose: PlacementCameraPose, duration = SCENE_CAMERA_DURATION) {
  if (!camera || !controls) return
  if (reducedMotion) {
    sceneCameraAnimation = null
    placementCameraAnimation = null
    camera.position.copy(pose.position)
    controls.target.copy(pose.target)
    camera.zoom = pose.zoom
    camera.lookAt(pose.target)
    camera.updateProjectionMatrix()
    controls.update()
    requestRender()
    return
  }
  placementCameraAnimation = null
  sceneCameraAnimation = {
    from: {
      position: camera.position.clone(),
      target: controls.target.clone(),
      zoom: camera.zoom,
    },
    to: {
      position: pose.position.clone(),
      target: pose.target.clone(),
      zoom: pose.zoom,
    },
    startedAt: window.performance.now(),
    duration,
  }
  requestRender()
}

function applyInitialCameraPose(animate = false) {
  if (!camera || !controls) return
  if (props.placementMode) {
    applyPlacementCameraPose()
    return
  }
  placementCameraAnimation = null
  controls.minDistance = 6.4
  controls.maxDistance = 13
  camera.near = 0.1
  camera.far = 120
  if (scene?.fog instanceof THREE.Fog) {
    scene.fog.near = 10.5
    scene.fog.far = 20
  }
  cameraUserMoved = false
  controls.enabled = true
  const pose = defaultSceneCameraPose()
  // Avoid OrbitControls snapping the surround pose inward on the last frame.
  controls.maxDistance = Math.max(controls.maxDistance, pose.position.distanceTo(pose.target))
  if (animate) {
    animateSceneCamera(pose)
  } else {
    sceneCameraAnimation = null
    camera.position.copy(pose.position)
    controls.target.copy(pose.target)
    camera.zoom = pose.zoom
    camera.lookAt(pose.target)
    camera.updateProjectionMatrix()
    controls.update()
  }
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

function fitCameraToScene(animate = true) {
  if (!camera || !controls) return
  if (props.placementMode) return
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

  const target = sphere.center.clone()
  target.y = Math.max(0.35, target.y)
  const position = target.clone().addScaledVector(direction, distance)
  camera.near = Math.max(0.05, distance / 120)
  camera.far = Math.max(120, distance * 12)
  controls.minDistance = Math.max(1.2, radius * 0.45)
  controls.maxDistance = Math.max(distance * 1.75, radius * 4.2)
  controls.enabled = true
  cameraUserMoved = false

  if (scene?.fog instanceof THREE.Fog) {
    scene.fog.near = Math.max(10.5, distance * 1.15)
    scene.fog.far = Math.max(20, distance * 2.6)
  }
  const pose: PlacementCameraPose = {
    position,
    target,
    zoom: camera.zoom,
  }
  if (animate) {
    animateSceneCamera(pose)
  } else {
    placementCameraAnimation = null
    sceneCameraAnimation = null
    camera.position.copy(position)
    controls.target.copy(target)
    camera.lookAt(target)
    camera.updateProjectionMatrix()
    controls.update()
    requestRender()
  }
}

function handleControlStart() {
  controlInteractionActive = true
  clearResolutionRestoreTimer()
  cameraUserMoved = true
  placementCameraAnimation = null
  sceneCameraAnimation = null
}

function clearResolutionRestoreTimer() {
  if (resolutionRestoreTimer === null) return
  window.clearTimeout(resolutionRestoreTimer)
  resolutionRestoreTimer = null
}

function preferredRenderPixelRatio() {
  return Math.min(window.devicePixelRatio || 1, RENDER_PIXEL_RATIO_CAP)
}

function currentRenderPixelRatio() {
  const preferred = preferredRenderPixelRatio()
  return dragResolutionActive
    ? Math.min(preferred, DRAG_PIXEL_RATIO_CAP)
    : preferred
}

function syncRenderResolution() {
  if (!renderer || !canvas.value) return
  const ratio = currentRenderPixelRatio()
  const pixelWidth = Math.max(1, Math.floor(stageWidth * ratio))
  const pixelHeight = Math.max(1, Math.floor(stageHeight * ratio))
  if (
    renderer.getPixelRatio() === ratio
    && canvas.value.width === pixelWidth
    && canvas.value.height === pixelHeight
  ) return
  // Resize only when the tier changes; the caller draws immediately afterwards.
  renderer.setDrawingBufferSize(stageWidth, stageHeight, ratio)
}

function scheduleResolutionRestore() {
  if (
    !dragResolutionActive
    || controlInteractionActive
    || resolutionRestoreTimer !== null
  ) return
  const delay = Math.max(
    0,
    RESOLUTION_SETTLE_DELAY - (window.performance.now() - lastControlChangeAt),
  )
  resolutionRestoreTimer = window.setTimeout(() => {
    resolutionRestoreTimer = null
    if (controlInteractionActive || !dragResolutionActive) return
    const remaining = (
      RESOLUTION_SETTLE_DELAY - (window.performance.now() - lastControlChangeAt)
    )
    if (remaining > 0) {
      scheduleResolutionRestore()
      return
    }
    dragResolutionActive = false
    requestRender()
  }, delay)
}

function handleControlChange() {
  lastControlChangeAt = window.performance.now()
  if (controlInteractionActive) {
    if (
      !dragResolutionActive
      && preferredRenderPixelRatio() > DRAG_PIXEL_RATIO_CAP + 0.001
    ) {
      dragResolutionActive = true
    }
  } else if (dragResolutionActive) {
    scheduleResolutionRestore()
  }
  requestRender()
}

function handleControlEnd() {
  controlInteractionActive = false
  scheduleResolutionRestore()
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

function setAudioWaveDirection(
  uniformName: string,
  speakerId: SpeakerChannelId | null,
  defaultX: number,
  defaultZ: number,
) {
  const material = audioWaveMesh?.material
  if (!material) return
  const direction = material.uniforms[uniformName]?.value as THREE.Vector2 | undefined
  if (!direction) return
  let x = defaultX
  let z = defaultZ
  if (speakerId) {
    const speaker = renderedSpeakers.value.find(item => item.id === speakerId)
    if (speaker) {
      x = speaker.scan?.x ?? speaker.position[0]
      z = speaker.scan?.z ?? speaker.position[2]
    }
  }
  const length = Math.hypot(x, z)
  if (length > 0.0001) direction.set(x / length, z / length)
  else direction.set(defaultX, defaultZ).normalize()
}

function updateAudioWaveBounds() {
  if (!audioWaveMesh) return
  let reach = 0
  for (const speaker of renderedSpeakers.value) {
    const x = speaker.scan?.x ?? speaker.position[0]
    const z = speaker.scan?.z ?? speaker.position[2]
    reach = Math.max(reach, Math.hypot(x, z))
  }
  const outerRadius = Math.max(4.65, reach + 1.05) - 0.11
  const scale = outerRadius / AUDIO_WAVE_LOCAL_OUTER
  audioWaveMesh.position.set(0, -0.018, 0)
  audioWaveMesh.scale.set(scale, 1, scale)
  setAudioWaveDirection('uDirFL', 'front-left', -0.71934, -0.69466)
  setAudioWaveDirection('uDirFR', 'front-right', 0.71934, -0.69466)
  setAudioWaveDirection('uDirC', 'center', 0, -1)
  setAudioWaveDirection('uDirLFE', 'subwoofer', -0.42262, -0.90631)
  setAudioWaveDirection('uDirSL', 'surround-left', -0.82904, 0.55919)
  setAudioWaveDirection('uDirSR', 'surround-right', 0.82904, 0.55919)
}

function createAudioWaveMesh() {
  if (!scene || audioWaveMesh) return
  const geometry = new THREE.RingGeometry(
    AUDIO_WAVE_LOCAL_INNER,
    AUDIO_WAVE_LOCAL_OUTER,
    AUDIO_WAVE_ANGULAR_SEGMENTS,
    AUDIO_WAVE_RADIAL_SEGMENTS,
  )
  geometry.rotateX(-Math.PI / 2)
  const material = new THREE.ShaderMaterial({
    uniforms: {
      uHistory: { value: waveHistory },
      uEnergy: { value: 0 },
      uDirFL: { value: new THREE.Vector2(-0.71934, -0.69466) },
      uDirFR: { value: new THREE.Vector2(0.71934, -0.69466) },
      uDirC: { value: new THREE.Vector2(0, -1) },
      uDirLFE: { value: new THREE.Vector2(-0.42262, -0.90631) },
      uDirSL: { value: new THREE.Vector2(-0.82904, 0.55919) },
      uDirSR: { value: new THREE.Vector2(0.82904, 0.55919) },
      uFront: { value: new THREE.Vector3() },
      uBack: { value: new THREE.Vector3() },
    },
    vertexShader: AUDIO_WAVE_VERTEX_SHADER,
    fragmentShader: AUDIO_WAVE_FRAGMENT_SHADER,
    transparent: true,
    depthTest: true,
    depthWrite: false,
    blending: THREE.NormalBlending,
    side: THREE.DoubleSide,
    toneMapped: false,
  })
  const mesh = new THREE.Mesh(geometry, material)
  material.forceSinglePass = true
  mesh.name = 'audio-wave-ring'
  mesh.renderOrder = 2
  mesh.frustumCulled = false
  mesh.visible = false
  audioWaveMesh = mesh
  scene.add(mesh)
  updateAudioWaveBounds()
}

function readAudioWaveTargets() {
  const levels = readAudioLevels()
  if (!levels || levels.length < 6) return false
  let hasSignal = false
  for (let index = 0; index < 6; index += 1) {
    const raw = levels[index]
    const normalized = typeof raw === 'number' && Number.isFinite(raw)
      ? THREE.MathUtils.clamp(raw, 0, 1)
      : 0
    audioWaveTargets[index] = Math.pow(normalized, 0.58)
    if (normalized > AUDIO_WAVE_SILENCE_THRESHOLD) hasSignal = true
  }
  return hasSignal
}

function writeAudioWaveUniforms(energy: number) {
  const uniforms = audioWaveMesh?.material.uniforms
  if (!uniforms) return
  const now = performance.now()
  if (now - historyAt >= 40) {
    waveHistory.copyWithin(6, 0, waveHistory.length - 6)
    waveHistory.set(audioWaveTargets)
    historyAt = now
  }
  uniforms.uEnergy.value = energy
  uniforms.uFront.value.fromArray(audioWaveLevels)
  uniforms.uBack.value.fromArray(audioWaveLevels, 3)
}

function hideAudioWave() {
  if (!audioWaveMesh) return false
  const wasVisible = audioWaveMesh.visible
  audioWaveAnimating = false
  audioWaveLastUpdateAt = 0
  audioWaveSilentMs = 0
  audioWaveTargets.fill(0)
  audioWaveLevels.fill(0)
  waveHistory.fill(0)
  writeAudioWaveUniforms(0)
  audioWaveMesh.visible = false
  return wasVisible
}

function updateAnimatedAudioWave(now: number) {
  if (!audioWaveMesh) return false
  const hasSignal = readAudioWaveTargets()
  const dt = audioWaveLastUpdateAt === 0
    ? 1 / 60
    : Math.min(0.05, Math.max(0.001, (now - audioWaveLastUpdateAt) / 1000))
  audioWaveLastUpdateAt = now
  if (!hasSignal) {
    audioWaveSilentMs += dt * 1000
    if (audioWaveSilentMs >= AUDIO_WAVE_SILENCE_HOLD_MS) {
      hideAudioWave()
      return false
    }
  } else {
    audioWaveSilentMs = 0
  }
  const attack = 1 - Math.exp(-dt * 26)
  const release = 1 - Math.exp(-dt * 14)
  let energy = 0
  for (let index = 0; index < 6; index += 1) {
    const current = audioWaveLevels[index]
    const target = audioWaveTargets[index]
    const next = current + (target - current) * (target > current ? attack : release)
    audioWaveLevels[index] = next
    energy = Math.max(energy, next)
  }
  writeAudioWaveUniforms(energy)
  audioWaveMesh.visible = true
  return true
}

function updateStaticAudioWave() {
  if (!audioWaveMesh) return
  if (!readAudioWaveTargets()) {
    if (hideAudioWave()) requestRender()
    return
  }
  let changed = false
  let energy = 0
  for (let index = 0; index < 6; index += 1) {
    const target = audioWaveTargets[index]
    if (Math.abs(target - audioWaveLevels[index]) > 0.012) changed = true
    audioWaveLevels[index] = target
    energy = Math.max(energy, target)
  }
  if (!audioWaveMesh.visible || changed) {
    writeAudioWaveUniforms(energy)
    audioWaveMesh.visible = true
    requestRender()
  }
}

function pollAudioWave() {
  if (!audioWaveMesh) return
  if (reducedMotion) {
    updateStaticAudioWave()
    return
  }
  if (audioWaveAnimating) return
  if (!readAudioWaveTargets()) {
    if (hideAudioWave()) requestRender()
    return
  }
  audioWaveAnimating = true
  audioWaveLastUpdateAt = 0
  audioWaveSilentMs = 0
  audioWaveMesh.visible = true
  requestRender()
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
    renderer.outputColorSpace = THREE.SRGBColorSpace
    renderer.toneMapping = THREE.ACESFilmicToneMapping
    renderer.toneMappingExposure = props.embedded ? 1.1 : 1.08
    renderer.setClearColor(0xffffff, 0)
    renderer.shadowMap.enabled = true
    renderer.shadowMap.type = THREE.PCFShadowMap
    renderer.shadowMap.autoUpdate = false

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
    createAudioWaveMesh()
    // Changing the WebGL drawing buffer clears it. Resize in the frame
    // that draws the new projection, never between drawing and compositing.
    resizeObserver = new ResizeObserver(() => {
      resizePending = true
      requestRender()
    })
    resizeObserver.observe(stage.value)
    controls.addEventListener('change', handleControlChange)
    controls.addEventListener('start', handleControlStart)
    controls.addEventListener('end', handleControlEnd)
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
  shadowMapDirty = true
  const hadLayout = Boolean(layoutRoot)
  if (layoutRoot) {
    scene.remove(layoutRoot)
    disposeObject(layoutRoot)
  }
  visuals.clear()
  pickTargets.length = 0
  inspectionChannel.value = null
  angleGuides = null
  listenerVisual = null
  listeningRing = null
  targetRoot = null

  layoutRoot = new THREE.Group()
  scene.add(layoutRoot)
  addFloor(layoutRoot)
  listenerVisual = addListener(layoutRoot)
  angleGuides = createAngleGuides()
  angleGuides.visible = props.showAngles || props.placementMode
  layoutRoot.add(angleGuides)
  renderedSpeakers.value.forEach((speaker, index) => addSpeaker(layoutRoot!, speaker, index))
  syncTargetOverlay()
  updateVisualStates(false)
  syncMeasurementMarkers()
  const animateCamera = hadLayout && !props.placementMode
  if (!props.placementMode && (scanData.value || (props.showTargets && props.targets.length))) {
    fitCameraToScene(animateCamera)
  } else {
    applyInitialCameraPose(animateCamera)
  }
  updateAudioWaveBounds()
}

function reconcileLayout() {
  if (!scene) return
  if (!layoutRoot) {
    rebuildLayout()
    return
  }
  shadowMapDirty = true
  const now = window.performance.now()
  const speakers = renderedSpeakers.value
  const desiredIds = new Set<SpeakerChannelId>()

  speakers.forEach((speaker, index) => {
    desiredIds.add(speaker.id)
    const existing = visuals.get(speaker.id)
    if (existing) {
      existing.order = index
      existing.exiting = false
      animateSpeakerTransform(existing, speaker, now)
      if (existing.presence < 0.999 || existing.presenceTransition?.to !== 1) {
        animatePresence(existing, 1, now, SPEAKER_ENTER_DURATION)
      }
      return
    }
    addSpeaker(layoutRoot!, speaker, index)
  })

  visuals.forEach((visual, id) => {
    if (desiredIds.has(id) || visual.exiting) return
    visual.exiting = true
    animatePresence(visual, 0, now, SPEAKER_EXIT_DURATION)
  })

  if (angleGuides) {
    layoutRoot.remove(angleGuides)
    disposeObject(angleGuides)
  }
  angleGuides = createAngleGuides()
  angleGuides.visible = props.showAngles || props.placementMode
  layoutRoot.add(angleGuides)

  if (listenerVisual) {
    const targetHeightScale = (() => {
      const measuredEarHeight = scanData.value?.earHeight
      return measuredEarHeight && measuredEarHeight > 0.4
        ? THREE.MathUtils.clamp(measuredEarHeight / 0.88, 0.75, 1.4)
        : 1
    })()
    listenerVisual.heightScale = targetHeightScale
    animateGroupPosition(
      listenerVisual,
      new THREE.Vector3(
        listenerPosition.value[0],
        0,
        listenerPosition.value[2],
      ),
      now,
      LAYOUT_MOTION_DURATION,
    )
  }
  syncTargetOverlay()
  updateVisualStates(false)
  syncMeasurementMarkers()
  if (!props.placementMode && (scanData.value || (props.showTargets && props.targets.length))) {
    fitCameraToScene(true)
  } else {
    applyInitialCameraPose(true)
  }
  updateAudioWaveBounds()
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
    color: props.placementMode ? 0xe8edff : props.embedded ? 0xeaf3f6 : 0xe5eef2,
    metalness: 0.03,
    roughness: 0.9,
    transparent: true,
    opacity: props.placementMode ? 0.16 : props.embedded ? 0.52 : 0.94,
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
      color: props.placementMode ? 0xc9d6f6 : 0xa8c7d1,
      transparent: true,
      opacity: props.placementMode ? 0.18 : props.embedded ? 0.4 : 0.56,
      side: THREE.DoubleSide,
      depthWrite: false,
    }),
  )
  floorEdge.rotation.x = -Math.PI / 2
  floorEdge.position.y = -0.034
  floorEdge.renderOrder = 1
  root.add(floorEdge)

  const grid = new THREE.GridHelper(
    floorRadius * 2,
    gridDivisions,
    props.placementMode ? 0xd4def7 : 0x87b4c1,
    props.placementMode ? 0xdde5fa : 0xb5cbd3,
  )
  const materials = Array.isArray(grid.material) ? grid.material : [grid.material]
  materials.forEach((material) => {
    material.transparent = true
    material.opacity = props.placementMode ? 0.22 : props.embedded ? 0.16 : 0.24
    material.depthWrite = false
  })
  grid.position.y = -0.032
  grid.renderOrder = 1
  root.add(grid)

  listeningRing = new THREE.Mesh(
    new THREE.RingGeometry(0.35, 0.39, 64),
    new THREE.MeshBasicMaterial({
      color: props.placementMode ? 0x0092fe : 0x147f9c,
      transparent: true,
      opacity: props.placementMode ? 0.16 : props.embedded ? 0.52 : 0.62,
      side: THREE.DoubleSide,
      depthWrite: false,
      toneMapped: !props.placementMode,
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

  const shadow = createContactShadow(
    props.placementMode ? 0.72 : 1.15,
    props.placementMode ? 0.6 : 0.95,
    props.placementMode ? 0.16 : 0.28,
  )
  listener.add(shadow, body)
  root.add(listener)
  return {
    group: listener,
    body,
    material: bodyMaterial,
    shadowMaterial: shadow.material as THREE.MeshBasicMaterial,
    heightScale,
    presence: reducedMotion ? 1 : 0,
    presenceTransition: reducedMotion
      ? undefined
      : {
          startedAt: window.performance.now(),
          duration: SPEAKER_ENTER_DURATION,
          delay: 0,
          from: 0,
          to: 1,
        },
    appliedPresence: -1,
    appliedHeightScale: -1,
    appliedPlacementMode: null,
    appliedVisible: true,
    appliedPositionX: Number.POSITIVE_INFINITY,
    appliedPositionZ: Number.POSITIVE_INFINITY,
  }
}

function createAngleGuides() {
  const root = new THREE.Group()
  const [listenerX, , listenerZ] = listenerPosition.value
  const listener = new THREE.Vector3(listenerX, 0.025, listenerZ)
  for (const speaker of renderedSpeakers.value) {
    if (!isJointMeasuredSpeaker(speaker)) continue
    const isPlacementGuide = (
      props.placementMode
      && isPlacementHeroChannel(speaker.id)
    )
    const placementTone = isPlacementGuide ? placementToneFor(speaker.id) : null
    const target = new THREE.Vector3(speaker.position[0], 0.025, speaker.position[2])
    const geometry = new THREE.BufferGeometry().setFromPoints([listener, target])
    const material = new THREE.LineDashedMaterial({
      color: isPlacementGuide
        ? placementGuideColorForTone(placementTone)
        : 0x4b899b,
      dashSize: isPlacementGuide ? 0.17 : 0.12,
      gapSize: isPlacementGuide ? 0.12 : 0.1,
      transparent: true,
      opacity: isPlacementGuide
        ? 0.9
        : props.placementMode
          ? 0.06
          : props.embedded ? 0.26 : 0.36,
      depthWrite: false,
      toneMapped: !isPlacementGuide,
    })
    const line = new THREE.Line(geometry, material)
    line.computeLineDistances()
    line.renderOrder = isPlacementGuide ? 5 : 0
    line.userData.channelId = speaker.id
    line.userData.placementGuide = isPlacementGuide
    root.add(line)
  }
  return root
}

function syncPlacementGuideColors() {
  if (!angleGuides) return
  const active = effectiveActiveChannels.value
  angleGuides.children.forEach((child) => {
    if (!(child instanceof THREE.Line)) return
    const id = child.userData.channelId as SpeakerChannelId | undefined
    if (!id || !child.userData.placementGuide) return
    const material = child.material
    if (material instanceof THREE.LineDashedMaterial) {
      material.color.setHex(
        placementGuideColorForTone(placementModeToneForGuide(id)),
      )
      if (placementResultMode.value) {
        material.opacity = 0.9
      } else if (active.length) {
        material.opacity = active.includes(id) ? 0.92 : 0.22
      } else {
        material.opacity = 0.58
      }
    }
  })
}

function placementModeToneForGuide(id: SpeakerChannelId) {
  return props.placementMode ? placementToneFor(id) : null
}

function markPickTarget(object: THREE.Object3D, channelId: SpeakerChannelId) {
  object.userData.channelId = channelId
  pickTargets.push(object)
}

function speakerTransformTarget(speaker: DisplaySpeaker): SpeakerTransform {
  const scan = speaker.scan
  const dimensions = dimensionsForSpeaker(speaker.kind)
  const bodyTop = SPEAKER_BODY_BOTTOM + dimensions.height
  const scaleY = scan ? Math.min(1, scan.y / bodyTop) : 1
  const baseY = scan ? scan.y - bodyTop * scaleY : speaker.position[1]
  const target = new THREE.Object3D()
  target.position.set(
    scan ? scan.x : speaker.position[0],
    baseY,
    scan ? scan.z : speaker.position[2],
  )
  if (scan) {
    target.rotation.y = THREE.MathUtils.degToRad(scan.yaw)
    target.translateZ(-dimensions.depth / 2)
    target.scale.set(1, scaleY, 1)
  } else {
    target.lookAt(
      listenerPosition.value[0],
      0,
      listenerPosition.value[2],
    )
  }
  return {
    position: target.position.clone(),
    quaternion: target.quaternion.clone(),
    scale: target.scale.clone(),
  }
}

function applyTransform(target: THREE.Object3D, transform: SpeakerTransform) {
  target.position.copy(transform.position)
  target.quaternion.copy(transform.quaternion)
  target.scale.copy(transform.scale)
}

function addSpeaker(
  root: THREE.Group,
  speaker: DisplaySpeaker,
  order: number,
  enterDelay = order * SPEAKER_ENTER_STAGGER,
) {
  const scan = speaker.scan
  const dimensions = dimensionsForSpeaker(speaker.kind)
  const bodyBottom = SPEAKER_BODY_BOTTOM
  const bodyCenterY = bodyBottom + dimensions.height / 2
  const bodyTop = bodyBottom + dimensions.height
  const scaleY = scan ? Math.min(1, scan.y / bodyTop) : 1
  const baseY = scan ? scan.y - bodyTop * scaleY : speaker.position[1]
  const group = new THREE.Group()
  applyTransform(group, speakerTransformTarget(speaker))
  group.userData.channelId = speaker.id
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
      color: props.placementMode
        ? placementColorForTone(placementToneFor(speaker.id))
        : 0x0d8aa7,
      transparent: true,
      opacity: props.placementMode ? 0.96 : 0.78,
      side: THREE.DoubleSide,
      depthWrite: false,
      toneMapped: !props.placementMode,
    }),
  )
  halo.rotation.x = -Math.PI / 2
  halo.position.y = (-0.018 - baseY) / scaleY
  halo.renderOrder = 4
  halo.visible = false
  group.add(halo)

  const inspectRing = new THREE.Mesh(
    new THREE.RingGeometry(
      footprint.outer + (props.placementMode ? 0.095 : 0.105),
      footprint.outer + (props.placementMode ? 0.145 : 0.122),
      56,
    ),
    new THREE.MeshBasicMaterial({
      color: 0x356b79,
      transparent: true,
      opacity: props.placementMode ? 0.92 : 0.58,
      side: THREE.DoubleSide,
      depthWrite: false,
      toneMapped: !props.placementMode,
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
      color: props.placementMode
        ? placementColorForTone(placementToneFor(speaker.id))
        : 0x0b86a3,
      transparent: true,
      opacity: 0.94,
      side: THREE.DoubleSide,
      depthTest: false,
      depthWrite: false,
      toneMapped: !props.placementMode,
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
    {
      material: halo.material,
      opacity: props.placementMode ? 0.96 : 0.78,
      depthWrite: false,
    },
    {
      material: inspectRing.material,
      opacity: props.placementMode ? 0.92 : 0.58,
      depthWrite: false,
    },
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
    presence: reducedMotion ? 1 : 0,
    presenceTransition: reducedMotion
      ? undefined
      : {
          startedAt: window.performance.now(),
          duration: SPEAKER_ENTER_DURATION,
          delay: enterDelay,
          from: 0,
          to: 1,
        },
    stateOpacity: 1,
    appliedPresence: -1,
    appliedEffectiveOpacity: -1,
    appliedVisible: true,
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

interface PresenceTarget {
  presence: number
  presenceTransition?: PresenceTransition
}

interface MotionTarget {
  group: THREE.Group
  motionTransition?: TransformTransition
}

function animatePresence(
  target: PresenceTarget,
  to: number,
  now: number,
  duration: number,
  delay = 0,
) {
  if (target.presenceTransition?.to === to) return
  const from = target.presence
  if (reducedMotion || Math.abs(from - to) < 0.001) {
    target.presence = to
    target.presenceTransition = undefined
    return
  }
  target.presenceTransition = {
    startedAt: now,
    duration,
    delay,
    from,
    to,
  }
  requestRender()
}

function animateObjectTransform(
  target: MotionTarget,
  toPosition: THREE.Vector3,
  toQuaternion: THREE.Quaternion,
  toScale: THREE.Vector3,
  now: number,
  duration: number,
) {
  const group = target.group
  const samePosition = group.position.distanceToSquared(toPosition) < 1e-6
  const sameRotation = group.quaternion.angleTo(toQuaternion) < 1e-4
  const sameScale = group.scale.distanceToSquared(toScale) < 1e-6
  if (reducedMotion || (samePosition && sameRotation && sameScale)) {
    target.motionTransition = undefined
    group.position.copy(toPosition)
    group.quaternion.copy(toQuaternion)
    group.scale.copy(toScale)
    return
  }
  target.motionTransition = {
    startedAt: now,
    duration,
    fromPosition: group.position.clone(),
    toPosition: toPosition.clone(),
    fromQuaternion: group.quaternion.clone(),
    toQuaternion: toQuaternion.clone(),
    fromScale: group.scale.clone(),
    toScale: toScale.clone(),
  }
  requestRender()
}

function animateSpeakerTransform(
  visual: SpeakerVisual,
  speaker: DisplaySpeaker,
  now: number,
) {
  const target = speakerTransformTarget(speaker)
  animateObjectTransform(
    visual,
    target.position,
    target.quaternion,
    target.scale,
    now,
    LAYOUT_MOTION_DURATION,
  )
}

function animateGroupPosition(
  target: ListenerVisual,
  toPosition: THREE.Vector3,
  now: number,
  duration: number,
) {
  animateObjectTransform(
    target,
    toPosition,
    target.group.quaternion.clone(),
    target.group.scale.clone(),
    now,
    duration,
  )
}

function updatePresence(target: PresenceTarget, now: number): boolean {
  const transition = target.presenceTransition
  if (!transition) return false
  const raw = Math.min(
    1,
    Math.max(0, (now - transition.startedAt - transition.delay) / transition.duration),
  )
  const eased = easeOutCubic(raw)
  target.presence = transition.from + (transition.to - transition.from) * eased
  if (raw >= 1) {
    target.presence = transition.to
    target.presenceTransition = undefined
    return false
  }
  return true
}

function updateObjectTransform(target: MotionTarget, now: number): boolean {
  const transition = target.motionTransition
  if (!transition) return false
  const raw = Math.min(
    1,
    Math.max(0, (now - transition.startedAt) / transition.duration),
  )
  const eased = easeInOutCubic(raw)
  target.group.position.lerpVectors(
    transition.fromPosition,
    transition.toPosition,
    eased,
  )
  target.group.quaternion.slerpQuaternions(
    transition.fromQuaternion,
    transition.toQuaternion,
    eased,
  )
  target.group.scale.lerpVectors(transition.fromScale, transition.toScale, eased)
  shadowMapDirty = true
  if (raw >= 1) {
    target.group.position.copy(transition.toPosition)
    target.group.quaternion.copy(transition.toQuaternion)
    target.group.scale.copy(transition.toScale)
    target.motionTransition = undefined
    return false
  }
  return true
}

function applyVisualPresentation(visual: SpeakerVisual, now: number): boolean {
  let active = updatePresence(visual, now)
  if (updateObjectTransform(visual, now)) active = true
  const presence = visual.presence
  if (Math.abs(presence - visual.appliedPresence) > 1e-4) {
    visual.appliedPresence = presence
    visual.model.position.y = -SPEAKER_ENTER_OFFSET * (1 - presence)
    visual.model.scale.setScalar(
      SPEAKER_ENTER_SCALE + (1 - SPEAKER_ENTER_SCALE) * presence,
    )
    visual.model.rotation.y = (
      (1 - presence) * (visual.order % 2 === 0 ? -0.045 : 0.045)
    )
    shadowMapDirty = true
  }
  const fade = visual.opacityTransition
  if (fade) {
    const t = easeOutCubic((now - fade.start) / 320)
    visual.stateOpacity = fade.from + (fade.to - fade.from) * t
    if (t >= 1) {
      visual.stateOpacity = fade.to
      visual.opacityTransition = undefined
    } else {
      active = true
    }
  }
  const effectiveOpacity = visual.stateOpacity * presence
  const visible = effectiveOpacity > 0.0005
  if (visual.appliedVisible !== visible) {
    visual.appliedVisible = visible
    visual.group.visible = visible
    shadowMapDirty = true
  }
  if (Math.abs(effectiveOpacity - visual.appliedEffectiveOpacity) > 1e-4) {
    visual.appliedEffectiveOpacity = effectiveOpacity
    const depthWrite = effectiveOpacity > 0.96
    visual.opacityBindings.forEach((binding) => {
      binding.material.opacity = binding.opacity * effectiveOpacity
      binding.material.depthWrite = binding.depthWrite && depthWrite
    })
  }
  return active
}

function applyListenerPresentation(now: number): boolean {
  if (!listenerVisual) return false
  let active = updatePresence(listenerVisual, now)
  if (updateObjectTransform(listenerVisual, now)) active = true
  const presence = listenerVisual.presence
  if (
    Math.abs(presence - listenerVisual.appliedPresence) > 1e-4
    || Math.abs(listenerVisual.heightScale - listenerVisual.appliedHeightScale) > 1e-4
    || props.placementMode !== listenerVisual.appliedPlacementMode
  ) {
    listenerVisual.appliedPresence = presence
    listenerVisual.appliedHeightScale = listenerVisual.heightScale
    listenerVisual.appliedPlacementMode = props.placementMode
    const presenceScale = 0.92 + 0.08 * presence
    const detailScale = props.placementMode ? 0.72 : 1
    listenerVisual.body.position.y = -0.07 * (1 - presence)
    listenerVisual.body.scale.set(
      presenceScale * detailScale,
      presenceScale * listenerVisual.heightScale * detailScale,
      presenceScale * detailScale,
    )
    listenerVisual.material.opacity = (
      (props.placementMode ? 0.94 : 0.88) * presence
    )
    listenerVisual.material.depthWrite = presence > 0.97
    listenerVisual.shadowMaterial.opacity = (
      (props.placementMode ? 0.16 : 0.28) * presence
    )
    shadowMapDirty = true
  }
  const visible = presence > 0.0005
  if (listenerVisual.appliedVisible !== visible) {
    listenerVisual.appliedVisible = visible
    listenerVisual.group.visible = visible
    shadowMapDirty = true
  }
  if (listeningRing) {
    const positionX = listenerVisual.group.position.x
    const positionZ = listenerVisual.group.position.z
    if (
      Math.abs(positionX - listenerVisual.appliedPositionX) > 1e-4
      || Math.abs(positionZ - listenerVisual.appliedPositionZ) > 1e-4
    ) {
      listenerVisual.appliedPositionX = positionX
      listenerVisual.appliedPositionZ = positionZ
      listeningRing.position.set(positionX, -0.021, positionZ)
    }
  }
  return active
}

function removeSpeakerVisual(id: SpeakerChannelId, visual: SpeakerVisual) {
  shadowMapDirty = true
  if (visual.group.parent) visual.group.parent.remove(visual.group)
  const descendants = new Set<THREE.Object3D>()
  visual.group.traverse((object) => descendants.add(object))
  for (let index = pickTargets.length - 1; index >= 0; index -= 1) {
    if (descendants.has(pickTargets[index])) pickTargets.splice(index, 1)
  }
  disposeObject(visual.group)
  if (visuals.get(id) === visual) visuals.delete(id)
}

function setVisualState(visual: SpeakerVisual, id: SpeakerChannelId, now: number) {
  const isPlacement = props.placementMode
  const isPlacementHero = isPlacement && isPlacementHeroChannel(id)
  const isActive = effectiveActiveChannels.value.includes(id)
    && (!isPlacement || isPlacementHero)
  const isInactive = inactiveChannelSet.value.has(id)
  const isInspected = !props.verificationMode && inspectionChannel.value === id
  const placementTone = props.placementMode ? placementToneFor(id) : null
  const placementAccent = placementColorForTone(placementTone, isActive)
  const isDimmed = isPlacement ? !isPlacementHero && !isActive : isInactive
  const placementHasActive = effectiveActiveChannels.value.some(
    channel => isJointMeasuredChannel(channel),
  )
  const isVerificationSelected = (
    props.verificationMode
    && props.verificationSpeakerId === id
  )

  visual.cabinetMaterials.forEach((material) => {
    material.color.setHex(isActive ? 0xfff4e4 : isDimmed ? 0xc7ccce : 0xffffff)
    material.emissive.setHex(
      isActive ? (props.placementMode ? 0x004de6 : 0x0c6074) : 0x000000,
    )
    material.emissiveIntensity = isActive ? (props.placementMode ? 0.2 : 0.18) : 0
    material.roughness = isActive ? 0.42 : isDimmed ? 0.7 : 0.48
  })
  visual.baffleMaterials.forEach((material) => {
    material.color.setHex(isActive ? 0x273942 : isDimmed ? 0x98a2a7 : 0x30383e)
    material.emissive.setHex(
      isActive
        ? (props.placementMode ? 0x0052ff : 0x0b6d84)
        : !isDimmed && isInspected ? 0x0d4b5b : 0x000000,
    )
    material.emissiveIntensity = isActive
      ? (props.placementMode ? 0.54 : 0.48)
      : !isDimmed && isInspected ? 0.16 : 0
    material.roughness = isActive ? 0.68 : isDimmed ? 0.82 : 0.78
  })
  visual.coneMaterials.forEach((material) => {
    material.color.setHex(isActive ? 0x3f5a65 : isDimmed ? 0xb3bcc0 : 0x3d474d)
    material.emissive.setHex(
      isActive
        ? (props.placementMode ? 0x0092fe : 0x0c819c)
        : !isDimmed && isInspected ? 0x0b5568 : 0x000000,
    )
    material.emissiveIntensity = isActive
      ? (props.placementMode ? 0.54 : 0.46)
      : !isDimmed && isInspected ? 0.12 : 0
    material.roughness = isActive ? 0.56 : isDimmed ? 0.72 : 0.64
  })
  visual.trimMaterials.forEach((material) => {
    material.color.setHex(
      isActive
        ? (props.placementMode ? 0x6eb4ff : 0x68bdd0)
        : isDimmed ? 0xbbc3c6 : isInspected ? 0x69b3c3 : 0xb0bcc1,
    )
    material.emissive.setHex(
      isActive
        ? (props.placementMode ? 0x008cff : 0x0b7892)
        : !isDimmed && isInspected ? 0x0b5d72 : 0x000000,
    )
    material.emissiveIntensity = isActive
      ? (props.placementMode ? 0.72 : 0.65)
      : !isDimmed && isInspected ? 0.22 : 0
    material.roughness = isActive ? 0.24 : isDimmed ? 0.4 : 0.26
  })

  visual.halo.material.color.setHex(
    props.placementMode
      ? placementAccent
      : isVerificationSelected && !isActive ? 0x0162fe : 0x0d8aa7,
  )
  visual.halo.visible = props.placementMode
    ? isPlacementHero
    : isActive || isVerificationSelected
  visual.beacon.material.color.setHex(
    props.placementMode ? placementAccent : 0x0b86a3,
  )
  visual.beacon.visible = props.placementMode
    ? !placementResultMode.value && isPlacementHero && isActive
    : isActive
  visual.inspectRing.material.color.setHex(
    placementResultMode.value
      ? PLACEMENT_AMBER
      : props.placementMode
        ? placementColorForTone(placementTone, true)
        : 0x356b79,
  )
  visual.inspectRing.visible = isInspected
  let target = 1
  if (props.placementMode) {
    if (!isPlacementHero) target = 0.1
    else if (placementResultMode.value) target = 1
    else if (placementHasActive) target = isActive ? 1 : 0.6
    else target = 0.94
  } else if (isInactive) {
    target = 0.32
  }
  if (reducedMotion) {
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
  syncPlacementGuideColors()
  if (allowPulse && !props.placementMode) triggerHighlightPulse()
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
  stageWidth = width
  stageHeight = height
  syncRenderResolution()
  camera.aspect = width / height
  const shouldFitScene = (
    !cameraUserMoved
    && !props.placementMode
    && (scanData.value || (props.showTargets && props.targets.length))
  )
  // Fit the full ring in the available area while preserving the orbit and user zoom.
  if (props.placementMode) {
    applyPlacementCameraPose(true)
  } else if (shouldFitScene) {
    camera.updateProjectionMatrix()
    if (layoutRoot) fitCameraToScene(true)
  } else {
    if (sceneCameraAnimation) {
      if (props.embedded) {
        sceneCameraAnimation.to.zoom = Math.min(0.8, camera.aspect * 0.72)
      }
    } else if (props.embedded) {
      camera.zoom = Math.min(0.8, camera.aspect * 0.72)
    }
    camera.updateProjectionMatrix()
  }
  requestRender()
}

function hasActiveVisual() {
  for (const visual of visuals.values()) {
    if (visual.group.visible && visual.halo.visible) return true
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

function updateVisualAnimations(now: number) {
  let active = false
  visuals.forEach((visual, id) => {
    const animating = (
      visual.presenceTransition
      || visual.motionTransition
      || visual.opacityTransition
      || visual.exiting
    )
    if (animating && applyVisualPresentation(visual, now)) active = true
    if (
      visual.exiting
      && !visual.presenceTransition
      && visual.presence <= 0.001
    ) {
      removeSpeakerVisual(id, visual)
    }
  })
  if (
    listenerVisual
    && (listenerVisual.presenceTransition || listenerVisual.motionTransition)
    && applyListenerPresentation(now)
  ) {
    active = true
  }
  return active
}

function renderFrame(now = window.performance.now()) {
  animationFrame = 0
  if (!renderer || !scene || !camera) return
  frameRunning = true
  if (resizePending) {
    resizePending = false
    resize()
  }
  const placementCameraActive = updatePlacementCamera(now)
  const sceneCameraActive = updateSceneCamera(now)
  const cameraActive = placementCameraActive || sceneCameraActive
  const controlsChanged = cameraActive ? false : controls?.update() ?? false
  const audioWaveActive = audioWaveAnimating && !reducedMotion
    ? updateAnimatedAudioWave(now)
    : false
  const transitionActive = updateVisualAnimations(now)
  const placementTesting = (
    props.placementMode
    && !placementResultMode.value
    && effectiveActiveChannels.value.length > 0
  )
  const placementPulseActive = !reducedMotion && placementTesting
  const timedPulseActive = (
    !reducedMotion
    && !props.placementMode
    && hasActiveVisual()
    && now < pulseUntil
  )
  const pulseActive = placementPulseActive || timedPulseActive
  const pulseProgress = placementPulseActive
    ? (now % HIGHLIGHT_PULSE_DURATION) / HIGHLIGHT_PULSE_DURATION
    : timedPulseActive
      ? Math.min(1, Math.max(0, (now - pulseStartedAt) / HIGHLIGHT_PULSE_DURATION))
      : 1
  const pulseStrength = props.placementMode ? 0.12 : 0.09
  const pulseScale = pulseActive
    ? 1 + Math.sin(pulseProgress * Math.PI) * pulseStrength
    : 1

  visuals.forEach((visual, id) => {
    if (pulseActive || pulseVisualApplied) {
      const followsPulse = (
        !props.placementMode
        || effectiveActiveChannels.value.includes(id)
      )
      const visualScale = followsPulse ? pulseScale : 1
      if (visual.halo.visible) visual.halo.scale.setScalar(visualScale)
      if (visual.beacon.visible) visual.beacon.scale.setScalar(visualScale)
    }
    if (visual.beacon.visible) visual.beacon.lookAt(camera!.position)
  })
  pulseVisualApplied = pulseActive
  measurementLayer?.faceCamera(camera)
  if (transitionActive || shadowMapDirty) {
    renderer.shadowMap.needsUpdate = true
    shadowMapDirty = false
  }
  syncRenderResolution()
  renderer.render(scene, camera)
  projectPins(camera)
  projectPlacementLabels(camera)
  projectReadouts(camera)
  projectVerificationMarkers(camera)
  frameRunning = false

  if (controlsChanged || pulseActive || transitionActive || cameraActive || audioWaveActive) {
    requestRender()
  }
}

let press: { x: number, y: number } | null = null
function beginInspection(event: PointerEvent) {
  press = event.isPrimary ? { x: event.clientX, y: event.clientY } : null
}
function inspectSpeaker(event: PointerEvent) {
  const start = press
  press = null
  if (!start || Math.hypot(start.x - event.clientX, start.y - event.clientY) > 5) return
  if (
    !canvas.value
    || !camera
    || (!canActivateSpeaker.value && !placementResultMode.value)
  ) return
  const rect = canvas.value.getBoundingClientRect()
  pointer.x = ((event.clientX - rect.left) / rect.width) * 2 - 1
  pointer.y = -((event.clientY - rect.top) / rect.height) * 2 + 1
  raycaster.setFromCamera(pointer, camera)
  const match = raycaster.intersectObjects(pickTargets, true)[0]
  const channelId = match?.object.userData.channelId as SpeakerChannelId | undefined
  if (!channelId) {
    if (placementResultMode.value) closePlacementResultDetail()
    return
  }
  if (placementResultMode.value) togglePlacementResultInspection(channelId)
  else activateSpeaker(channelId)
}

function togglePlacementResultInspection(channelId: SpeakerChannelId) {
  if (!placementResultMode.value || !isPlacementHeroChannel(channelId)) return
  const nextChannel = inspectionChannel.value === channelId ? null : channelId
  inspectionChannel.value = nextChannel
  placementDetailAnchor = null
  placementDetailAnchorChannel = null
  placementDetailSide.value = nextChannel
    ? preferredPlacementDetailSide(nextChannel)
    : null
  animatePlacementCamera(nextChannel)
  nextTick(() => {
    positionPlacementDetail()
    requestRender()
  })
  updateVisualStates()
}

function closePlacementResultDetail() {
  if (!inspectionChannel.value) return
  inspectionChannel.value = null
  placementDetailAnchor = null
  placementDetailAnchorChannel = null
  placementDetailSide.value = null
  animatePlacementCamera(null)
  updateVisualStates()
  requestRender()
}

function handlePlacementOutsidePointer(event: PointerEvent) {
  if (!placementResultMode.value || !inspectionChannel.value) return
  const target = event.target
  if (!(target instanceof Element)) return
  if (
    target.closest('.placement-result-detail')
    || target.closest('.placement-result-marker')
    || target.closest('.fallback-speaker')
    || target.closest('canvas')
  ) return
  closePlacementResultDetail()
}

function handlePlacementKeydown(event: KeyboardEvent) {
  if (event.key !== 'Escape') return
  if (!placementResultMode.value || !inspectionChannel.value) return
  event.preventDefault()
  closePlacementResultDetail()
}

function activateSpeaker(channelId: SpeakerChannelId) {
  if (placementResultMode.value) {
    togglePlacementResultInspection(channelId)
    return
  }
  if (!canActivateSpeaker.value) return
  if (props.verificationMode) {
    emit('speaker-activate', channelId)
    return
  }
  selectInspection(channelId, true)
}

function selectInspection(channelId: SpeakerChannelId, audition = false) {
  if (placementResultMode.value) {
    togglePlacementResultInspection(channelId)
    return
  }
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
  if (placementResultMode.value) return
  auditionError.value = ''
  if (props.liveAudition && props.auditionOutputDeviceId) {
    try {
      await auditionUpmixChannel(props.auditionOutputDeviceId, channelId)
    } catch (error) {
      auditionError.value = error instanceof Error ? error.message : String(error)
    }
    return
  }
  if (props.hdmiAudition) {
    hdmiAuditionChannel.value = channelId
    return
  }
  if (auditionBusy.value) return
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

function closeHdmiAudition() {
  hdmiAuditionChannel.value = null
}

watch(() => [props.auditionOutputDeviceId, props.layout], () => {
  auditionError.value = ''
})
watch(() => props.hdmiAudition, (enabled) => {
  auditionError.value = ''
  if (!enabled) closeHdmiAudition()
})

function fallbackPosition(position: [number, number, number]) {
  return {
    left: `${Math.max(8, Math.min(92, 50 + position[0] * 13))}%`,
    top: `${Math.max(8, Math.min(88, 48 + position[2] * 11))}%`,
  }
}

function fallbackSpeakerPosition(speaker: DisplaySpeaker) {
  if (props.placementMode && isPlacementHeroChannel(speaker.id)) {
    const isCenter = speaker.id === 'center'
    const isSurround = speaker.id === 'surround-left' || speaker.id === 'surround-right'
    return {
      left: speaker.position[0] < 0
        ? isSurround ? '27%' : '34%'
        : speaker.position[0] > 0
          ? isSurround ? '73%' : '66%'
          : '50%',
      top: isCenter ? '34%' : isSurround ? '56%' : '34%',
    }
  }
  return fallbackPosition(speaker.position)
}

function fallbackPlacementLabelPosition(speaker: DisplaySpeaker) {
  const position = fallbackPosition(speaker.position)
  return {
    left: position.left,
    top: `${Math.max(6, Number.parseFloat(position.top) - 11)}%`,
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
  [() => props.layout, () => props.roomScan],
  () => {
    if (props.placementMode) rebuildLayout()
    else reconcileLayout()
  },
  { deep: true },
)
watch(
  () => props.placementMode,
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
  if (angleGuides) angleGuides.visible = props.showAngles || props.placementMode
  requestRender()
})
watch(
  () => props.measurementMarkers,
  () => syncMeasurementMarkers(),
  { deep: true },
)
watch(
  () => props.placementSummary,
  () => {
    if (props.placementMode) {
      inspectionChannel.value = null
      placementDetailAnchor = null
      placementDetailAnchorChannel = null
      placementDetailSide.value = null
      applyPlacementCameraPose()
      updateVisualStates(false)
    }
  },
  { deep: true },
)
watch(
  () => inspectionChannel.value,
  () => {
    if (!placementResultMode.value) return
    nextTick(() => {
      positionPlacementDetail()
      requestRender()
    })
  },
)

onMounted(() => {
  initializeScene()
  document.addEventListener('pointerdown', handlePlacementOutsidePointer, true)
  document.addEventListener('keydown', handlePlacementKeydown)
  pollAudioWave()
  audioWavePollTimer = window.setInterval(pollAudioWave, AUDIO_WAVE_POLL_MS)
})
onUnmounted(() => {
  document.removeEventListener('pointerdown', handlePlacementOutsidePointer, true)
  document.removeEventListener('keydown', handlePlacementKeydown)
  if (audioWavePollTimer !== null) window.clearInterval(audioWavePollTimer)
  audioWavePollTimer = null
  if (animationFrame) window.cancelAnimationFrame(animationFrame)
  animationFrame = 0
  frameRunning = false
  audioWaveAnimating = false
  if (audioWaveMesh) {
    scene?.remove(audioWaveMesh)
    audioWaveMesh.geometry.dispose()
    audioWaveMesh.material.dispose()
    audioWaveMesh = null
  }
  placementCameraAnimation = null
  sceneCameraAnimation = null
  resizeObserver?.disconnect()
  controls?.removeEventListener('change', handleControlChange)
  controls?.removeEventListener('start', handleControlStart)
  controls?.removeEventListener('end', handleControlEnd)
  controls?.dispose()
  clearResolutionRestoreTimer()
  controlInteractionActive = false
  dragResolutionActive = false
  overlayElementCache.clear()
  pulseVisualApplied = false
  measurementLayer?.dispose()
  if (measurementLayer?.group.parent) measurementLayer.group.parent.remove(measurementLayer.group)
  measurementLayer = null
  if (layoutRoot) disposeObject(layoutRoot)
  targetRoot = null
  angleGuides = null
  listenerVisual = null
  listeningRing = null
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
  background: var(--scene-canvas);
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
.stage { position: relative; height: 310px; background: var(--scene-canvas); }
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
  width: 31px;
  height: 31px;
  transform: translate(13px, -8px);
  border-radius: 50%;
  background: #2eaa50;
  box-shadow: 0 0 0 2px rgba(255, 255, 255, .92), 0 3px 9px rgba(24, 105, 48, .24);
  color: #fff;
}
.verification-check svg,
.fallback-check svg {
  fill: none;
  stroke: currentColor;
  stroke-width: 2.5;
  stroke-linecap: round;
  stroke-linejoin: round;
}
.verification-check svg {
  width: 31px;
  height: 31px;
}
.fallback-check svg {
  width: 17px;
  height: 17px;
}
.placement-labels {
  position: absolute;
  inset: 0;
  z-index: 4;
  overflow: hidden;
  pointer-events: none;
}
.placement-label {
  position: absolute;
  transform: translate(-50%, -100%);
  color: #0052ff;
  font-size: clamp(17px, 1.7vw, 23px);
  font-weight: 650;
  line-height: 1.15;
  white-space: nowrap;
  transition: color 160ms ease, opacity 160ms ease;
}
.placement-label.active {
  color: #0047f2;
}
.placement-label.subdued { opacity: .38; }
.placement-result-markers {
  position: absolute;
  inset: 0;
  z-index: 6;
  overflow: hidden;
  pointer-events: none;
}
.placement-result-marker {
  position: absolute;
  margin: 0;
  padding: 3px 8px;
  translate: -50% calc(-100% + clamp(3px, .55vh, 6px));
  border: 0;
  border-radius: 8px;
  background: transparent;
  color: #0052ff;
  font: inherit;
  font-size: clamp(17px, 1.7vw, 23px);
  font-weight: 650;
  line-height: 1.15;
  white-space: nowrap;
  cursor: pointer;
  pointer-events: auto;
  transition:
    color 160ms ease,
    background-color 160ms ease,
    border-color 160ms ease;
}
.placement-result-marker:not(.has-bubble):hover {
  background: rgba(1, 100, 252, .07);
  color: #0046dc;
}
.placement-marker-passed {
  position: relative;
  display: inline-grid;
  place-items: center;
}
.placement-marker-check {
  display: inline-grid;
  flex: none;
  width: clamp(16px, 1.4vw, 19px);
  height: clamp(16px, 1.4vw, 19px);
  color: #2eb89c;
  place-items: center;
}
.placement-marker-passed .placement-marker-label {
  position: absolute;
  top: 50%;
  left: calc(100% + 6px);
  padding: 2px 6px;
  transform: translateY(-50%);
  border: 1px solid #d5e4ee;
  border-radius: 6px;
  background: rgba(255, 255, 255, .94);
  color: #24506a;
  font-size: clamp(12px, .95vw, 14px);
  font-weight: 600;
  line-height: 1.25;
  display: none;
  pointer-events: none;
  white-space: nowrap;
}
.placement-result-marker:not(.has-bubble):hover .placement-marker-passed .placement-marker-label,
.placement-result-marker:not(.has-bubble):focus-visible .placement-marker-passed .placement-marker-label {
  display: block;
}
.placement-marker-check svg {
  width: 100%;
  height: 100%;
  overflow: visible;
}
.placement-marker-check circle {
  fill: currentColor;
  stroke: none;
}
.placement-marker-check path {
  fill: none;
  stroke: #fff;
  stroke-width: 2.2;
  stroke-linecap: round;
  stroke-linejoin: round;
}
.placement-result-marker:focus-visible {
  outline: 2px solid #0164fc;
  outline-offset: 3px;
}
.placement-result-marker.has-bubble {
  display: flex;
  flex-direction: column;
  align-items: flex-start;
  box-sizing: border-box;
  min-width: clamp(150px, 16.6vw, 228px);
  translate: -50% calc(-100% + 1px);
  padding:
    clamp(5px, .75vh, 8px)
    clamp(10px, 1.1vw, 15px)
    clamp(5px, .65vh, 7px);
  border: 1px solid var(--marker-border);
  border-radius: 8px;
  background: var(--marker-bg);
  color: var(--marker-ink);
  line-height: 1;
  text-align: left;
}
.placement-result-marker.expanded {
  color: var(--marker-ink, #0052ff);
  background: rgba(255, 255, 255, .78);
  border-radius: 6px;
}
.placement-result-marker.has-bubble::after {
  position: absolute;
  top: 100%;
  left: 50%;
  width: 0;
  height: 0;
  transform: translateX(-50%);
  border-top: 8px solid var(--marker-border);
  border-right: 7px solid transparent;
  border-left: 7px solid transparent;
  content: '';
  pointer-events: none;
}
.placement-result-marker.has-bubble:hover {
  background: var(--marker-bg-hover);
}
.placement-result-marker.tone-balance {
  --marker-bg: #f1f7ff;
  --marker-bg-hover: #e8f2ff;
  --marker-border: #4b99f2;
  --marker-ink: #001bb2;
}
.placement-result-marker.tone-placement {
  --marker-bg: #fff7ec;
  --marker-bg-hover: #ffefd9;
  --marker-border: #efb34e;
  --marker-ink: #8c3c00;
}
.placement-marker-caption {
  font-size: clamp(14px, 1.45vw, 20px);
  font-weight: 600;
  line-height: 1.1;
}
.placement-marker-action {
  display: flex;
  align-items: center;
  gap: clamp(2px, .35vw, 5px);
  margin-top: clamp(2px, .55vh, 6px);
  font-size: clamp(17px, 1.75vw, 24px);
  font-weight: 650;
  line-height: 1.06;
}
.placement-marker-action svg {
  flex: none;
  width: clamp(13px, 1.15vw, 16px);
  height: clamp(13px, 1.15vw, 16px);
  fill: none;
  stroke: currentColor;
  stroke-width: 1.8;
  stroke-linecap: round;
  stroke-linejoin: round;
}
.placement-result-detail {
  --detail-accent: #0164fc;
  --detail-border: rgba(166, 189, 222, .72);
  --detail-bg: #fff;
  position: absolute;
  z-index: 9;
  box-sizing: border-box;
  width: clamp(240px, 28vw, 372px);
  padding: 14px 16px 15px 18px;
  border: 1px solid var(--detail-border);
  border-radius: 8px;
  background: var(--detail-bg);
  color: #284761;
  font-size: clamp(12.5px, 1.06vw, 15px);
  line-height: 1.55;
  pointer-events: auto;
}
.placement-result-detail.tone-balance {
  --detail-accent: #0060ed;
}
.placement-result-detail.tone-placement {
  --detail-accent: #d28a20;
}
.placement-result-detail.tone-passed {
  --detail-accent: #168d78;
}
.placement-result-detail-heading {
  display: flex;
  align-items: center;
  gap: 8px;
  padding-right: 28px;
}
.placement-detail-cabinet {
  display: grid;
  flex: none;
  width: 24px;
  height: 24px;
  color: var(--detail-accent);
  place-items: center;
}
.placement-detail-cabinet svg {
  width: 100%;
  height: 100%;
  fill: none;
  stroke: currentColor;
  stroke-width: 1.7;
  stroke-linecap: round;
  stroke-linejoin: round;
}
.placement-result-detail-heading strong {
  color: #163653;
  font-size: clamp(16px, 1.32vw, 19px);
  font-weight: 700;
  line-height: 1.35;
  white-space: nowrap;
}
.placement-detail-metric {
  margin: 8px 0 0;
  color: #193b58;
  font-size: clamp(13px, 1.16vw, 16px);
  font-weight: 650;
  line-height: 1.4;
  white-space: nowrap;
}
.placement-detail-advice {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  margin-top: 6px;
  color: #4a6279;
  font-size: clamp(12.5px, 1.02vw, 14px);
  line-height: 1.45;
}
.placement-detail-advice:first-of-type {
  margin-top: 9px;
}
.placement-detail-advice-icon {
  display: grid;
  flex: none;
  width: 18px;
  height: 18px;
  margin-top: 1px;
  color: #66819b;
  place-items: center;
}
.placement-detail-advice-icon svg {
  width: 100%;
  height: 100%;
  fill: none;
  stroke: currentColor;
  stroke-width: 1.55;
  stroke-linecap: round;
  stroke-linejoin: round;
}
.placement-result-detail .placement-detail-trim {
  display: flex;
  flex-direction: column;
  gap: 3px;
  margin-top: 12px;
  padding: 9px 11px;
  border-radius: 6px;
  background: rgba(1, 100, 252, .075);
  white-space: nowrap;
}
.placement-detail-trim-label {
  color: #3b6da8;
  font-size: clamp(11.5px, .9vw, 13px);
  font-weight: 500;
  line-height: 1.35;
}
.placement-detail-trim-value {
  color: #0052ff;
  font-size: clamp(13px, 1.1vw, 15.5px);
  font-weight: 650;
  line-height: 1.35;
}
.placement-result-detail-close {
  position: absolute;
  top: 8px;
  right: 8px;
  display: grid;
  width: 28px;
  height: 28px;
  padding: 0;
  border: 0;
  border-radius: 6px;
  background: transparent;
  color: #647b92;
  cursor: pointer;
  place-items: center;
}
.placement-result-detail-close:hover { background: rgba(23, 63, 113, .08); }
.placement-result-detail-close:focus-visible {
  outline: 2px solid var(--detail-accent);
  outline-offset: 1px;
}
.placement-result-detail-close svg {
  width: 17px;
  height: 17px;
  fill: none;
  stroke: currentColor;
  stroke-width: 1.7;
  stroke-linecap: round;
  stroke-linejoin: round;
}
@media (max-width: 1000px) {
  .placement-result-marker {
    padding: 2px 6px;
    font-size: 16px;
  }
  .placement-result-marker.has-bubble {
    min-width: 140px;
    padding: 4px 7px 3px;
    border-radius: 8px;
  }
  .placement-result-marker.has-bubble::after {
    border-top-width: 6px;
    border-right-width: 5px;
    border-left-width: 5px;
  }
  .placement-marker-caption { font-size: 12px; }
  .placement-marker-action {
    gap: 2px;
    margin-top: 1px;
    font-size: 15px;
  }
  .placement-marker-action svg {
    width: 11px;
    height: 11px;
  }
  .placement-result-detail {
    padding: 12px 12px 12px 14px;
  }
  .placement-detail-cabinet {
    width: 21px;
    height: 21px;
  }
  .placement-result-detail-heading strong {
    font-size: 15px;
  }
  .placement-detail-metric {
    margin-top: 7px;
    font-size: 12.5px;
  }
  .placement-detail-advice {
    gap: 6px;
    margin-top: 5px;
    font-size: 12px;
    line-height: 1.42;
  }
  .placement-detail-advice:first-of-type {
    margin-top: 8px;
  }
  .placement-detail-advice-icon {
    width: 16px;
    height: 16px;
  }
  .placement-result-detail .placement-detail-trim {
    margin-top: 10px;
    padding: 8px 10px;
  }
  .placement-detail-trim-label {
    font-size: 11.5px;
  }
  .placement-detail-trim-value {
    font-size: 12.5px;
  }
  .fallback-result-bubble {
    min-width: 0;
    padding: 4px 7px 3px;
    border-radius: 8px;
  }
  .fallback-result-bubble span { font-size: 12px; }
  .fallback-result-bubble strong {
    margin-top: 1px;
    font-size: 15px;
  }
}
canvas { display: block; width: 100%; height: 100%; cursor: grab; touch-action: none; }
canvas:active { cursor: grabbing; }
.speaker-layout.placement-mode canvas,
.speaker-layout.placement-mode canvas:active { cursor: default; }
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
.speaker-layout.placement-mode .fallback-speaker.placement-muted {
  opacity: .14;
  filter: saturate(.35);
}
.speaker-layout.embedded.placement-mode .fallback-speaker.placement-hero,
.speaker-layout.embedded.placement-mode .fallback-speaker.placement-hero.active {
  --fallback-placement-ring: #0092fe;
  width: auto;
  min-width: 68px;
  height: 38px;
  padding: 0 12px;
  border: 0;
  background: transparent;
  box-shadow: none;
  color: #0052ff;
  font-size: clamp(17px, 1.7vw, 23px);
  font-weight: 650;
  letter-spacing: 0;
}
.speaker-layout.embedded.placement-mode .fallback-speaker.placement-hero.placement-tone-passed {
  --fallback-placement-ring: #2eb89c;
}
.speaker-layout.embedded.placement-mode .fallback-speaker.placement-hero.placement-tone-placement {
  --fallback-placement-ring: #f8b015;
}
.fallback-placement-name {
  position: relative;
  display: inline-grid;
  place-items: center;
}
.fallback-passed-label {
  position: absolute;
  top: 50%;
  left: calc(100% + 6px);
  padding: 2px 6px;
  transform: translateY(-50%);
  border: 1px solid #d5e4ee;
  border-radius: 6px;
  background: rgba(255, 255, 255, .94);
  color: #24506a;
  font-size: clamp(12px, .95vw, 14px);
  font-weight: 600;
  line-height: 1.25;
  opacity: 0;
  visibility: hidden;
  pointer-events: none;
  transition: opacity 120ms ease;
  white-space: nowrap;
}
.fallback-speaker:hover .fallback-passed-label,
.fallback-speaker:focus-visible .fallback-passed-label,
.fallback-speaker.inspected .fallback-passed-label {
  opacity: 1;
  visibility: visible;
}
.speaker-layout.placement-mode .fallback-speaker.placement-hero::after {
  position: absolute;
  top: calc(100% + 18px);
  left: 50%;
  width: min(12vw, 112px);
  height: 38px;
  transform: translateX(-50%);
  border: 4px solid var(--fallback-placement-ring);
  border-radius: 50%;
  content: '';
  pointer-events: none;
}
.fallback-result-bubble {
  --fallback-bubble-bg: #f1f7ff;
  --fallback-bubble-border: #4b99f2;
  --fallback-bubble-ink: #001bb2;
  position: absolute;
  bottom: calc(100% + clamp(10px, 4.8vh, 52px));
  left: 50%;
  display: flex;
  flex-direction: column;
  align-items: flex-start;
  box-sizing: border-box;
  min-width: clamp(140px, 20.1vw, 276px);
  padding:
    clamp(5px, .8vh, 9px)
    clamp(14px, 1.65vw, 23px)
    clamp(5px, .7vh, 8px);
  transform: translateX(-50%);
  border: 1px solid var(--fallback-bubble-border);
  border-radius: 8px;
  background: var(--fallback-bubble-bg);
  color: var(--fallback-bubble-ink);
  line-height: 1;
  text-align: left;
  white-space: nowrap;
  pointer-events: auto;
}
.fallback-result-bubble::after {
  position: absolute;
  top: 100%;
  left: 50%;
  width: 0;
  height: 0;
  transform: translateX(-50%);
  border-top: 7px solid var(--fallback-bubble-border);
  border-right: 6px solid transparent;
  border-left: 6px solid transparent;
  content: '';
}
.fallback-result-bubble.tone-placement {
  --fallback-bubble-bg: #fff7ec;
  --fallback-bubble-border: #efb34e;
  --fallback-bubble-ink: #8c3c00;
}
.fallback-result-bubble span {
  font-size: clamp(13px, 1.6vw, 22px);
  font-weight: 600;
  line-height: 1.1;
}
.fallback-result-bubble strong {
  margin-top: clamp(2px, .55vh, 6px);
  font-size: clamp(16px, 2.2vw, 30px);
  font-weight: 650;
  line-height: 1.06;
}
.speaker-layout.placement-mode .fallback-speaker.placement-hero.active::after {
  animation: placement-ring-pulse 820ms ease-in-out infinite;
}
@keyframes placement-ring-pulse {
  50% {
    transform: translateX(-50%) scale(1.1);
  }
}
@media (max-width: 640px) {
  .stage { height: 250px; }
  .view-hint { display: none; }
  .speaker-list { grid-template-columns: repeat(2, 1fr); }
}
@media (prefers-reduced-motion: reduce) {
  .speaker-list button, .fallback-speaker { transition: none; }
  .speaker-layout.placement-mode .fallback-speaker.placement-hero.active::after { animation: none; }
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
.placement-note .placement-note-close {
  display: grid;
  float: right;
  width: 24px;
  height: 24px;
  padding: 0;
  border: none;
  background: none;
  color: inherit;
  cursor: pointer;
  place-items: center;
}
.placement-note-close svg {
  width: 16px;
  height: 16px;
  fill: none;
  stroke: currentColor;
  stroke-width: 1.8;
  stroke-linecap: round;
  stroke-linejoin: round;
}
</style>
