// Gardens. The map has no plots, so each house gets one from where its
// neighbours and its road are: a wall, fence or hedge in front, tall fences
// behind, a path to the door, a drive, a lawn, beds and shrubs.
import { boxes, SMALLEST } from './houses'
import { layerU, wallLayer, type Wall } from './styles'
import { clamp, hash, type Mesher, type Point } from './util'

/** How far a garden may run in front, to each side and behind, metres. */
const [FRONT, SIDE, BACK] = [17, 11, 20]
/** Bigger than this is not somebody's house, unless it is a thin terrace. */
const LARGEST = 250
const [TERRACE, THIN] = [700, 12.5]
/** Houses with a front any shallower open on to the street. */
const SHALLOW = 1.3
/** One panel of fence, metres. */
const PANEL = 1.8
const STEP = 0.5
const DRIVE = 2.7
/** A way in rises to the road over its last few metres, by this much. */
const [RAMP, RISE] = [2.4, 0.14]

type Edge = 'wall' | 'picket' | 'hedge' | 'rail' | 'open'

interface Home {
  /** The outline of the house. */
  house: Point[]
  home: boolean
  /** Its box, in a frame of its own: `u` along the front, `v` towards the road. */
  u: [number, number]
  v: [number, number]
  out: (u: number, v: number) => Point
  into: (x: number, y: number) => Point
  /** Its place in the world, for luck that is the same every ride. */
  luck: (salt: number) => number
}

/** A garden, in its house's frame. */
export interface Plot extends Home {
  /** Its corners, in order round it. */
  ring: Point[]
  front: number
  /** What it has where it meets the road. */
  edge: Edge
}

export interface Place {
  corner: Point
  /** Road or pavement. */
  onWay: (x: number, y: number) => boolean
  /** Where no garden goes: woods, water, bridges. */
  isWild: (x: number, y: number) => boolean
  road: (x: number, y: number) => Point | null
}

function homeOf(house: Point[], { corner, road }: Place): Home | null {
  const { found, out } = boxes(house)
  if (!found.length) return null
  const size = found.reduce((a, b) => a + (b[2] - b[0]) * (b[3] - b[1]), 0)
  // Sheds stand in gardens; anything else keeps them off.
  if (size < SMALLEST) return null
  const x = [Math.min(...found.map((b) => b[0])), Math.max(...found.map((b) => b[2]))]
  const y = [Math.min(...found.map((b) => b[1])), Math.max(...found.map((b) => b[3]))]
  const thin = Math.min(x[1] - x[0], y[1] - y[0]) <= THIN
  const middle = out((x[0] + x[1]) / 2, (y[0] + y[1]) / 2)
  const lane = road(middle[0], middle[1])
  if (!lane) return null
  // A turn back into the frame: `out` only turns.
  const [cs, sn] = out(1, 0)
  const to = [
    (lane[0] - middle[0]) * cs + (lane[1] - middle[1]) * sn,
    -(lane[0] - middle[0]) * sn + (lane[1] - middle[1]) * cs,
  ]
  const across = Math.abs(to[0]) - (x[1] - x[0]) / 2 > Math.abs(to[1]) - (y[1] - y[0]) / 2
  const s = Math.sign(across ? to[0] : to[1]) || 1
  const range = ([a, b]: number[], by: number): [number, number] => (by > 0 ? [a, b] : [-b, -a])
  // Turned so that `v` is towards the road, and `u` to the right of that.
  return {
    house,
    home: size <= LARGEST || (size <= TERRACE && thin),
    u: across ? range(y, -s) : range(x, s),
    v: range(across ? x : y, s),
    out: (u, v) => (across ? out(v * s, -u * s) : out(u * s, v * s)),
    into: (px, py) => {
      const [a, b] = [px * cs + py * sn, -px * sn + py * cs]
      return across ? [-b * s, a * s] : [a * s, b * s]
    },
    luck: (salt) => hash((middle[0] + corner[0]) * 3, (middle[1] + corner[1]) * 3, salt),
  }
}

