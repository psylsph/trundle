// Whoever else is out on the road: other cyclists, and people on horseback. One
// at a time, met coming the other way or caught up with. They are only there to
// be seen: nothing about the ride depends on them.
import type { Frame } from '../types'
import { pace, type Clothes, type Figure } from './figures'
import { Path, roadOf } from './line'
import type { Seen } from './riders'
import { clamp, lerp, smooth, type Point } from './util'

/** Seconds of riding between one and the next. */
const GAP_S = [25, 80]
/** The first is met sooner. */
const FIRST_S = 15
/** Let go once this far behind, or this far ahead and out of sight, metres. */
const GONE_M = -40
const LOST_M = 230
/** Further than this between two frames is a skip and not riding. */
const JUMP = 40
/** Where they ride: how far left of the middle, as the rider sees it, and how
 * far left the rider moves for them. On a track there is less room. */
const PLACES = {
  road: { with: [1.15, -1.9], against: [-1.25, 0] },
  track: { with: [0.75, -0.75], against: [-0.75, 0.6] },
}
/** Horses keep further over, and are given more room. */
const WIDE = 0.25
/** Seconds to put right most of an error in how far off they are. */
const TRUE_S = 0.3
/** Moving over starts this far from them, and is done by here. */
const BESIDE_M = [15, 5]

/** How far ahead another cyclist is, metres, when they wave and when the rider
 * waves back: from the first to the second. Met, and then caught up with. */
const HELLO = {
  against: { theirs: [55, 0], ours: [42, 4] },
  with: { theirs: [8, -4], ours: [6, -1] },
}

const SHIRTS = ['#c8202c', '#f0f2f2', '#1c2f6b', '#e9c412', '#5a2d82', '#20252a', '#ef7d1a', '#2f8f4e']
const HORSES: [Point, Point][] = [
  [[0.17, 0.065, 0.026], [0.012, 0.01, 0.009]],
  [[0.27, 0.1, 0.035], [0.25, 0.1, 0.04]],
  [[0.5, 0.49, 0.47], [0.36, 0.35, 0.34]],
  [[0.03, 0.022, 0.018], [0.012, 0.01, 0.009]],
]
/** Which part of a point on the road says so (`roadOf`). */
const ONE_WAY = 5
const FLESH: Point = [0.62, 0.36, 0.24]

interface Stranger {
  name: string
  horse: Clothes | null
  colour: string
  /** Coming the other way. */
  against: boolean
  speed: number
  /** Where they are on their road, metres ahead of where the rider met it. */
  at: number
  path: Path
  went: number
}

export class Traffic {
  private who: Stranger | null = null
  private wait = FIRST_S
  private count = 0
  private last: Frame | null = null
  /** Where the rider has just been, oldest first. */
  private behind: Point[] = []
  /** How far ahead of the rider they are. */
  private ahead = 0
  /** How far the rider is along their road, and seconds since a frame said so.
   * Only 20 frames a second do: in between, and smoothly, it is worked out. */
  private mine = 0
  private since = 0

  constructor(private luck: () => number = Math.random) {}

  /** Move everyone on by `dt` seconds of the ride. `homes`: people live here,
   * where there are no horses. */
  move(frame: Frame, dt: number, homes: boolean) {
    this.since += dt
    if (frame !== this.last) this.take(frame)
    if (!this.who) {
      this.wait -= dt
      if (this.wait <= 0) this.meet(frame, homes)
      return
    }
    const { who } = this
    who.at += who.speed * dt * (who.against ? -1 : 1)
    who.went += who.speed * dt
    const { speed } = frame.snap
    const mine = this.along(who.path, frame.road[0]) + speed * Math.min(this.since, 0.1)
    this.mine += speed * dt
    const off = mine - this.mine
    this.mine += Math.abs(off) > 5 ? off : off * (1 - Math.exp(-dt / TRUE_S))
    this.ahead = who.at - this.mine
    const over = who.at > who.path.end - 1 || who.at < who.path.start + 1
    if (over || this.ahead < GONE_M || this.ahead > LOST_M) this.leave()
  }

  private leave() {
    this.who = null
    this.wait = lerp(GAP_S[0], GAP_S[1], this.luck())
  }

  private take(frame: Frame) {
    this.last = frame
    this.since = 0
    const road = roadOf(frame)
    const here = road[0]
    if (!here) return
    const was = this.behind.at(-1)
    const moved = was ? Math.hypot(here[0] - was[0], here[1] - was[1]) : Infinity
    if (moved > JUMP) {
      this.behind = [here]
      if (this.who) this.leave()
      return
    }
    if (moved >= 2) this.behind = [...this.behind.slice(-40), here]
    const { who } = this
    if (!who) return
    // Their road goes on as the rider's does, for as long as it is the same one.
    const end = who.path.pts[who.path.pts.length - 1]
    const k = road.findIndex((p) => Math.hypot(p[0] - end[0], p[1] - end[1]) < 6)
    if (k < 0 || k > road.length - 3) return
    const on = road.slice(k + 1).filter((p) => Math.hypot(p[0] - end[0], p[1] - end[1]) > 6)
    if (on.length) {
      const { pts, start } = who.path
      const longer = new Path([...pts, ...on], 0, frame.snap.heading)
      who.path = shifted(longer, start)
    }
  }

