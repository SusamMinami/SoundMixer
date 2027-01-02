import type { PlacementHint } from '../models/placementAdvice'
import type { MeasurementMarker } from '../models/measurementMarkers'
import type { JointResult } from '../models/jointPlacement'
import { computed, onScopeDispose, shallowRef } from 'vue'
import { layoutForDeviceType, type SpeakerChannelId, type SpeakerLayoutId } from '../models/speakerLayouts'
import { config } from './tuning'

interface SceneState {
  layout: SpeakerLayoutId
  auditionOutputDeviceId?: string | null
  liveAudition?: boolean
  hdmiAudition?: boolean
  activeChannels?: SpeakerChannelId[]
  showAngles?: boolean
  placementHints?: PlacementHint[]
  placementSummary?: JointResult
  inactiveChannels?: SpeakerChannelId[]
  measurementMarkers?: MeasurementMarker[]
  verificationMode?: boolean
  verificationSpeakerId?: SpeakerChannelId | null
  verifiedSpeakerIds?: SpeakerChannelId[]
  verificationBusy?: boolean
  onSpeakerActivate?: (channelId: SpeakerChannelId) => void
}

// Route components supply presentation state without mutating the tuning session.
export const workspaceOutput = shallowRef('')
const source = shallowRef<() => SceneState>()
export const speakerScene = computed<SceneState>(() =>
  source.value?.() ?? { layout: layoutForDeviceType(config.deviceType) },
)

export function useSpeakerScene(read: () => SceneState) {
  source.value = read
  onScopeDispose(() => {
    if (source.value === read) source.value = undefined
  })
}
