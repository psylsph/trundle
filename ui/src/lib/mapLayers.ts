// Pure layer specs for the road network, so the shape can be unit-tested
// without a WebGL context. MapLibre 6 validates filters at addLayer time:
// `in` with an expression needle needs a ['literal', [...]] haystack, while
// `!in` is legacy-only and needs a string property name. A throw here once
// crashed the Svelte effect flush and locked the GUI.

import { STRETCH } from './stretches'
import { TRAIL } from './trail'

export const PATHS = ['footway', 'cycleway', 'path', 'steps']

export interface RoadLayerSpec {
  id: string
  type: 'line'
  source: 'graph'
  filter: unknown[]
  layout: Record<string, unknown>
  paint: Record<string, unknown>
}

/** A value per road class; the last argument covers every other class. */
function byClass<T>(
  motorway: T,
  trunk: T,
  primary: T,
  secondary: T,
  tertiary: T,
  track: T,
  service: T,
  other: T,
): unknown[] {
  return [
    'match',
    ['get', 'class'],
    ['motorway', 'motorway_link'],
    motorway,
    ['trunk', 'trunk_link'],
    trunk,
    ['primary', 'primary_link'],
    primary,
    ['secondary', 'secondary_link'],
    secondary,
    ['tertiary', 'tertiary_link'],
    tertiary,
    ['track', 'bridleway'],
    track,
    'service',
    service,
    other,
  ]
}

// Ordnance Survey road colours: blue motorway, green trunk, red A, orange B,
// yellow lesser roads, white lanes.
const FILL = byClass(
  '#4a86d8',
  '#2f9e66',
  '#e4546b',
  '#f59a36',
  '#fbd23c',
  '#c9a46c',
  '#ffffff',
  '#ffffff',
)

// Bigger roads draw over smaller ones where they meet.
const RANK = byClass(7, 6, 5, 4, 3, 0, 1, 2)

/** Line width growing with zoom, `extra` pixels wider for the casing. */
function width(extra: number): unknown[] {
  const at = (scale: number) =>
    byClass(9, 9, 8.5, 8, 7, 2.5, 3.5, 5.5).map((v) =>
      typeof v === 'number' ? v * scale + extra * Math.min(1, scale) : v,
    )
  return ['interpolate', ['linear'], ['zoom'], 11, at(0.2), 14, at(0.6), 17, at(1.6), 20, at(4)]
}

// Legacy form: `!in` takes a string property name, not an expression, and
// only goes with other legacy filters.
const SMOOTH_ROADS = ['all', ['!in', 'class', ...PATHS], ['!=', 'rough', true]]
const ROUGH = ['==', ['get', 'rough'], true]

// Unsurfaced ways, whatever their class: a pale earth line, dashed darker on
// the flat map. Tilted, a pattern appears to crawl.
const ROUGH_WIDTH = ['interpolate', ['linear'], ['zoom'], 11, 0.8, 14, 2, 17, 5, 20, 11]

export function roadLayers(): RoadLayerSpec[] {
  const layout = { 'line-cap': 'round', 'line-join': 'round', 'line-sort-key': RANK }
  return [
    {
      id: 'roads-paths',
      type: 'line',
      source: 'graph',
      // Footways and cycles read as thin green tracks.
      filter: ['all', ['in', ['get', 'class'], ['literal', PATHS]], ['!=', ['get', 'rough'], true]],
      layout: { 'line-cap': 'round', 'line-join': 'round' },
      paint: {
        'line-color': '#4f8a55',
        'line-width': ['interpolate', ['linear'], ['zoom'], 11, 0.5, 17, 2],
      },
    },
    {
      id: 'roads-rough',
      type: 'line',
      source: 'graph',
      filter: ROUGH,
      layout: { 'line-cap': 'round', 'line-join': 'round' },
      paint: { 'line-color': '#e3cfa4', 'line-width': ROUGH_WIDTH },
    },
    {
      id: 'roads-rough-dashes',
      type: 'line',
      source: 'graph',
      filter: ROUGH,
      layout: { 'line-cap': 'butt', 'line-join': 'round' },
      paint: { 'line-color': '#8a5a2b', 'line-width': ROUGH_WIDTH, 'line-dasharray': [2.5, 1.5] },
    },
    {
      id: 'roads-casing',
      type: 'line',
      source: 'graph',
      filter: SMOOTH_ROADS,
      layout,
      paint: { 'line-color': '#55574f', 'line-width': width(2.4) },
    },
    {
      id: 'roads',
      type: 'line',
      source: 'graph',
      filter: SMOOTH_ROADS,
      layout,
      paint: { 'line-color': FILL, 'line-width': width(0) },
    },
  ]
}

/** Roads the rider has been along, over all the others. */
export function riddenLayers() {
  const width = (extra: number) => ['interpolate', ['linear'], ['zoom'], 9, 2 + extra, 14, 5 + extra, 17, 10 + extra, 20, 22 + extra]
  const line = (id: string, color: string, extra: number) => ({
    id,
    type: 'line',
    source: 'ridden',
    layout: { 'line-cap': 'round', 'line-join': 'round' },
    paint: { 'line-color': color, 'line-width': width(extra) },
  })
  return [line('ridden-edge', '#ffffff', 2), line('ridden', TRAIL, 0)]
}

/** The band under the route where there is a climb or a sprint to race. */
export function stretchLayer() {
  return {
    id: 'stretches',
    type: 'line',
    source: 'stretches',
    layout: { 'line-cap': 'butt', 'line-join': 'round' },
    paint: {
      'line-color': ['match', ['get', 'kind'], 'climb', STRETCH.climb, STRETCH.sprint],
      'line-opacity': 0.85,
      'line-width': ['interpolate', ['linear'], ['zoom'], 11, 5, 14, 8, 17, 14, 20, 30],
    },
  }
}
