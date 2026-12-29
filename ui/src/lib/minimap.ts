// The roads round the rider for the first-person minimap, as SVG path data in
// metres (x east, y south) from a fixed origin.
import type { LonLat } from './camera'

export interface MiniRoad {
  d: string
  color: string
  width: number
}

interface Source {
  properties: Record<string, unknown>
  geometry: { coordinates: unknown }
}

const M_PER_DEG = 111_320
// Metres across the drawn line, so bigger roads stand out.
const STYLE: Record<string, [string, number]> = {
  motorway: ['#4a86d8', 26],
  trunk: ['#2f9e66', 22],
  primary: ['#e4546b', 22],
  secondary: ['#f59a36', 20],
  tertiary: ['#fbd23c', 18],
}
const MINOR: [string, number] = ['#ffffff', 11]
const ROUGH: [string, number] = ['#c9a46c', 8]
const HIDDEN = new Set(['footway', 'cycleway', 'path', 'steps', 'service'])

export function createMiniMap(roads: Source[]) {
  const first = (roads[0]?.geometry.coordinates as LonLat[] | undefined)?.[0] ?? [0, 0]
  const kx = M_PER_DEG * Math.cos((first[1] * Math.PI) / 180)
  const xy = ([lon, lat]: LonLat): [number, number] => [
    (lon - first[0]) * kx,
    (first[1] - lat) * M_PER_DEG,
  ]

  const all = roads
    .filter((r) => r.properties.rough === true || !HIDDEN.has(String(r.properties.class)))
    .map((r) => {
      const points = (r.geometry.coordinates as LonLat[]).map(xy)
      const [color, width] =
        r.properties.rough === true
          ? ROUGH
          : (STYLE[String(r.properties.class).replace(/_link$/, '')] ?? MINOR)
      return {
        points,
        color,
        width,
        d: 'M' + points.map(([x, y]) => `${x.toFixed(0)} ${y.toFixed(0)}`).join('L'),
      }
    })
    // Big roads last, so they draw on top.
    .sort((a, b) => a.width - b.width)

  return {
    xy,
    /** One path per road size: thousands of separate ones are slow to turn. */
    near(centre: LonLat, radius: number): MiniRoad[] {
      const [cx, cy] = xy(centre)
      const merged = new Map<string, MiniRoad>()
      for (const { points, d, color, width } of all) {
        if (!points.some(([x, y]) => Math.abs(x - cx) < radius && Math.abs(y - cy) < radius))
          continue
        const key = `${color} ${width}`
        const road = merged.get(key)
        if (road) road.d += d
        else merged.set(key, { d, color, width })
      }
      return [...merged.values()]
    },
  }
}
