// Railway bridges over the road: brick walls either side, an iron deck with
// brick parapets, from the shapes `ride-data::bridges` works out.
import { layerU, wallLayer } from './styles'
import type { Mesher, Point } from './util'

export interface BridgePart {
  part: 'wall' | 'deck' | 'parapet'
  ring: Point[]
  /** Its underside and top, metres above the sea. */
  z: [number, number]
}

const IRON = [0.1, 0.13, 0.12]
const UNDERSIDE = [0.05, 0.055, 0.055]
const STONE = [0.36, 0.33, 0.28]
/** Smoke and weather over the houses' old brick. */
const BRICK = [0.8, 0.76, 0.72]
const OLD_BRICK = wallLayer('old', false)
/** One picture of brick: this wide and this high, metres. */
const [BAY, FLOOR] = [3.3, 2.6]
/** Walls go down into the ground this far. */
const FOOTING = 1.2
/** Of a parapet, what is above the deck, and the stone along the top of that. */
const BRICKWORK = 1.1
const COPING = 0.14

/** The corners alone: these outlines have spare points along their sides. */
export function corners(ring: Point[]): Point[] {
  const open = ring.filter((p, i) => {
    const q = ring[(i + 1) % ring.length]
    return Math.hypot(p[0] - q[0], p[1] - q[1]) > 0.02
  })
  return open.filter((p, i) => {
    const [a, b] = [open[(i + open.length - 1) % open.length], open[(i + 1) % open.length]]
    const [ux, uy, vx, vy] = [p[0] - a[0], p[1] - a[1], b[0] - p[0], b[1] - p[1]]
    return Math.abs(ux * vy - uy * vx) > 0.02 * Math.hypot(ux, uy) * Math.hypot(vx, vy)
  })
}

/** An upright block, of brick or one colour. Every face is wound to be seen
 * from outside: from the back it is lit as if it faced the other way, and
 * flickers with specks of its own shadow. */
function block(m: Mesher, given: Point[], z0: number, z1: number, colour: Point, { under = colour, brick = false } = {}) {
  const area = given.reduce((sum, p, i) => {
    const q = given[(i + 1) % given.length]
    return sum + p[0] * q[1] - p[1] * q[0]
  }, 0)
  const ring = area < 0 ? [...given].reverse() : given
  // Brick is one picture of many, told by `u`, which must not reach the next.
  const u = (metres: number) => (brick ? layerU(OLD_BRICK, metres / BAY) : metres / BAY)
  const [x0, y0] = ring[0]
  ring.forEach((a, i) => {
    const b = ring[(i + 1) % ring.length]
    const l = Math.hypot(b[0] - a[0], b[1] - a[1])
    const n = [(b[1] - a[1]) / l, 0, (b[0] - a[0]) / l]
    const at = (p: Point, z: number, along: number) => m.vert([p[0], z, -p[1]], n, [u(along), (z - z0) / FLOOR], colour)
    m.quad(at(a, z0, 0), at(b, z0, l), at(b, z1, l), at(a, z1, 0))
  })
  for (const [z, up, c] of [[z1, 1, colour], [z0, -1, under]] as const) {
    const all = ring.map((p) => m.vert([p[0], z, -p[1]], [0, up, 0], [u((p[0] - x0) / 2), (p[1] - y0) / FLOOR], c))
    for (let i = 2; i < all.length; i++) m.i.push(all[0], ...(up > 0 ? [all[i - 1], all[i]] : [all[i], all[i - 1]]))
  }
}

/** The same outline, `by` metres bigger all round. */
function wider(ring: Point[], by: number): Point[] {
  // Along each corner's own two sides, so that long thin ones widen evenly.
  return ring.map((p, i) => {
    const [a, b] = [ring[(i + ring.length - 1) % ring.length], ring[(i + 1) % ring.length]]
    const away = (q: Point) => {
      const l = Math.hypot(p[0] - q[0], p[1] - q[1]) || 1
      return [((p[0] - q[0]) / l) * by, ((p[1] - q[1]) / l) * by]
    }
    const [u, v] = [away(a), away(b)]
    return [p[0] + u[0] + v[0], p[1] + u[1] + v[1]]
  })
}

/** The deck as something to shelter under (`ROOF` in `shelter.ts`), if that is
 * what this is: its longest side, and how far it is across that. */
export function roofOf({ part: kind, ring, z: [low, high] }: BridgePart, [ox, oy]: Point): number[] {
  const shape = corners(ring)
  if (kind !== 'deck' || shape.length < 3) return []
  let [l, ux, uy] = [0, 1, 0]
  shape.forEach((a, i) => {
    const b = shape[(i + 1) % shape.length]
    const d = Math.hypot(b[0] - a[0], b[1] - a[1])
    if (d > l) [l, ux, uy] = [d, (b[0] - a[0]) / d, (b[1] - a[1]) / d]
  })
  const along = shape.map(([x, y]) => x * ux + y * uy)
  const across = shape.map(([x, y]) => y * ux - x * uy)
  const [a0, a1, c0, c1] = [Math.min(...along), Math.max(...along), Math.min(...across), Math.max(...across)]
  const [a, c] = [(a0 + a1) / 2, (c0 + c1) / 2]
  return [a * ux - c * uy + ox, a * uy + c * ux + oy, ux, uy, (a1 - a0) / 2, (c1 - c0) / 2, low, high]
}

export function buildBridge({ part: kind, ring, z }: BridgePart, part: (name: string) => Mesher) {
  const shape = corners(ring)
  if (shape.length < 3) return
  const [low, high] = z
  if (kind === 'wall') block(part('walls'), shape, low - FOOTING, high, BRICK, { brick: true })
  else if (kind === 'deck') block(part('trim'), shape, low, high, IRON, { under: UNDERSIDE })
  else {
    const top = high - COPING
    block(part('trim'), shape, low, high - BRICKWORK, IRON, { under: UNDERSIDE })
    block(part('walls'), shape, high - BRICKWORK, top, BRICK, { brick: true })
    block(part('trim'), wider(shape, 0.07), top, high, STONE)
  }
}
