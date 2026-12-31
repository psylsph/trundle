// One square of the world round the rider, built in a worker: the lie of the
// land, its colours, roads, hedges, houses and where everything grows. What
// the map does not say is made up from the place itself, so it is the same on
// every ride and matches the square next door.
//
// x is east and y north, in metres from the square's south-west corner; in the
// meshes, as in Three.js, y is up and z is south.
import { buildBridge, roofOf, type BridgePart } from './bridges'
import { buildGarden, lawnOf, plotsOf, waysOf, type Door, type Place, type Plot, type Way } from './gardens'
import { offRoad, SOLID, sweep } from './clear'
import { buildCorner, CAMBER, cornersOf, lengthOf, type Corner } from './corners'
import { buildHouses } from './houses'
import { along, headings } from './join'
import { buildLamps } from './lamps'
import { carAt, parkAlong, walksAlong, type Street } from './parking'
import { buildPavement, PAVED } from './pavement'
import { ANIMALS, cropColour, cropOn, FLOCK, flock, floor, grazing, lambs, lookOf, sward, type Look } from './season'
import {
  clamp,
  fbm,
  hash,
  inside,
  lerp,
  Mesher,
  noise,
  smooth,
  SQUARE,
  type Mesh,
  type Point,
} from './util'

export interface Road {
  id: number
  cls: string | null
  rough: boolean
  bridge: boolean
  /** On the left and right, as `pts` run. */
  pavement: [boolean, boolean]
  /** x, y and height. */
  pts: Point[]
}
export interface Shape extends Partial<Pick<BridgePart, 'part' | 'z'>> {
  kind: string
  ring: Point[]
}
export interface Source {
  roads: Road[]
  shapes: Shape[]
  heights: Float32Array
}

/** Floats for each: x, y, height, scale, turn, kind. */
export const TREE = 6
/** Floats for each: x, y, height, scale, turn, and 1 on the verge. */
export const TUFT = 6
/** Floats for each: x, y, height, how tall, turn, how thick. */
export const HEDGE = 6
/** Floats for each: x, y, height, scale, turn, and which of `ANIMALS`. */
export const GRAZER = 6
/** Plants are kept in cells this size, which come and go near the rider. */
export const CELL = 60
const CELLS = SQUARE / CELL

/** What grows in one cell. */
export interface Cell {
  /** The middle of it. */
  x: number
  y: number
  trees: Float32Array
  hedge: Float32Array
  grass: Float32Array
  parsley: Float32Array
  flowers: Float32Array
  /** Garden hedges and bushes. */
  clipped: Float32Array
  shrubs: Float32Array
}
export interface Built {
  ground: Mesh
  /** The ground's colours; north is at the top. */
  picture: ImageBitmap
  /** Everything else that stands still, by material. */
  parts: Record<string, Mesh>
  cells: Cell[]
  animals: Float32Array
  /** Parked (`CAR`), and the lines people walk along (`walksAlong`). */
  cars: Float32Array
  walks: Float32Array
  /** What keeps the rain off (`ROOF`), in metres east and north. */
  roofs: Float32Array
}

const STEP = 4
const PAD = 6
const SIDE = SQUARE / STEP + 1 + 2 * PAD
/** Ground looked at beyond the edges, so that neighbours agree. */
const MARGIN = 24
const PIXELS = 512
/** Houses are kept this far from the edge of a road, metres. */
const CLEAR = 0.7

const HALF: Record<string, number> = {
  motorway: 5.5,
  trunk: 4,
  primary: 3.8,
  secondary: 3.3,
  tertiary: 2.9,
  unclassified: 2.3,
  residential: 2.7,
  service: 1.8,
  track: 1.5,
  bridleway: 1.2,
}
/** Bigger roads lie on top where they meet. */
const RANK: Record<string, number> = {
  service: 1,
  residential: 2,
  living_street: 2,
  unclassified: 3,
  tertiary: 4,
  secondary: 5,
  primary: 6,
  trunk: 7,
  motorway: 8,
}
const VERGE = 2.4
const LAP = 0.04
const classOf = (road: Road) => (road.cls ?? 'unclassified').replace(/_link$/, '')
export const halfOf = (road: Road) => HALF[classOf(road)] ?? 1.2
const rankOf = (road: Road) => RANK[classOf(road)] ?? 0
/** How far a road lies above its own height, so that crossing ones never tie. */
const liftOf = (road: Road) => 0.02 + rankOf(road) * 0.014 + (road.id % 5) * 0.0015
export type Skin = 'main' | 'lined' | 'plain' | 'track'
export function skinOf(road: Road): Skin {
  if (road.rough) return 'track'
  const rank = rankOf(road)
  return rank >= 5 ? 'main' : rank === 4 ? 'lined' : 'plain'
}

export function parse(bytes: ArrayBuffer): Source {
  const length = new DataView(bytes).getUint32(0, true)
  const json = new TextDecoder().decode(new Uint8Array(bytes, 4, length))
  const { roads, shapes } = JSON.parse(json) as Omit<Source, 'heights'>
  return { roads, shapes, heights: new Float32Array(bytes, 4 + length) }
}

/** The ground is a road's own height this far from its edge, and as it was
 * from here on, metres. */
const LEVEL = 4.4
const EASED = 15

