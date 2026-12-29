import { describe, expect, it } from 'vitest'
import { createMiniMap } from './minimap'

const road = (cls: string, lat: number) => ({
  properties: { class: cls },
  geometry: {
    coordinates: [
      [-1, lat],
      [-0.999, lat],
    ],
  },
})

describe('minimap', () => {
  it('lists only nearby roads, big ones drawn last', () => {
    const map = createMiniMap([road('primary', 51), road('residential', 51), road('primary', 52)])
    const near = map.near([-1, 51], 500)
    expect(near.map((r) => r.width)).toEqual([11, 22])
  })
})