/** The line halfway between two houses: a place on it, and the way across it,
 * from `a` to `b`. Either house finds the same one. */
function between(a: Home, b: Home): { at: Point; way: Point } {
  const corners = (h: Home) => h.u.flatMap((u) => h.v.map((v) => h.out(u, v)))
  let best = { d: Infinity, p: [0, 0], q: [0, 0] }
  for (const [one, two, turned] of [[a, b, false], [b, a, true]] as const)
    for (const c of corners(one)) {
      const [u, v] = two.into(c[0], c[1])
      const n = two.out(clamp(u, ...two.u), clamp(v, ...two.v))
      const d = Math.hypot(n[0] - c[0], n[1] - c[1])
      if (d < best.d) best = turned ? { d, p: n, q: c } : { d, p: c, q: n }
    }
  const at = [(best.p[0] + best.q[0]) / 2, (best.p[1] + best.q[1]) / 2]
  if (best.d > 0.3) return { at, way: [(best.q[0] - best.p[0]) / best.d, (best.q[1] - best.p[1]) / best.d] }
  // Joined on: along the wall they share.
  const middle = b.out((b.u[0] + b.u[1]) / 2, (b.v[0] + b.v[1]) / 2)
  const [u, v] = a.into(middle[0], middle[1])
  const past = [u - clamp(u, ...a.u), v - clamp(v, ...a.v)]
  const [o, w] = [a.out(0, 0), Math.abs(past[0]) > Math.abs(past[1]) ? a.out(Math.sign(past[0]), 0) : a.out(0, Math.sign(past[1]) || 1)]
  return { at, way: [w[0] - o[0], w[1] - o[1]] }
}

/** What is left of a shape on the near side of a line. */
function clip(ring: Point[], at: Point, way: Point): Point[] {
  const over = ([x, y]: Point) => (x - at[0]) * way[0] + (y - at[1]) * way[1]
  return ring.flatMap((p, i) => {
    const q = ring[(i + 1) % ring.length]
    const [d, e] = [over(p), over(q)]
    const cross = () => [p[0] + ((q[0] - p[0]) * d) / (d - e), p[1] + ((q[1] - p[1]) * d) / (d - e)]
    return [...(d <= 0 ? [p] : []), ...(d < 0 !== e < 0 && d !== 0 && e !== 0 ? [cross()] : [])]
  })
}

/** Whether a place is in a shape that has no dents. */
export const within = (ring: Point[], x: number, y: number) => {
  let [left, right] = [false, false]
  ring.forEach((p, i) => {
    const q = ring[(i + 1) % ring.length]
    const side = (q[0] - p[0]) * (y - p[1]) - (q[1] - p[1]) * (x - p[0])
    if (side > 1e-6) left = true
    if (side < -1e-6) right = true
  })
  return !(left && right)
}

/** What a street mostly has in front, and what this house has. */
function edgeOf(h: Home, { corner }: Place, lone: boolean): Edge {
  const [x, y] = h.out(h.u[0], h.v[1])
  const street = hash(Math.floor((x + corner[0]) / 130), Math.floor((y + corner[1]) / 130), 91)
  const luck = h.luck(81) < 0.6 ? street : h.luck(82)
  if (lone) return luck < 0.35 ? 'hedge' : luck < 0.6 ? 'rail' : luck < 0.85 ? 'picket' : 'wall'
  return luck < 0.36 ? 'wall' : luck < 0.6 ? 'hedge' : luck < 0.82 ? 'picket' : 'open'
}

