// What the time of year does to the scenery. The day comes from outside and is
// never read from the clock here: the same day always looks the same. No
// Three.js: the worker that paints the fields uses this as well.
import { clamp, hash, lerp, smooth, type Point } from './util'

export type Season = 'spring' | 'summer' | 'autumn' | 'winter'

/** A day in the middle of each, counted from 1 January. */
export const SEASONS: Record<Season, number> = { spring: 128, summer: 196, autumn: 298, winter: 15 }
const YEAR = 365

/** Days since the start of the year, by the calendar where the rider is. */
export function dayOf(when: Date): number {
  const [y, m, d] = [when.getFullYear(), when.getMonth(), when.getDate()]
  return Math.round((Date.UTC(y, m, d) - Date.UTC(y, 0, 1)) / 86_400_000)
}

/** Values on some days of the year, and evenly between them, round and round. */
function through(day: number, points: [number, ...number[]][]): number[] {
  const next = points.findIndex(([d]) => d > day)
  const b = points[Math.max(0, next)]
  const a = next < 0 ? points[points.length - 1] : (points[next - 1] ?? points[points.length - 1])
  const span = (b[0] - a[0] + YEAR) % YEAR || YEAR
  const t = ((day - a[0] + YEAR) % YEAR) / span
  return a.slice(1).map((v, i) => lerp(v, b[i + 1], t))
}

const mix = (a: Point, b: Point, t: number): Point => a.map((v, i) => lerp(v, b[i], t))

export type Leaf = 'oak' | 'ash' | 'thorn'
export interface Leaves {
  /** How many are out, 0 to 1. */
  amount: number
  /** How far they have turned, 0 to 1. */
  turned: number
  /** Hue, saturation and light. */
  hues: Point[]
}

/** Buds open, all out, first turning, all turned, first bare. */
const LIVES: Record<Leaf, { days: [number, number, number, number, number]; green: Point[]; gold: Point[] }> = {
  oak: {
    days: [100, 142, 268, 308, 338],
    green: [[80, 32, 28], [73, 30, 25], [87, 34, 32]],
    gold: [[36, 52, 34], [29, 52, 30], [46, 48, 37]],
  },
  ash: {
    days: [112, 150, 255, 290, 318],
    green: [[86, 30, 36], [79, 30, 32], [92, 27, 39]],
    gold: [[53, 56, 46], [48, 58, 42], [60, 44, 42]],
  },
  thorn: {
    days: [72, 108, 262, 305, 332],
    green: [[76, 34, 24], [83, 32, 28], [70, 32, 22]],
    gold: [[77, 32, 24], [60, 36, 27], [84, 31, 25]],
  },
}

function leavesOn(day: number, kind: Leaf): Leaves {
  const { days, green, gold } = LIVES[kind]
  const [bud, out, turning, turnedBy, bare] = days
  // They start to drop once half of them have turned.
  const amount = smooth(bud, out, day) * (1 - smooth((turning + turnedBy) / 2, bare, day))
  // Those still lying about in the new year are last autumn's.
  const turned = day < bud ? 1 : smooth(turning, turnedBy, day)
  // New leaves are paler and brighter, for about a month.
  const fresh = 1 - smooth(out, out + 40, day)
  const hues = green.map(([h, s, l], i) =>
    mix([h + 3 * fresh, s * (1 + 0.3 * fresh), l * (1 + 0.28 * fresh)], gold[i], turned),
  )
  return { amount, turned, hues }
}

export interface Look {
  leaves: Record<Leaf, Leaves>
  /** How much trees of a kind differ in colour, 0 to 1. */
  differ: number
  /** White flowers on hawthorn, 0 to 1. */
  may: number
  /** Added to the hue of grass, and what its saturation and light are times. */
  grass: Point
  /** How tall the grass by the road is, 1 in summer. */
  verge: number
  /** Cow parsley: in flower, gone to seed, or not up. */
  parsley: 'flower' | 'seed' | 'none'
  /** Flowers in the gardens, 1 in summer. */
  blooms: number
  /** Dead leaves on the floor of a wood, 0 to 1. */
  litter: number
  /** Leaves in the air, 1 in summer. */
  falling: number
  /** How wintry the light is, 0 to 1 (`hour.ts`). */
  winter: number
  /** And how summery. */
  summer: number
}

