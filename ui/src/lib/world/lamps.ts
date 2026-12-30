// Street lamps down the roads of towns and villages, and the light under them.
import type { Mesher, Point } from './util'

const APART = 36
const TALL = 5.4
/** Kept clear of the ends of a road, where others join it. */
const CLEAR = 9
/** How far the light under a lamp reaches, metres. */
const REACH = 8.5

export interface Place {
  p: Point
  /** The way the road runs, a unit vector. */
  u: Point
}

/** Where a road is, `far` metres along it. */
export function placeAt(pts: Point[], far: number): Place | null {
  for (let i = 1; i < pts.length; i++) {
    const [a, b] = [pts[i - 1], pts[i]]
    const l = Math.hypot(b[0] - a[0], b[1] - a[1])
    if (l > 0 && far <= l) {
      const t = far / l
      return {
        p: a.map((v, k) => v + (b[k] - v) * t),
        u: [(b[0] - a[0]) / l, (b[1] - a[1]) / l],
      }
    }
    far -= l
  }
  return null
}

/** How far along a road its lamps stand: evenly, and never at its ends. */
export function lampsAlong(length: number): number[] {
  const room = length - 2 * CLEAR
  if (room < APART / 3) return []
  const count = Math.max(1, Math.round(room / APART))
  return Array.from({ length: count }, (_, i) => CLEAR + (room * (i + 0.5)) / count)
}

/**
 * One road's lamps, on alternate sides, `out` metres from its middle.
 * `wanted` says whether one may stand at a place.
 */
export function buildLamps(
  pts: Point[],
  out: (left: boolean) => number,
  wanted: (x: number, y: number) => boolean,
  ground: (x: number, y: number) => number,
  part: (name: string) => Mesher,
) {
  let length = 0
  for (let i = 1; i < pts.length; i++)
    length += Math.hypot(pts[i][0] - pts[i - 1][0], pts[i][1] - pts[i - 1][1])
  lampsAlong(length).forEach((far, n) => {
    const here = placeAt(pts, far)
    if (!here) return
    const { p, u } = here
    const side = n % 2 ? -1 : 1
    const o = side * out(side > 0)
    const [x, y] = [p[0] - u[1] * o, p[1] + u[0] * o]
    if (!wanted(x, y)) return
    const foot = Math.min(ground(x, y), p[2]) - 0.1
    const top = p[2] + TALL
    // Towards the road, and along it.
    const [ix, iy] = [u[1] * side, -u[0] * side]
    const steel = [0.2, 0.22, 0.22]
    const box = (m: Mesher, from: Point, to: Point, half: number, colour: Point) => {
      // A square bar between two points, seen from its four sides.
      const up = Math.abs(to[2] - from[2]) > 1
      const across = up ? [ix, iy, 0] : [0, 0, 1]
      const along = [u[0], u[1], 0]
      const corners = [
        [-1, -1],
        [1, -1],
        [1, 1],
        [-1, 1],
      ]
      const at = (q: Point, [a, b]: Point): Point => {
        const v = q.map((c, k) => c + across[k] * a * half + along[k] * b * half)
        return [v[0], v[2], -v[1]]
      }
      corners.forEach((c, k) => {
        const d = corners[(k + 1) % 4]
        const f = [(c[0] + d[0]) / 2, (c[1] + d[1]) / 2]
        const w = [0, 1, 2].map((i) => across[i] * f[0] + along[i] * f[1])
        const normal = [w[0], w[2], -w[1]]
        const vert = (q: Point, e: Point) => m.vert(at(q, e), normal, [0, 0], colour)
        m.quad(vert(from, c), vert(from, d), vert(to, d), vert(to, c))
      })
    }
    const trim = part('trim')
    box(trim, [x, y, foot], [x, y, top], 0.055, steel)
    box(trim, [x, y, top], [x + ix * 0.8, y + iy * 0.8, top + 0.1], 0.04, steel)
    box(
      part('lamp'),
      [x + ix * 0.6, y + iy * 0.6, top + 0.03],
      [x + ix * 1.2, y + iy * 1.2, top + 0.06],
      0.08,
      [1, 1, 1],
    )
    // The pool of light, laid along the road so that it lies on hills.
    const pool = part('pool')
    const rows = [-1, -0.5, 0, 0.5, 1].flatMap((v) => {
      const q = placeAt(pts, Math.min(length - 0.01, Math.max(0.01, far + v * REACH)))
      if (!q) return []
      const beyond = far + v * REACH - Math.min(length, Math.max(0, far + v * REACH))
      return [
        [-1, 0, 1].map((w) => {
          const s = o * 0.55 + w * REACH * 0.8
          const spot = [q.p[0] - q.u[1] * s + q.u[0] * beyond, q.p[1] + q.u[0] * s + q.u[1] * beyond]
          return pool.vert([spot[0], q.p[2] + 0.17, -spot[1]], [0, 1, 0], [(w + 1) / 2, (v + 1) / 2])
        }),
      ]
    })
    for (let i = 1; i < rows.length; i++)
      for (const k of [0, 1]) pool.quad(rows[i - 1][k], rows[i - 1][k + 1], rows[i][k + 1], rows[i][k])
  })
}
