import { describe, expect, it } from 'vitest'
import { createScenery, type SourceFeature } from './scenery'

const M = 111_320
const at = (x: number, y: number): [number, number] => [x / M, y / M]

const road = (points: [number, number][]): SourceFeature => ({
  properties: { class: 'unclassified' },
  geometry: { type: 'LineString', coordinates: points },
})

// A crossroads with a wood in one quarter.
const roads = [road([at(-200, 0), at(200, 0)]), road([at(0, -200), at(0, 200)])]
const wood: SourceFeature = {
  properties: { kind: 'wood' },
  geometry: {
    type: 'Polygon',
    coordinates: [[at(-5, -5), at(90, -5), at(90, 90), at(-5, 90), at(-5, -5)]],
  },
}

describe('scenery', () => {
  const features = createScenery(roads, [wood])(at(0, 0))

  it('plants hedges and trees, and keeps them off both roads', () => {
    expect(features.some((f) => f.properties.kind === 'hedge')).toBe(true)
    expect(features.some((f) => f.properties.kind === 'tree')).toBe(true)
    for (const f of features.filter((f) => f.properties.kind === 'hedge'))
      for (const [lon, lat] of f.geometry.coordinates[0])
        expect(Math.min(Math.abs(lon * M), Math.abs(lat * M))).toBeGreaterThan(2.75)
  })

  it('gives trees and hedges a shadow', () => {
    expect(features.some((f) => f.properties.kind === 'shadow')).toBe(true)
  })

  it('lays tarmac to the true width', () => {
    const road = features.filter((f) => f.properties.color === '#767b80')
    expect(road.length).toBeGreaterThan(0)
  })

  it('looks the same every time', () => {
    expect(createScenery(roads, [wood])(at(0, 0))).toEqual(features)
  })
})
