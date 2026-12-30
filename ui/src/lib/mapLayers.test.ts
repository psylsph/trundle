import { describe, expect, it } from 'vitest'
import { featureFilter, validateStyleMin } from '@maplibre/maplibre-gl-style-spec'
import { PATHS, roadLayers, stretchLayer } from './mapLayers'

// MapLibre 6 validates filters at addLayer time and throws otherwise: `in`
// with an expression needle needs a ['literal', [...]] haystack, while `!in`
// is legacy-only (string property name). A throw here once crashed the
// Svelte effect flush and locked the GUI. These specs pin both shapes.
describe('road layer specs', () => {
  it('paths layer: expression `in` with a literal haystack', () => {
    const [paths] = roadLayers()
    expect(paths.id).toBe('roads-paths')
    expect(paths.filter[1]).toEqual(['in', ['get', 'class'], ['literal', PATHS]])
  })

  it('roads layer: legacy `!in` with a string property name', () => {
    const [casing, roads] = roadLayers().slice(-2)
    const classes = roads.filter[1] as unknown[]
    expect(casing.id).toBe('roads-casing')
    expect(casing.filter).toEqual(roads.filter)
    expect(roads.id).toBe('roads')
    expect(classes[0]).toBe('!in')
    expect(classes[1]).toBe('class')
    // Legacy values must be plain strings, not nested arrays.
    expect(classes.slice(2).every((v) => typeof v === 'string')).toBe(true)
    expect(classes.slice(2)).toEqual(PATHS)
  })

  // The style spec's own checker, as MapLibre runs it in addLayer.
  it('every layer is valid to MapLibre', () => {
    const empty = { type: 'geojson' as const, data: { type: 'FeatureCollection', features: [] } }
    const style = {
      version: 8 as const,
      sources: { graph: empty, stretches: empty },
      layers: [...roadLayers(), stretchLayer()],
    }
    expect(validateStyleMin(style as never)).toEqual([])
  })

  it('draws each road once: rough, path or road', () => {
    const drawn = (properties: Record<string, unknown>) =>
      roadLayers()
        .filter((l) =>
          featureFilter(l.filter as never, {} as never).filter({ zoom: 15 }, { type: 2, properties } as never),
        )
        .map((l) => l.id)
    const rough = ['roads-rough', 'roads-rough-dashes']
    expect(drawn({ class: 'bridleway', rough: true })).toEqual(rough)
    expect(drawn({ class: 'path', rough: true })).toEqual(rough)
    expect(drawn({ class: 'unclassified', rough: true })).toEqual(rough)
    expect(drawn({ class: 'cycleway', rough: false })).toEqual(['roads-paths'])
    expect(drawn({ class: 'track', rough: false })).toEqual(['roads-casing', 'roads'])
  })
})