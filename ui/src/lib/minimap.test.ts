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

  it('shows a rideable dirt path, but not a paved one', () => {
    const [dirt, paved] = [road('path', 51), road('path', 51)]
    const rough = { ...dirt, properties: { class: 'path', rough: true } }
    expect(createMiniMap([rough, paved]).near([-1, 51], 500)).toHaveLength(1)
  })
})
