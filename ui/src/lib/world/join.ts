// Where one road runs on as another, both ends are cut along the same line:
// cut square, each to its own road, they leave a wedge of grass in a bend.
import type { Point } from './util'

interface Line {
  id: number
  pts: Point[]
}

/** Which way a line runs at point `i`: a unit vector. */
export function along(pts: Point[], i: number): Point {
  const [a, b] = [pts[Math.max(0, i - 1)], pts[Math.min(pts.length - 1, i + 1)]]
  const l = Math.hypot(b[0] - a[0], b[1] - a[1]) || 1
  return [(b[0] - a[0]) / l, (b[1] - a[1]) / l]
}

/** Which way each road runs at its points, agreed with the one it runs on
 * into: the straightest on, but one of the same rank before any other. */
export function headings<R extends Line>(roads: R[], rankOf: (road: R) => number) {
  // The ends that meet at each place, each with its way out from there.
  const places = new Map<string, { road: R; i: number; out: Point }[]>()
  for (const road of roads) {
    const { pts } = road
    if (pts.length < 2) continue
    for (const i of [0, pts.length - 1]) {
      const [x, y] = along(pts, i)
      const key = `${Math.round(pts[i][0] * 10)},${Math.round(pts[i][1] * 10)}`
      if (!places.has(key)) places.set(key, [])
      places.get(key)!.push({ road, i, out: i ? [-x, -y] : [x, y] })
    }
  }
  const agreed = new Map<R, Map<number, Point>>()
  for (const ends of places.values()) {
    const pairs = ends.flatMap((a, n) =>
      ends.slice(n + 1).map((b) => ({
        a,
        b,
        other: rankOf(a.road) === rankOf(b.road) ? 0 : 1,
        // -1 for straight on.
        bend: a.out[0] * b.out[0] + a.out[1] * b.out[1],
        ids: Math.min(a.road.id, b.road.id) * 1e6 + Math.max(a.road.id, b.road.id),
      })),
    )
    pairs.sort((p, q) => p.other - q.other || p.bend - q.bend || p.ids - q.ids)
    const done = new Set<object>()
    for (const { a, b, bend } of pairs) {
      // Sharper than a right angle is a turning, not the same road.
      if (bend > 0 || done.has(a) || done.has(b)) continue
      done.add(a).add(b)
      const [x, y] = [a.out[0] - b.out[0], a.out[1] - b.out[1]]
      const l = Math.hypot(x, y)
      for (const [end, way] of [[a, 1], [b, -1]] as const) {
        const s = ((end.i ? -1 : 1) * way) / l
        if (!agreed.has(end.road)) agreed.set(end.road, new Map())
        agreed.get(end.road)!.set(end.i, [x * s, y * s])
      }
    }
  }
  return (road: R, i: number): Point => agreed.get(road)?.get(i) ?? along(road.pts, i)
}
