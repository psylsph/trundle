// The corners where roads meet: the kerb goes round in a curve, the tarmac
// runs out to it, and the pavement follows it from one road into the other.
import { BANK, DROPPED, KERB, PAVED, UPSTAND } from './pavement'
import { CAMBER } from './ranks'
import type { Road } from './square'
import { lerp, smooth, type Mesher, type Point } from './util'

/** Radius of the kerb, metres: into a street, and into a yard or drive. */
const ROUND = 4.5
const TIGHT = 2.3
/** As tight as it goes, where the map has a road in short pieces. */
const LEAST = 0.9
/** A corner takes up no more of a road than this; and what share of it, alone
 * on its side of it or with another at the far end. */
const LONGEST = 14
const [ALONE, SHARE] = [0.95, 0.47]
/** Nearly straight on, or doubling back, there is no corner to round. */
const [NARROW, STRAIGHT] = [0.4, 2.9]
const PIECE = 0.5
/** The tarmac covers the road's ragged, mossy edge, and out under the kerb. */
const [LAP, OUT] = [0.45, 0.1]
/** Laid in pieces about this big, this far over the roads. */
const PATCH = 1
const OVER = 0.02
/** The steepest it falls away from a road's edge. */
const SAG = 0.2
/** A side road comes up to the one it joins over this far. */
const RAMP = 2.8
/** Its inner edges reach down this far, so that nobody sees in under them. */
const SKIRT = 0.45
/** Roads are this much lower at their edges than in the middle (`square.ts`). */
const EDGE = [0, 0.12, 0.25, 0.5, 0.75, 1]

/** One place round the kerb. */
interface Step {
  p: Point
  /** Away from the road: a unit vector. */
  land: Point
  /** How much of a pavement is here, 0 to 1. */
  paved: number
  far: number
}
export interface Corner {
  /** Where the roads meet. */
  at: Point
  kerb: Step[]
  /** The extra tarmac, starting where both roads cover it. */
  tarmac: Point[]
  /** Half of where a side road meets the one it joins, which may lie higher or
   * lower there: rows across it, starting in the other's edge. */
  mouth: Point[][]
  /** Where that is along `tarmac`: beside its last places, or its first. */
  after: boolean
  /** How high its tarmac lies: over both roads, and between the two beyond. */
  level: (x: number, y: number) => number
  /** Where in the picture of its tarmac a place on it is. */
  paint: (x: number, y: number) => Point
  pavement: boolean
}
/** How much of each end of a road's pavements corners take up, metres: by the
 * side, left first, then at its start and its end. */
export type Cuts = [Point, Point]

interface Rules {
  half: (road: Road) => number
  /** How far its surface lies above its height. */
  lift: (road: Road) => number
  heading: (road: Road, i: number) => Point
}

/** A road as it leaves a junction. */
interface Arm {
  road: Road
  end: 0 | 1
  length: number
  /** The way it goes over its first few metres. */
  way: Point
  /** Whether it carries on straight over the junction. */
  through?: boolean
}

export const lengthOf = (pts: Point[]) =>
  pts.slice(1).reduce((sum, p, i) => sum + Math.hypot(p[0] - pts[i][0], p[1] - pts[i][1]), 0)

/** `d` metres out along an arm: the place, the way on, and the way to its left,
 * just as `buildPavement` has it. */
function out({ road, end }: Pick<Arm, 'road' | 'end'>, d: number, heading: Rules['heading']) {
  const { pts } = road
  const s = end ? -1 : 1
  let i = end ? pts.length - 1 : 0
  for (;;) {
    const j = i + s
    const [a, b] = [pts[i], pts[j]]
    const l = Math.hypot(b[0] - a[0], b[1] - a[1])
    if (d > l && pts[j + s]) {
      d -= l
      i = j
      continue
    }
    const t = l ? Math.min(1, d / l) : 0
    const [u, v] = [heading(road, i), heading(road, j)]
    const on = [lerp(u[0], v[0], t) * s, lerp(u[1], v[1], t) * s]
    return { p: a.map((w, k) => lerp(w, b[k], t)), on, left: [-on[1], on[0]] }
  }
}