/** The ground, levelled to the roads: heights and a way to ask for one. */
export function levelled({ roads, heights }: Source) {
  const H = heights.slice()
  // How firmly roads hold each point, 0 to 1, and their heights, weighted.
  const hold = new Float32Array(H.length)
  const weight = new Float64Array(H.length)
  const sum = new Float64Array(H.length)
  const node = (v: number) => v / STEP + PAD
  for (const road of roads) {
    // The ground carries on below a bridge.
    if (road.bridge) continue
    const half = halfOf(road)
    const reach = half + EASED
    for (let k = 1; k < road.pts.length; k++) {
      const [a, b] = [road.pts[k - 1], road.pts[k]]
      const i0 = Math.max(0, Math.floor(node(Math.min(a[0], b[0]) - reach)))
      const i1 = Math.min(SIDE - 1, Math.ceil(node(Math.max(a[0], b[0]) + reach)))
      const j0 = Math.max(0, Math.floor(node(Math.min(a[1], b[1]) - reach)))
      const j1 = Math.min(SIDE - 1, Math.ceil(node(Math.max(a[1], b[1]) + reach)))
      const [dx, dy] = [b[0] - a[0], b[1] - a[1]]
      const len2 = dx * dx + dy * dy || 1
      for (let j = j0; j <= j1; j++)
        for (let i = i0; i <= i1; i++) {
          const [x, y] = [(i - PAD) * STEP, (j - PAD) * STEP]
          const t = clamp(((x - a[0]) * dx + (y - a[1]) * dy) / len2, 0, 1)
          const d = Math.max(0, Math.hypot(x - a[0] - t * dx, y - a[1] - t * dy) - half)
          if (d >= EASED) continue
          const n = j * SIDE + i
          const firm = 1 - smooth(LEVEL, EASED, d)
          // The nearest road counts most, changing smoothly to the next: a
          // sudden change would be a step in the ground between them.
          const w = firm / (d * d + 1) ** 2
          hold[n] = Math.max(hold[n], firm)
          weight[n] += w
          sum[n] += w * lerp(a[2], b[2], t)
        }
    }
  }
  for (let n = 0; n < H.length; n++)
    if (weight[n] > 0) H[n] = lerp(H[n], sum[n] / weight[n] - 0.22, hold[n])

  /** Ground height, on the triangles as drawn. */
  const height = (x: number, y: number) => {
    const [u, v] = [clamp(node(x), 0, SIDE - 1.001), clamp(node(y), 0, SIDE - 1.001)]
    const [i, j] = [Math.floor(u), Math.floor(v)]
    const [s, t] = [u - i, v - j]
    const at = (a: number, b: number) => H[(j + b) * SIDE + i + a]
    return s + t < 1
      ? at(0, 0) + s * (at(1, 0) - at(0, 0)) + t * (at(0, 1) - at(0, 0))
      : at(1, 1) + (1 - s) * (at(0, 1) - at(1, 1)) + (1 - t) * (at(1, 0) - at(1, 1))
  }
  return { H, height }
}

function landMesh(H: Float32Array): Mesh {
  const m = new Mesher()
  const count = SQUARE / STEP
  for (let j = 0; j <= count; j++)
    for (let i = 0; i <= count; i++) {
      const at = (a: number, b: number) => H[(j + PAD + b) * SIDE + i + PAD + a]
      const n = [at(-1, 0) - at(1, 0), 2 * STEP, at(0, 1) - at(0, -1)]
      const l = Math.hypot(...n)
      m.vert(
        [i * STEP, at(0, 0), -j * STEP],
        n.map((v) => v / l),
        [i / count, 1 - j / count],
      )
    }
  const at = (i: number, j: number) => j * (count + 1) + i
  for (let j = 0; j < count; j++)
    for (let i = 0; i < count; i++)
      m.i.push(at(i, j), at(i + 1, j), at(i, j + 1), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1))
  return m.build()
}

type Pen = OffscreenCanvasRenderingContext2D

function trace(g: Pen, line: Point[], close = true) {
  g.beginPath()
  line.forEach(([x, y], i) => (i ? g.lineTo(x, y) : g.moveTo(x, y)))
  if (close) g.closePath()
}

function strokeRoads(g: Pen, roads: Road[], extra: number) {
  for (const r of roads) {
    g.lineWidth = (halfOf(r) + extra) * 2
    trace(g, r.pts, false)
    g.stroke()
  }
}

type Heading = (road: Road, i: number) => Point

function strokePavements(g: Pen, roads: Road[], heading: Heading) {
  g.lineWidth = PAVED + 0.3
  for (const road of roads)
    for (const k of [0, 1]) {
      const { pts } = road
      if (road.rough || !road.pavement[k]) continue
      const o = (k ? -1 : 1) * (halfOf(road) + PAVED / 2)
      const line = pts.map((p, i) => {
        const [ux, uy] = heading(road, i)
        return [p[0] - uy * o, p[1] + ux * o]
      })
      trace(g, line, false)
      g.stroke()
    }
}

