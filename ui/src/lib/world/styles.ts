// What kinds of house there are, and which stands where. Shared by the worker
// that builds them and the page that paints them.
import { hash, rng, type Point } from './util'

/** What walls are made of. Each is painted twice: with a window, and blank. */
export const WALLS = ['red', 'old', 'buff', 'brown', 'flint', 'render', 'timber', 'hung', 'boards'] as const
export const ROOFS = ['clay', 'mossy', 'slate', 'pantile', 'thatch', 'ridge'] as const
export type Wall = (typeof WALLS)[number]
export type Roof = (typeof ROOFS)[number]

/**
 * All the walls are one stack of pictures and all the roofs another, so that a
 * street of many kinds is drawn in two goes. Which picture is told by whole
 * steps of `u` this long; it starts a little way in, clear of the next one.
 */
export const LAYER_U = 64
const INSET_U = 16
export const layerU = (layer: number, u: number) => layer * LAYER_U + INSET_U + u
export const wallLayer = (wall: Wall, open: boolean) => WALLS.indexOf(wall) * 2 + (open ? 0 : 1)
export const roofLayer = (roof: Roof) => ROOFS.indexOf(roof)

export interface Style {
  /** The ground floor, and the one above. */
  ground: Wall
  upper: Wall
  tint: Point
  upperTint: Point
  roof: Roof
  roofTint: Point
  /** How steep: the rise for each metre in from the wall. */
  pitch: number
  /** How far up the end wall goes before the roof leans in: 1 for a gable. */
  gable: number
  /** To the eaves, metres, which tells how many floors there are. */
  eaves: number
  /** Gutters and boards along the edge of the roof. */
  edge: Point
  chimney: boolean
}

const WHITE = [1, 1, 0.97]
const BLACK = [0.05, 0.05, 0.05]
const PAINTS = [WHITE, WHITE, [1, 0.94, 0.78], [1, 0.9, 0.68], [0.95, 0.77, 0.68], [0.82, 0.86, 0.8]]
export const DOORS = [
  [0.03, 0.1, 0.07],
  [0.32, 0.02, 0.02],
  [0.02, 0.05, 0.16],
  [0.02, 0.02, 0.02],
  [0.85, 0.85, 0.82],
  [0.22, 0.32, 0.34],
  [0.25, 0.11, 0.04],
  [0.38, 0.44, 0.33],
]

/** To the eaves of a house with only a ground floor. */
export const ONE_FLOOR = 2.6

type Rng = () => number
const pick = <T>(from: readonly T[], r: Rng): T => from[Math.min(from.length - 1, Math.floor(r() * from.length))]
/** Its own shade, which also tells its lit windows from next door's. */
const shadeOf = (r: Rng, of: Point = [1, 1, 1], by = 0.16): Point => {
  const own = 1 - by / 2 + by * r()
  return [of[0] * own, of[1] * own * (0.98 + 0.04 * r()), of[2] * own * (0.96 + 0.07 * r())]
}
const tintOf = (wall: Wall, r: Rng): Point => {
  if (wall === 'render') return shadeOf(r, pick(PAINTS, r), 0.08)
  if (wall === 'boards') return shadeOf(r, pick([WHITE, BLACK, BLACK, [0.3, 0.19, 0.11]], r), 0.1)
  return shadeOf(r)
}

type Kind = Pick<Style, 'ground' | 'upper' | 'roof'> & Partial<Style>

/** Under thatch: long, low and old. */
const thatched = (r: Rng): Kind => {
  const wall = pick<Wall>(['render', 'render', 'timber', 'timber', 'old', 'flint'], r)
  const gable = pick([1, 0.45, 0.45, 0], r)
  return { ground: wall, upper: wall, roof: 'thatch', pitch: 1.12, gable, eaves: 3.9, edge: BLACK, chimney: true }
}