/** How far beyond a road's edge a place is, and how high the road is there. */
function near({ pts }: Road, half: number, lift: number, x: number, y: number) {
  let [best, z, past] = [Infinity, 0, 0]
  for (let i = 1; i < pts.length; i++) {
    const [a, b] = [pts[i - 1], pts[i]]
    const [dx, dy] = [b[0] - a[0], b[1] - a[1]]
    const l = Math.hypot(dx, dy)
    if (!l) continue
    const along = ((x - a[0]) * dx + (y - a[1]) * dy) / l
    const on = Math.min(l, Math.max(0, along))
    const d = Math.hypot(x - a[0] - (dx * on) / l, y - a[1] - (dy * on) / l)
    if (d >= best) continue
    // It stops square at its ends, and not in a round.
    past = (i === 1 && along < 0) || (i === pts.length - 1 && along > l) ? Math.abs(along - on) : 0
    best = d
    z = lerp(a[2], b[2], on / l)
  }
  const aside = Math.sqrt(Math.max(0, best * best - past * past))
  return { off: Math.max(0, aside - half, past), z: z + lift - CAMBER * Math.min(1, aside / half) }
}

/** Every corner, and what each takes off the pavements that lead to it. */
export function cornersOf(roads: Road[], rules: Rules) {
  const { half, lift, heading } = rules
  const cuts = new Map<Road, Cuts>()
  const places = new Map<string, Arm[]>()
  for (const road of roads) {
    const { pts } = road
    if (road.rough || road.bridge || pts.length < 2) continue
    const length = lengthOf(pts)
    if (length < 1) continue
    for (const end of [0, 1] as const) {
      const from = pts[end ? pts.length - 1 : 0]
      const { p } = out({ road, end }, Math.min(6, length / 2), heading)
      const l = Math.hypot(p[0] - from[0], p[1] - from[1]) || 1
      const spot = `${Math.round(from[0] * 10)},${Math.round(from[1] * 10)}`
      if (!places.has(spot)) places.set(spot, [])
      places.get(spot)!.push({ road, end, length, way: [(p[0] - from[0]) / l, (p[1] - from[1]) / l] })
    }
  }
  // Which corners there are comes first, as those on one short road share it.
  const found: { a: Arm; b: Arm; turn: number; all: Road[] }[] = []
  const used = new Set<string>()
  // As each road's points run, which of its sides a corner is on.
  const sides = (a: Arm, b: Arm) => [a.end ? 1 : 0, b.end ? 0 : 1]
  const key = ({ road }: Arm, side: number, end: number) => `${roads.indexOf(road)},${side},${end}`
  for (const arms of places.values()) {
    if (arms.length < 2) continue
    const angle = ({ way }: Arm) => Math.atan2(way[1], way[0])
    arms.sort((a, b) => angle(a) - angle(b) || a.road.id - b.road.id)
    for (const a of arms) a.through = arms.some((b) => a.way[0] * b.way[0] + a.way[1] * b.way[1] < -0.9)
    arms.forEach((a, n) => {
      // The corner is on the left of one and the right of the next.
      const b = arms[(n + 1) % arms.length]
      const turn = (angle(b) - angle(a) + 2 * Math.PI) % (2 * Math.PI)
      if (turn < NARROW || turn > STRAIGHT) return
      // Two that run on as one road are cut along the same line already.
      const [u, v] = [a, b].map(({ road, end }) => heading(road, end ? road.pts.length - 1 : 0))
      if (Math.abs(u[0] * v[0] + u[1] * v[1]) > 0.9999) return
      // The road that carries on counts with both its pieces.
      const all = arms.filter((c) => c === a || c === b || c.through).map(({ road }) => road)
      found.push({ a, b, turn, all })
      const [ka, kb] = sides(a, b)
      used.add(key(a, ka, a.end)).add(key(b, kb, b.end))
    })
  }
  const corners: Corner[] = []
  // Where a side road comes out from under the one it joins, by the half.
  const outs = new Map<Road, [Point, Point]>()
  for (const { a, b, turn, all } of found) {
    const [ka, kb] = sides(a, b)
    const [ha, hb] = [half(a.road), half(b.road)]
    // How far out along each the two kerbs would cross.
    const [sa, sb] = [
      (hb + ha * Math.cos(turn)) / Math.sin(turn),
      (ha + hb * Math.cos(turn)) / Math.sin(turn),
    ]
    const wanted = [a, b].some(({ road }) => (road.cls ?? '').startsWith('service')) ? TIGHT : ROUND
    const room = Math.min(
      ...([[a, sa, ka], [b, sb, kb]] as const).map(([arm, s, side]) => {
        const share = used.has(key(arm, side, 1 - arm.end)) ? SHARE : ALONE
        return Math.min(share * arm.length, LONGEST) - s
      }),
    )
    const reach = Math.min(wanted / Math.tan(turn / 2), room)
    const radius = reach * Math.tan(turn / 2)
    if (radius < LEAST || sa + reach < 0.2 || sb + reach < 0.2) continue

    const [from, to] = [out(a, sa + reach, heading), out(b, sb + reach, heading)]
    const beside = ({ p, left }: typeof from, o: number, up: number) => [p[0] + left[0] * o, p[1] + left[1] * o, p[2] + up]
    const [start, stop] = [beside(from, ha, lift(a.road)), beside(to, -hb, lift(b.road))]
    const level = (x: number, y: number) => {
      const by = all.map((road) => near(road, half(road), lift(road), x, y))
      // Never far below any either: it would show through.
      const least = Math.max(...by.map(({ off, z }) => z - off * SAG))
      if (by.some(({ off }) => !off)) return least + OVER
      // Beyond them the nearer counts the most, and at its edge is all that does.
      let [sum, weight] = [0, 0]
      for (const { off, z } of by) {
        const w = 1 / (off * off + 1e-4)
        sum += z * w
        weight += w
      }
      return Math.max(least, sum / weight) + OVER
    }
    const pull = (4 / 3) * Math.tan((Math.PI - turn) / 4) * radius
    const bend = [
      start,
      [start[0] - from.on[0] * pull, start[1] - from.on[1] * pull],
      [stop[0] - to.on[0] * pull, stop[1] - to.on[1] * pull],
      stop,
    ]
    const [pa, pb] = [a.road.pavement[ka], b.road.pavement[kb]]
    const count = Math.max(4, Math.ceil(((Math.PI - turn) * radius) / PIECE))
    const kerb: Step[] = []
    for (let i = 0; i <= count; i++) {
      const t = i / count
      const w = [(1 - t) ** 3, 3 * t * (1 - t) ** 2, 3 * t * t * (1 - t), t ** 3]
      const [x, y] = [0, 1].map((k) => bend.reduce((sum, q, m) => sum + q[k] * w[m], 0))
      const g = [-((1 - t) ** 2), (1 - t) ** 2 - 2 * t * (1 - t), 2 * t * (1 - t) - t * t, t * t]
      const [dx, dy] = [0, 1].map((k) => bend.reduce((sum, q, m) => sum + q[k] * g[m], 0))
      const l = Math.hypot(dx, dy) || 1
      // At either end just as the road there has it, so that nothing shows.
      const land = i === 0 ? from.left : i === count ? to.left.map((q) => -q) : [dy / l, -dx / l]
      // One with nothing to join on the other road comes down to it.
      const paved = pa && pb ? 1 : pa ? 1 - smooth(0.55, 1, t) : pb ? smooth(0, 0.45, t) : 0
      const last = kerb.at(-1)
      const far = last ? last.far + Math.hypot(x - last.p[0], y - last.p[1]) : 0
      const z = i === 0 ? start[2] : i === count ? stop[2] : level(x, y) - OVER + CAMBER
      kerb.push({ p: [x, y, z], land, paved, far })
    }
    const at = a.road.pts[a.end ? a.road.pts.length - 1 : 0]
    const crossing = out(a, Math.max(0, sa), heading)
    const tip = beside(crossing, ha, Math.min(lift(a.road), lift(b.road)))
    const l = Math.hypot(tip[0] - at[0], tip[1] - at[1]) || 1
    const tarmac = [
      [0, 1].map((k) => tip[k] - ((tip[k] - at[k]) / l) * 2 * LAP).concat(tip[2]),
      // Out along the edge of one road, which may bend, and back along the other's.
      ...EDGE.map((t) => beside(out(a, Math.max(0, sa) + (sa + reach - Math.max(0, sa)) * t, heading), ha - LAP, lift(a.road))),
      ...kerb.map(({ p, land }) => [p[0] + land[0] * OUT, p[1] + land[1] * OUT, p[2]]),
      ...EDGE.map((t) => beside(out(b, Math.max(0, sb) + (sb + reach - Math.max(0, sb)) * t, heading), LAP - hb, lift(b.road))).reverse(),
    ]
    // The picture lies as the first road's does, and repeats.
    const paint = (x: number, y: number) => {
      const [dx, dy] = [x - at[0], y - at[1]]
      return [(a.way[0] * dy - a.way[1] * dx) / 6, (dx * a.way[0] + dy * a.way[1]) / 12]
    }
    const mouth: Point[][] = []
    if (a.through !== b.through) {
      const [arm, side, own, other] = a.through ? [b, -1, hb, ha] : [a, 1, ha, hb]
      const across = Math.ceil(own / PATCH)
      for (let k = 0; k <= 4; k++)
        mouth.push(
          Array.from({ length: across + 1 }, (_, m) => {
            const o = lerp(0, own - LAP + 0.1, m / across)
            const from = Math.max(0, (other - LAP + o * Math.cos(turn)) / Math.sin(turn))
            const far = Math.min(from + (RAMP * k) / 4, Math.max(from, arm.length * 0.6))
            return beside(out(arm, far, heading), side * o, 0)
          }),
        )
      const edge = (o: number) => Math.max(0, (other - LAP + o * Math.cos(turn)) / Math.sin(turn))
      if (!outs.has(arm.road)) outs.set(arm.road, [[], []])
      // As far as the ramp is sure to cover it, and no more than it needs.
      outs.get(arm.road)![arm.end].push(Math.min(Math.max(edge(0), edge(own)), Math.min(edge(0), edge(own)) + RAMP - 0.6, arm.length * 0.4))
    }
    corners.push({ at, kerb, tarmac, mouth, after: a.through === true, level, paint, pavement: pa || pb })
    for (const [arm, k, cut] of [[a, ka, sa + reach], [b, kb, sb + reach]] as const) {
      if (!cuts.has(arm.road)) cuts.set(arm.road, [[0, 0], [0, 0]])
      cuts.get(arm.road)![k][arm.end] = cut
    }
  }
  return {
    corners,
    cuts: (road: Road) => cuts.get(road),
    /** How much of each end of a road lies hidden under another, metres: only
     * where there is a ramp on both sides of it to hide where it starts. */
    hidden: (road: Road) => [0, 1].map((end) => {
      const halves = outs.get(road)?.[end] ?? []
      return halves.length === 2 ? Math.min(...halves) : 0
    }),
  }
}

