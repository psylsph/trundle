// Houses, sheds and barns with proper roofs, from their outlines on the map.
import { DOORS, layerU, NEAR_M, ONE_FLOOR, roofLayer, STREET, styleOf, wallLayer, type Roof, type Wall } from './styles'
import { clamp, hash, Mesher, rng, type Point } from './util'

const isIn = (pts: Point[], x: number, y: number) => {
  let on = false
  for (let i = 0, j = pts.length - 1; i < pts.length; j = i++) {
    const [a, b] = [pts[i], pts[j]]
    if (a[1] > y !== b[1] > y && x < ((b[0] - a[0]) * (y - a[1])) / (b[1] - a[1]) + a[0]) on = !on
  }
  return on
}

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
  const cell = ys
    .slice(1)
    .map((y, j) => xs.slice(1).map((x, i) => isIn(pts, (x + xs[i]) / 2, (y + ys[j]) / 2)))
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

/** Any smaller is a shed or a garage, square metres. */
export const SMALLEST = 34

type Box = [number, number, number, number]
/** Draw a box's sides in until it is clear of the road. A box squares off an
 * outline's slanting walls, and may reach further than they do. Null if there
 * is nothing much left. */
export function clearOf(box: Box, onRoad: (x: number, y: number) => boolean): Box | null {
  const b: Box = [...box]
  for (;;) {
    const [w, d] = [b[2] - b[0], b[3] - b[1]]
    if (w < 1.2 || d < 1.2) return null
    // The road may cut across a corner, and so meet two sides: it is the side
    // with more of it that gives way.
    const met = [0, 1, 2, 3].map((k) => {
      const count = Math.ceil((k % 2 ? w : d) / 0.5)
      let hits = 0
      for (let i = 0; i <= count; i++) {
        const t = i / count
        if (k % 2 ? onRoad(b[0] + w * t, b[k]) : onRoad(b[k], b[1] + d * t)) hits++
      }
      return hits / (count + 1)
    })
    const most = Math.max(...met)
    if (!most) return b
    b[met.indexOf(most)] += met.indexOf(most) < 2 ? 0.25 : -0.25
  }
}

/** A long building on a slope steps down it, at every drop of this, metres. */
const DROP = 0.9
/** Parts thinner than this are left off, and than this are one floor high. */
const SLIVER = 1.7
const NARROW = 3.4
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

/** Homes no deeper than this may stand in a row; anything deeper is a hall. */
const DEEP = 12.5
/** From one floor to the next, metres, give or take. */
const FLOOR = 2.55
/** No bungalow is less wide than this. */
const NARROWEST = 7.5
/** No window or door goes on less wall than this. */
const PIECE = 1.8

/** A length of wall, and whether something is built against it. */
interface Stretch {
  from: number
  to: number
  hidden: boolean
}
/** A wall in the lengths that can be seen and those that cannot. */
export function stretches(long: number, hidden: (s: number) => boolean): Stretch[] {
  const count = Math.max(1, Math.ceil(long / 0.2))
  const out: Stretch[] = []
  for (let i = 0; i < count; i++) {
    const [from, to] = [(long * i) / count, (long * (i + 1)) / count]
    const now = hidden((from + to) / 2)
    const last = out[out.length - 1]
    if (last?.hidden === now) last.to = to
    else out.push({ from, to, hidden: now })
  }
  return out
}

/** The front of each home in a row, metres. */
const FRONT = 6.2
const TERRACOTTA = [0.45, 0.17, 0.08]
const THATCH_M = 0.3

const centre = (ring: Point[]): Point =>
  [0, 1].map((k) => {
    const all = ring.map((p) => p[k])
    return (Math.min(...all) + Math.max(...all)) / 2
  })