/** The garden of every house in `rings` that has one. */
export function plotsOf(rings: Point[][], place: Place): Plot[] {
  const homes = rings.map((r) => homeOf(r, place)).filter((h) => h !== null)
  return homes.flatMap((h) => {
    if (!h.home) return []
    /** How far it is before a road or something wild, whichever is soonest. */
    const reach = (froms: Point[], way: Point, most: number) => {
      for (let d = STEP; d <= most; d += STEP)
        for (const from of froms) {
          const [x, y] = h.out(from[0] + way[0] * d, from[1] + way[1] * d)
          if (place.onWay(x, y)) return { d: d - STEP, way: true }
          if (place.isWild(x, y)) return { d: d - STEP, way: false }
        }
      return { d: most, way: false }
    }
    const ends = [0.1, 0.5, 0.9].map((k) => h.u[0] + (h.u[1] - h.u[0]) * k)
    const sides = [h.v[0] - 3, (h.v[0] + h.v[1]) / 2, h.v[1] + 1]
    const ahead = reach(ends.map((u) => [u, h.v[1]]), [0, 1], FRONT)
    const left = h.u[0] - reach(sides.map((v) => [h.u[0], v]), [-1, 0], SIDE).d
    const right = h.u[1] + reach(sides.map((v) => [h.u[1], v]), [1, 0], SIDE).d
    const back = h.v[0] - reach(ends.map((u) => [u, h.v[0]]), [0, -1], BACK).d
    const front = h.v[1] + (ahead.way ? Math.max(0, ahead.d - 0.3) : Math.min(ahead.d, 6))
    let ring = [[left, back], [right, back], [right, front], [left, front]].map(([u, v]) => h.out(u, v))
    let lone = true
    for (const other of homes) {
      if (other === h) continue
      const { at, way } = between(h, other)
      const less = clip(ring, at, way)
      if (less.length !== ring.length || less.some((p, i) => p[0] !== ring[i][0] || p[1] !== ring[i][1])) lone = false
      ring = less
    }
    if (ring.length < 3) return []
    return { ...h, ring, front, edge: ahead.way && ahead.d > SHALLOW ? edgeOf(h, place, lone) : 'open' }
  })
}

/** Where a front door is, and the way out of it. */
export interface Door {
  at: Point
  out: Point
}

/** A path to a door, or a drive: from the house to the road or pavement. */
export interface Way {
  from: Point
  to: Point
  wide: number
  drive: boolean
  /** Where it goes through the front of the garden, in the house's frame, and
   * half the width of the gap for it. */
  u: number
  half: number
}

export interface Garden extends Place {
  height: (x: number, y: number) => number
  /** Against or in a building. */
  onHouse: (x: number, y: number) => boolean
  /** On anybody's drive or path. */
  onPath: (x: number, y: number) => boolean
  part: (name: string) => Mesher
  /** Told of the ground under paths, where no grass grows. */
  pave: (x: number, y: number) => void
  /** Told of a car standing on a drive. */
  car?: (x: number, y: number, turn: number) => void
  /** Where fences are already, so that neighbours share one. */
  fenced: Set<string>
  hedge: (x: number, y: number, tall: number, turn: number) => void
  flowers: (x: number, y: number, scale: number, turn: number) => void
  shrub: (x: number, y: number, scale: number, turn: number) => void
  tree: (x: number, y: number, kind: number, scale: number, turn: number) => void
}

const WHITE = [0.78, 0.78, 0.74]
const FENCES = [
  [0.27, 0.17, 0.09],
  [0.2, 0.13, 0.08],
  [0.27, 0.22, 0.15],
  [0.17, 0.16, 0.14],
]
const WALLS: Wall[] = ['red', 'old', 'buff', 'brown', 'flint']

/** From side to side of a garden, this far towards the road. */
function spanOf(p: Plot, v: number): [number, number] {
  const own = p.ring.map(([x, y]) => p.into(x, y))
  const hits = own.flatMap((a, i) => {
    const b = own[(i + 1) % own.length]
    return a[1] <= v !== b[1] <= v ? [a[0] + ((b[0] - a[0]) * (v - a[1])) / (b[1] - a[1])] : []
  })
  return hits.length > 1 ? [Math.min(...hits), Math.max(...hits)] : [p.u[0], p.u[1]]
}