export function lookOf(day: number): Look {
  const leaves = { oak: leavesOn(day, 'oak'), ash: leavesOn(day, 'ash'), thorn: leavesOn(day, 'thorn') }
  const one = (points: [number, number][]) => through(day, points)[0]
  return {
    leaves,
    differ: leaves.oak.turned * leaves.oak.amount,
    may: smooth(112, 126, day) * (1 - smooth(140, 158, day)),
    grass: through(day, [
      [15, -7, 0.74, 0.87],
      [75, -2, 0.9, 0.95],
      [128, 7, 1.25, 1.02],
      [165, 3, 1.1, 1],
      [196, 0, 1, 1],
      [228, -9, 0.96, 1.08],
      [298, -1, 0.94, 0.95],
    ]),
    // Mown after the flowers have seeded.
    verge: one([[15, 0.5], [85, 0.55], [128, 0.95], [160, 1.15], [196, 1], [206, 0.98], [210, 0.5], [250, 0.7], [298, 0.65]]),
    parsley: day >= 112 && day < 208 ? 'flower' : day >= 208 && day < 325 ? 'seed' : 'none',
    blooms: one([[15, 0.02], [65, 0.1], [90, 0.4], [128, 0.75], [165, 1], [220, 1], [298, 0.35], [325, 0.03]]),
    litter: day < 200 ? 1 - smooth(85, 135, day) : smooth(285, 325, day),
    falling: one([[15, 0.1], [128, 0.3], [196, 1], [262, 1.3], [300, 3], [332, 1.6], [350, 0.2]]),
    // Neither at the same time as the other.
    summer: one([[120, 0], [152, 1], [228, 1], [255, 0]]),
    winter: one([[25, 1], [80, 0.35], [120, 0], [255, 0], [298, 0.3], [335, 1]]),
  }
}

/** The colour of grass at this time of year, from its summer one. */
export const sward = ({ grass: [turn, rich, light] }: Look, [h, s, l]: Point): Point => [h + turn, s * rich, l * light]

/** The tops of a wood from afar. */
export function canopy({ leaves: { oak } }: Look): Point {
  const [h, s, l] = oak.hues[0]
  return mix([34, 8, 22], [h - 1, s * 0.875, l * 0.607], oak.amount)
}
/** The floor of one. */
export const floor = ({ litter }: Look): Point => mix([70, 26, 20], [30, 20, 20], litter)

/** How a tree differs from others of its kind: red, green and blue, from its
 * brightness, 0.84 to 1.16. The far ones are coloured alike (`far-trees.ts`). */
export function shadeOf(v: number, differ: number): [number, number, number] {
  const w = ((v - 1) / 0.16) * differ
  return [v * (1 + 0.1 * w), v * (1 - 0.16 * w), v * (1 - 0.2 * w)]
}

// ---- Fields ----

/** Hue, saturation and light. */
const CROP = {
  plough: [28, 26, 33],
  shoots: [76, 28, 36],
  green: [84, 36, 32],
  gold: [44, 48, 55],
  stubble: [42, 40, 60],
  /** Stubble after months of rain. */
  weathered: [38, 24, 44],
  rape: [54, 72, 50],
  dry: [35, 28, 44],
} satisfies Record<string, Point>
export type Crop = keyof typeof CROP | 'pasture'