/** One place for each outline, the same for all that touch. */
export function joined(rings: Point[][]): Point[] {
  const parent = rings.map((_, i) => i)
  const root = (i: number): number => (parent[i] === i ? i : (parent[i] = root(parent[i])))
  const met = new Map<string, number>()
  rings.forEach((ring, i) => {
    for (const [x, y] of ring) {
      const key = `${Math.round(x * 5)},${Math.round(y * 5)}`
      const other = met.get(key)
      if (other === undefined) met.set(key, i)
      else parent[root(i)] = root(other)
    }
  })
  // The most south-westerly corner of them all, wherever the list began.
  const least = new Map<number, Point>()
  rings.forEach((ring, i) => {
    for (const p of ring) {
      const l = least.get(root(i))
      if (!l || p[0] < l[0] || (p[0] === l[0] && p[1] < l[1])) least.set(root(i), p)
    }
  })
  return rings.map((_, i) => least.get(root(i))!)
}

/** Pictures to face something with: a mesh, and which of its layers. */
interface Skin {
  mesh: Mesher
  layer: number | null
  tint: Point
}

/** A flat face, whichever way round its points are given. */
function face({ mesh, layer, tint }: Skin, points: Point[], normal: Point, uvs: Point[]) {
  const [a, b, c] = [points[0], points[1], points[points.length - 1]]
  const [p, q] = [b.map((v, k) => v - a[k]), c.map((v, k) => v - a[k])]
  const cross = [p[1] * q[2] - p[2] * q[1], p[2] * q[0] - p[0] * q[2], p[0] * q[1] - p[1] * q[0]]
  const at = points.map((v, k) => {
    const [u, w] = uvs[k] ?? [0, 0]
    return mesh.vert(v, normal, [layer === null ? u : layerU(layer, u), w], tint)
  })
  if (cross.reduce((s, v, k) => s + v * normal[k], 0) < 0) at.reverse()
  for (let k = 2; k < at.length; k++) mesh.i.push(at[0], at[k - 1], at[k])
}

/**
 * Build the houses at `rings` (metres from the square's corner, which is at
 * `corner` in the world) into `part`, one mesh for each material. `road` gives
 * the nearest place on a road, which front doors look towards.
 */
