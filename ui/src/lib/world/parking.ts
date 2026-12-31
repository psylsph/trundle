// Where cars are parked: along the streets, two wheels up on the pavement, and
// on the drives of houses (`gardens.ts`). No Three.js: the worker uses this.
import { placeAt } from './lamps'
import { hash, type Point } from './util'

/** Floats for each: x, y, height, turn, pitch, roll, kind, colour. */
export const CAR = 8
export type CarKind = 'hatch' | 'estate' | 'van'
const KINDS: [CarKind, number][] = [['hatch', 0.62], ['estate', 0.92], ['van', 1]]
export const CARS: CarKind[] = KINDS.map(([kind]) => kind)
/** Paint, linear, about as common here as on a British street. */
export const PAINTS: Point[] = [
  [0.17, 0.18, 0.19],
  [0.17, 0.18, 0.19],
  [0.02, 0.021, 0.024],
  [0.02, 0.021, 0.024],
  [0.38, 0.38, 0.37],
  [0.38, 0.38, 0.37],
  [0.23, 0.24, 0.25],
  [0.022, 0.075, 0.24],
  [0.03, 0.13, 0.33],
  [0.36, 0.02, 0.02],
  [0.2, 0.02, 0.03],
  [0.03, 0.09, 0.06],
  [0.33, 0.29, 0.22],
]

/** Narrower roads than this have no room for one, metres to each side. */
const ROOM = 2.7
/** The middle of a car from the edge of the road. */
const OUT = 0.4
const SLOT = 6.3
/** Clear of either end of a piece of road, and of the mouth of another. */
const END = 3.2
const MOUTH = 8
/** The kerb is this high, under wheels this far apart. */
const ROLL = Math.atan(0.13 / 1.5)

export interface Street {
  pts: Point[]
  half: number
  /** How far it lies above its own height. */
  lift: number
  /** On the left and right, as `pts` run. */
  pavement: [boolean, boolean]
}
interface Ground {
  corner: Point
  /** Whether a car may stand with its middle here. */
  wanted: (x: number, y: number) => boolean
  onRoad: (x: number, y: number) => boolean
  /** The mouth of a drive. */
  isDrive: (x: number, y: number) => boolean
}

/** What stands at a place: always the same car. */
export function carAt([ox, oy]: Point, x: number, y: number): [kind: number, colour: number] {
  const luck = (salt: number) => hash((x + ox) * 3, (y + oy) * 3, salt)
  const l = luck(91)
  return [KINDS.findIndex(([, to]) => l < to), Math.floor(luck(92) * PAINTS.length)]
}

export function parkAlong({ pts, half, lift, pavement }: Street, g: Ground): number[] {
  const cars: number[] = []
  if (half < ROOM || !pavement.some(Boolean)) return cars
  let length = 0
  for (let i = 1; i < pts.length; i++) length += Math.hypot(pts[i][0] - pts[i - 1][0], pts[i][1] - pts[i - 1][1])
  const count = Math.floor((length - 2 * END) / SLOT)
  const [ox, oy] = g.corner
  // Some streets are full of them, and most on one side.
  const luck = (salt: number) => hash(pts[0][0] + ox, pts[0][1] + oy, salt)
  const full = 0.07 + 0.31 * luck(93) ** 1.5
  const busy = luck(94) < 0.5 ? 0 : 1
  for (let i = 0; i < count; i++)
    for (const k of [0, 1]) {
      if (!pavement[k]) continue
      const here = placeAt(pts, END + (length - 2 * END) * ((i + 0.5) / count))
      if (!here) continue
      const { p, u } = here
      const side = k ? -1 : 1
      const at = (o: number, d = 0): [number, number] => [
        p[0] + u[0] * d - u[1] * side * o,
        p[1] + u[1] * d + u[0] * side * o,
      ]
      const [x, y] = at(half + OUT)
      if (hash((x + ox) * 3, (y + oy) * 3, 95) > (k === busy ? full : full * 0.35)) continue
      if (!g.wanted(x, y)) continue
      let clear = true
      for (let d = -MOUTH; clear && d <= MOUTH; d += 0.8)
        clear = !g.onRoad(...at(half + 1, d)) && !(Math.abs(d) < 3.6 && g.isDrive(...at(half + 2.3, d)))
      if (!clear) continue
      // Most were left facing the way they came: the kerb on their left.
      const along = hash((x + ox) * 3, (y + oy) * 3, 96) < 0.8 === side > 0
      const [a, b] = [placeAt(pts, Math.max(0, END + SLOT * i)), placeAt(pts, Math.min(length, END + SLOT * (i + 1)))]
      const run = a && b ? Math.hypot(b.p[0] - a.p[0], b.p[1] - a.p[1]) : 0
      const climb = run > 1 ? Math.atan((b!.p[2] - a!.p[2]) / run) : 0
      cars.push(
        ...[x, y, p[2] + lift + 0.06],
        Math.atan2(u[1], u[0]) + (along ? 0 : Math.PI),
        along ? climb : -climb,
        along === side > 0 ? ROLL : -ROLL,
        ...carAt(g.corner, x, y),
      )
    }
  return cars
}

/** How far from the edge of the road people walk: past the parked cars. */
const WALK = 1.48
/** Shorter pavements than this are not worth walking up and down. */
const SHORTEST = 25
const PACE = 2

/** The lines people walk along one road's pavements: for each its number of
 * points, then x, y and height of every one. */
export function walksAlong(
  { pts, half, lift, pavement }: Street,
  wanted: (x: number, y: number) => boolean,
  onRoad: (x: number, y: number) => boolean,
): number[] {
  const walks: number[] = []
  let length = 0
  for (let i = 1; i < pts.length; i++) length += Math.hypot(pts[i][0] - pts[i - 1][0], pts[i][1] - pts[i - 1][1])
  for (const k of [0, 1]) {
    if (!pavement[k]) continue
    let run: number[] = []
    const end = () => {
      if ((run.length / 3 - 1) * PACE >= SHORTEST) walks.push(run.length / 3, ...run)
      run = []
    }
    for (let far = 0.5; far < length; far += PACE) {
      const { p, u } = placeAt(pts, far)!
      const o = (k ? -1 : 1) * (half + WALK)
      const [x, y] = [p[0] - u[1] * o, p[1] + u[0] * o]
      if (wanted(x, y) && !onRoad(x, y)) run.push(x, y, p[2] + lift + 0.09)
      else end()
    }
    end()
  }
  return walks
}
