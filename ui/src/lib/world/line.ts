// The line ridden: the road with its corners rounded, as a bike takes them.
// The ride itself runs along the middle of each road and turns on the spot
// where two meet.
import { jersey, YOU } from '../company'
import type { Companion, Frame } from '../types'
import type { Seen } from './riders'
import { clamp, lerp, type Point } from './util'

/** The road is averaged this far either way. A right angle is cut by 2 m. */
const REACH = 8
/** The road behind is kept for this far: the camera in third person is there. */
const KEEP = REACH + 8
/** Further than this between two frames is a skip and not riding. */
const JUMP = 40
const apart = (a: Point, b: Point) => Math.hypot(b[0] - a[0], b[1] - a[1])

/** How far ahead the eyes are aimed, metres. The view swings round about half
 * a second late, so the faster, the sooner. */
export const aim = (speed: number) => clamp(4 + 1.1 * speed, 4, 16)

/** How far left of the middle each friend rides, clear of the rider's eyes. */
const LEFT_M = [0.2, 1.4, 0.5, 0.4, 1.4]
/** Nearer than this they have pulled out to pass. */
const PASSING_M = [2, 6]
const PASS_LEFT_M = 0.2
/** A group on a road goes two by two: in the rider's own line, or beside it. */
const FILE_M = [1.15, 0.1, 0.1, 1.15, 0.1]
/** Nearer than this, whoever is in that line moves out of it. */
const WHEEL_M = [2, 3.4]
/** Off road the rider has the middle, and a track is narrow: they keep this far
 * to one side of it, and move over to pass. */
const TRACK_M = 0.6
const TRACK_PASS_M = 0.95
/** Those further back than this are out of sight, or would fill the view of the
 * camera behind the bike. */
const BEHIND_M = -3.5
/** The road's own surface lies about this far above its height. */
const SURFACE_M = 0.07

export function leftOf(who: Companion, i: number, offRoad = false): number {
  if (who.ghost) return offRoad ? TRACK_PASS_M : PASS_LEFT_M
  const t = clamp((who.ahead_m - PASSING_M[0]) / (PASSING_M[1] - PASSING_M[0]), 0, 1)
  if (who.close && !offRoad) {
    const near = clamp((Math.abs(who.ahead_m) - WHEEL_M[0]) / (WHEEL_M[1] - WHEEL_M[0]), 0, 1)
    return lerp(0.1, FILE_M[i % FILE_M.length], near)
  }
  if (offRoad) return (i % 2 ? 1 : -1) * lerp(TRACK_PASS_M, TRACK_M, t)
  return lerp(PASS_LEFT_M, LEFT_M[i % LEFT_M.length], t)
}

export class Line {
  /** Where the rider has just been, oldest first. */
  private behind: Point[] = []
  private last: Frame | null = null
  /** That and the road ahead, and metres from the rider to each point. */
  private way: Point[] = []
  private far: number[] = []
  private now = { e: 0, n: 0, heading: 0 }
  private seen: Seen[] = []

  /** Where the rider is on that line, and the way to look. */
  at(frame: Frame): { e: number; n: number; heading: number } {
    this.take(frame)
    return this.now
  }

  /** Everyone else in sight. */
  company(frame: Frame): Seen[] {
    this.take(frame)
    return this.seen
  }

  private take(frame: Frame) {
    if (frame === this.last) return
    this.last = frame
    const { position, heading, speed, surface } = frame.snap
    const offRoad = surface !== 'paved'
    const road = frame.road.length ? frame.road : [[...position, 0]]
    this.remember(road[0], direction(road, 0))
    this.way = [...this.behind, ...road]
    const far = [0]
    for (let i = 1; i < this.way.length; i++)
      far.push(far[i - 1] + apart(this.way[i - 1], this.way[i]))
    const here = far[this.behind.length]
    this.far = far.map((f) => f - here)
    this.now = this.pose(0, aim(speed), heading)
    const end = this.far[this.far.length - 1]
    this.seen = frame.company.flatMap((who, i) => {
      const d = who.ahead_m
      if (d < BEHIND_M || d > end + 1) return []
      const as = { name: who.name, colour: jersey(who), ghost: who.ghost }
      return { ...as, ...this.wheels(d, leftOf(who, i, offRoad), heading) }
    })
  }

