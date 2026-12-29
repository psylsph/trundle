// The line ridden: the road with its corners rounded, as a bike takes them.
// The ride itself runs along the middle of each road and turns on the spot
// where two meet.
import type { Frame } from '../types'
import { clamp, lerp } from './util'

type Place = [number, number]

/** The road is averaged this far either way. A right angle is cut by 2 m. */
const REACH = 8
/** Further than this between two frames is a skip and not riding. */
const JUMP = 40
const apart = (a: Place, b: Place) => Math.hypot(b[0] - a[0], b[1] - a[1])

/** How far ahead the eyes are aimed, metres. The view swings round about half
 * a second late, so the faster, the sooner. */
export const aim = (speed: number) => clamp(4 + 1.1 * speed, 4, 16)

export class Line {
  /** Where the rider has just been, oldest first. */
  private behind: Place[] = []
  private last: Frame | null = null
  private now = { e: 0, n: 0, heading: 0 }

  /** Where the rider is on that line, and the way to look. */
  at(frame: Frame): { e: number; n: number; heading: number } {
    if (frame === this.last) return this.now
    this.last = frame
    const { position, heading, speed } = frame.snap
    this.remember(position)
    const way = [...this.behind, ...(frame.road.length ? frame.road : [position])]
    // Metres from the rider to each point, those behind being less than none.
    const far = [0]
    for (let i = 1; i < way.length; i++) far.push(far[i - 1] + apart(way[i - 1], way[i]))
    const here = far[this.behind.length]
    const straight: Place = [Math.cos(heading), Math.sin(heading)]
    const point = (d: number): Place => {
      const at = here + d
      const end = far.length - 1
      // Straight on from either end, for want of anything better.
      if (at <= 0 || at >= far[end]) {
        const [i, over] = at <= 0 ? [0, at] : [end, at - far[end]]
        const [x, y] = direction(way, i ? end - 1 : 0) ?? straight
        return [way[i][0] + x * over, way[i][1] + y * over]
      }
      const i = far.findIndex((f) => f > at)
      const t = (at - far[i - 1]) / (far[i] - far[i - 1])
      return [lerp(way[i - 1][0], way[i][0], t), lerp(way[i - 1][1], way[i][1], t)]
    }
    const smooth = (d: number): Place => {
      let [e, n, total] = [0, 0, 0]
      for (let k = 1 - REACH; k < REACH; k++) {
        const [w, p] = [REACH - Math.abs(k), point(d + k)]
        e += p[0] * w
        n += p[1] * w
        total += w
      }
      return [e / total, n / total]
    }
    const [from, reach] = [smooth(0), aim(speed)]
    const to = smooth(reach)
    // Turning round in the road, the two are nearly the same place.
    const round = apart(from, to) < reach * 0.4
    this.now = {
      e: from[0],
      n: from[1],
      heading: round ? heading : Math.atan2(to[1] - from[1], to[0] - from[0]),
    }
    return this.now
  }

  private remember(position: Place) {
    const last = this.behind.at(-1)
    if (last && apart(last, position) > JUMP) this.behind = []
    else if (last && apart(last, position) < 0.2) return
    this.behind.push(position)
    let [i, far] = [this.behind.length - 1, 0]
    while (i > 0 && far < REACH) {
      far += apart(this.behind[i - 1], this.behind[i])
      i--
    }
    this.behind = this.behind.slice(i)
  }
}

/** Which way a line runs from point `i` to the next; null if no way at all. */
function direction(way: Place[], i: number): Place | null {
  if (i < 0 || i + 1 >= way.length) return null
  const l = apart(way[i], way[i + 1])
  return l < 0.01 ? null : [(way[i + 1][0] - way[i][0]) / l, (way[i + 1][1] - way[i][1]) / l]
}
