import { describe, expect, it } from 'vitest'
import { describeGap, describeShelter, jersey, pacesOf, place, sizeFromSaddle } from './company'
import type { Companion } from './types'

const friend: Companion = {
  name: 'Robin',
  ghost: false,
  position_wgs84: [-1, 51],
  bearing_deg: 0,
  ahead_m: 12.4,
  lead_s: null,
  finished: false,
  close: false,
  says: null,
}
const ghost = { ...friend, name: 'Ghost', ghost: true, lead_s: 75.2 }

describe('company', () => {
  it('says when those in front keep the wind off', () => {
    expect(describeShelter(0.02)).toBeNull()
    expect(describeShelter(0.243)).toBe('Drafting, 24% Less Wind')
  })

  it('says how far apart you are, by time in a race', () => {
    expect(describeGap(friend)).toBe('12 m ahead')
    expect(describeGap({ ...friend, ahead_m: -40 })).toBe('40 m behind')
    expect(describeGap({ ...friend, ahead_m: -2 })).toBe('Beside you')
    expect(describeGap(ghost)).toBe('You are 1:15 ahead')
    expect(describeGap({ ...ghost, lead_s: -8 })).toBe('You are 0:08 behind')
    expect(describeGap({ ...ghost, lead_s: 0.3 })).toBe('Level with you')
    expect(describeGap({ ...ghost, finished: true })).toBe('You finished 1:15 ahead')
  })

  it('keeps friends to their side of the road, and the ghost on the line', () => {
    // Heading north, the first friend rides to the west.
    expect(place(friend, 0)[0]).toBeLessThan(-1)
    expect(place(friend, 1)[0]).toBeGreaterThan(-1)
    expect(place({ ...friend, bearing_deg: 180 }, 0)[0]).toBeGreaterThan(-1)
    expect(place(ghost, 0)).toEqual([-1, 51])
    expect(jersey(ghost)).not.toBe(jersey(friend))
  })

  it('gives each of a group their own colour', () => {
    const names = ['Robin', 'Alex', 'Jo', 'Sam', 'Kit']
    expect(new Set(names.map((name) => jersey({ ...friend, name }))).size).toBe(5)
  })

  it('draws riders ahead smaller with distance, and none behind', () => {
    const north = (m: number): [number, number] => [-1, 51 + m / 111_320]
    const size = (m: number) => sizeFromSaddle([-1, 51], 0, north(m), 600)
    expect(size(10)).toBeCloseTo(157.5, 0)
    expect(size(20)).toBeCloseTo(size(10) / 2, 1)
    expect(size(1)).toBe(0)
    expect(size(-10)).toBe(0)
    expect(sizeFromSaddle([-1, 51], 0, north(7), 600, 8)).toBe(0)
    expect(size(5000)).toBe(0)
    // Looking the other way.
    expect(sizeFromSaddle([-1, 51], 180, north(-10), 600)).toBeCloseTo(157.5, 0)
    expect(sizeFromSaddle([-1, 51], 90, north(10), 600)).toBe(0)
  })

  it('asks along who was chosen', () => {
    expect(pacesOf('all')).toHaveLength(3)
    for (const n of [3, 4, 5]) expect(pacesOf(`match${n}`)).toEqual(Array(n).fill('match'))
    expect(pacesOf('none')).toEqual([])
    expect(pacesOf('someone from an older version')).toEqual([])
  })
})