/** The ways in: a path to each door, and a drive down the wider side. */
export function waysOf(p: Plot, doors: Door[], g: Pick<Garden, 'onWay' | 'isWild' | 'onHouse'>): Way[] {
  /** On from `from` towards the road; null if something is in the way. */
  const toRoad = (from: Point, way: Point): Point | null => {
    for (let d = 0.6; d < FRONT + 4; d += 0.25) {
      const [x, y] = [from[0] + way[0] * d, from[1] + way[1] * d]
      if (g.onWay(x, y)) return [x, y]
      if (g.isWild(x, y) || (d > 1.2 && g.onHouse(x, y))) return null
    }
    return null
  }
  const ways: Way[] = []
  for (const { at, out } of doors) {
    const to = toRoad(at, out)
    const from = [at[0] + out[0] * 0.4, at[1] + out[1] * 0.4]
    if (to) ways.push({ from, to, wide: 1.1, drive: false, u: p.into(at[0], at[1])[0], half: 0.75 })
  }
  const beside = spanOf(p, p.v[1] - 0.5)
  const [roomL, roomR] = [p.u[0] - beside[0], beside[1] - p.u[1]]
  if (Math.max(roomL, roomR) > 3 && p.front - p.v[1] > 3.5 && p.luck(84) < 0.8) {
    const u = roomR >= roomL ? p.u[1] + 1.65 : p.u[0] - 1.65
    const from = p.out(u, p.v[1] - 2)
    const to = toRoad(from, [p.out(0, 1)[0] - p.out(0, 0)[0], p.out(0, 1)[1] - p.out(0, 0)[1]])
    if (to) ways.push({ from, to, wide: DRIVE, drive: true, u, half: 1.6 })
  }
  return ways
}

