// Houses, sheds and barns with proper roofs, from their outlines on the map.
import { hash, Mesher, rng, type Point } from './util'

/** Different walls and roofs a house can have. */
export const LOOKS = 4

/** Split an outline into upright boxes in its own frame, biggest first. */
export function boxes(ring: Point[]) {
  let [len, ang] = [0, 0]
  for (let i = 0; i < ring.length; i++) {
    const [a, b] = [ring[i], ring[(i + 1) % ring.length]]
    const l = Math.hypot(b[0] - a[0], b[1] - a[1])
    if (l > len) [len, ang] = [l, Math.atan2(b[1] - a[1], b[0] - a[0])]
  }
  const [cs, sn] = [Math.cos(ang), Math.sin(ang)]
  const pts = ring.map(([x, y]) => [x * cs + y * sn, -x * sn + y * cs])
  const cuts = (k: number) => {
    const sorted = pts.map((p) => p[k]).sort((a, b) => a - b)
    for (let gap = 0.9; ; gap *= 1.5) {
      const out: number[] = []
      for (const v of sorted) if (!out.length || v - out[out.length - 1] > gap) out.push(v)
      if (out.length <= 10) return out
    }
  }
  const [xs, ys] = [cuts(0), cuts(1)]
  const isIn = (x: number, y: number) => {
    let on = false
    for (let i = 0, j = pts.length - 1; i < pts.length; j = i++) {
      const [a, b] = [pts[i], pts[j]]
      if (a[1] > y !== b[1] > y && x < ((b[0] - a[0]) * (y - a[1])) / (b[1] - a[1]) + a[0]) on = !on
    }
    return on
  }
  const cell = ys
    .slice(1)
    .map((y, j) => xs.slice(1).map((x, i) => isIn((x + xs[i]) / 2, (y + ys[j]) / 2)))
  const found: Box[] = []
  for (let n = 0; n < 4; n++) {
    let top = { a: 0, i0: 0, i1: 0, j0: 0, j1: 0 }
    for (let j0 = 0; j0 < cell.length; j0++)
      for (let i0 = 0; i0 < cell[0].length; i0++)
        for (let j1 = j0; j1 < cell.length; j1++)
          for (let i1 = i0; i1 < cell[0].length; i1++) {
            const whole = cell.slice(j0, j1 + 1).every((r) => r.slice(i0, i1 + 1).every(Boolean))
            if (!whole) break
            const a = (xs[i1 + 1] - xs[i0]) * (ys[j1 + 1] - ys[j0])
            if (a > top.a) top = { a, i0, i1, j0, j1 }
          }
    if (top.a < 5) break
    for (let j = top.j0; j <= top.j1; j++)
      for (let i = top.i0; i <= top.i1; i++) cell[j][i] = false
    found.push([xs[top.i0], ys[top.j0], xs[top.i1 + 1], ys[top.j1 + 1]])
  }
  return { found, out: (x: number, y: number) => [x * cs - y * sn, x * sn + y * cs] }
}

type Box = [number, number, number, number]
/** A long building on a slope steps down it, at every drop of this, metres. */
const DROP = 0.9
/** No step makes a part shorter than this. */
const SHORTEST = 6

/** The lowest and highest ground under a box. */
function groundUnder([x0, y0, x1, y1]: Box, at: (x: number, y: number) => number) {
  let [low, high] = [Infinity, -Infinity]
  const along = (a: number, b: number) => {
    const n = Math.max(1, Math.ceil((b - a) / 3))
    return Array.from({ length: n + 1 }, (_, i) => a + ((b - a) * i) / n)
  }
  for (const y of along(y0, y1))
    for (const x of along(x0, x1)) {
      const h = at(x, y)
      low = Math.min(low, h)
      high = Math.max(high, h)
    }
  return { low, high }
}

/** The box in as many lengths as its slope asks for. */
export function stepped(box: Box, at: (x: number, y: number) => number): Box[] {
  const [x0, y0, x1, y1] = box
  const alongX = x1 - x0 >= y1 - y0
  const long = alongX ? x1 - x0 : y1 - y0
  const [mx, my] = [(x0 + x1) / 2, (y0 + y1) / 2]
  const fall = alongX ? at(x0, my) - at(x1, my) : at(mx, y0) - at(mx, y1)
  const count = Math.max(1, Math.min(Math.round(Math.abs(fall) / DROP), Math.floor(long / SHORTEST)))
  return Array.from({ length: count }, (_, i): Box => {
    const [a, b] = [i / count, (i + 1) / count]
    return alongX
      ? [x0 + long * a, y0, x0 + long * b, y1]
      : [x0, y0 + long * a, x1, y0 + long * b]
  })
}

/**
 * Build the houses at `rings` (metres from the square's corner, which is at
 * `corner` in the world) into `part`, one mesh for each material.
 */