/** Yes or no for every half metre, painted once and looked up. */
function stencils({ roads, shapes }: Source, heading: Heading, corners: Corner[], ways: Way[]) {
  const size = (SQUARE + 2 * MARGIN) * 2
  const g = new OffscreenCanvas(size, size).getContext('2d', { willReadFrequently: true })
  if (!g) throw new Error('no canvas to draw on')
  return (kind: string | null, outline: number) => {
    g.setTransform(1, 0, 0, 1, 0, 0)
    g.fillStyle = '#000'
    g.fillRect(0, 0, size, size)
    g.setTransform(2, 0, 0, 2, 2 * MARGIN, 2 * MARGIN)
    g.fillStyle = g.strokeStyle = '#fff'
    g.lineJoin = g.lineCap = 'round'
    if (kind === 'pavement') {
      strokePavements(g, roads, heading)
      for (const { kerb, pavement } of corners) {
        if (!pavement) continue
        trace(g, kerb.map(({ p, land }) => [p[0] + (land[0] * PAVED) / 2, p[1] + (land[1] * PAVED) / 2]), false)
        g.stroke()
      }
    }
    else if (kind === 'path')
      for (const { from, to, wide } of ways) {
        g.lineWidth = wide + outline
        trace(g, [from, to], false)
        g.stroke()
      }
    else if (kind) {
      g.lineWidth = outline
      for (const s of shapes) {
        if (s.kind !== kind) continue
        trace(g, s.ring)
        g.fill()
        if (outline) g.stroke()
      }
    } else {
      strokeRoads(g, roads, outline)
      g.lineWidth = outline * 2
      for (const { tarmac } of corners) {
        trace(g, tarmac)
        g.fill()
        g.stroke()
      }
    }
    const px = g.getImageData(0, 0, size, size).data
    const out = new Uint8Array(size * size)
    for (let i = 0; i < out.length; i++) out[i] = px[i * 4]
    const at = (v: number) => clamp(Math.floor((v + MARGIN) * 2), 0, size - 1)
    return (x: number, y: number) => out[at(y) * size + at(x)] > 127
  }
}

/** The nearest place on a road, for front doors to look towards. */
function nearestOf(roads: Road[], x: number, y: number): Point | null {
  let best: Point | null = null
  let least = Infinity
  for (const { pts } of roads)
    for (const p of pts) {
      const d = (p[0] - x) ** 2 + (p[1] - y) ** 2
      if (d < least) [least, best] = [d, p]
    }
  return best
}

const area = (ring: Point[]) =>
  Math.abs(
    ring.reduce((sum, p, i) => {
      const q = ring[(i + 1) % ring.length]
      return sum + p[0] * q[1] - p[1] * q[0]
    }, 0) / 2,
  )

/** What a farm's field is used for, the same from every square it is in. */
function fieldOf({ ring }: Shape, [ox, oy]: Point, day: number) {
  const luck = (salt: number) => hash(ring[0][0] + ox, ring[0][1] + oy, salt)
  return { crop: cropOn(day, luck(3), luck(8)), luck }
}

const css = ([h, s, l]: Point) => `hsl(${h} ${s}% ${l}%)`

/** Fields, woods and verges seen from above. */
function paint({ roads, shapes }: Source, [ox, oy]: Point, plots: Plot[], day: number, look: Look): ImageBitmap {
  const canvas = new OffscreenCanvas(PIXELS, PIXELS)
  const g = canvas.getContext('2d')
  if (!g) throw new Error('no canvas to draw on')
  g.fillStyle = css(sward(look, [76, 31, 35]))
  g.fillRect(0, 0, PIXELS, PIXELS)
  const k = PIXELS / SQUARE
  g.setTransform(k, 0, 0, -k, 0, PIXELS)
  const luck = (s: Shape, salt: number) => hash(s.ring[0][0] + ox, s.ring[0][1] + oy, salt)
  const of = (kind: string) =>
    shapes.filter((s) => s.kind === kind).sort((a, b) => area(b.ring) - area(a.ring))
  const field = ({ ring }: Shape, [h, s, l]: Point, rows = false) => {
    trace(g, ring)
    g.fillStyle = `hsl(${h} ${s}% ${l}%)`
    g.fill()
    if (!rows) return
    // Rows along the longest side.
    let [len, angle] = [0, 0]
    for (let i = 1; i < ring.length; i++) {
      const [dx, dy] = [ring[i][0] - ring[i - 1][0], ring[i][1] - ring[i - 1][1]]
      if (Math.hypot(dx, dy) > len) [len, angle] = [Math.hypot(dx, dy), Math.atan2(dy, dx)]
    }
    const c = [0, 1].map((n) => ring.reduce((sum, p) => sum + p[n], 0) / ring.length)
    const reach = Math.max(...ring.map((p) => Math.hypot(p[0] - c[0], p[1] - c[1])))
    g.save()
    g.clip()
    g.translate(c[0], c[1])
    g.rotate(angle)
    for (let y = -reach; y < reach; y += 3) {
      g.fillStyle = `hsl(${h} ${s}% ${l + (hash(y, c[0] + ox) - 0.5) * 7}% / .5)`
      g.fillRect(-reach, y, 2 * reach, 3)
    }
    // Tramlines, where the sprayer goes.
    g.fillStyle = `hsl(${h - 8} ${s * 0.8}% ${l * 0.72}%)`
    for (let y = -reach; y < reach; y += 24)
      for (const o of [0, 1.9]) g.fillRect(-reach, y + o, 2 * reach, 0.55)
    g.restore()
  }
  for (const s of of('green')) {
    const r = luck(s, 7)
    field(s, sward(look, [70 + r * 12, 30 + r * 7, 34 + r * 6]))
  }
  for (const s of of('urban')) field(s, sward(look, [78, 29, 35]))
  for (const s of of('farm')) {
    const { crop } = fieldOf(s, [ox, oy], day)
    field(s, cropColour(look, crop), crop !== 'pasture')
  }
  g.lineJoin = g.lineCap = 'round'
  for (const s of of('wood')) {
    const [h, sat, l] = floor(look)
    field(s, [h, sat, l])
    g.strokeStyle = `hsl(${h + 10 * (1 - look.litter)} ${sat + 4}% ${l + 4}% / .6)`
    g.lineWidth = 5
    g.stroke()
  }
  for (const s of of('water')) field(s, [200, 30, 30])
  // Lawns, mown up and down or not.
  for (const { ring, colour, way, striped } of plots.map(lawnOf)) {
    field({ kind: 'lawn', ring }, sward(look, colour))
    if (!striped) continue
    g.save()
    g.clip()
    g.strokeStyle = 'rgba(225,240,150,.13)'
    g.lineWidth = 1
    const [cx, cy] = [0, 1].map((n) => ring.reduce((sum, p) => sum + p[n], 0) / ring.length)
    for (let o = -30; o < 30; o += 2) {
      const [x, y] = [cx - way[1] * o, cy + way[0] * o]
      trace(g, [[x - way[0] * 40, y - way[1] * 40], [x + way[0] * 40, y + way[1] * 40]], false)
      g.stroke()
    }
    g.restore()
  }
  // Longer, darker grass by the roads and worn ground by the houses.
  g.strokeStyle = css(sward(look, [74, 31, 31]))
  strokeRoads(g, roads, 3.4)
  g.strokeStyle = 'hsl(50 14% 48%)'
  g.lineWidth = 3
  for (const s of of('building')) {
    trace(g, s.ring)
    g.stroke()
  }
  // Less of the sky reaches the ground at the foot of a wall.
  g.strokeStyle = 'rgba(14,18,10,.17)'
  for (const width of [0.8, 1.8, 3.2, 5])
    for (const s of of('building')) {
      g.lineWidth = width
      trace(g, s.ring)
      g.stroke()
    }
  return canvas.transferToImageBitmap()
}

