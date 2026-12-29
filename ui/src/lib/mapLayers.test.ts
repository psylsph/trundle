import { describe, expect, it } from 'vitest'
import { PATHS, roadLayers } from './mapLayers'

// MapLibre 6 validates filters at addLayer time and throws otherwise: `in`
// with an expression needle needs a ['literal', [...]] haystack, while `!in`
// is legacy-only (string property name). A throw here once crashed the
// Svelte effect flush and locked the GUI. These specs pin both shapes.
describe('road layer specs', () => {
  it('paths layer: expression `in` with a literal haystack', () => {
    const [paths] = roadLayers()
    expect(paths.id).toBe('roads-paths')
    expect(paths.filter).toEqual(['in', ['get', 'class'], ['literal', PATHS]])
  })

  it('roads layer: legacy `!in` with a string property name', () => {
    const [, casing, roads] = roadLayers()
    expect(casing.id).toBe('roads-casing')
    expect(casing.filter).toEqual(roads.filter)
    expect(roads.id).toBe('roads')
    expect(roads.filter[0]).toBe('!in')
    expect(roads.filter[1]).toBe('class')
    // Legacy values must be plain strings, not nested arrays.
    expect(roads.filter.slice(2).every((v) => typeof v === 'string')).toBe(true)
    expect(roads.filter.slice(2)).toEqual(PATHS)
  })
})