import type { MeasurementResult } from '../services/backend'

export interface MeasurementSummary {
  pointCount: number
  lowDb: number
  midDb: number
  highDb: number
  spatialSpreadDb: number
}

const referenceRange: [number, number] = [300, 1_000]

export function summarizeMeasurements(
  measurements: MeasurementResult[],
): MeasurementSummary | null {
  const usable = measurements.filter(Boolean)
  const first = usable[0]
  if (!first || usable.length === 0) return null

  const normalized = usable.map((measurement) => {
    const reference = averageBand(measurement, ...referenceRange)
    return measurement.magnitude_db.map((value) => value - reference)
  })
  const frequencies = first.frequencies_hz
  const band = (minimum: number, maximum: number) => average(
    normalized.flatMap((values) => frequencies
      .map((frequency, index) => (
        frequency >= minimum && frequency <= maximum ? values[index] : null
      ))
      .filter((value): value is number => value !== null)),
  )
  const spreadValues = frequencies
    .map((frequency, index) => {
      if (frequency < 200 || frequency > 8_000) return null
      const values = normalized.map((response) => response[index]).filter(Number.isFinite)
      return values.length > 1 ? Math.max(...values) - Math.min(...values) : null
    })
    .filter((value): value is number => value !== null)

  return {
    pointCount: usable.length,
    lowDb: band(20, 200),
    midDb: band(200, 2_000),
    highDb: band(2_000, 8_000),
    spatialSpreadDb: average(spreadValues),
  }
}

function averageBand(
  measurement: MeasurementResult,
  minimum: number,
  maximum: number,
): number {
  return average(measurement.magnitude_db.filter((_, index) => {
    const frequency = measurement.frequencies_hz[index]
    return frequency >= minimum && frequency <= maximum
  }))
}

function average(values: number[]): number {
  return values.length
    ? values.reduce((sum, value) => sum + value, 0) / values.length
    : 0
}
