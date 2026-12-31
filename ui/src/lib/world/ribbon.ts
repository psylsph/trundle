// The planned route, painted along the road.
import { lerp, Mesher, type Mesh, type Point } from './util'

/** Half its width, and how far it is laid above the road: clear of the widest
 * road's own surface, metres. */
export const HALF = 0.2
export const LIFT = 0.15
/** How far ahead it is painted, metres. */
export const AHEAD_M = 700
/** And how far behind the bike it starts, out of sight of the camera there:
 * laid afresh every few metres, its end would be seen to jump along. */
export const BEHIND_M = 20

/** East, north, height, and distance from the start, metres. */
export type Way = Point[]

/** The stretch from `from` to `to` metres, ends included. */
export function stretch(way: Way, from: number, to: number): Way {
  const out: Way = []
  const add = (p: Point) => {
    const last = out.at(-1)
    // Roads meet at the same point twice over.
    if (!last || Math.hypot(p[0] - last[0], p[1] - last[1]) > 0.05) out.push(p)
  }
  for (let i = 1; i < way.length; i++) {
    const [a, b] = [way[i - 1], way[i]]
    if (b[3] <= from || a[3] >= to || b[3] <= a[3]) continue
    const at = (d: number) => {
      const t = (Math.min(b[3], Math.max(a[3], d)) - a[3]) / (b[3] - a[3])
      return a.map((v, k) => lerp(v, b[k], t))
    }
    add(at(from))
    add(at(to))
  }
  return out
}

/** Corners cut twice, so that turns at junctions are round. */
function rounded(way: Way): Way {
  for (let pass = 0; pass < 2 && way.length > 2; pass++) {
    const cut = way.slice(1).flatMap((b, i) => {
      const mix = (t: number) => way[i].map((v, k) => lerp(v, b[k], t))
      return [mix(0.25), mix(0.75)]
    })
    way = [way[0], ...cut, way[way.length - 1]]
  }
  return way
}

/** The route round a rider `gone` metres along it, laid out from its own
 * first point; null when there is none. */
export function buildRibbon(way: Way, gone: number): { mesh: Mesh; e: number; n: number } | null {
  const path = rounded(stretch(way, gone - BEHIND_M, gone + AHEAD_M))
  if (path.length < 2 || gone >= way[way.length - 1][3]) return null
  const [e, n] = path[0]
  const m = new Mesher()
  path.forEach((p, i) => {
    const [a, b] = [path[Math.max(0, i - 1)], path[Math.min(path.length - 1, i + 1)]]
    const l = Math.hypot(b[0] - a[0], b[1] - a[1]) || 1
    const [ox, oy] = [(-(b[1] - a[1]) / l) * HALF, ((b[0] - a[0]) / l) * HALF]
    for (const side of [1, -1])
      m.vert([p[0] - e + ox * side, p[2] + LIFT, -(p[1] - n + oy * side)], [0, 1, 0])
    if (i) m.quad(2 * i - 2, 2 * i - 1, 2 * i + 1, 2 * i)
  })
  return { mesh: m.build(), e, n }
}