/** What each kind of field turns into, and on which day. */
const FIELDS: [number, Crop][][] = [
  // Wheat, then barley, both sown in autumn.
  [[0, 'shoots'], [95, 'green'], [184, 'gold'], [224, 'stubble'], [262, 'plough'], [308, 'shoots']],
  [[0, 'shoots'], [90, 'green'], [168, 'gold'], [200, 'stubble'], [244, 'plough'], [285, 'shoots']],
  // Barley sown in spring.
  [[0, 'weathered'], [40, 'plough'], [106, 'shoots'], [140, 'green'], [208, 'gold'], [240, 'stubble'], [318, 'weathered']],
  // Oilseed rape.
  [[0, 'shoots'], [60, 'green'], [106, 'rape'], [142, 'green'], [188, 'dry'], [212, 'stubble'], [236, 'plough'], [262, 'shoots']],
  [[0, 'pasture']],
  [[0, 'pasture']],
]
/** Farmers are this many days early or late. */
const SPREAD = 9

/** What a field is like today: `kind` and `luck` are 0 to 1, and its own. */
export function cropOn(day: number, kind: number, luck: number): Crop {
  const stages = FIELDS[Math.min(FIELDS.length - 1, Math.floor(kind * FIELDS.length))]
  const own = clamp(day + (luck - 0.5) * 2 * SPREAD, 0, YEAR)
  return stages.reduce((now, [from, crop]) => (own >= from ? crop : now), stages[0][1])
}
export const cropColour = (look: Look, crop: Crop): Point =>
  crop === 'pasture' ? sward(look, [68, 33, 39]) : CROP[crop]

// ---- Animals ----

export type Animal = 'sheep' | 'lamb' | 'friesian' | 'brown'
/** In the order the meshes are made (`animals.ts`). */
export const ANIMALS: Animal[] = ['sheep', 'lamb', 'friesian', 'brown']

/** What grazes a pasture today, if anything: cattle winter indoors. */
export function grazing(day: number, luck: number): 'sheep' | 'friesian' | 'brown' | null {
  if (luck < 0.5) return 'sheep'
  if (luck > 0.92 || day < 98 || day > 312) return null
  return luck < 0.7 ? 'friesian' : 'brown'
}
/** How big lambs are beside their mothers, or 0 when there are none. */
export const lambs = (day: number) => (day < 68 || day > 215 ? 0 : lerp(0.42, 0.8, (day - 68) / 147))

/** Pasture is shared out in patches this size, metres, each with a flock or none. */
export const FLOCK = 110
/** Where the flock in one patch of the world stands, if it has one: x and y in
 * the world, turn, and `mine` for a lamb beside the ewe before it. */
export function flock(i: number, j: number, cattle: boolean, lambing: boolean) {
  const out: { x: number; y: number; turn: number; mine: boolean }[] = []
  if (hash(i, j, 60) > 0.8) return out
  const middle = [i + 0.25 + 0.5 * hash(i, j, 61), j + 0.25 + 0.5 * hash(i, j, 68)].map((v) => v * FLOCK)
  const count = (cattle ? 4 : 6) + Math.floor(hash(i, j, 69) * (cattle ? 6 : 9))
  // Cattle most of all like to face the same way.
  const facing = hash(i, j, 70) * 6.28
  for (let k = 0; k < count; k++) {
    const luck = (salt: number) => hash(i * 31 + k, j * 17 - k, salt)
    const [far, way] = [4 + 22 * Math.sqrt(luck(62)), k * 2.4 + luck(63)]
    const [x, y] = [middle[0] + Math.cos(way) * far, middle[1] + Math.sin(way) * far]
    const turn = facing + (luck(64) - 0.5) * (cattle ? 3 : 5)
    out.push({ x, y, turn, mine: false })
    if (!lambing) continue
    for (let c = 0; c < Math.floor(luck(65) * 3); c++)
      out.push({
        x: x + Math.cos(turn + 1.4 + c * 2.6) * 1.1,
        y: y + Math.sin(turn + 1.4 + c * 2.6) * 1.1,
        turn: turn + (luck(66 + c) - 0.5) * 3,
        mine: true,
      })
  }
  return out
}
