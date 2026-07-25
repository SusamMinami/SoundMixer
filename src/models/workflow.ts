import type { ListeningMode } from '../services/backend'
import type { DeviceType } from '../stores/tuning'

export function usesSubwooferSetup(deviceType: DeviceType | null): boolean {
  return deviceType === '2.1'
}

export function wizardTotalSteps(
  deviceType: DeviceType | null,
  listeningMode: ListeningMode,
): number {
  const baseSteps = listeningMode === 'whole-room' ? 8 : 10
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

export function subwooferStep(): number {
  return 6
}

export function placementStep(deviceType: DeviceType | null): number {
  return 6 + stepOffset(deviceType)
}

export function distanceStep(deviceType: DeviceType | null): number {
  return 7 + stepOffset(deviceType)
}

export function measurementStep(
  deviceType: DeviceType | null,
  listeningMode: ListeningMode,
): number {
  const baseStep = listeningMode === 'whole-room' ? 6 : 8
  return baseStep + stepOffset(deviceType)
}

export function curveStep(
  deviceType: DeviceType | null,
  listeningMode: ListeningMode,
): number {
  const baseStep = listeningMode === 'whole-room' ? 7 : 9
  return baseStep + stepOffset(deviceType)
}

export function routeAfterLevel(
  deviceType: DeviceType | null,
  listeningMode: ListeningMode,
): string {
  if (usesSubwooferSetup(deviceType)) return '/subwoofer'
  return listeningMode === 'whole-room' ? '/measure' : '/placement'
}

export function routeAfterSubwoofer(listeningMode: ListeningMode): string {
  return listeningMode === 'whole-room' ? '/measure' : '/placement'
}

export function routeBeforePlacement(deviceType: DeviceType | null): string {
  return usesSubwooferSetup(deviceType) ? '/subwoofer' : '/level'
}

export function routeBeforeMeasurement(
  deviceType: DeviceType | null,
  listeningMode: ListeningMode,
): string {
  if (listeningMode !== 'whole-room') return '/distance'
  return usesSubwooferSetup(deviceType) ? '/subwoofer' : '/level'
}

function stepOffset(deviceType: DeviceType | null): number {
  return usesSubwooferSetup(deviceType) ? 1 : 0
}