const isIn = (x: number, y: number, margin = 0) =>
  x >= -margin && y >= -margin && x < SQUARE + margin && y < SQUARE + margin

interface HedgePiece {
  a: Point
  b: Point
  run: number
  step: number
  tall: number
}

/** The solid middle of a hedge, in leaf, turned and bare; linear. */
const [GREEN, TURNED, BARE] = [[0.06, 0.078, 0.022], [0.064, 0.072, 0.022], [0.062, 0.055, 0.044]]

/** `ox`, `oy`: the square's corner in the world, metres. `day`: of the year. */
export function buildSquare(source: Source, ox: number, oy: number, day: number): Built {
  const look = lookOf(day)
  const { roads, shapes } = source
  const { H, height } = levelled(source)
  const heading = headings(roads, rankOf)
  const { corners, cuts, hidden } = cornersOf(roads, { half: halfOf, lift: liftOf, heading })
  // Every way in to a house, once they are known.
  const ways: Way[] = []
  const stencil = stencils(source, heading, corners, ways)
  const isWood = stencil('wood', 0)
  const isTown = stencil('urban', 0)
  const isWater = stencil('water', 0)
  const nearHouse = stencil('building', 9)
  /** Within 30 m of a building. */
  const isLived = stencil('building', 60)
  const nearRoad = stencil(null, 1.2)
  const onRoad = stencil(null, 0.2)
  const onPavement = stencil('pavement', 0)
  const bridges = shapes.filter((s) => s.kind === 'bridge')
  /** Nothing grows up through one. */
  const isBridge = bridges.length ? stencil('bridge', 2) : () => false
  const onHouse = stencil('building', 0.5)
  const place: Place = {
    corner: [ox, oy],
    onWay: (x, y) => onRoad(x, y) || onPavement(x, y),
    isWild: (x, y) => isWood(x, y) || isWater(x, y) || isBridge(x, y),
    road: (x, y) => nearestOf(roads, x, y),
  }
  const plots = plotsOf(
    shapes.filter((s) => s.kind === 'building').map((s) => s.ring),
    place,
  )
  const parts: Record<string, Mesher> = {}
  const part = (name: string) => (parts[name] ??= new Mesher())

  // Each belongs to the square its middle is in, so that it hangs over the
  // edge, where heights run out, as little as can be.
  const middle = (ring: Point[], k: number) => {
    const all = ring.map((p) => p[k])
    return (Math.min(...all) + Math.max(...all)) / 2
  }
  const houses = shapes.filter(
    (s) => s.kind === 'building' && isIn(middle(s.ring, 0), middle(s.ring, 1)),
  )
  const doors = new Map<Point[], Door[]>()
  const fenced = new Set<string>()
  const paved = new Set<string>()
  const cars: number[] = []
  const walks: number[] = []
  const metre = (x: number, y: number) => `${Math.round(x)},${Math.round(y)}`
  const tooNear = stencil(null, CLEAR)
  buildHouses(
    houses.map((s) => s.ring),
    [ox, oy],
    height,
    part,
    (x, y) => nearestOf(roads, x, y),
    (which, at, out) => doors.set(houses[which].ring, [...(doors.get(houses[which].ring) ?? []), { at, out }]),
    tooNear,
  )
  // Those of the houses next door too: they may come out on to a road here.
  const waysIn = new Map(plots.map((p) => [p, waysOf(p, doors.get(p.house) ?? [], { ...place, onHouse })]))
  for (const all of waysIn.values()) ways.push(...all)
  /** On a drive or a path; and too near one for anything to grow. */
  const onPath = stencil('path', -0.3)
  const nearPath = stencil('path', 1.4)

  // ---- Roads: each piece belongs to the square its middle is in ----
  const lists = Array.from({ length: CELLS * CELLS }, () => ({
    trees: [] as number[],
    hedge: [] as number[],
    grass: [] as number[],
    parsley: [] as number[],
    flowers: [] as number[],
    clipped: [] as number[],
    shrubs: [] as number[],
  }))
  const cellOf = (x: number, y: number) =>
    lists[
      clamp(Math.floor(y / CELL), 0, CELLS - 1) * CELLS + clamp(Math.floor(x / CELL), 0, CELLS - 1)
    ]
  for (const road of roads) {
    const { pts } = road
    const half = halfOf(road)
    const surface = part(skinOf(road))
    const verge = part('verge')
    const lift = liftOf(road)
    const taken = cuts(road)
    const whole = lengthOf(pts)
    const under = hidden(road)
    const row = (i: number, far: number) => {
      const [ux, uy] = heading(road, i)
      // A touch past each end, so that no light shows through where two meet.
      const past = i === 0 ? -LAP : i === pts.length - 1 ? LAP : 0
      let p = [pts[i][0] + ux * past, pts[i][1] + uy * past, pts[i][2]]
      const short = i === 0 ? under[0] : i === pts.length - 1 ? under[1] : 0
      if (short) {
        // Not in under the road it joins, or it might show through that.
        const [a, b] = [pts[i], pts[i ? i - 1 : 1]]
        const t = Math.min(0.9, short / (Math.hypot(b[0] - a[0], b[1] - a[1]) || 1))
        p = a.map((w, k) => lerp(w, b[k], t))
      }
      const y = p[2] + lift
      const at = (o: number, drop = 0): Point => [p[0] - uy * o, y - drop, -(p[1] + ux * o)]
      const side = (o: number) => {
        const q = at(o)
        return [q[0], Math.max(height(q[0], -q[2]) - 0.06, y - 0.5), q[2]]
      }
      const v = fbm((p[0] + ox) / 9, (p[1] + oy) / 9)
      const tint = [0.92 + v * 0.16, 0.95 + v * 0.1, 0.9]
      const up = [0, 1, 0]
      const across = [
        [half, CAMBER, 0],
        [0, 0, 0.5],
        [-half, CAMBER, 1],
      ]
      return {
        road: across.map(([o, drop, u]) => surface.vert(at(o, drop), up, [u, far / 12])),
        green: [
          verge.vert(side(half + VERGE), up, [0, far / 3], tint),
          verge.vert(at(half - 0.3, 0.06), up, [0.9, far / 3], tint),
          verge.vert(at(-half + 0.3, 0.06), up, [0.9, far / 3], tint),
          verge.vert(side(-half - VERGE), up, [0, far / 3], tint),
        ],
      }
    }
    let far = 0
    let last: { i: number; row: ReturnType<typeof row> } | null = null
    for (let i = 1; i < pts.length; i++) {
      const [a, b] = [pts[i - 1], pts[i]]
      const l = Math.hypot(b[0] - a[0], b[1] - a[1])
      far += l
      if (!l || !isIn((a[0] + b[0]) / 2, (a[1] + b[1]) / 2)) continue
      const from = last?.i === i - 1 ? last.row : row(i - 1, far - l)
      const to = row(i, far)
      last = { i, row: to }
      for (const k of [0, 1]) surface.quad(from.road[k], from.road[k + 1], to.road[k + 1], to.road[k])
      const [ux, uy] = [(b[0] - a[0]) / l, (b[1] - a[1]) / l]
      for (const k of [0, 2]) {
        // No verge across the mouth of another road, which may be anywhere
        // along this piece.
        const o = (k ? -1 : 1) * (half + 0.7)
        const count = Math.ceil(l / 0.6)
        const [first, end] = taken?.[k ? 1 : 0] ?? [0, 0]
        const open = Array.from({ length: count + 1 }, (_, n) =>
          // Nor where a corner has its own.
          far - l + (l * n) / count < first - 0.3 ||
          far - l + (l * n) / count > whole - end + 0.3 ||
          onRoad(a[0] + ux * l * (n / count) - uy * o, a[1] + uy * l * (n / count) + ux * o) ||
          onPath(a[0] + ux * l * (n / count) - uy * o, a[1] + uy * l * (n / count) + ux * o),
        )
        const at = (n: number) =>
          n === 0
            ? [from.green[k], from.green[k + 1]]
            : n === count
              ? [to.green[k], to.green[k + 1]]
              : [k, k + 1].map((c) => verge.between(from.green[c], to.green[c], n / count))
        for (let n = 0; n < count; ) {
          let end = n
          while (end < count && !open[end] && !open[end + 1]) end++
          if (end > n) {
            const [p, q] = [at(n), at(end)]
            verge.quad(p[0], p[1], q[1], q[0])
          }
          n = end + 1
        }
      }
      if (road.bridge) continue

      // Grass on the verge, thinning into the field.
      const [sx, sy] = [(a[0] + ox) * 3, (a[1] + oy) * 3]
      const count = Math.round(l * 22)
      for (let k = 0; k < count; k++) {
        const [r1, r2, r3] = [40, 41, 42].map((salt) => hash(sx + k * 17, sy, salt))
        const near = k % 11 < 6
        const o = (k % 2 ? 1 : -1) * (half + 0.45 + (near ? r1 * 1.9 : 2.4 + r1 ** 2 * 15))
        const [x, y] = [a[0] + ux * r2 * l - uy * o, a[1] + uy * r2 * l + ux * o]
        if (!isIn(x, y) || nearHouse(x, y) || isBridge(x, y)) continue
        if (onRoad(x, y) || onPavement(x, y) || (nearRoad(x, y) && Math.abs(o) > half + 1.3)) continue
        if (!near && isTown(x, y)) continue
        if (isWood(x, y) && r3 < 0.6) continue
        const flowers =
          near && r3 > 0.72 && !isTown(x, y) && noise((x + ox) / 14, (y + oy) / 14, 50) > 0.62
        const short = isTown(x, y) ? 0.45 : near ? 1 : 0.75 - 0.4 * r1
        const scale = (0.7 + r3 * 0.75) * short
        cellOf(x, y)[flowers ? 'parsley' : 'grass'].push(
          ...[x, y, height(x, y) + (near ? 0.02 : -0.02), scale, r1 * 6.28, near ? 1 : 0],
        )
      }
    }
  }

  for (const road of roads)
    if (!road.rough && road.pavement.some(Boolean))
      buildPavement(
        road,
        halfOf(road),
        liftOf(road),
        { isIn, onRoad, height, heading: (i) => heading(road, i), cuts: cuts(road), onPath },
        part('pavement'),
        part('verge'),
      )
  for (const corner of corners)
    if (isIn(corner.at[0], corner.at[1]))
      buildCorner(corner, { onRoad, height }, part('corner'), part('pavement'), part('verge'))

  // ---- Street lamps, where people live ----
  for (const road of roads)
    if (!road.rough && !road.bridge && rankOf(road) >= 2 && rankOf(road) < 8)
      buildLamps(
        road.pts,
        // At the back of the pavement, if there is one.
        (left) => halfOf(road) + (road.pavement[left ? 0 : 1] ? PAVED - 0.05 : 0.55),
        (x, y) =>
          isIn(x, y) &&
          !onRoad(x, y) &&
          !isBridge(x, y) &&
          !nearPath(x, y) &&
          (isTown(x, y) || (road.pavement.some(Boolean) && isLived(x, y))),
        height,
        part,
      )

  // ---- Hedges: along the roads, then round the fields ----
  const taken = new Map<string, number>()
  const spot = (x: number, y: number) => `${Math.round(x / 3)},${Math.round(y / 3)}`
  const free = ([x, y]: Point, run: number) =>
    [-3, 0, 3].every((i) =>
      [-3, 0, 3].every((j) => (taken.get(spot(x + i, y + j)) ?? run) === run),
    )
  /** On the pavement round a corner, or hanging over it. */
  const roundCorner = (x: number, y: number) =>
    corners.some(
      ({ at, kerb, pavement }) =>
        pavement &&
        Math.abs(at[0] - x) < 25 &&
        Math.abs(at[1] - y) < 25 &&
        kerb.some(({ p }) => Math.hypot(p[0] - x, p[1] - y) < PAVED + 0.6),
    )
  const hedges: HedgePiece[] = []
  let runs = 0
  const plant = (line: Point[], open: (x: number, y: number) => boolean) => {
    const PIECE = 2.4
    const run = ++runs
    const from = hedges.length
    let [left, step] = [0, 0]
    let at: Point | null = null
    for (let i = 1; i < line.length; i++) {
      const [p, q] = [line[i - 1], line[i]]
      const l = Math.hypot(q[0] - p[0], q[1] - p[1])
      for (; left < l; left += PIECE) {
        const b = [lerp(p[0], q[0], left / l), lerp(p[1], q[1], left / l)]
        if (at && isIn(b[0], b[1], MARGIN - 4)) {
          const mid = [(at[0] + b[0]) / 2, (at[1] + b[1]) / 2]
          const blocked = [at, mid, b].some(
            ([x, y]) =>
              nearRoad(x, y) || nearHouse(x, y) || nearPath(x, y) || roundCorner(x, y) || isTown(x, y) || isWater(x, y) || isBridge(x, y),
          )
          const [x, y] = [mid[0] + ox, mid[1] + oy]
          if (!blocked && !open(mid[0], mid[1]) && free(mid, run))
            hedges.push({
              a: at,
              b,
              run,
              step,
              tall: 0.8 + 0.5 * fbm(x / 40, y / 40, 4) + 0.2 * hash(x, y, 2),
            })
        }
        at = b
        step++
      }
      left -= l
    }
    for (const h of hedges.slice(from)) taken.set(spot(h.a[0], h.a[1]), run)
  }
  const patchy = (salt: number, size: number, most: number) => (x: number, y: number) =>
    isWood(x, y) || noise((x + ox) / size, (y + oy) / size, salt) > most
  for (const road of [...roads].sort((a, b) => rankOf(b) - rankOf(a) || a.id - b.id)) {
    if (classOf(road) === 'service' || road.bridge || HALF[classOf(road)] === undefined) continue
    for (const side of [1, -1]) {
      const o = side * (halfOf(road) + 2.5)
      const line = road.pts.map((p, i) => {
        const [ux, uy] = along(road.pts, i)
        return [p[0] - uy * o, p[1] + ux * o]
      })
      plant(line, patchy(10 + side, 70, 0.68))
    }
  }
  for (const { kind, ring } of shapes)
    if ((kind === 'farm' || kind === 'green') && area(ring) > 3000)
      plant([...ring, ring[0]], patchy(20, 90, 0.8))

  const core = part('hedge')
  const { amount, turned } = look.leaves.thorn
  // Bare ones let more light through: less of a wall inside them.
  const full = lerp(0.85, 1, amount)
  const dark = GREEN.map((v, k) => lerp(BARE[k], lerp(v, TURNED[k], turned), amount))
  hedges.forEach((h, i) => {
    const mid = [(h.a[0] + h.b[0]) / 2, (h.a[1] + h.b[1]) / 2]
    if (!isIn(mid[0], mid[1])) return
    const [wx, wy] = [mid[0] + ox, mid[1] + oy]
    const { hedge, trees } = cellOf(mid[0], mid[1])
    const turn = Math.atan2(h.b[1] - h.a[1], h.b[0] - h.a[0]) + (h.step % 2 ? Math.PI : 0)
    const z = height(mid[0], mid[1])
    hedge.push(mid[0], mid[1], z - 0.1, h.tall, turn, 1 + 0.25 * hash(wx, wy, 3))
    const luck = hash(wx * 3, wy * 3, 12)
    if (luck < 0.075) {
      const [kind, scale] = luck < 0.034 ? [Math.floor(luck * 1e4) % 4, 0.7] : [4, 0.6]
      const size = scale + 0.4 * hash(wx, wy, 4)
      trees.push(mid[0], mid[1], z - 0.15, size, hash(wx * 7, wy * 7, 9) * 6.28, kind)
    }
    // The solid middle, which is all that shows of a distant hedge. Leaves
    // alone at the ends of each run, or it would show there.
    const joins = (o: HedgePiece | undefined, by: number) => o?.run === h.run && o.step === h.step + by
    if (!joins(hedges[i - 1], -1) || !joins(hedges[i + 1], 1)) return
    const l = Math.hypot(h.b[0] - h.a[0], h.b[1] - h.a[1]) || 1
    const [nx, ny] = [-(h.b[1] - h.a[1]) / l, (h.b[0] - h.a[0]) / l]
    const shade = 0.8 + 0.4 * hash(wx, wy, 6)
    const profile = [
      [0.42, -0.2, 1],
      [0.34 * full, 1.3 * h.tall * full, 1],
      [-0.34 * full, 1.3 * h.tall * full, -1],
      [-0.42, -0.2, -1],
    ]
    const [a, b] = [h.a, h.b].map((e) => {
      const ground = height(e[0], e[1])
      return profile.map(([w, t, out]) => {
        const lit = t > 0 ? shade : shade * 0.55
        const up = t > 0 ? 0.9 : 0.1
        const n = Math.hypot(1, up)
        return core.vert(
          [e[0] + nx * w, ground + t, -(e[1] + ny * w)],
          [(nx * out) / n, up / n, (-ny * out) / n],
          [0, 0],
          dark.map((v) => v * lit),
        )
      })
    })
    for (const k of [0, 1, 2]) core.quad(a[k], b[k], b[k + 1], a[k + 1])
  })

  // ---- Trees, on a jittered grid that runs on from square to square ----
  const GRID = 6.4
  for (let j = Math.floor(oy / GRID); j * GRID < oy + SQUARE + GRID; j++)
    for (let i = Math.floor(ox / GRID); i * GRID < ox + SQUARE + GRID; i++) {
      const luck = (salt: number) => hash(i, j, salt)
      const x = i * GRID - ox + (luck(1) - 0.5) * 5.4
      const y = j * GRID - oy + (luck(2) - 0.5) * 5.4
      if (!isIn(x, y) || nearRoad(x, y) || nearHouse(x, y) || nearPath(x, y) || isWater(x, y)) continue
      if (isBridge(x, y)) continue
      let [kind, scale] = [-1, 0]
      if (isWood(x, y)) {
        kind = [0.28, 0.5, 0.72, 0.86, 1].findIndex((to) => luck(3) < to)
        scale = 0.8 + 0.45 * luck(4)
      } else if (isTown(x, y)) {
        if (luck(5) < 0.05) [kind, scale] = [luck(6) < 0.5 ? 3 : 4, 0.6 + 0.4 * luck(4)]
      } else if (luck(8) < 0.0012) [kind, scale] = [0, 1.1 + 0.3 * luck(4)]
      if (kind >= 0)
        cellOf(x, y).trees.push(x, y, height(x, y) - 0.15, scale, luck(9) * 6.28, kind)
    }

  for (const p of plots)
    if (isIn(middle(p.house, 0), middle(p.house, 1)))
      buildGarden(p, waysIn.get(p) ?? [], {
        ...place,
        height,
        onHouse,
        onPath,
        part,
        fenced,
        pave: (x, y) => paved.add(metre(x, y)),
        car: (x, y, turn) => {
          if (tooNear(x, y)) return
          const [ex, ey] = [Math.cos(turn), Math.sin(turn)]
          const [front, back] = [1.3, -1.3].map((d) => height(x + ex * d, y + ey * d))
          cars.push(x, y, (front + back) / 2 + 0.05, turn, Math.atan((front - back) / 2.6), 0, ...carAt([ox, oy], x, y))
        },
        hedge: (x, y, tall, turn) => cellOf(x, y).clipped.push(x, y, height(x, y) - 0.1, tall, turn, 0.62),
        flowers: (x, y, scale, turn) => cellOf(x, y).flowers.push(x, y, height(x, y) - 0.02, scale, turn, 0),
        shrub: (x, y, scale, turn) => cellOf(x, y).shrubs.push(x, y, height(x, y) - 0.05, scale, turn, 0),
        tree: (x, y, kind, scale, turn) => cellOf(x, y).trees.push(x, y, height(x, y) - 0.15, scale, turn, kind),
      })
  // ---- Cars in the streets, and people on their pavements ----
  const lived = (x: number, y: number) => isIn(x, y) && (isTown(x, y) || isLived(x, y)) && !isBridge(x, y)
  for (const road of roads) {
    if (road.rough || road.bridge || !road.pavement.some(Boolean)) continue
    const street: Street = { pts: road.pts, half: halfOf(road), lift: liftOf(road), pavement: road.pavement }
    // Nobody leaves one on a main road.
    if (rankOf(road) <= 4)
      cars.push(
        ...parkAlong(street, {
          corner: [ox, oy],
          wanted: lived,
          onRoad,
          isDrive: nearPath,
        }),
      )
    walks.push(...walksAlong(street, lived, onRoad))
  }
  // Whatever was built above, none of it stands in a rider's way.
  for (const name of SOLID) if (parts[name]) sweep(parts[name], onRoad, height)
  // A railway bridge does, over its head.
  const roofs: number[] = []
  for (const { ring, part: which, z } of bridges) {
    if (!which || !z || !isIn(middle(ring, 0), middle(ring, 1))) continue
    buildBridge({ ring, part: which, z }, part)
    roofs.push(...roofOf({ ring, part: which, z }, [ox, oy]))
  }
  // ---- Whatever is out at grass ----
  const animals: number[] = []
  for (const shape of shapes) {
    // Meadows too; the map calls parks by the same name, so not near houses.
    const meadow = shape.kind === 'green'
    if (!meadow && shape.kind !== 'farm') continue
    const { crop, luck } = fieldOf(shape, [ox, oy], day)
    const kind = meadow || crop === 'pasture' ? grazing(day, luck(9)) : null
    if (!kind) continue
    const { ring } = shape
    if (area(ring) < (meadow ? 12_000 : 4000)) continue
    const young = kind === 'sheep' ? lambs(day) : 0
    const open = (x: number, y: number) =>
      inside(ring, x, y) &&
      ![nearRoad, isTown, isWood, isWater, isBridge, meadow ? isLived : nearHouse].some((is) => is(x, y))
    // Flocks from next door may reach in.
    const [i0, j0, i1, j1] = [ox - 30, oy - 30, ox + SQUARE + 30, oy + SQUARE + 30].map((v) => Math.floor(v / FLOCK))
    for (let j = j0; j <= j1; j++)
      for (let i = i0; i <= i1; i++)
        for (const { x: wx, y: wy, turn, mine } of flock(i, j, kind !== 'sheep', young > 0)) {
          const [x, y] = [wx - ox, wy - oy]
          if (!isIn(x, y) || ![[0, 0], [4, 0], [-4, 0], [0, 4], [0, -4]].every(([a, b]) => open(x + a, y + b))) continue
          const scale = (mine ? young : 1) * (0.92 + 0.16 * hash(wx * 5, wy * 5, 67))
          animals.push(x, y, height(x, y) - 0.03, scale, turn, ANIMALS.indexOf(mine ? 'lamb' : kind))
        }
  }
  const clear = (list: number[], size: number) => new Float32Array(offRoad(list, size, tooNear))
  const bare = (list: number[]) => {
    const kept: number[] = []
    for (let i = 0; i < list.length; i += TUFT)
      if (!paved.has(metre(list[i], list[i + 1]))) kept.push(...list.slice(i, i + TUFT))
    return new Float32Array(kept)
  }
  return {
    ground: landMesh(H),
    picture: paint(source, [ox, oy], plots, day, look),
    animals: new Float32Array(animals),
    cars: new Float32Array(cars),
    walks: new Float32Array(walks),
    roofs: new Float32Array(roofs),
    parts: Object.fromEntries(
      Object.entries(parts)
        .filter(([, m]) => m.i.length)
        .map(([name, m]) => [name, m.build()]),
    ),
    cells: lists.map((c, n) => ({
      x: ((n % CELLS) + 0.5) * CELL,
      y: (Math.floor(n / CELLS) + 0.5) * CELL,
      trees: clear(c.trees, TREE),
      hedge: clear(c.hedge, HEDGE),
      grass: bare(c.grass),
      parsley: bare(c.parsley),
      flowers: new Float32Array(c.flowers),
      clipped: clear(c.clipped, HEDGE),
      shrubs: clear(c.shrubs, TUFT),
    })),
  }
}