/** Houses on their own, built one at a time over the centuries. */
const country = (r: Rng): Kind => {
  const roof = pick<Roof>(['clay', 'mossy', 'mossy', 'slate'], r)
  const old = { roof, pitch: 0.95, gable: r() < 0.25 ? 0.5 : 1, chimney: true }
  switch (Math.floor(r() * 10)) {
    case 0:
    case 1:
      return { ...old, ground: 'old', upper: 'old' }
    case 2:
      return { ...old, ground: 'flint', upper: 'flint' }
    case 3:
      return { ...old, ground: 'old', upper: 'hung', roof: 'clay' }
    case 4:
      return { ...old, ground: 'timber', upper: 'timber', roof: 'mossy' }
    case 5:
      return { ...old, ground: 'old', upper: 'boards' }
    case 6: // Georgian: square, tall and plain.
      return { ...old, ...(r() < 0.5 ? { ground: 'old', upper: 'old' } : { ground: 'render', upper: 'render' }), roof: 'slate', gable: 0, pitch: 0.6, eaves: 5.7 }
    case 7:
    case 8:
      return bungalow(r)
    default:
      return { ...old, ground: 'render', upper: 'render' }
  }
}

/** All on one floor. */
const bungalow = (r: Rng): Kind => {
  const ground = pick<Wall>(['red', 'brown', 'buff', 'render', 'render'], r)
  const hipped = r() < 0.55
  return {
    ground,
    upper: ground,
    roof: pick<Roof>(['clay', 'pantile', 'pantile', 'slate', 'mossy'], r),
    gable: hipped ? pick([0, 0, 0.5], r) : 1,
    pitch: 0.55 + r() * 0.2,
    eaves: ONE_FLOOR,
    chimney: r() < 0.5,
  }
}

/** Streets put up in one go, so that neighbours match. */
const street = (r: Rng): Kind => {
  switch (Math.floor(r() * 13)) {
    case 0: // Victorian.
      return { ground: 'red', upper: 'red', roof: 'slate', chimney: true }
    case 1:
      return { ground: 'red', upper: 'hung', roof: 'clay', chimney: true }
    case 2: // Between the wars.
      return { ground: 'brown', upper: 'render', roof: 'clay', gable: 0, pitch: 0.8, chimney: true }
    case 3: // The sixties and seventies.
      return { ground: 'buff', upper: 'boards', upperTint: WHITE, roof: 'pantile', pitch: 0.55 }
    case 4:
      return { ground: 'brown', upper: 'hung', roof: 'pantile', pitch: 0.6 }
    case 5: // New.
      return { ground: 'buff', upper: 'buff', roof: 'slate', pitch: 0.85 }
    case 6:
    case 7:
    case 8:
      return bungalow(r)
    case 9: { // Town houses.
      const upper = pick<Wall>(['red', 'buff', 'render'], r)
      return { ground: upper === 'buff' ? 'buff' : 'red', upper, roof: 'slate', pitch: 0.7, eaves: 7.6 }
    }
    case 10: // Rendered all over, as councils built them.
      return { ground: 'render', upper: 'render', roof: 'pantile', gable: r() < 0.5 ? 0 : 1, pitch: 0.7, chimney: true }
    case 11: // New, with a boarded top in a quiet colour.
      return { ground: 'red', upper: 'boards', upperTint: pick([[0.42, 0.48, 0.5], [0.5, 0.55, 0.46], WHITE], r), roof: 'slate', pitch: 0.85 }
    default:
      return { ground: 'red', upper: 'red', roof: 'pantile', pitch: 0.75, gable: r() < 0.4 ? 0 : 1 }
  }
}

/** How far apart streets of one kind are, metres. */
const STREET_M = 130
/** Homes near enough to count as neighbours, and how many make a street. */
export const NEAR_M = 70
export const STREET = 7

/**
 * The style of a house at `at` in the world, with `near` others round it.
 * `cottage` is whether its shape would suit thatch. The same `seed` is given to
 * houses that touch, so that a terrace is all of a piece.
 */
export function styleOf(seed: number, at: Point, near: number, cottage: boolean): Style {
  const own = rng(seed)
  const lone = near < STREET
  const thatch = cottage && own() < (lone ? 0.22 : 0.04)
  let kind: Kind
  if (thatch) kind = thatched(own)
  else if (lone || own() < 0.14) kind = country(own)
  else kind = street(rng(hash(at[0] / STREET_M, at[1] / STREET_M, 78) * 1e9))
  const tint = tintOf(kind.ground, own)
  return {
    pitch: 0.85,
    gable: 1,
    eaves: 5.1,
    edge: own() < 0.75 ? [0.8, 0.8, 0.77] : BLACK,
    chimney: false,
    tint,
    upperTint: kind.upper === kind.ground ? tint : tintOf(kind.upper, own),
    roofTint: shadeOf(own, [1, 1, 1], 0.3),
    ...kind,
  }
}
