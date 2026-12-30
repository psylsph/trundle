/** Landmarks and names drawn on the map that places are picked from. */
import type { Point } from './places'

export type LandmarkKind = 'town' | 'village' | 'sight' | 'view' | 'cafe' | 'pub' | 'station' | 'bikes'

export interface Landmark {
  name: string
  kind: LandmarkKind
  at: Point
}

/** What can be shown or hidden, with the colour of its dot. */
export const KINDS: { kind: LandmarkKind; label: string; color: string }[] = [
  { kind: 'cafe', label: 'Cafés', color: '#b4471f' },
  { kind: 'pub', label: 'Pubs', color: '#7a3fa0' },
  { kind: 'sight', label: 'Sights', color: '#c4127e' },
  { kind: 'view', label: 'Views and Summits', color: '#1f7a3d' },
  { kind: 'station', label: 'Stations', color: '#1d5fb0' },
  { kind: 'bikes', label: 'Bike Shops', color: '#33434b' },
]

/** Which name goes first where there is no room for all. */
const ORDER: LandmarkKind[] = ['town', 'village', 'sight', 'view', 'cafe', 'pub', 'station', 'bikes']

export function landmarkData(landmarks: Landmark[]) {
  return {
    type: 'FeatureCollection' as const,
    features: landmarks.map((l, i) => ({
      type: 'Feature' as const,
      properties: {
        i,
        kind: l.kind,
        order: ORDER.indexOf(l.kind),
        image: `name|${l.kind}|${l.name}`,
      },
      geometry: { type: 'Point' as const, coordinates: l.at },
    })),
  }
}

const SETTLED = ['town', 'village']
const DOT = ['match', ['get', 'kind'], ...KINDS.flatMap((k) => [k.kind, k.color]), '#33434b']

/** Names are pictures: MapLibre has no letters of its own without a server. */
export function landmarkLayers() {
  return [
    {
      id: 'road-names',
      type: 'symbol',
      source: 'graph',
      minzoom: 13,
      filter: ['!=', ['get', 'name'], 'unnamed'],
      layout: {
        'icon-image': ['concat', 'name|road|', ['get', 'name']],
        'symbol-placement': 'line-center',
        'icon-rotation-alignment': 'map',
        'icon-keep-upright': true,
        'icon-padding': 30,
        'symbol-sort-key': 100,
      },
    },
    {
      id: 'landmark-dots',
      type: 'circle',
      source: 'landmarks',
      filter: ['!', ['in', ['get', 'kind'], ['literal', SETTLED]]],
      paint: {
        'circle-color': DOT,
        'circle-radius': ['interpolate', ['linear'], ['zoom'], 10, 3, 14, 6],
        'circle-stroke-color': '#ffffff',
        'circle-stroke-width': 1.5,
      },
    },
    {
      id: 'landmark-names',
      type: 'symbol',
      source: 'landmarks',
      layout: {
        'icon-image': ['get', 'image'],
        'icon-anchor': ['match', ['get', 'kind'], SETTLED, 'center', 'left'],
        'icon-offset': [
          'match',
          ['get', 'kind'],
          SETTLED,
          ['literal', [0, 0]],
          ['literal', [8, 0]],
        ],
        'icon-padding': 3,
        'symbol-sort-key': ['get', 'order'],
      },
    },
  ]
}

const LONGEST = 32
const SHARP = 2

/** The picture for an image id made above. */
export function namePicture(id: string): ImageData | null {
  const [what, kind, ...rest] = id.split('|')
  const pen = document.createElement('canvas').getContext('2d', { willReadFrequently: true })
  if (what !== 'name' || !pen) return null
  const whole = rest.join('|')
  const text = whole.length > LONGEST ? `${whole.slice(0, LONGEST - 1)}…` : whole
  const size = kind === 'town' ? 17 : kind === 'village' ? 14 : kind === 'road' ? 11 : 12
  const font = `${kind === 'road' ? 500 : 600} ${size * SHARP}px Barlow, sans-serif`
  pen.font = font
  const edge = 3 * SHARP
  pen.canvas.width = Math.ceil(pen.measureText(text).width) + 2 * edge
  pen.canvas.height = Math.ceil(size * 1.3 * SHARP) + edge
  // Setting the size forgets the rest.
  pen.font = font
  pen.textBaseline = 'middle'
  pen.lineJoin = 'round'
  pen.lineWidth = 3 * SHARP
  pen.strokeStyle = 'rgba(255, 255, 255, 0.9)'
  pen.fillStyle = KINDS.find((k) => k.kind === kind)?.color ?? '#14232b'
  const middle = pen.canvas.height / 2
  pen.strokeText(text, edge, middle)
  pen.fillText(text, edge, middle)
  return pen.getImageData(0, 0, pen.canvas.width, pen.canvas.height)
}
export const NAME_SCALE = SHARP
