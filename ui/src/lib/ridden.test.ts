import { describe, expect, it } from 'vitest'
import { howMuch, riddenLines } from './ridden'
import type { RoadsRidden } from './types'

const all = (ridden_m: number, roads_m: number, off: [number, number][][] = []): RoadsRidden => ({
  rides: 1,
  pretend: false,
  roads: null,
  start: null,
  on: [[[0, 51], [0, 51.1]]],
  off,
  ridden_m,
  roads_m,
})

describe('roads ridden', () => {
  it('says how much of the map has been ridden', () => {
    expect(howMuch(all(84_300, 1_210_000))).toBe(
      'You have ridden 84 km of the 1,210 km of road and path on your map: 7.0%.',
    )
    expect(howMuch(all(500, 1_210_000))).toContain('0.5 km of the 1,210 km')
    expect(howMuch(all(500, 1_210_000))).toContain('under 0.1%')
    // Never all of it before it is.
    expect(howMuch(all(1_209_000, 1_210_000))).toContain(': 99%')
    expect(howMuch(all(0, 0))).toContain('under 0.1%')
    expect(howMuch(all(1, 2, [[[1, 52], [1, 53]]]))).toContain('not counted')
  })

  it('draws what was ridden on the map and off it', () => {
    const lines = riddenLines(all(1, 2, [[[1, 52], [1, 53]]]))
    expect(lines.features.map((f) => f.geometry.coordinates[0])).toEqual([[0, 51], [1, 52]])
  })
})
