// Where the rider's eyes are, and how much detail this computer can manage.
import type { View } from '../camera'
import type { Frame } from '../types'
import type { Eye, Level } from './world'

/** Height of a rider's eyes above the road, and how far out from its middle. */
const EYE_M = 1.62
const LEFT_M = 1.15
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

export function eyeOf(frame: Frame): Eye {
  const [e, n] = frame.snap.position
  const here = heightAhead(frame.ahead, 0)
  return {
    e,
    n,
    up: here,
    heading: frame.snap.heading,
    pitch: Math.atan((heightAhead(frame.ahead, LOOK_M) - here) / LOOK_M - 0.01),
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

/** The smoothed view as eyes on the left of the road. */
export function fromView(v: View): Eye {
  const heading = (90 - v.bearing) / DEG
  return {
    e: v.lon * EAST - Math.sin(heading) * LEFT_M,
    n: v.lat * NORTH + Math.cos(heading) * LEFT_M,
    up: v.ground + EYE_M,
    heading,
    pitch: v.pitch / DEG,
  }
}

/** Less detail when frames come too slowly to look smooth. */
export function nextLevel(level: Level, fps: number): Level {
  if (fps >= 33) return level
  return level === 'high' ? 'medium' : 'low'
}
