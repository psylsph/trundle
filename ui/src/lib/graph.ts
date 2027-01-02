/** The graphs of a ride: what is drawn, and where. */
import type { GraphPoint } from './types'

export interface Measure {
  name: string
  unit: string
  colour: string
  of: (p: GraphPoint) => number | null
  /** Drawn up from nought, where nought all the way means it was not measured. */
  fromZero: boolean
  /** The least the scale covers, so that small changes stay looking small. */
  least: number
  digits: number
}

/** The colours told apart by colour-blind riders too, in this order. */
export const MEASURES: Measure[] = [
  { name: 'Height', unit: 'm', colour: '#9db4bf', of: (p) => p.height_m, fromZero: false, least: 20, digits: 0 },
  { name: 'Power', unit: 'W', colour: '#c98500', of: (p) => p.power_w, fromZero: true, least: 100, digits: 0 },
  { name: 'Speed', unit: 'km/h', colour: '#3b93dd', of: (p) => p.speed_mps === null ? null : p.speed_mps * 3.6, fromZero: true, least: 10, digits: 1 },
  { name: 'Heart Rate', unit: 'bpm', colour: '#ee5a4a', of: (p) => p.heart_rate_bpm, fromZero: false, least: 30, digits: 0 },
  { name: 'Cadence', unit: 'rpm', colour: '#1fa38a', of: (p) => p.cadence_rpm, fromZero: true, least: 60, digits: 0 },
]

/** The ones this ride recorded. */
export function recorded(points: GraphPoint[]): Measure[] {
  return MEASURES.filter((m) => points.some((p) => (m.fromZero ? m.of(p) : m.of(p) !== null)))
}

/** Whether it is known how far along each point was. */
export const hasDistance = (points: GraphPoint[]) => points.some((p) => p.distance_m !== null)

/** The first of 1, 2, 5, 10, 20… that is no less than `n`. */
export function round(n: number): number {
  const ten = 10 ** Math.floor(Math.log10(n))
  return ([1, 2, 5].find((k) => k * ten >= n * (1 - 1e-9)) ?? 10) * ten
}

export interface Scale {
  low: number
  high: number
  ticks: number[]
}

export const upTo = (low: number, high: number, step: number) =>
  Array.from({ length: Math.round((high - low) / step) + 1 }, (_, i) => low + i * step)

/** The scale up the side: round numbers, all of the ride between them. */
export function scaleOf(points: GraphPoint[], { of, fromZero, least }: Measure): Scale {
  const values = points.map(of).filter((v) => v !== null)
  return scaleBetween(fromZero ? 0 : Math.min(...values), Math.max(...values), least)
}

/** Round numbers with all of this between them, and at least so much of it. */
export function scaleBetween(bottom: number, highest: number, least: number): Scale {
  const top = Math.max(highest, bottom + least)
  const step = round((top - bottom) / 3)
  const low = Math.floor(bottom / step) * step
  const high = Math.ceil(top / step) * step
  return { low, high, ticks: upTo(low, high, step) }
}

export type Along = 'time' | 'distance'

export const along = (p: GraphPoint, by: Along) => (by === 'time' ? p.time_s : (p.distance_m ?? 0))

const SECONDS = [10, 30, 60, 120, 300, 600, 900, 1800, 3600, 7200, 14400]

/** Where to write the time or distance along the bottom: six places at most. */
export function marksAlong(end: number, by: Along): number[] {
  const step = by === 'time' ? (SECONDS.find((s) => end / s <= 6) ?? 28800) : round(Math.max(end, 1) / 6)
  return upTo(0, Math.floor(end / step) * step, step)
}

export function markLabel(at: number, by: Along): string {
  if (by === 'distance') return `${Number((at / 1000).toFixed(3))} km`
  const [h, m, s] = [Math.floor(at / 3600), Math.floor((at % 3600) / 60), at % 60]
  const two = (n: number) => String(n).padStart(2, '0')
  return h ? `${h}:${two(m)}:${two(s)}` : `${m}:${two(s)}`
}

/** The line of a graph in a 100 × 100 box, broken where nothing was known. */
export function linePath(points: GraphPoint[], by: Along, { of }: Measure, { low, high }: Scale): string {
  const end = along(points[points.length - 1], by) || 1
  let path = ''
  let drawing = false
  for (const p of points) {
    const v = of(p)
    if (v !== null) {
      const at = `${((along(p, by) / end) * 100).toFixed(2)} ${(100 - ((v - low) / (high - low)) * 100).toFixed(2)}`
      // The h0 makes a dot of one on its own.
      path += drawing ? `L${at}` : `M${at}h0`
    }
    drawing = v !== null
  }
  return path
}

/** The point nearest to `at`, seconds or metres, by its place in the list. */
export function nearest(points: GraphPoint[], by: Along, at: number): number {
  let best = 0
  points.forEach((p, i) => {
    if (Math.abs(along(p, by) - at) < Math.abs(along(points[best], by) - at)) best = i
  })
  return best
}

/** Compass bearing the rider was going at a point, degrees. */
export function headingAt(points: GraphPoint[], i: number): number {
  const a = points[Math.min(i, points.length - 2)]?.at
  const b = points[Math.min(i + 1, points.length - 1)]?.at
  if (!a || !b) return 0
  const east = (b[0] - a[0]) * Math.cos((a[1] * Math.PI) / 180)
  return (Math.atan2(east, b[1] - a[1]) * 180) / Math.PI
}
