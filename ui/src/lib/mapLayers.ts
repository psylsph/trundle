// Pure layer specs for the road network, so the shape can be unit-tested
// without a WebGL context. MapLibre 6 validates filters at addLayer time:
// `in` with an expression needle needs a ['literal', [...]] haystack, while
// `!in` is legacy-only and needs a string property name. A throw here once
// crashed the Svelte effect flush and locked the GUI.

export const PATHS = ['footway', 'cycleway', 'path', 'steps']

export interface RoadLayerSpec {
  id: string
  type: 'line'
  source: 'graph'
  filter: unknown[]
  layout: Record<string, unknown>
  paint: Record<string, unknown>
}

export function roadLayers(): RoadLayerSpec[] {
  return [
    {
      id: 'roads-paths',
      type: 'line',
      source: 'graph',
      // Footways and cycles read as thin dashed tracks.
      filter: ['in', ['get', 'class'], ['literal', PATHS]],
      layout: { 'line-cap': 'round', 'line-join': 'round' },
      paint: {
        'line-color': '#46543f',
        'line-width': ['interpolate', ['linear'], ['zoom'], 11, 0.8, 17, 3.5],
        'line-dasharray': [2, 1.5],
      },
    },
    {
      id: 'roads',
      type: 'line',
      source: 'graph',
      // Legacy form: `!in` takes a string property name, not an expression.
      filter: ['!in', 'class', ...PATHS],
      layout: { 'line-cap': 'round', 'line-join': 'round' },
      paint: {
        'line-color': [
          'match',
          ['get', 'class'],
          'motorway',
          '#8f5f52',
          'trunk',
          '#8a6a4e',
          'primary',
          '#8a7452',
          'secondary',
          '#7d6f52',
          'tertiary',
          '#5a636b',
          '#4c555d',
        ],
        'line-width': ['interpolate', ['linear'], ['zoom'], 11, 0.8, 17, 7],
      },
    },
  ]
}