export function buildGarden(p: Plot, ways: Way[], g: Garden) {
  const { luck } = p
  const own = p.ring.map(([x, y]) => p.into(x, y))
  const span = (v: number) => spanOf(p, v)
  const back = Math.min(...own.map((a) => a[1]))
  const trim = g.part('trim')
  const free = (x: number, y: number) => !g.onWay(x, y) && !g.isWild(x, y) && !g.onHouse(x, y) && !g.onPath(x, y)

  /** `joins`: its far end runs on to the edge of the road, however that lies. */
  const strip = (mesh: Mesher, a: Point, b: Point, wide: number, tint: Point, joins = false) => {
    const l = Math.hypot(b[0] - a[0], b[1] - a[1])
    if (l < 0.3) return
    const [ux, uy] = [(b[0] - a[0]) / l, (b[1] - a[1]) / l]
    const count = Math.max(1, Math.ceil(l))
    let last: number[] | null = null
    const across = [-0.5, 0, 0.5]
    const at = (k: number, d: number) => [a[0] + ux * d - uy * wide * k, a[1] + uy * d + ux * wide * k]
    // Each side of it to the road, and in under the edge.
    const ends = across.map((k) => {
      if (!joins) return l
      for (let d = Math.max(0.3, l - 2); d < l + 3; d += 0.1) {
        const [x, y] = at(k, d)
        if (g.onWay(x, y)) return d + 0.4
      }
      return l
    })
    for (let i = 0; i <= count; i++) {
      const row = across.map((k, n) => {
        const d = (ends[n] * i) / count
        const [x, y] = at(k, d)
        g.pave(x, y)
        const up = joins ? RISE * clamp(1 - (ends[n] - 0.4 - d) / RAMP, 0, 1) : 0
        return mesh.vert([x, g.height(x, y) + 0.05 + up, -y], [0, 1, 0], [(k * wide) / 1.8, d / 1.8], tint)
      })
      if (last) for (const k of [0, 1]) mesh.quad(last[k], row[k], row[k + 1], last[k + 1])
      last = row
    }
  }

  // ---- Ways in ----
  const stone = [
    [0.62, 0.6, 0.56],
    [0.5, 0.36, 0.28],
    [0.68, 0.62, 0.5],
    [0.42, 0.42, 0.42],
  ][Math.floor(luck(83) * 4)]
  for (const { from, to, wide, drive } of ways) {
    strip(g.part('path'), from, to, wide, stone, true)
    const long = Math.hypot(to[0] - from[0], to[1] - from[1])
    if (!drive || long < 5.6 || luck(87) >= 0.55) continue
    const [ux, uy] = [(to[0] - from[0]) / long, (to[1] - from[1]) / long]
    const d = Math.min(long - 2.6, 2.7 + 1.5 * luck(88))
    // Driven in forwards, more often than not.
    const turn = Math.atan2(uy, ux) + (luck(89) < 0.7 ? Math.PI : 0)
    g.car?.(from[0] + ux * d, from[1] + uy * d, turn)
  }
  const deep = p.front - p.v[1]
  const isWay = (u: number, wide = 0) => ways.some((w) => Math.abs(w.u - u) < w.half + wide)

  // ---- Round the outside ----
  const boards = FENCES[Math.floor(luck(85) * FENCES.length)]
  const brick = WALLS[Math.floor(luck(86) * WALLS.length)]
  /** An upright sheet from `a` to `b`, `z` above the ground at each end. */
  const sheet = (
    mesh: Mesher,
    [a, b]: Point[],
    z: [number, number],
    tint: Point,
    uv: (s: number, t: number) => Point,
    thick = 0,
  ) => {
    const l = Math.hypot(b[0] - a[0], b[1] - a[1]) || 1
    const n = [-(b[1] - a[1]) / l, (b[0] - a[0]) / l]
    const [ga, gb] = [g.height(a[0], a[1]), g.height(b[0], b[1])]
    for (const side of thick ? [1, -1] : [1]) {
      const o = (side * thick) / 2
      const at = ([x, y]: Point, up: number) => [x + n[0] * o, up, -(y + n[1] * o)]
      const face = [n[0] * side, 0, -n[1] * side]
      const v = [
        mesh.vert(at(a, ga + z[0]), face, uv(0, z[0]), tint),
        mesh.vert(at(b, gb + z[0]), face, uv(l, z[0]), tint),
        mesh.vert(at(b, gb + z[1]), face, uv(l, z[1]), tint),
        mesh.vert(at(a, ga + z[1]), face, uv(0, z[1]), tint),
      ]
      if (side > 0) v.reverse()
      mesh.quad(v[0], v[1], v[2], v[3])
    }
    if (!thick) return
    const top = [a, b, b, a].map(([x, y], k) => {
      const o = ((k < 2 ? 1 : -1) * thick) / 2
      return mesh.vert([x + n[0] * o, (k % 3 ? gb : ga) + z[1], -(y + n[1] * o)], [0, 1, 0], uv(k % 3 ? l : 0, z[1] + (k < 2 ? 0 : thick)), tint)
    })
    mesh.quad(top[3], top[2], top[1], top[0])
  }
  const plain = (): Point => [0, 0]
  const post = ([x, y]: Point, size: number, z: number, tint: Point) => {
    for (const d of [[1, 0], [0, 1]]) {
      const [a, b] = [-1, 1].map((k) => [x + (d[0] * k * size) / 2, y + (d[1] * k * size) / 2])
      sheet(trim, [a, b], [-0.2, z], tint, plain, size)
    }
  }
  const build = (kind: Edge | 'fence', a: Point, b: Point) => {
    for (const t of [0.1, 0.5, 0.9]) built.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t])
    const l = Math.hypot(b[0] - a[0], b[1] - a[1])
    if (kind === 'fence') {
      // The boards of a wall, stood on end.
      const uv = (s: number, z: number): Point => [layerU(wallLayer('boards', false), z / 3.3), s / 2.6]
      sheet(g.part('walls'), [a, b], [-0.15, 1.65], boards, uv, 0.05)
      post(a, 0.1, 1.72, boards)
    } else if (kind === 'wall') {
      const tall = 0.6 + 0.35 * luck(87)
      const uv = (s: number, z: number): Point => [layerU(wallLayer(brick, false), s / 3.3), z / 2.6]
      sheet(g.part('walls'), [a, b], [-0.25, tall], [1, 1, 1], uv, 0.22)
      sheet(trim, [a, b], [tall, tall + 0.06], [0.42, 0.4, 0.36], plain, 0.3)
    } else if (kind === 'picket') {
      const tint = luck(88) < 0.7 ? WHITE : boards
      const count = Math.max(2, Math.round(l / 0.17))
      for (let i = 0; i < count; i++) {
        const [s, e] = [(i + 0.22) / count, (i + 0.78) / count]
        const on = (t: number): Point => [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
        sheet(trim, [on(s), on(e)], [0.06, i % 2 ? 0.92 : 0.97], tint, plain)
      }
      for (const z of [0.25, 0.7]) sheet(trim, [a, b], [z, z + 0.07], tint.map((v) => v * 0.85), plain, 0.04)
      post(a, 0.09, 1.02, tint)
    } else if (kind === 'rail') {
      for (const z of [0.4, 0.85]) sheet(trim, [a, b], [z, z + 0.1], [0.27, 0.22, 0.16], plain, 0.05)
      post(a, 0.12, 1.1, [0.24, 0.2, 0.15])
    } else if (kind === 'hedge') {
      const mid = [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2]
      const tall = 0.62 + 0.4 * luck(89)
      g.hedge(mid[0], mid[1], tall, Math.atan2(b[1] - a[1], b[0] - a[0]))
      const shade = 0.85 + 0.3 * luck(90)
      const uv = (s: number, z: number): Point => [(s + luck(114) * 9) / 1.3, z / 1.3]
      sheet(g.part('clipped'), [a, b], [-0.1, tall * 1.3], [shade, shade, shade], uv, 0.5)
    }
  }
  const spot = (x: number, y: number) => `${Math.round(x)},${Math.round(y)}`
  /** Next door has fenced here. Its own are not known until it is done. */
  const shared = ([x, y]: Point) => {
    for (const i of [-1, 0, 1]) for (const j of [-1, 0, 1]) if (g.fenced.has(spot(x + i, y + j))) return true
    return false
  }
  const built: Point[] = []
  /** Along a line in the house's frame, in panels, wherever there is room. */
  const run = (kind: Edge | 'fence', from: Point, to: Point, gaps: boolean) => {
    if (kind === 'open') return
    const l = Math.hypot(to[0] - from[0], to[1] - from[1])
    const each = kind === 'hedge' ? 2.2 : PANEL
    const count = Math.max(1, Math.round(l / each))
    if (l < 0.8) return
    let row: [Point, Point][] = []
    // A panel or two by themselves would fence nothing off.
    const finish = () => {
      if (row.length >= (kind === 'fence' ? 3 : 1)) for (const [a, b] of row) build(kind, a, b)
      row = []
    }
    for (let i = 0; i < count; i++) {
      const on = (t: number): Point => [from[0] + (to[0] - from[0]) * t, from[1] + (to[1] - from[1]) * t]
      let ends = [i / count, (i + 1) / count]
      if (gaps) {
        // Cut back to the edge of the way in.
        for (const w of ways) {
          const [lo, hi] = [w.u - w.half, w.u + w.half].map((u) => (u - from[0]) / (to[0] - from[0])).sort((a, b) => a - b)
          if (ends[0] >= lo && ends[1] <= hi) ends = [0, 0]
          else if (ends[0] < lo && ends[1] > lo) ends[1] = lo
          else if (ends[0] < hi && ends[1] > hi) ends[0] = hi
        }
        if ((ends[1] - ends[0]) * l < 0.35) continue
      }
      const [a, b] = ends.map((t) => p.out(...(on(t) as [number, number])))
      const tests = [0.05, 0.5, 0.95].map((t) => [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t])
      if (!tests.every(([x, y]) => free(x, y)) || shared(tests[1])) {
        finish()
        continue
      }
      row.push([a, b])
    }
    finish()
  }
  // Low where it can be seen from the road, and tall from the house back.
  const turn = p.v[1] - 1
  own.forEach((a, i) => {
    const b = own[(i + 1) % own.length]
    if (Math.min(a[1], b[1]) > p.front - 0.05) return run(p.edge, a, b, true)
    // Up against the next house.
    const against = [a, b].every(([u, v]) => u > p.u[0] - 0.6 && u < p.u[1] + 0.6 && v > p.v[0] - 0.6 && v < p.v[1] + 0.6)
    if (against) return
    const [lo, hi] = a[1] < b[1] ? [a, b] : [b, a]
    if (hi[1] <= turn) return run('fence', lo, hi, false)
    if (lo[1] >= turn) return run(p.edge, lo, hi, false)
    const at = [lo[0] + ((hi[0] - lo[0]) * (turn - lo[1])) / (hi[1] - lo[1]), turn]
    run('fence', lo, at, false)
    run(p.edge, at, hi, false)
  })
  for (const [x, y] of built) g.fenced.add(spot(x, y))

  // ---- What grows: beds under the windows and by the road, shrubs, a tree ----
  const grown = luck(92)
  const sow = (u: number, v: number, n: number, most: number) => {
    const [x, y] = p.out(u, v)
    if (isWay(u, 0.35) || !free(x, y) || !within(p.ring, x, y)) return
    const by = (salt: number) => hash((x + g.corner[0]) * 9, (y + g.corner[1]) * 9, salt)
    if (by(93) < 0.08 && most > 0.7) g.shrub(x, y, 0.8 + 0.7 * by(94), by(95) * 6.28)
    else if (by(96) < 0.2 + grown * 0.75) g.flowers(x, y, (0.55 + 0.5 * by(97)) * most, by(98) * 6.28 + n)
  }
  if (deep > SHALLOW) {
    /** Soil along the front, but not over a way in. */
    const soil = (from: number, to: number, v: number) => {
      const cuts = ways.map((w) => [w.u - w.half, w.u + w.half]).sort((a, b) => a[0] - b[0])
      let at = from
      for (const [lo, hi] of [...cuts, [to, to]]) {
        const end = Math.min(lo, to)
        const middle = p.out((at + end) / 2, v)
        if (end - at > 0.8 && free(middle[0], middle[1])) strip(trim, p.out(at, v), p.out(end, v), 0.75, [0.06, 0.042, 0.028])
        at = Math.max(at, hi)
      }
    }
    if (grown > 0.3) soil(p.u[0], p.u[1], p.v[1] + 0.95)
    const bed = clamp(Math.round((p.u[1] - p.u[0]) / 0.42), 1, 50)
    for (let i = 0; i < bed; i++) sow(p.u[0] + ((p.u[1] - p.u[0]) * (i + 0.5)) / bed, p.v[1] + 0.95, i, 0.8)
    const [west, east] = span(p.front - 0.75)
    const bordered = p.edge !== 'open' && deep > 3 && grown > 0.35
    const along = clamp(Math.round((east - west) / 0.45), 1, 60)
    if (bordered) soil(west + 0.4, east - 0.4, p.front - 0.75)
    if (bordered)
      for (let i = 0; i < along; i++) sow(west + ((east - west) * (i + 0.5)) / along, p.front - 0.75, i, 0.75)
  }
  const spots: [number, number][] = [
    [back + (p.v[0] - back) * 0.35, 0.75],
    [p.front - 2.4, 0.3],
  ]
  for (const [i, [v, chance]] of spots.entries()) {
    const [west, east] = span(v)
    const u = west + (east - west) * (0.15 + 0.7 * luck(99 + i * 10))
    const [x, y] = p.out(u, v)
    const room = i ? deep > 6 : p.v[0] - back > 6
    if (!room || isWay(u, 1.2) || luck(101 + i) > chance || !free(x, y) || !within(p.ring, x, y)) continue
    g.tree(x, y, luck(103 + i) < 0.5 ? 3 : 4, 0.42 + 0.3 * luck(105 + i), luck(107 + i) * 6.28)
  }
}

/** The lawn, as corners and its colour; and how its stripes run. */
export function lawnOf(p: Plot) {
  const [a, b] = [p.out(0, 0), p.out(0, 1)]
  return {
    ring: p.ring,
    colour: [73 + 10 * p.luck(110), 28 + 7 * p.luck(111), 32 + 7 * p.luck(112)] as Point,
    /** Along the way to the road. */
    way: [b[0] - a[0], b[1] - a[1]] as Point,
    striped: p.luck(113) < 0.45,
  }
}
