// Pavements: a kerb, and paving behind it, dropped where another road joins.
import type { Cuts } from './corners'
import { along } from './join'
import type { Road } from './square'
import { lerp, type Mesher, type Point } from './util'

/** Kerb and paving together, metres. */
export const PAVED = 1.75
export const KERB = 0.13
export const UPSTAND = 0.11
/** What is left of the kerb where it is dropped. */
export const DROPPED = 0.02
const PIECE = 1.25
/** How far an end may run on to meet the other road, and in under its edge. */
const REACH = 4
const TUCK = 0.3
/** Roads are only known to half a metre: any nearer than this to the kerb, and
 * a pavement's own road would count as being in its way. */
const OFF = 0.8
/** Behind it grass slopes down to the ground, this far out. */
export const BANK = 0.9

interface Ground {
  isIn: (x: number, y: number) => boolean
  onRoad: (x: number, y: number) => boolean
  /** Which way the road runs at a point, if not just as its points do. */
  heading?: (i: number) => Point
  height: (x: number, y: number) => number
  /** Where a drive or a path comes out. */
  onPath?: (x: number, y: number) => boolean
  /** What its corners take off each end (`corners.ts`). */
  cuts?: Cuts
}

/** Both sides that have one. In the picture, u is across, kerb first, v along. */
export function buildPavement(
  { pts, pavement }: Pick<Road, 'pts' | 'pavement'>,
  half: number,
  lift: number,
  { isIn, onRoad, heading = (i) => along(pts, i), height, cuts, onPath = () => false }: Ground,
  mesh: Mesher,
  grass: Mesher,
) {
  // Points close together, each with the way to its left.
  type Spot = { p: Point; left: Point; far: number }
  const whole: Spot[] = []
  const turn = (i: number): Point => {
    const [ux, uy] = heading(i)
    return [-uy, ux]
  }
  let far = 0
  for (let i = 1; i < pts.length; i++) {
    const [a, b, from, to] = [pts[i - 1], pts[i], turn(i - 1), turn(i)]
    const l = Math.hypot(b[0] - a[0], b[1] - a[1])
    if (!l) continue
    const count = Math.ceil(l / PIECE)
    for (let k = whole.length ? 1 : 0; k <= count; k++) {
      const t = k / count
      const mix = (u: Point, v: Point) => u.map((w, n) => lerp(w, v[n], t))
      whole.push({ p: mix(a, b), left: mix(from, to), far: far + t * l })
    }
    far += l
  }

  for (const [k, side] of [1, -1].entries()) {
    if (!pavement[k]) continue
    const line = between(whole, cuts?.[k][0] ?? 0, far - (cuts?.[k][1] ?? 0))
    const out = ({ p, left }: Spot, o: number) => [
      p[0] + left[0] * side * o,
      p[1] + left[1] * side * o,
    ]
    // Whether another road's tarmac is in the way, from kerb to back.
    const clear = line.slice(1).map((b, i) =>
      [OFF, 1.3, PAVED].every((o) => {
        const [p, q] = [out(line[i], half + o), out(b, half + o)]
        return !onRoad((p[0] + q[0]) / 2, (p[1] + q[1]) / 2)
      }),
    )
    // At another road's mouth, how much further on the pavement meets it, this
    // far from the kerb: its end lies along that road, however it joins.
    const runOn = (i: number, way: number, o: number): number => {
      const { left } = line[i]
      const [x, y] = out(line[i], half + Math.max(o, OFF))
      for (let d = 0; d < REACH; d += 0.1)
        if (onRoad(x + left[1] * way * d, y - left[0] * way * d)) return d + TUCK
      return 0
    }
    /** The kerb is dropped where a drive crosses it. */
    const crossed = (i: number) => {
      const [x, y] = out(line[i], half + PAVED + 0.4)
      return onPath(x, y)
    }
    const row = (i: number) => {
      const { p, left, far } = line[i]
      const way = clear[i] === false ? 1 : clear[i - 1] === false ? -1 : 0
      const on = [0, KERB, PAVED].map((o) => (way ? way * runOn(i, way, o) : 0))
      const full = clear[i - 1] !== false && clear[i] !== false && !crossed(i)
      const top = p[2] + lift - 0.05 + (full ? UPSTAND + 0.03 : DROPPED)
      const at = (o: number, y: number): Point => {
        const [x, n] = out(line[i], half + o)
        const d = on[o < KERB ? 0 : o < PAVED ? 1 : 2]
        return [x + left[1] * d, y, -(n - left[0] * d)]
      }
      const v = far / 2.4
      const [up, face] = [
        [0, 1, 0],
        [-left[0] * side, 0, left[1] * side],
      ]
      return [
        mesh.vert(at(-0.02, p[2] + lift - 0.12), face, [0, v]),
        mesh.vert(at(0, top), face, [0.03, v]),
        mesh.vert(at(0, top), up, [0.03, v]),
        mesh.vert(at(KERB, top), up, [KERB / PAVED, v]),
        mesh.vert(at(PAVED, top + 0.02), up, [1, v]),
        // The gutter: over the verge, and just under the road's ragged edge.
        mesh.vert(at(-0.4, p[2] + lift - 0.055), up, [0.3, v]),
        mesh.vert(at(0, p[2] + lift - 0.055), up, [0.36, v]),
      ]
    }
    /** The bank behind, from under the paving's edge. */
    const bank = (i: number) => {
      const { p, left, far } = line[i]
      const [x, y] = out(line[i], half + PAVED - 0.03)
      const [fx, fy] = out(line[i], half + PAVED + BANK)
      const top = p[2] + lift + UPSTAND
      const foot = Math.min(height(fx, fy) - 0.03, top)
      const l = Math.hypot(BANK, top - foot)
      const face = [(left[0] * side * (top - foot)) / l, BANK / l, (-left[1] * side * (top - foot)) / l]
      const tint = [1, 1.02, 0.9]
      return [
        grass.vert([x, top - 0.01, -y], face, [0.55, far / 3], tint),
        grass.vert([fx, foot, -fy], face, [0.05, far / 3], tint),
      ]
    }
    let last: { i: number; row: number[] } | null = null
    for (let i = 1; i < line.length; i++) {
      const [a, b] = [line[i - 1].p, line[i].p]
      if (!clear[i - 1] || !isIn((a[0] + b[0]) / 2, (a[1] + b[1]) / 2)) continue
      const from: number[] = last?.i === i - 1 ? last.row : row(i - 1)
      const to = row(i)
      last = { i, row: to }
      const strip = (m: Mesher, p: number[], q: number[], n: number) => {
        if (side > 0) m.quad(p[n], q[n], q[n + 1], p[n + 1])
        else m.quad(p[n], p[n + 1], q[n + 1], q[n])
      }
      for (const n of [0, 2, 3, 5]) strip(mesh, from, to, n)
      // At a mouth it would lie over the other road.
      const mouth = clear[i - 2] === false || clear[i] === false
      const foot = [line[i - 1], line[i]].map((q) => out(q, half + PAVED + BANK))
      if (!mouth && !crossed(i - 1) && !crossed(i) && !foot.some(([x, y]) => onRoad(x, y))) strip(grass, bank(i - 1), bank(i), 0)
    }
  }
}

/** The part of a line from `lo` to `hi` metres along it. */
function between<S extends { p: Point; left: Point; far: number }>(line: S[], lo: number, hi: number): S[] {
  const at = (d: number): S[] => {
    const i = line.findIndex((s) => s.far >= d)
    if (i < 1) return []
    const [a, b] = [line[i - 1], line[i]]
    const t = (d - a.far) / (b.far - a.far || 1)
    const mix = (u: Point, v: Point) => u.map((w, n) => lerp(w, v[n], t))
    return [{ ...a, p: mix(a.p, b.p), left: mix(a.left, b.left), far: d }]
  }
  const end = line.at(-1)?.far ?? 0
  if (lo <= 0 && hi >= end) return line
  if (hi - lo < 0.1) return []
  const inner = line.filter((s) => (lo <= 0 || s.far > lo + 0.05) && (hi >= end || s.far < hi - 0.05))
  return [...(lo > 0 ? at(lo) : []), ...inner, ...(hi < end ? at(hi) : [])]
}
