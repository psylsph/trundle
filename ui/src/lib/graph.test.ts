import { describe, expect, it } from 'vitest'

import { headingAt, linePath, markLabel, marksAlong, MEASURES, nearest, recorded, scaleOf } from './graph'
import type { GraphPoint } from './types'

const point = (i: number, more: Partial<GraphPoint> = {}): GraphPoint => ({
  time_s: i * 10,
  distance_m: i * 50,
  at: [-1 + i / 1000, 51],
  height_m: 100 + i,
  speed_mps: 5,
  power_w: 150,
  cadence_rpm: 80,
  heart_rate_bpm: 140,
  ...more,
})
const measure = (name: string) => MEASURES.find((m) => m.name === name)!

describe('the graphs of a ride', () => {
  it('leave out what it did not record', () => {
    const names = (points: GraphPoint[]) => recorded(points).map((m) => m.name)
    expect(names([point(0), point(1)])).toEqual(['Height', 'Power', 'Speed', 'Heart Rate', 'Cadence'])
    const bare = { heart_rate_bpm: null, power_w: null, cadence_rpm: 0 }
    expect(names([point(0, bare), point(1, bare)])).toEqual(['Height', 'Speed'])
  })

  it('have round numbers up the side, with all of the ride between them', () => {
    const ride = [point(0, { power_w: 40, heart_rate_bpm: 97 }), point(1, { power_w: 420, heart_rate_bpm: 168 })]
    expect(scaleOf(ride, measure('Power'))).toEqual({ low: 0, high: 600, ticks: [0, 200, 400, 600] })
    expect(scaleOf(ride, measure('Heart Rate'))).toEqual({ low: 50, high: 200, ticks: [50, 100, 150, 200] })
    // A flat road stays looking flat.
    const { low, high } = scaleOf(ride, measure('Height'))
    expect(high - low).toBeGreaterThanOrEqual(20)
  })

  it('have round times and distances along the bottom', () => {
    expect(marksAlong(3000, 'time').map((s) => markLabel(s, 'time'))).toEqual([
      '0:00', '10:00', '20:00', '30:00', '40:00', '50:00',
    ])
    expect(markLabel(5400, 'time')).toBe('1:30:00')
    expect(marksAlong(24_000, 'distance').map((m) => markLabel(m, 'distance'))).toEqual([
      '0 km', '5 km', '10 km', '15 km', '20 km',
    ])
    expect(markLabel(500, 'distance')).toBe('0.5 km')
  })

  it('break where nothing was known, rather than fall to nought', () => {
    const ride = [0, 1, 2, 3, 4].map((i) => point(i, i === 2 ? { power_w: null } : {}))
    const path = linePath(ride, 'time', measure('Power'), { low: 0, high: 300, ticks: [] })
    expect(path).toBe('M0.00 50.00h0L25.00 50.00M75.00 50.00h0L100.00 50.00')
  })

  it('find the place pointed at, and the way the rider was going', () => {
    const ride = [0, 1, 2].map((i) => point(i))
    expect(nearest(ride, 'time', 14)).toBe(1)
    expect(nearest(ride, 'distance', 9999)).toBe(2)
    expect(headingAt(ride, 0)).toBeCloseTo(90)
    expect(headingAt(ride, 2)).toBeCloseTo(90)
  })
})