  /** The rider, `left` metres out from the middle, for others to see. */
  rider(frame: Frame, left: number): Seen {
    this.take(frame)
    const cadence = frame.tel.cadence_rpm
    return { ...YOU, ghost: false, cadence, ...this.wheels(0, left, frame.snap.heading) }
  }

  /** From `back` metres behind the bike to the bike, as it will be in `lead`
   * metres: which way that runs, and the road's height `back` behind it now
   * and `ahead` in front. */
  trail(back: number, lead: number, ahead: number) {
    const { heading } = this.last!.snap
    const [from, to] = [this.smooth(lead - back, heading), this.smooth(lead, heading)]
    return {
      heading: Math.atan2(to[1] - from[1], to[0] - from[0]),
      back: this.point(-back, heading)[2],
      ahead: this.point(ahead, heading)[2],
    }
  }

  /** A bike on the road `d` metres ahead and `left` of its middle. */
  private wheels(d: number, left: number, heading: number) {
    const { e, n, heading: way } = this.pose(d, 3, heading)
    return {
      e: e - Math.sin(way) * left,
      n: n + Math.cos(way) * left,
      up: this.point(d, heading)[2] + SURFACE_M,
      heading: way,
      pitch: Math.atan((this.point(d + 2, heading)[2] - this.point(d - 2, heading)[2]) / 4),
    }
  }

  /** The place `d` metres ahead, facing one `reach` beyond it. */
  private pose(d: number, reach: number, heading: number) {
    const [from, to] = [this.smooth(d, heading), this.smooth(d + reach, heading)]
    // Turning round in the road, the two are nearly the same place.
    const round = apart(from, to) < reach * 0.4
    return {
      e: from[0],
      n: from[1],
      heading: round ? heading : Math.atan2(to[1] - from[1], to[0] - from[0]),
    }
  }

  private smooth(d: number, heading: number): Point {
    let [e, n, total] = [0, 0, 0]
    for (let k = 1 - REACH; k < REACH; k++) {
      const [w, p] = [REACH - Math.abs(k), this.point(d + k, heading)]
      e += p[0] * w
      n += p[1] * w
      total += w
    }
    return [e / total, n / total]
  }

  private point(d: number, heading: number): Point {
    const { way, far } = this
    const end = far.length - 1
    // Straight on from either end, for want of anything better.
    if (d <= far[0] || d >= far[end]) {
      const [i, over] = d <= far[0] ? [0, d - far[0]] : [end, d - far[end]]
      const [x, y] = direction(way, i ? end - 1 : 0) ?? [Math.cos(heading), Math.sin(heading)]
      return [way[i][0] + x * over, way[i][1] + y * over, way[i][2]]
    }
    const i = far.findIndex((f) => f > d)
    const t = (d - far[i - 1]) / (far[i] - far[i - 1])
    return way[i].map((v, k) => lerp(way[i - 1][k], v, t))
  }

  /** `on`: the way the road now goes on from there. */
  private remember(position: Point, on: Point | null) {
    const came = direction(this.behind, this.behind.length - 2)
    // Turned round in the road: what was behind is now ahead.
    if (on && came && on[0] * came[0] + on[1] * came[1] < -0.9) this.behind = []
    const last = this.behind.at(-1)
    if (last && apart(last, position) > JUMP) this.behind = []
    else if (last && apart(last, position) < 0.2) return
    this.behind.push(position)
    let [i, far] = [this.behind.length - 1, 0]
    while (i > 0 && far < KEEP) {
      far += apart(this.behind[i - 1], this.behind[i])
      i--
    }
    this.behind = this.behind.slice(i)
  }
}

/** Which way a line runs from point `i` to the next; null if no way at all. */
function direction(way: Point[], i: number): Point | null {
  if (i < 0 || i + 1 >= way.length) return null
  const l = apart(way[i], way[i + 1])
  return l < 0.01 ? null : [(way[i + 1][0] - way[i][0]) / l, (way[i + 1][1] - way[i][1]) / l]
}