export function buildHouses(
  rings: Point[][],
  corner: Point,
  height: (x: number, y: number) => number,
  part: (name: string) => Mesher,
  road: (x: number, y: number) => Point | null = () => null,
  /** Told of every front door: whose, where, and the way out of it. */
  onDoor: (ring: number, at: Point, out: Point) => void = () => {},
  /** What is too near a road to build on. */
  onRoad: (x: number, y: number) => boolean = () => false,
) {
  const centres = rings.map(centre)
  const together = joined(rings)
  const reach = rings.map((ring, i) => Math.max(...ring.map((p) => Math.hypot(p[0] - centres[i][0], p[1] - centres[i][1]))))
  rings.forEach((ring, which) => {
    const { found: drawn, out } = boxes(ring)
    const clear = drawn.map((b) =>
      clearOf(b, (x, y) => {
        const [e, no] = out(x, y)
        return onRoad(e, no)
      }),
    )
    const found = clear.filter((b) => b !== null)
    if (!found.length) return
    const r = rng(hash(ring[0][0] + corner[0], ring[0][1] + corner[1], 77) * 1e9)
    const [cx, cy] = centres[which]
    const near = centres.filter((c) => Math.hypot(c[0] - cx, c[1] - cy) < NEAR_M).length - 1
    const whole = found.reduce((a, b) => a + (b[2] - b[0]) * (b[3] - b[1]), 0)
    const [bx0, by0, bx1, by1] = found[0]
    const [deep, wide] = [Math.min(bx1 - bx0, by1 - by0), Math.max(bx1 - bx0, by1 - by0)]
    const shed = whole < SMALLEST
    const large = whole > 240
    const amongHomes = near >= 4
    /** A terrace drawn as one, or a school or shop, or else a farm building. */
    const row = large && amongHomes && deep <= DEEP
    const hall = large && amongHomes && !row && whole < 1500
    const barn = large && !row && !hall
    const oldBarn = barn && deep < 14 && whole < 600 && r() < 0.55
    const sheet = barn && !oldBarn
    const cottage = !large && !shed && whole > 45 && whole < 170 && wide > deep * 1.25 && deep < 8.5
    const [ax, ay] = [together[which][0] + corner[0], together[which][1] + corner[1]]
    const style = styleOf(hash(ax, ay, 77) * 1e9, [ax, ay], near, cottage)
    const garage = shed && whole > 12 && near >= STREET && r() < 0.6
    if (shed && !garage)
      Object.assign(style, {
        ground: 'boards',
        tint: [[0.3, 0.19, 0.11], [0.16, 0.13, 0.1], [0.3, 0.34, 0.27]][Math.floor(r() * 3)],
        roof: r() < 0.6 ? 'slate' : 'mossy',
        gable: 1,
      })
    if (shed) Object.assign(style, { pitch: 0.6, upper: style.ground, edge: [0.12, 0.1, 0.08] })
    if (shed && style.roof === 'thatch') style.roof = 'clay'
    if (oldBarn)
      Object.assign(style, { ground: 'boards', tint: [0.05, 0.05, 0.05], roof: r() < 0.7 ? 'mossy' : 'slate', pitch: 0.95, gable: r() < 0.5 ? 0.5 : 1 })
    if (hall) Object.assign(style, { gable: 0, pitch: 0.4, chimney: false })
    // A terrace, a school and a house with a narrow front are never on one floor.
    if (style.eaves === ONE_FLOOR && (row || hall || wide < NARROWEST)) style.eaves = 5.1
    if (sheet) Object.assign(style, { gable: 1, pitch: 0.32 })
    const thatch = style.roof === 'thatch'

    const land = (x: number, y: number) => {
      const [e, no] = out(x, y)
      return height(e, no)
    }
    const P = (x: number, y: number, z: number): Point => {
      const [e, no] = out(x, y)
      return [e, z, -no]
    }
    const N = (x: number, y: number): Point => {
      const [e, no] = out(x, y)
      return [e, 0, -no]
    }
    const skin = (wall: Wall, open: boolean, tint: Point): Skin =>
      sheet
        ? { mesh: part('barn'), layer: null, tint }
        : { mesh: part('walls'), layer: wallLayer(wall, open), tint }
    const roofed = (roof: Roof): Skin =>
      sheet
        ? { mesh: part('barnRoof'), layer: null, tint: style.roofTint }
        : { mesh: part('roofs'), layer: roofLayer(roof), tint: style.roofTint }
    const paint = (tint: Point): Skin => ({ mesh: part('trim'), layer: null, tint })
    const windows = !shed && !barn

    // Which way the road is, in the house's own frame.
    const lane = road(cx, cy)
    const ahead = [N(1, 0), N(0, 1)].map((n) =>
      lane ? n[0] * (lane[0] - cx) - n[2] * (lane[1] - cy) : 1,
    )

    const wings = found.flatMap((box, n) => {
      const thin = Math.min(box[2] - box[0], box[3] - box[1])
      // A sliver would be all roof, sticking out through the one beside it.
      if (n && thin < SLIVER) return []
      const low = n > 0 && (r() < 0.5 || thin < NARROW)
      const eaves = sheet ? 4.6 : oldBarn ? 3.4 : shed ? 2.1 : low ? Math.min(2.7, style.eaves) : style.eaves
      const steps = stepped(box, land)
      return steps.map((b, k) => ({ box: b, n, eaves, first: k === 0, last: k === steps.length - 1 }))
    })
    const beside = rings.filter(
      (_, i) => i !== which && Math.hypot(centres[i][0] - cx, centres[i][1] - cy) < reach[i] + reach[which] + 1,
    )
    /** Whether another part of the house, or the one next door, stands here. */
    const built = (x: number, y: number) => {
      if (wings.some(({ box: b }) => x > b[0] && x < b[2] && y > b[1] && y < b[3])) return true
      const [e, no] = out(x, y)
      return beside.some((other) => isIn(other, e, no))
    }
    wings.forEach(({ box, n, eaves, first, last }) => {
      const [x0, y0, x1, y1] = box
      // The floor is level with the highest ground, so no window is buried.
      const { low, high: floor } = groundUnder(box, land)
      const alongX = x1 - x0 >= y1 - y0
      const span = alongX ? y1 - y0 : x1 - x0
      const rise = (span / 2) * style.pitch
      const lo = low - 0.4
      const hi = floor + eaves
      const floors = windows ? Math.max(1, Math.round(eaves / FLOOR)) : 1
      const storey = eaves / floors
      const homesIn = (l: number) => (row ? Math.max(1, Math.round(l / FRONT)) : 1)

      const side = (a: Point, b: Point, f: Point, open: boolean, front: boolean, peep: number) => {
        const l = Math.hypot(b[0] - a[0], b[1] - a[1])
        const along = [(b[0] - a[0]) / l, (b[1] - a[1]) / l]
        /** `s` along the wall, `z` up and `by` out from it. */
        const W = (s: number, z: number, by = 0): Point => {
          const p = P(a[0] + along[0] * s, a[1] + along[1] * s, z)
          return [p[0] + f[0] * by, z, p[2] + f[2] * by]
        }
        const patch = (of: Skin, s0: number, s1: number, z0: number, z1: number, by: number, uv: Point[] = []) =>
          face(of, [W(s0, z0, by), W(s1, z0, by), W(s1, z1, by), W(s0, z1, by)], f, uv)
        // Windows are spaced along what can be seen of the wall: one that ran on
        // behind another part of the house would be cut in half at the join.
        const parts = open || peep
          ? stretches(l, (s) => built(a[0] + along[0] * s + along[1] * 0.3, a[1] + along[1] * s - along[0] * 0.3))
          : [{ from: 0, to: l, hidden: false }]
        const seen = parts.filter((p) => !p.hidden && p.to - p.from >= PIECE)
        const widest = seen.reduce<Stretch | null>((m, p) => (m && m.to - m.from >= p.to - p.from ? m : p), null)
        const strip = (of: Skin, s0: number, s1: number, us: number, z0: number, z1: number, v0: number, v1: number) =>
          patch(of, s0, s1, z0, z1, 0, [[0, v0], [us, v0], [us, v1], [0, v1]])
        /** Where the doors go: the wall in lengths, each of so many homes and bays. */
        const fronts: { from: number; wide: number; each: number; bays: number }[] = []
        if (sheet) strip(skin('boards', false, style.tint), 0, l, l / 4, lo, hi, 0, (hi - lo) / 4)
        else
          for (const p of open ? parts : [{ from: 0, to: l, hidden: false }]) {
            const wide = p.to - p.from
            const each = homesIn(wide)
            const bays = each * Math.max(wide / each > 4.6 ? 2 : 1, Math.round(wide / each / 3.3))
            const fits = open && (parts.length === 1 || seen.includes(p))
            // With room for only one or the other, a front has its door.
            const doorOnly = fits && front && !hall && parts.length > 1 && p === widest && bays === 1
            const glazed = fits && !doorOnly
            if (fits && (doorOnly || bays >= 2 * each) && (row || p === widest)) fronts.push({ from: p.from, wide, each, bays })
            const us = Math.min(40, glazed ? bays : Math.max(1, Math.round(wide / 3.3)))
            // Down to the lowest ground: the same wall, with no windows in it.
            strip(skin(style.ground, false, style.tint), p.from, p.to, us, lo, floor, (lo - floor) / 2.6, 0)
            for (let k = 0; k < floors; k++) {
              const [wall, tint] = k ? [style.upper, style.upperTint] : [style.ground, style.tint]
              const tall = glazed ? 1 : storey / 2.6
              strip(skin(wall, glazed, tint), p.from, p.to, us, floor + k * storey, floor + (k + 1) * storey, k * tall, (k + 1) * tall)
            }
          }
        // Flint has no corners of its own: they are brick.
        if (style.ground === 'flint' && !shed)
          for (const s of [0, l - 0.36])
            patch(skin('old', false, [1, 1, 1]), s, s + 0.36, lo, hi, 0.02, [[0, 0], [0.11, 0], [0.11, (hi - lo) / 2.6], [0, (hi - lo) / 2.6]])
        if (peep && widest && widest.to - widest.from >= 3.4)
          for (let k = 0; k < floors; k++) {
            const [wall, tint] = k ? [style.upper, style.upperTint] : [style.ground, style.tint]
            const s = clamp(l * peep, widest.from + 1.7, widest.to - 1.7)
            patch(skin(wall, true, tint), s - 1.65, s + 1.65, floor + k * storey, floor + (k + 1) * storey, 0.012, [[k, k], [k + 1, k], [k + 1, k + 1], [k, k + 1]])
          }
        if (!front) return
        if (garage) {
          const w = Math.min(2.3, l - 0.5)
          patch(paint(r() < 0.6 ? [0.75, 0.75, 0.72] : DOORS[Math.floor(r() * DOORS.length)]), (l - w) / 2, (l + w) / 2, floor, floor + 1.95, 0.03)
          return
        }
        if (!open || hall || !fronts.length) return
        // A bungalow's eaves are too low for one.
        const porches = !row && floors > 1 && r() < 0.55
        const swing = r()
        const places = fronts.flatMap(({ from, wide, each, bays }) =>
          Array.from({ length: each }, (_, k) => {
            const per = bays / each
            // Between two windows.
            return from + (per < 2 ? 0.5 : ((k * per + 1 + Math.floor(swing * (per - 1))) / bays)) * wide
          }),
        )
        for (const s of places) {
          const top = floor + Math.min(2.05, storey - 0.05)
          const sill = W(s, floor)
          onDoor(which, [sill[0], -sill[2]], [f[0], -f[2]])
          patch(paint([0.8, 0.8, 0.77]), s - 0.56, s + 0.56, lo, top + 0.08, 0.03)
          patch(paint(DOORS[Math.floor(r() * DOORS.length)]), s - 0.45, s + 0.45, floor, top, 0.045)
          patch(paint([0.05, 0.07, 0.09]), s - 0.22, s + 0.22, top - 0.6, top - 0.2, 0.055)
          // A step.
          face(paint([0.35, 0.34, 0.32]), [W(s - 0.6, floor + 0.02), W(s + 0.6, floor + 0.02), W(s + 0.6, floor + 0.02, 0.45), W(s - 0.6, floor + 0.02, 0.45)], [0, 1, 0], [])
          patch(paint([0.3, 0.29, 0.27]), s - 0.6, s + 0.6, lo, floor + 0.02, 0.45)
          // A little roof on posts, where there is room for one.
          const [w, by] = [0.95, 1.05]
          const room = [-w, 0, w].every((o) => {
            const p = W(s + o, floor, by)
            return !onRoad(p[0], -p[2])
          })
          if (!porches || !room) continue
          const [z0, z1] = [top + 0.12, top + 0.62]
          const tilt = Math.hypot(by, z1 - z0)
          const up = [(f[0] * (z1 - z0)) / tilt, by / tilt, (f[2] * (z1 - z0)) / tilt]
          face(roofed(style.roof), [W(s - w, z0, by), W(s + w, z0, by), W(s + w, z1), W(s - w, z1)], up, [[0, 0], [0.63, 0], [0.63, 0.4], [0, 0.4]])
          patch(paint(style.edge), s - w, s + w, z0 - 0.13, z0 + 0.01, by)
          for (const at of [s - w + 0.12, s + w - 0.12]) {
            patch(paint([0.7, 0.69, 0.65]), at - 0.05, at + 0.05, lo, z0, by - 0.1)
            const flank = [along[0], along[1]]
            face(paint([0.6, 0.59, 0.56]), [W(at, lo, by - 0.15), W(at, lo, by - 0.05), W(at, z0, by - 0.05), W(at, z0, by - 0.15)], N(flank[0], flank[1]), [])
          }
        }
      }
      const faces: [Point, Point, Point, boolean][] = [
        [[x0, y0], [x1, y0], [0, -1], alongX],
        [[x1, y1], [x0, y1], [0, 1], alongX],
        [[x1, y0], [x1, y1], [1, 0], !alongX],
        [[x0, y1], [x0, y0], [-1, 0], !alongX],
      ]
      for (const [a, b, f, long] of faces) {
        // A window in some of the end walls.
        const peep = windows && !long && !n && span > 5 && r() < 0.45 ? 0.3 + 0.4 * r() : 0
        const looks = f[0] * ahead[0] + f[1] * ahead[1] > 0
        side(a, b, N(f[0], f[1]), windows && long, n === 0 && looks && long !== garage && (first || row), peep)
      }

      // From here on, along the ridge and across it.
      const over = shed ? 0.15 : thatch ? 0.45 : 0.35
      const drop = over * style.pitch
      const thick = thatch ? THATCH_M : 0
      const Q = (l: number, w: number, z: number) => (alongX ? P(l, w, z) : P(w, l, z))
      const F = (l: number, w: number) => (alongX ? N(l, w) : N(w, l))
      const [l0, l1, w0, w1] = alongX ? [x0, x1, y0, y1] : [y0, y1, x0, x1]
      const mid = (w0 + w1) / 2
      const long = l1 - l0 + over * 2
      const half = span / 2 + over
      // Whole bays along the end walls, so that a frame has a post at each corner.
      const bay = span / Math.max(1, Math.round(span / 3.3))
      const slope = Math.hypot(half, rise + drop)
      const [out0, up0] = [(rise + drop) / slope, half / slope]
      /** On the roof: along it, and from the eaves (0) to the ridge (1). */
      const R = (l: number, t: number, dir: number, lift = thick) =>
        Q(l, mid + dir * half * (1 - t), hi - drop + (rise + drop) * t + lift)
      // Where a long house steps down a hill, its parts meet at gables.
      const gables = [n || !first ? 1 : style.gable, n || !last ? 1 : style.gable]
      const insets = gables.map((g) => Math.min((1 - g) * half * 0.95, long / 2 - 0.3))
      const [a, b] = [l0 - over, l1 + over]
      const cover = roofed(style.roof)
      const edge = thatch ? cover : paint(style.edge)
      const band = thatch ? 0.36 : 0.17
      for (const dir of [-1, 1]) {
        const flat = F(0, dir)
        const outline: Point[] = [[a, 0], [b, 0]]
        if (gables[1] > 0) outline.push([b, gables[1]])
        if (gables[1] < 1) outline.push([b - insets[1], 1])
        outline.push([a + insets[0], 1])
        if (gables[0] > 0 && gables[0] < 1) outline.push([a, gables[0]])
        const k = sheet ? 4 : 3
        face(
          cover,
          outline.map(([l, t]) => R(l, t, dir)),
          [flat[0] * out0, up0, flat[2] * out0],
          outline.map(([l, t]) => [(l - a) / k, (t * slope) / k]),
        )
        face(edge, [R(a, 0, dir), R(b, 0, dir), R(b, 0, dir, thick - band), R(a, 0, dir, thick - band)], flat, [[0, 0], [long / 3, 0], [long / 3, 0.1], [0, 0.1]])
        if (thatch) {
          const cap = 1 - 0.62 / slope
          const [c, d] = [a + insets[0] * 0.92, b - insets[1] * 0.92]
          face(
            roofed('ridge'),
            [R(c, cap, dir, thick + 0.07), R(d, cap, dir, thick + 0.07), R(d, 1, dir, thick + 0.07), R(c, 1, dir, thick + 0.07)],
            [flat[0] * out0, up0, flat[2] * out0],
            [[0, 0], [(d - c) / 3, 0], [(d - c) / 3, 1], [0, 1]],
          )
        } else if (!sheet) {
          const cap = 1 - 0.16 / slope
          const tone = style.roof === 'slate' ? [0.1, 0.1, 0.11] : [0.2, 0.09, 0.055]
          face(paint(tone), [R(a + insets[0], cap, dir, 0.05), R(b - insets[1], cap, dir, 0.05), R(b - insets[1], 1, dir, 0.05), R(a + insets[0], 1, dir, 0.05)], [flat[0] * out0, up0, flat[2] * out0], [])
        }
      }
      for (const e of [0, 1]) {
        const [g, inset, l] = [gables[e], insets[e], e ? b : a]
        const way = e ? 1 : -1
        const ahead = F(way, 0)
        // Its edge up the gable, and the slope that leans in above.
        if (g > 0)
          for (const dir of [-1, 1])
            face(edge, [R(l, 0, dir), R(l, g, dir), R(l, g, dir, thick - band), R(l, 0, dir, thick - band)], ahead, [[0, 0], [(g * slope) / 3, 0], [(g * slope) / 3, 0.1], [0, 0.1]])
        if (g < 1) {
          const lift = (rise + drop) * (1 - g)
          const lean = Math.hypot(lift, inset)
          const across = half * (1 - g)
          face(
            cover,
            [R(l, g, -1), R(l, g, 1), R(l - way * inset, 1, 1)],
            [(ahead[0] * lift) / lean, inset / lean, (ahead[2] * lift) / lean],
            [[0, 0], [(across * 2) / 3, 0], [across / 3, lean / 3]],
          )
          face(edge, [R(l, g, -1), R(l, g, 1), R(l, g, 1, thick - band), R(l, g, -1, thick - band)], ahead, [[0, 0], [(across * 2) / 3, 0], [(across * 2) / 3, 0.1], [0, 0.1]])
        }
        // The wall up to it.
        const under = g < 1 ? Math.min(1, g + ((1 - g) * over) / inset) : 1
        const to = clamp((under * (rise + drop) - drop) / rise, 0, 1)
        const [wl, reach] = [e ? l1 : l0, (span / 2) * (1 - to)]
        const top = hi + rise * to
        const v = (z: number) => (z - floor) / 2.6
        face(
          skin(style.upper, false, floors > 1 ? style.upperTint : style.tint),
          [Q(wl, w0, hi), Q(wl, w1, hi), Q(wl, mid + reach, top), Q(wl, mid - reach, top)],
          ahead,
          [[0, v(hi)], [span / bay, v(hi)], [(span / 2 + reach) / bay, v(top)], [(span / 2 - reach) / bay, v(top)]],
        )
      }
      if (!style.chimney || shed || barn || n) return
      // Chimneys: near an end, or between homes in a row.
      const stacks = row
        ? Array.from({ length: homesIn(l1 - l0) }, (_, k) => l0 + ((l1 - l0) * (k + 0.5)) / homesIn(l1 - l0))
        : [r() < 0.5 ? a + Math.max(insets[0], over) + 0.75 : b - Math.max(insets[1], over) - 0.75]
      if (!row && l1 - l0 > 9 && gables[0] === 1 && r() < 0.4) stacks.push(l0 + l1 - stacks[0])
      const brick = skin(style.ground === 'red' || style.ground === 'brown' ? style.ground : 'old', false, [0.9, 0.9, 0.9])
      const block = (of: Skin, at: number, w: number, size: number, z0: number, z1: number) => {
        const spots = [[-1, -1], [1, -1], [1, 1], [-1, 1]].map(([i, j]) => [at + i * size, w + j * size])
        const facing = [F(0, -1), F(1, 0), F(0, 1), F(-1, 0)]
        spots.forEach(([l, m], k) => {
          const [l2, m2] = spots[(k + 1) % 4]
          const [u, t] = [(size * 2) / 3.3, (z1 - z0) / 2.6]
          face(of, [Q(l, m, z0), Q(l2, m2, z0), Q(l2, m2, z1), Q(l, m, z1)], facing[k], [[0, 0], [u, 0], [u, t], [0, t]])
        })
        face(paint(of.layer === null ? [0.03, 0.03, 0.03] : [0.3, 0.27, 0.24]), spots.map(([l, m]) => Q(l, m, z1)), [0, 1, 0], [])
      }
      for (const at of stacks) {
        const tall = hi + rise + thick + 0.95
        block(brick, at, mid, 0.42, hi, tall)
        block(brick, at, mid, 0.48, tall - 0.28, tall - 0.1)
        for (const by of [-0.19, 0.19]) block(paint(TERRACOTTA), at, mid + by, 0.12, tall, tall + 0.38)
      }
    })
  })
}
