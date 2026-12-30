import { describe, expect, it } from 'vitest'

import { onRoad, type Roads } from './pins'

const road = (name: string, coordinates: [number, number][]) => ({
  properties: { name },
  geometry: { coordinates },
})
const roads: Roads = {
  features: [
    road('High Street', [[-1, 51], [-0.99, 51]]),
    road('unnamed', [[-1, 51.002], [-0.99, 51.002]]),
  ],
}

describe('a place picked', () => {
  it('goes on the nearest road, between its points', () => {
    const pin = onRoad(roads, [-0.996, 51.0005])
    expect(pin?.name).toBe('High Street')
    expect(pin?.at[0]).toBeCloseTo(-0.996, 9)
    expect(pin?.at[1]).toBeCloseTo(51, 9)
    expect(onRoad(roads, [-0.996, 51.0018])?.name).toBe('Unnamed Road')
  })

  it('stops at the end of a road, and is nowhere far from all of them', () => {
    expect(onRoad(roads, [-0.989, 51])?.at).toEqual([-0.99, 51])
    expect(onRoad(roads, [-0.98, 51])).toBeNull()
    expect(onRoad({ features: [] }, [-1, 51])).toBeNull()
  })
})
