import { describe, expect, it } from 'vitest'

import { createTrail } from './trail'

/** Due north from the equator, a point every 0.001° (111.32 m). */
const line = [0, 1, 2, 3].map((i): [number, number] => [0, i / 1000])

describe('trail', () => {
  const trail = createTrail(line, 300)

  it('is the whole route at the start', () => {
    expect(trail.ahead(300)).toEqual(line)
  })

  it('starts at the rider, by the share of the ride left', () => {
    const half = trail.ahead(150)
    expect(half).toHaveLength(3)
    expect(half[0][1]).toBeCloseTo(0.0015, 9)
    expect(half[2]).toEqual(line[3])
  })

  it('stops at the reach asked for', () => {
    expect(trail.ahead(300, 150)).toEqual(line.slice(0, 2))
  })

  it('is empty when the route is done or missing', () => {
    expect(trail.ahead(0)).toEqual([])
    expect(createTrail([], 0).ahead(10)).toEqual([])
    expect(trail.ribbon(0, 100)).toEqual([])
  })

  it('paints closed pieces under a metre wide', () => {
    const [strip] = trail.ribbon(300, 150)
    const ring = strip.geometry.coordinates[0]
    expect(ring[0]).toEqual(ring[ring.length - 1])
    const width = (Math.max(...ring.map((p) => p[0])) - Math.min(...ring.map((p) => p[0]))) * 111_320
    expect(width).toBeCloseTo(0.9, 3)
  })
})
