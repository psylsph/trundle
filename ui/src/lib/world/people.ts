// People out for a walk on the pavements that `parking.ts` found for them, some
// with a dog. Who they are and how fast they go comes from the place.
import { pace, type Clothes, type Figure, type Kind } from './figures'
import { clamp, hash, lerp, type Point } from './util'

/** One pavement: the points along it, in metres, and how far each is. */
export interface Walk {
  pts: Point[]
  far: number[]
}

/** The walks of a square, whose corner is at `ox`, `oy`. */
export function readWalks(list: Float32Array, ox: number, oy: number): Walk[] {
  const walks: Walk[] = []
  for (let i = 0; i < list.length; ) {
    const count = list[i++]
    const pts: Point[] = []
    for (let k = 0; k < count; k++, i += 3) pts.push([list[i] + ox, list[i + 1] + oy, list[i + 2]])
    const far = [0]
    for (let k = 1; k < count; k++) far.push(far[k - 1] + Math.hypot(pts[k][0] - pts[k - 1][0], pts[k][1] - pts[k - 1][1]))
    walks.push({ pts, far })
  }
  return walks
}

const FLESH: Point[] = [[0.62, 0.36, 0.24], [0.55, 0.3, 0.19], [0.66, 0.41, 0.29], [0.24, 0.12, 0.07], [0.1, 0.05, 0.03]]
const HAIR: Point[] = [[0.035, 0.02, 0.012], [0.012, 0.01, 0.009], [0.13, 0.07, 0.03], [0.36, 0.24, 0.1], [0.4, 0.4, 0.4]]
const TROUSERS: Point[] = [[0.03, 0.05, 0.11], [0.02, 0.022, 0.028], [0.2, 0.15, 0.09], [0.07, 0.08, 0.09], [0.05, 0.09, 0.19]]
/** For warm days, and for cold ones. */
const LIGHT: Point[] = [[0.7, 0.7, 0.68], [0.5, 0.06, 0.05], [0.1, 0.27, 0.5], [0.62, 0.42, 0.07], [0.12, 0.33, 0.2], [0.6, 0.27, 0.32]]
const DARK: Point[] = [[0.025, 0.035, 0.07], [0.03, 0.03, 0.032], [0.09, 0.02, 0.025], [0.05, 0.075, 0.04], [0.22, 0.15, 0.08], [0.33, 0.05, 0.04]]
const FUR: Point[] = [[0.5, 0.33, 0.14], [0.02, 0.018, 0.016], [0.6, 0.55, 0.46], [0.16, 0.08, 0.035]]

const of = <T>(list: T[], luck: number) => list[Math.min(list.length - 1, Math.floor(luck * list.length))]

export interface Walker {
  walk: Walk
  /** Metres along it at the start, and metres a second. */
  from: number
  speed: number
  kind: Kind
  size: number
  clothes: Clothes
  dog: Clothes | null
}

/** One to about every 60 m of pavement; `winter` runs from 0 to 1. */
export function walkersOn(walk: Walk, winter: number): Walker[] {
  const length = walk.far[walk.far.length - 1]
  const [x, y] = walk.pts[0]
  const count = Math.floor(length / 60 + hash(x * 3, y * 3, 100) * 0.9)
  return Array.from({ length: Math.min(3, count) }, (_, i) => {
    const luck = (salt: number) => hash(x * 3 + i * 11, y * 3, salt)
    const coat = of(luck(101) < winter ? DARK : LIGHT, luck(102))
    const fur = of(FUR, luck(107))
    return {
      walk,
      from: luck(103) * 2 * length,
      speed: 1.15 + 0.4 * luck(104),
      kind: luck(105) < 0.5 ? 'man' : 'woman',
      size: 0.92 + 0.12 * luck(106),
      clothes: [coat, of(TROUSERS, luck(108)), of(FLESH, luck(109) ** 1.6), of(HAIR, luck(110))],
      dog: luck(111) < 0.25 ? [fur, fur, fur, fur.map((v) => v * 0.7)] : null,
    }
  })
}

/** Seconds to turn round at the end of the pavement. */
const TURN_S = 1.4

/** Where one is `t` seconds in: up the pavement and back, over and over. */
export function whereAt({ walk: { pts, far }, from, speed }: Walker, t: number) {
  const length = far[far.length - 1]
  const lap = length / speed + TURN_S
  const time = (from / speed + t) % (2 * lap)
  const [back, into] = [time >= lap, time % lap]
  const gone = Math.min(length, into * speed)
  const d = back ? length - gone : gone
  let i = 1
  while (i < far.length - 1 && far[i] < d) i++
  const s = clamp((d - far[i - 1]) / (far[i] - far[i - 1] || 1), 0, 1)
  const [a, b] = [pts[i - 1], pts[i]]
  const [e, n, up] = [0, 1, 2].map((k) => lerp(a[k], b[k], s))
  const round = clamp((into * speed - length) / (speed * TURN_S), 0, 1)
  const heading = Math.atan2(b[1] - a[1], b[0] - a[0]) + (back ? Math.PI : 0) + round * Math.PI
  return { e, n, up, heading, walking: round === 0, gone }
}

/** Nobody further off than this is drawn, nor more than this many. */
const REACH = 130
const MOST = 40

export function draw(
  walkers: Iterable<Walker>,
  t: number,
  eye: { e: number; n: number },
  spot: (e: number, n: number) => [number, number],
  /** The share of them who are out. */
  out: number,
): Record<'man' | 'woman' | 'dog', Figure[]> {
  const all: Record<'man' | 'woman' | 'dog', Figure[]> = { man: [], woman: [], dog: [] }
  let count = 0
  for (const w of walkers) {
    const [x0, y0] = w.walk.pts[0]
    if (Math.hypot(x0 - eye.e, y0 - eye.n) > REACH + w.walk.far[w.walk.far.length - 1]) continue
    if (hash(w.from * 90, w.speed * 9000, 112) > out) continue
    const at = whereAt(w, t)
    if (Math.hypot(at.e - eye.e, at.n - eye.n) > REACH || ++count > MOST) continue
    const [x, z] = spot(at.e, at.n)
    const step = at.walking ? at.gone * pace(w.kind as 'man') : 0
    const figure = { x, y: at.up, z, turn: at.heading, pitch: 0, step, size: w.size, clothes: w.clothes }
    all[w.kind as 'man' | 'woman'].push(figure)
    if (!w.dog) continue
    // In front, a little to one side.
    const [de, dn] = [Math.cos(at.heading) * 0.95 - Math.sin(at.heading) * 0.16, Math.sin(at.heading) * 0.95 + Math.cos(at.heading) * 0.16]
    all.dog.push({ ...figure, x: x + de, z: z - dn, step: at.walking ? at.gone * pace('dog') : 0, size: 0.8 + (w.size - 0.92) * 3, clothes: w.dog })
  }
  return all
}