/** The tarmac, kerb, paving and grass of one corner. */
export function buildCorner(
  { kerb, tarmac, mouth, after, level, paint, pavement }: Corner,
  { onRoad, height }: { onRoad: (x: number, y: number) => boolean; height: (x: number, y: number) => number },
  road: Mesher,
  paving: Mesher,
  grass: Mesher,
) {
  const up = [0, 1, 0]
  const lay = (x: number, y: number) => road.vert([x, level(x, y), -y], up, paint(x, y))
  // In rings about the point where it starts.
  const [tip, ...rim] = tarmac
  const rings = Math.ceil(Math.max(...rim.map((p) => Math.hypot(p[0] - tip[0], p[1] - tip[1]))) / PATCH)
  const centre = lay(tip[0], tip[1])
  const spokes = rim.map((p) =>
    Array.from({ length: rings }, (_, k) => lay(lerp(tip[0], p[0], (k + 1) / rings), lerp(tip[1], p[1], (k + 1) / rings))),
  )
  for (let i = 1; i < rim.length; i++) {
    const [p, q, u, v] = [rim[i - 1], rim[i], spokes[i - 1], spokes[i]]
    const left = (p[0] - tip[0]) * (q[1] - tip[1]) - (p[1] - tip[1]) * (q[0] - tip[0]) > 0
    const [s, t] = left ? [u, v] : [v, u]
    road.i.push(centre, s[0], t[0])
    for (let k = 1; k < rings; k++) road.quad(s[k - 1], s[k], t[k], t[k - 1])
  }

  // Down from its edges out on the roads, but not where the mouth joins on.
  const last = mouth.length > 0 && after ? [] : tarmac.slice(-EDGE.length)
  const inner = [...last, ...tarmac.slice(0, mouth.length > 0 && !after ? 1 : EDGE.length + 1)]
  const hem = inner.map(([x, y]) => [
    road.vert([x, level(x, y) - 0.01, -y], up, paint(x, y)),
    road.vert([x, level(x, y) - SKIRT, -y], up, paint(x, y)),
  ])
  for (let i = 1; i < hem.length; i++) road.quad(hem[i - 1][0], hem[i - 1][1], hem[i][1], hem[i][0])

  const rowsIn = mouth.map((row) => row.map(([x, y]) => lay(x, y)))
  for (let k = 1; k < mouth.length; k++)
    for (let m = 1; m < mouth[k].length; m++) {
      const [p, q, v] = [mouth[k - 1][m - 1], mouth[k - 1][m], mouth[k][m]]
      const [c, d, e, f] = [rowsIn[k - 1][m - 1], rowsIn[k - 1][m], rowsIn[k][m], rowsIn[k][m - 1]]
      if ((q[0] - p[0]) * (v[1] - p[1]) - (q[1] - p[1]) * (v[0] - p[0]) > 0) road.quad(c, d, e, f)
      else road.quad(c, f, e, d)
    }

  const strip = (m: Mesher, p: number[], q: number[], n: number) => m.quad(p[n], p[n + 1], q[n + 1], q[n])
  const rows = kerb.map(({ p: [x, y, z], land: [lx, ly], paved, far }) => {
    const at = (o: number, h: number): Point => [x + lx * o, h, -(y + ly * o)]
    const edge = pavement ? PAVED : 0
    const top = z - 0.05 + (pavement ? lerp(DROPPED, UPSTAND + 0.03, paved) : 0)
    // Behind it all, grass down to the ground.
    const back = edge - 0.03
    const foot = Math.min(height(x + lx * (edge + BANK), y + ly * (edge + BANK)) - 0.03, top)
    const l = Math.hypot(BANK, top - foot)
    const slope = [(lx * (top - foot)) / l, BANK / l, (-ly * (top - foot)) / l]
    const tint = [1, 1.02, 0.9]
    const bank = [
      grass.vert(at(back, top + (pavement ? 0.01 : -0.012)), slope, [0.55, far / 3], tint),
      grass.vert(at(edge + BANK, foot), slope, [0.05, far / 3], tint),
    ]
    const open = onRoad(x + lx * (edge + BANK), y + ly * (edge + BANK))
    if (!pavement) return { bank, open, paved: [] }
    const v = far / 2.4
    const face = [-lx, 0, ly]
    return {
      bank,
      open,
      paved: [
        paving.vert(at(-0.02, z - 0.12), face, [0, v]),
        paving.vert(at(0, top), face, [0.03, v]),
        paving.vert(at(0, top), up, [0.03, v]),
        paving.vert(at(KERB, top), up, [KERB / PAVED, v]),
        paving.vert(at(PAVED, top + 0.02), up, [1, v]),
      ],
    }
  })
  for (let i = 1; i < rows.length; i++) {
    const [p, q] = [rows[i - 1], rows[i]]
    if (pavement) for (const n of [0, 2, 3]) strip(paving, p.paved, q.paved, n)
    if (!p.open && !q.open) strip(grass, p.bank, q.bank, 0)
  }
}
