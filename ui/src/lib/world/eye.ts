// Where the rider's eyes are, and how much detail this computer can manage.
import type { View } from '../camera'
import type { Frame } from '../types'
import type { Line } from './line'
import type { Eye, Level } from './world'

/** Height of a rider's eyes above the road, and how far left of its middle they
 * are on tarmac. Off road there is no side to keep to. */
export const EYE_M = 1.62
const LEFT_M = 1.15
/** Seconds it takes to cross from one to the other, or most of the way. */
const DRIFT_S = 1.2
/** The eyes rest on the road this far ahead. */
const LOOK_M = 16

/** Height of the road `d` metres ahead, from the profile in each frame. */
export function heightAhead(ahead: [number, number][], d: number): number {
  const i = ahead.findIndex((p) => p[0] >= d)
  if (i < 0) return ahead.at(-1)?.[1] ?? 0
  if (i === 0) return ahead[0][1]
  const [a, b] = [ahead[i - 1], ahead[i]]
  return a[1] + ((b[1] - a[1]) * (d - a[0])) / (b[0] - a[0] || 1)
}

/** The camera behind the bike in third person: how far back, how far above the
 * road there, and how far down it looks (radians), which keeps the bike clear of
 * the junction sign. High enough to see over
 * hedges on the inside of a bend. */
const BACK_M = 5.5
const CHASE_UP_M = 2.5
const DOWN = 0.2
/** The camera swings round about this late, so it is told of bends as early. */
const SWING_S = 0.5

/** The bike, and which way the camera behind it looks. The camera keeps to the
 * road just ridden: straight back from the bike is off it on a bend. */
export function chaseOf(frame: Frame, line: Line): Eye {
  const { e, n } = line.at(frame)
  const lead = Math.min(8, frame.snap.speed * SWING_S)
  const { heading, back, ahead } = line.trail(BACK_M, lead, LOOK_M)
  return { e, n, heading, up: back, pitch: Math.atan((ahead - back) / (LOOK_M + BACK_M)) - DOWN }
}

/** The smoothed view as a camera behind a bike `left` metres out. */
export function fromChase(v: View, left: number): Eye {
  const bike = fromView(v, left)
  return {
    ...bike,
    e: bike.e - Math.cos(bike.heading) * BACK_M,
    n: bike.n - Math.sin(bike.heading) * BACK_M,
    up: v.ground + CHASE_UP_M,
  }
}

export function eyeOf(frame: Frame, line: Line): Eye {
  const at = line.at(frame)
  const here = heightAhead(frame.ahead, line.lead)
  return {
    ...at,
    up: here,
    pitch: Math.atan((heightAhead(frame.ahead, line.lead + LOOK_M) - here) / LOOK_M - 0.01),
  }
}

// `glide` smooths a map's view, in degrees; a metre is one part in these.
const EAST = 70_000
const NORTH = 111_320
const DEG = 180 / Math.PI

export function toView(eye: Eye): View {
  return {
    lon: eye.e / EAST,
    lat: eye.n / NORTH,
    bearing: (90 - eye.heading * DEG + 720) % 360,
    pitch: eye.pitch * DEG,
    zoom: 0,
    ground: eye.up,
  }
}

/** How far left to ride, `dt` seconds after riding `left` metres out. */
export function keepLeft(left: number | null, surface: Frame['snap']['surface'], dt: number): number {
  const wanted = surface === 'paved' ? LEFT_M : 0
  return left === null ? wanted : left + (wanted - left) * (1 - Math.exp(-dt / DRIFT_S))
}

/** The smoothed view as eyes `left` metres out from the middle of the road. */
export function fromView(v: View, left: number): Eye {
  const heading = (90 - v.bearing) / DEG
  return {
    e: v.lon * EAST - Math.sin(heading) * left,
    n: v.lat * NORTH + Math.cos(heading) * left,
    up: v.ground + EYE_M,
    heading,
    pitch: v.pitch / DEG,
  }
}

/** The rider seen through their own eyes: where the bike under them is. */
export const ownEyes = (eye: Eye) => ({ ...eye, up: eye.up - EYE_M, own: true })

/** Less detail when frames come too slowly to look smooth. */
export function nextLevel(level: Level, fps: number): Level {
  if (fps >= 33) return level
  return level === 'high' ? 'medium' : 'low'
}
