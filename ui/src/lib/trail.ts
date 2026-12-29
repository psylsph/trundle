// The planned route still to ride, as a line for the maps and as a ribbon
// painted on the road at street level, where map lines smear.
import type { LonLat } from './camera'

/** Purple: no road on the map is, and it is not the rider's magenta. */
export const TRAIL = '#7a2ff0'
const M_PER_DEG = 111_320
/** Half the painted ribbon's width, metres. */
const HALF = 0.45

type XY = [number, number]

export interface Ribbon {
  type: 'Feature'
  properties: Record<string, never>
  geometry: { type: 'Polygon'; coordinates: LonLat[][] }
}

/**
 * `length` is the route's length as the ride counts it, so that `remaining`
 * lands in the right place however this line was sampled.
 */
export function createTrail(line: LonLat[], length: number) {
  const first = line[0] ?? [0, 0]
  const kx = M_PER_DEG * Math.cos((first[1] * Math.PI) / 180)
  const xy = ([lon, lat]: LonLat): XY => [(lon - first[0]) * kx, (lat - first[1]) * M_PER_DEG]
  const lonlat = ([x, y]: XY): LonLat => [first[0] + x / kx, first[1] + y / M_PER_DEG]
  const pts = line.map(xy)
  const at = [0]
  for (let i = 1; i < pts.length; i++)
    at.push(at[i - 1] + Math.hypot(pts[i][0] - pts[i - 1][0], pts[i][1] - pts[i - 1][1]))
  const total = at[at.length - 1]

  /** The route from where `remaining` metres are left, for `reach` metres. */
  function ahead(remaining: number, reach = Infinity): LonLat[] {
    if (line.length < 2 || remaining <= 0) return []
    const from = total * (1 - Math.min(1, remaining / (length || 1)))
    const next = at.findIndex((d) => d > from)
    if (next < 1) return []
    const t = (from - at[next - 1]) / (at[next] - at[next - 1])
    const [a, b] = [pts[next - 1], pts[next]]
    const start = lonlat([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t])
    const end = at.findIndex((d) => d > from + reach)
    return [start, ...line.slice(next, end < 0 ? undefined : Math.max(end, next + 1))]
  }

  /** The same stretch as flat pieces, round at every bend so they join. */
  function ribbon(remaining: number, reach: number): Ribbon[] {
    const piece = (corners: XY[]): Ribbon => {
      const ring = corners.map(lonlat)
      return {
        type: 'Feature',
        properties: {},
        geometry: { type: 'Polygon', coordinates: [[...ring, ring[0]]] },
      }
    }
    const path = ahead(remaining, reach).map(xy)
    return path.slice(1).flatMap((b, i) => {
      const a = path[i]
      const len = Math.hypot(b[0] - a[0], b[1] - a[1])
      if (len < 0.05) return []
      const [ox, oy] = [(-(b[1] - a[1]) / len) * HALF, ((b[0] - a[0]) / len) * HALF]
      const round = Array.from({ length: 8 }, (_, k): XY => {
        const turn = (k / 8) * 2 * Math.PI
        return [b[0] + HALF * Math.cos(turn), b[1] + HALF * Math.sin(turn)]
      })
      return [
        piece([
          [a[0] - ox, a[1] - oy],
          [b[0] - ox, b[1] - oy],
          [b[0] + ox, b[1] + oy],
          [a[0] + ox, a[1] + oy],
        ]),
        piece(round),
      ]
    })
  }

  return { ahead, ribbon }
}
