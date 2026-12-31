import type { ListeningMode } from '../services/backend'
import type { DeviceType } from '../stores/tuning'
import type { SpeakerLayoutId } from './speakerLayouts'

export type WizardRoute =
  | '/device'
  | '/channels'
  | '/connect'
  | '/ambient'
  | '/level'
  | '/placement'
  | '/subwoofer'
  | '/measure'
  | '/curve'
  | '/complete'

export function usesSubwooferSetup(deviceType: DeviceType | null): boolean {
  return deviceType === '2.1'
}

// The selected physical system and listening purpose determine one formal
// workflow at device confirmation; independent HDMI diagnostics are not part
// of it. Both navigation and visible progress derive from this ordered list.
export function wizardPlan(
  deviceType: DeviceType | null,
  listeningMode: ListeningMode,
): readonly WizardRoute[] {
  const steps: WizardRoute[] = ['/device', '/channels', '/connect', '/ambient', '/level']
  if (listeningMode !== 'whole-room') steps.push('/placement')
  // For 2.1 the system's bass-managed subwoofer has no discrete LFE output.
  // This is a planned integration step, not a later change of layout.
  if (usesSubwooferSetup(deviceType)) steps.push('/subwoofer')
  steps.push('/measure', '/curve', '/complete')
  return steps
}

export function wizardTotalSteps(
  deviceType: DeviceType | null,
  listeningMode: ListeningMode,
): number {
  return wizardPlan(deviceType, listeningMode).length
}

function stepInPlan(
  route: WizardRoute,
  deviceType: DeviceType | null,
  listeningMode: ListeningMode,
): number {
  return wizardPlan(deviceType, listeningMode).indexOf(route) + 1
}

function commonStep(route: WizardRoute): number {
  // All measurable variants share the first five routes.
  return stepInPlan(route, 'wired', 'fixed-position')
}

function adjacentRoute(
  route: WizardRoute,
  offset: -1 | 1,
  deviceType: DeviceType | null,
  listeningMode: ListeningMode,
  fallback: WizardRoute,
): WizardRoute {
  const plan = wizardPlan(deviceType, listeningMode)
  const index = plan.indexOf(route)
  return index >= 0 ? plan[index + offset] ?? fallback : fallback
}

export function channelVerificationStep(): number { return commonStep('/channels') }
export function connectStep(): number { return commonStep('/connect') }
export function ambientStep(): number { return commonStep('/ambient') }
export function levelStep(): number { return commonStep('/level') }

export function subwooferStep(
  deviceType: DeviceType | null,
  listeningMode: ListeningMode,
): number {
  // Non-2.1 direct/stale links redirect to the main plan on mount. Keep the
  // historical number for this transitional view rather than reporting 0.
  return stepInPlan('/subwoofer', usesSubwooferSetup(deviceType) ? deviceType : '2.1', listeningMode)
}

export function placementStep(deviceType: DeviceType | null): number {
  return stepInPlan('/placement', deviceType, 'fixed-position')
}

export function distanceStep(deviceType: DeviceType | null): number {
  // Kept for the legacy /distance alias, which opens the joint step.
  return placementStep(deviceType)
}

export function measurementStep(
  deviceType: DeviceType | null,
  listeningMode: ListeningMode,
): number {
  return stepInPlan('/measure', deviceType, listeningMode)
}

export function curveStep(
  deviceType: DeviceType | null,
  listeningMode: ListeningMode,
): number {
  return stepInPlan('/curve', deviceType, listeningMode)
}

export function resultStep(
  deviceType: DeviceType | null,
  listeningMode: ListeningMode,
): number {
  return stepInPlan('/complete', deviceType, listeningMode)
}

export function routeAfterLevel(
  deviceType: DeviceType | null,
  listeningMode: ListeningMode,
): string {
  return adjacentRoute('/level', 1, deviceType, listeningMode, '/measure')
}

export function routeAfterSubwoofer(listeningMode: ListeningMode): string {
  return adjacentRoute('/subwoofer', 1, '2.1', listeningMode, '/measure')
}

export function routeAfterDistance(
  deviceType: DeviceType | null,
  listeningMode: ListeningMode,
): string {
  // A direct link to legacy distance while in whole-room mode remains a
  // compatibility redirect, never a new placement or subwoofer operation.
  return adjacentRoute('/placement', 1, deviceType, listeningMode, '/measure')
}

export function legacyDistanceRoute(listeningMode: ListeningMode): string {
  return listeningMode === 'whole-room' ? '/measure' : '/placement'
}

export function routeBeforePlacement(deviceType: DeviceType | null): string {
  return adjacentRoute('/placement', -1, deviceType, 'fixed-position', '/level')
}

export function routeBeforeSubwoofer(
  deviceType: DeviceType | null,
  listeningMode: ListeningMode,
): string {
  return adjacentRoute('/subwoofer', -1, deviceType, listeningMode, '/level')
}

export function routeBeforeMeasurement(
  deviceType: DeviceType | null,
  listeningMode: ListeningMode,
): string {
  return adjacentRoute('/measure', -1, deviceType, listeningMode, '/level')
}


// Explicit speaker selection expresses the physical system, not the encoded
// transport's channel count. A 5.0 decoder is supported by a diagnostic tool
// only until the formal measurement/session backend supports five channels.
// Null is intentionally unsupported rather than silently mapping 5.0 to stereo.
export function formalMeasurementDeviceType(
  selection: 'auto' | SpeakerLayoutId,
  displayedLayout: SpeakerLayoutId,
  outputChannels: number | undefined,
  bluetoothProfile: boolean,
  hasOutput: boolean,
): DeviceType | '' | null {
  if (displayedLayout === '5.0') return null
  if (selection !== 'auto') {
    if (selection === '5.0') return null
    if (selection === '2.0') return bluetoothProfile ? 'bluetooth-pc' : 'wired'
    return selection
  }
  if (outputChannels === 4) return '4.0'
  if (outputChannels === 6) return '5.1'
  if (displayedLayout === '2.1') return '2.1'
  if (bluetoothProfile) return 'bluetooth-pc'
  return hasOutput ? 'wired' : ''
}