  private meet(frame: Frame, homes: boolean) {
    const { snap } = frame
    const road = roadOf(frame)
    // Not in the middle of anything, nor where the road is about to end.
    this.wait = 5
    if (road.length < 3 || snap.junction?.dead_end || snap.speed < 1) return
    const past = this.behind.filter((p) => Math.hypot(p[0] - road[0][0], p[1] - road[0][1]) > 1)
    const path = new Path([...past, ...road], past.length, snap.heading)
    if (path.end < 120) return
    const { luck } = this
    // Nobody comes the wrong way down a dual carriageway or round a roundabout,
    // whether still to come or just left behind; nor are those for horses.
    const single = path.pts.some((p) => p[ONE_WAY])
    const horse = !homes && luck() < 0.4 && !single
    const against = luck() < 0.6 && !single
    // Someone going the same way is only met if they are slower.
    const speed = horse ? 1.9 : against ? 5 + 3 * luck() : Math.min(5.5, snap.speed * 0.7)
    const pick = <T>(all: T[]): T => all[Math.min(all.length - 1, Math.floor(luck() * all.length))]
    const [coat, mane] = pick(HORSES)
    this.count++
    this.who = {
      name: `Stranger ${this.count}`,
      horse: horse ? [coat, coat, FLESH, mane] : null,
      colour: pick(SHIRTS),
      against,
      speed,
      at: Math.min(path.end - 8, against ? 195 : 130),
      path,
      went: 0,
    }
    this.ahead = this.who.at
    this.mine = 0
  }

  /** How far along a path the rider is: the nearest place on it. */
  private along({ pts, far }: Path, here: Point): number {
    let [best, least] = [0, Infinity]
    for (let i = 1; i < pts.length; i++) {
      const [a, b] = [pts[i - 1], pts[i]]
      const [dx, dy] = [b[0] - a[0], b[1] - a[1]]
      const t = clamp(((here[0] - a[0]) * dx + (here[1] - a[1]) * dy) / (dx * dx + dy * dy || 1), 0, 1)
      const d = Math.hypot(here[0] - a[0] - dx * t, here[1] - a[1] - dy * t)
      if (d < least) [least, best] = [d, lerp(far[i - 1], far[i], t)]
    }
    return best
  }

  /** How far left whoever is `d` metres ahead of the rider moves to pass. */
  aside = (d: number): number => {
    if (!this.who || !this.last) return 0
    const near = 1 - smooth(BESIDE_M[1], BESIDE_M[0], Math.abs(this.ahead - d))
    return near * this.place()[1]
  }

  private place(): [number, number] {
    const { who, last } = this
    const places = PLACES[last!.snap.surface === 'paved' ? 'road' : 'track']
    const [left, shift] = places[who!.against ? 'against' : 'with']
    if (!who!.horse) return [left, shift]
    return [left + Math.sign(left) * WIDE, shift + Math.sign(shift) * WIDE]
  }

  private wheels() {
    const { who } = this
    if (!who) return null
    const at = who.path.wheels(who.at, this.place()[0])
    return who.against ? { ...at, heading: at.heading + Math.PI, pitch: -at.pitch } : at
  }

  /** Which hand is up, theirs or the rider's: 1 the right, -1 the left. */
  private hand(whose: 'theirs' | 'ours'): number {
    const { who, ahead } = this
    if (!who || who.horse) return 0
    const [from, to] = HELLO[who.against ? 'against' : 'with'][whose]
    if (ahead > from || ahead < to) return 0
    // Whichever is nearer the other: those caught up with are on the left.
    return whose === 'ours' && !who.against ? -1 : 1
  }

  /** The rider's own wave to whoever goes by. */
  get wave(): number {
    return this.hand('ours')
  }

  /** The cyclist, if that is who is about. */
  cyclists(): Seen[] {
    const at = this.who?.horse ? null : this.wheels()
    return at ? [{ name: this.who!.name, colour: this.who!.colour, ghost: false, wave: this.hand('theirs'), ...at }] : []
  }

  horses(spot: (e: number, n: number) => [number, number]): Figure[] {
    const clothes = this.who?.horse
    const at = clothes ? this.wheels() : null
    if (!at) return []
    const [x, z] = spot(at.e, at.n)
    const { heading: turn, pitch } = at
    return [{ x, y: at.up, z, turn, pitch, step: this.who!.went * pace('horse'), size: 1, clothes: clothes! }]
  }
}

/** The same path measured from elsewhere: its first point is at `start`. */
function shifted(path: Path, start: number): Path {
  path.far.forEach((f, i) => (path.far[i] = f + start))
  return path
}