export function buildHouses(
  rings: Point[][],
  corner: Point,
  height: (x: number, y: number) => number,
  part: (name: string) => Mesher,
) {
  for (const ring of rings) {
    const r = rng(hash(ring[0][0] + corner[0], ring[0][1] + corner[1], 77) * 1e9)
    const { found, out } = boxes(ring)
    if (!found.length) continue
    const whole = found.reduce((a, b) => a + (b[2] - b[0]) * (b[3] - b[1]), 0)
    const big = whole > 240
    const shed = whole < 34
    const look = Math.floor(r() * LOOKS)
    // Its own shade, which also tells its lit windows from next door's.
    const own = 0.86 + 0.2 * r()
    const shade = [own, own * (0.97 + 0.05 * r()), own * (0.94 + 0.08 * r())]
    const land = (x: number, y: number) => {
      const [e, no] = out(x, y)
      return height(e, no)
    }
    const ends = part(`end${look}`)
    const gable = big ? part('barn') : ends
    const wall = big ? part('barn') : shed ? ends : part(`wall${look}`)
    const roof = part(big ? 'barnRoof' : `roof${look}`)
    const P = (x: number, y: number, z: number): Point => {
      const [e, no] = out(x, y)
      return [e, z, -no]
    }
    const N = (x: number, y: number): Point => {
      const [e, no] = out(x, y)
      return [e, 0, -no]
    }
    const wings = found.flatMap((box, n) => {
      const eaves = big ? 4.6 : shed ? 2.1 : n && r() < 0.5 ? 2.7 : 5.1
      return stepped(box, land).map((b) => ({ box: b, n, eaves }))
    })
    wings.forEach(({ box, n, eaves }) => {
      const [x0, y0, x1, y1] = box
      // The floor is level with the highest ground, so no window is buried.
      const { low, high: floor } = groundUnder(box, land)
      const alongX = x1 - x0 >= y1 - y0
      const span = alongX ? y1 - y0 : x1 - x0
      const rise = (span / 2) * (big ? 0.32 : 0.82)
      const lo = low - 0.4
      const hi = floor + eaves
      const side = (m: Mesher, a: Point, b: Point, f: Point) => {
        const l = Math.hypot(b[0] - a[0], b[1] - a[1])
        const [us, vs] = big
          ? [l / 4, eaves / 4]
          : shed
            ? [l / 3, 0.8]
            : [Math.max(1, Math.round(l / 3.3)), Math.max(1, Math.round(eaves / 2.6))]
        const strip = (of: Mesher, z0: number, z1: number, u: number, v: number) =>
          of.quad(
            of.vert(P(a[0], a[1], z0), f, [0, 0], shade),
            of.vert(P(b[0], b[1], z0), f, [u, 0], shade),
            of.vert(P(b[0], b[1], z1), f, [u, v], shade),
            of.vert(P(a[0], a[1], z1), f, [0, v], shade),
          )
        strip(m, floor, hi, us, vs)
        // Down to the lowest ground: the same wall, with no windows in it.
        strip(gable, lo, floor, l / 3, (floor - lo) / 2.6)
      }
      const [level, upright] = alongX ? [wall, gable] : [gable, wall]
      side(level, [x0, y0], [x1, y0], N(0, -1))
      side(level, [x1, y1], [x0, y1], N(0, 1))
      side(upright, [x1, y0], [x1, y1], N(1, 0))
      side(upright, [x0, y1], [x0, y0], N(-1, 0))

      // From here on, along the ridge and across it.
      const over = shed ? 0.15 : 0.35
      const drop = (over * rise) / (span / 2)
      const Q = (l: number, w: number, z: number) => (alongX ? P(l, w, z) : P(w, l, z))
      const F = (l: number, w: number) => (alongX ? N(l, w) : N(w, l))
      const [l0, l1, w0, w1] = alongX ? [x0, x1, y0, y1] : [y0, y1, x0, x1]
      const mid = (w0 + w1) / 2
      const long = l1 - l0 + over * 2
      const slope = Math.hypot(span / 2 + over, rise + drop)
      const pitch = Math.hypot(rise, span / 2)
      for (const dir of [-1, 1]) {
        const edge = dir < 0 ? w0 - over : w1 + over
        const flat = F(0, dir)
        const f = [(flat[0] * rise) / pitch, span / 2 / pitch, (flat[2] * rise) / pitch]
        roof.quad(
          roof.vert(Q(l0 - over, edge, hi - drop), f, [0, 0], shade),
          roof.vert(Q(l1 + over, edge, hi - drop), f, [long / 3, 0], shade),
          roof.vert(Q(l1 + over, mid, hi + rise), f, [long / 3, slope / 3], shade),
          roof.vert(Q(l0 - over, mid, hi + rise), f, [0, slope / 3], shade),
        )
        // The triangle under the roof.
        const end = dir < 0 ? l0 : l1
        const g = F(dir, 0)
        gable.i.push(
          gable.vert(Q(end, w0, hi), g, [0, 0], shade),
          gable.vert(Q(end, w1, hi), g, [span / 3, 0], shade),
          gable.vert(Q(end, mid, hi + rise), g, [span / 6, rise / 2.6], shade),
        )
      }
      if (big || shed || n) return
      // A chimney.
      const at = l0 + (l1 - l0) * (r() < 0.5 ? 0.1 : 0.9)
      const [half, tall] = [0.42, hi + rise + 1]
      const corners = [
        [-1, -1],
        [1, -1],
        [1, 1],
        [-1, 1],
      ]
      const facing = [F(0, -1), F(1, 0), F(0, 1), F(-1, 0)]
      const spot = ([a, b]: Point, z: number) => Q(at + a * half, mid + b * half, z)
      corners.forEach((a, k) => {
        const b = corners[(k + 1) % 4]
        const f = facing[k]
        ends.quad(
          ends.vert(spot(a, hi), f, [0, 0], shade),
          ends.vert(spot(b, hi), f, [0.3, 0], shade),
          ends.vert(spot(b, tall), f, [0.3, 1], shade),
          ends.vert(spot(a, tall), f, [0, 1], shade),
        )
      })
      const trim = part('trim')
      const [a, b, c, d] = corners.map((k) =>
        trim.vert(spot(k, tall), [0, 1, 0], [0, 0], [0.62, 0.36, 0.26]),
      )
      trim.quad(a, b, c, d)
    })
  }
}
