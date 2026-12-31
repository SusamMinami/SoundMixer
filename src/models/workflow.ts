import type { ListeningMode } from '../services/backend'
import type { DeviceType } from '../stores/tuning'

export function usesSubwooferSetup(deviceType: DeviceType | null): boolean {
  return deviceType === '2.1'
}

export function wizardTotalSteps(
  deviceType: DeviceType | null,
  listeningMode: ListeningMode,
): number {
  // Fixed-position placement and distance now share step 6.
  const baseSteps = listeningMode === 'whole-room' ? 8 : 9
  return baseSteps + (usesSubwooferSetup(deviceType) ? 1 : 0)
}

export function channelVerificationStep(): number {
  return 2
}

export function connectStep(): number {
  return 3
}

export function ambientStep(): number {
  return 4
}

export function levelStep(): number {
  return 5
}

export function subwooferStep(
  _deviceType: DeviceType | null,
  listeningMode: ListeningMode,
): number {
  return listeningMode === 'whole-room' ? 6 : 7
}

export function placementStep(
  _deviceType: DeviceType | null,
): number {
  return 6
}

export function distanceStep(
  _deviceType: DeviceType | null,
): number {
  // Kept for the legacy /distance route, which now opens the joint step.
  return 6
}

export function measurementStep(
  deviceType: DeviceType | null,
  listeningMode: ListeningMode,
): number {
  const baseStep = listeningMode === 'whole-room' ? 6 : 7
  return baseStep + stepOffset(deviceType)
}

export function curveStep(
  deviceType: DeviceType | null,
  listeningMode: ListeningMode,
): number {
  const baseStep = listeningMode === 'whole-room' ? 7 : 8
  return baseStep + stepOffset(deviceType)
}

export function routeAfterLevel(
  deviceType: DeviceType | null,
  listeningMode: ListeningMode,
): string {
  if (listeningMode === 'whole-room' && usesSubwooferSetup(deviceType)) {
    return '/subwoofer'
  }
  return listeningMode === 'whole-room' ? '/measure' : '/placement'
}

export function routeAfterSubwoofer(
  _listeningMode: ListeningMode,
): string {
  return '/measure'
}

export function routeAfterDistance(
  deviceType: DeviceType | null,
  listeningMode: ListeningMode,
): string {
  if (listeningMode === 'whole-room') return '/measure'
  return usesSubwooferSetup(deviceType) ? '/subwoofer' : '/measure'
}

export function legacyDistanceRoute(listeningMode: ListeningMode): string {
  return listeningMode === 'whole-room' ? '/measure' : '/placement'
}

export function routeBeforePlacement(_deviceType: DeviceType | null): string {
  return '/level'
}

export function routeBeforeSubwoofer(
  deviceType: DeviceType | null,
  listeningMode: ListeningMode,
): string {
  if (listeningMode === 'whole-room') return '/level'
  return usesSubwooferSetup(deviceType) ? '/placement' : '/level'
}

export function routeBeforeMeasurement(
  deviceType: DeviceType | null,
  listeningMode: ListeningMode,
): string {
  if (listeningMode !== 'whole-room') {
    return usesSubwooferSetup(deviceType) ? '/subwoofer' : '/placement'
  }
  return usesSubwooferSetup(deviceType) ? '/subwoofer' : '/level'
}

function stepOffset(deviceType: DeviceType | null): number {
  return usesSubwooferSetup(deviceType) ? 1 : 0
}
