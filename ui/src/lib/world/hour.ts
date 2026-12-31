// The light at different times of day. Colours are linear.

import { lerp } from './util'
import type { Look } from './season'
import type { Air } from './weather'

export type Hour = 'morning' | 'day' | 'evening' | 'dusk'
type Rgb = [number, number, number]

export interface Light {
  /** Where the sun is, degrees: clockwise from north, and up. */
  azimuth: number
  elevation: number
  sun: Rgb
  power: number
  zenith: Rgb
  rim: Rgb
  /** Light from the whole sky, and back up off the ground. */
  sky: Rgb
  soil: Rgb
  ambient: number
  haze: number
  exposure: number
  /** How dark the shadows of clouds are, 0 to 1. */
  clouds: number
  /** How lit up windows and street lamps are, 0 to 1. */
  lamps: number
  /** How much of the sky is one grey cloud, 0 to 1. */
  cover: number
  /** How thick the mist is, 0 to 1. */
  mist: number
  /** How few white clouds there are, 0 to 1. */
  fair: number
}

export const LIGHTS: Record<Hour, Light> = {
  morning: {
    azimuth: 105, elevation: 17,
    sun: [1, 0.78, 0.52], power: 5.2,
    zenith: [0.13, 0.3, 0.64], rim: [0.76, 0.77, 0.78],
    sky: [0.62, 0.76, 1], soil: [0.32, 0.28, 0.18], ambient: 1.15,
    haze: 0.0006, exposure: 1.1, clouds: 0.5, lamps: 0, cover: 0, mist: 0, fair: 0,
  },
  day: {
    azimuth: 235, elevation: 30,
    sun: [1, 0.88, 0.68], power: 5.8,
    zenith: [0.1, 0.27, 0.68], rim: [0.66, 0.76, 0.86],
    sky: [0.62, 0.76, 1], soil: [0.36, 0.31, 0.18], ambient: 1.25,
    haze: 0.0004, exposure: 1, clouds: 0.62, lamps: 0, cover: 0, mist: 0, fair: 0,
  },
  evening: {
    azimuth: 282, elevation: 11,
    sun: [1, 0.6, 0.3], power: 4.8,
    zenith: [0.11, 0.21, 0.48], rim: [0.86, 0.6, 0.42],
    sky: [0.6, 0.66, 1], soil: [0.34, 0.25, 0.15], ambient: 1.05,
    haze: 0.0004, exposure: 1.15, clouds: 0.4, lamps: 0.25, cover: 0, mist: 0, fair: 0,
  },
  dusk: {
    // The last of the light, from where the sun went down.
    azimuth: 305, elevation: 14,
    sun: [0.9, 0.5, 0.42], power: 0.28,
    zenith: [0.018, 0.038, 0.11], rim: [0.2, 0.15, 0.19],
    sky: [0.45, 0.55, 1], soil: [0.2, 0.18, 0.2], ambient: 0.62,
    haze: 0.00022, exposure: 1.5, clouds: 0, lamps: 1, cover: 0, mist: 0, fair: 0,
  },
}

/** The same light through cloud and rain: grey, from all over the sky, with
 * hardly a shadow, and not as far to see. */
function under(l: Light, { cover, rain, snow, mist }: Air): Light {
  if (!cover) return l
  const mix = (a: Rgb, b: Rgb) => a.map((v, i) => lerp(v, b[i], cover)) as Rgb
  const bright = (l.rim[0] + l.rim[1] + l.rim[2]) / 3
  const grey = (v: number): Rgb => [0.95 * v, v, 1.06 * v]
  // Rain clouds are the darkest; mist is as light overhead as it is all round.
  const over = 0.58 - 0.16 * rain + 0.02 * snow + 0.24 * mist
  const round = 0.8 - 0.14 * rain + 0.04 * snow + 0.06 * mist
  return {
    ...l,
    sun: mix(l.sun, [0.95, 0.98, 1]),
    power: l.power * lerp(1, 0.14, cover),
    zenith: mix(l.zenith, grey(bright * over)),
    rim: mix(l.rim, grey(bright * round)),
    sky: mix(l.sky, [0.8, 0.9, 1]),
    // Snow throws the light back up.
    soil: mix(l.soil, [lerp(0.24, 0.6, snow), lerp(0.24, 0.65, snow), lerp(0.21, 0.72, snow)]),
    ambient: l.ambient * lerp(1, 1.3, cover),
    haze: l.haze + 0.0004 * cover + 0.0015 * rain + 0.0024 * snow + 0.011 * mist,
    clouds: l.clouds * (1 - cover),
    cover,
    mist,
  }
}

/** The light of an hour at a time of year, in this weather. */
export type Year = Pick<Look, 'winter' | 'summer'>
export const lightOn = (hour: Hour, year: Year, air: Air): Light => under(dryOn(hour, year), air)

/** And with a clear sky: in winter the sun is low and weak, under a paler sky;
 * in summer it is high and strong, under a deeper one. */
function dryOn(hour: Hour, { winter, summer }: Year): Light {
  const l = LIGHTS[hour]
  if (hour === 'dusk') return l
  if (summer) {
    const to = (a: Rgb, b: Rgb, most: number) => a.map((v, i) => lerp(v, b[i], most * summer)) as Rgb
    // Early and late keep their gold.
    const noon = hour === 'day' ? 1 : 0.25
    return {
      ...l,
      elevation: l.elevation * lerp(1, hour === 'day' ? 1.65 : 1.2, summer),
      sun: to(l.sun, [1, 0.92, 0.74], noon),
      power: l.power * lerp(1, 1.32, summer),
      zenith: to(l.zenith, [0.035, 0.18, 0.68], 1),
      rim: to(l.rim, [0.42, 0.67, 0.96], noon),
      haze: l.haze * lerp(1, 0.75, summer),
      clouds: l.clouds * lerp(1, 0.55, summer),
      fair: summer,
    }
  }
  if (!winter) return l
  const to = (v: number, times: number) => v * lerp(1, times, winter)
  const mix = (a: Rgb, b: Rgb) => a.map((v, i) => lerp(v, b[i], winter * 0.6)) as Rgb
  return {
    ...l,
    elevation: to(l.elevation, 0.58),
    sun: mix(l.sun, [1, 0.87, 0.72]),
    power: to(l.power, 0.68),
    ambient: to(l.ambient, 0.92),
    zenith: mix(l.zenith, [0.24, 0.32, 0.44]),
    rim: mix(l.rim, [0.5, 0.54, 0.58]),
    haze: to(l.haze, 1.5),
  }
}

/** How high the sun is, degrees, and whether it is still climbing. */
export function sunAt(when: Date, lat: number, lon: number) {
  const rad = Math.PI / 180
  const days = when.getTime() / 86_400_000 - 10_957.5
  const g = (357.529 + 0.98560028 * days) * rad
  const l = (280.459 + 0.98564736 * days + 1.915 * Math.sin(g) + 0.02 * Math.sin(2 * g)) * rad
  const tilt = 23.439 * rad
  const up = Math.asin(Math.sin(tilt) * Math.sin(l))
  const across = Math.atan2(Math.cos(tilt) * Math.sin(l), Math.cos(l))
  const turn = (280.46062 + 360.98564737 * days + lon) * rad - across
  const height = Math.asin(
    Math.sin(lat * rad) * Math.sin(up) + Math.cos(lat * rad) * Math.cos(up) * Math.cos(turn),
  )
  return { elevation: height / rad, climbing: Math.sin(turn) < 0 }
}

/** The light that best fits the real sun. */
export function hourAt(when: Date, lat: number, lon: number): Hour {
  const { elevation, climbing } = sunAt(when, lat, lon)
  if (elevation > 12) return 'day'
  if (elevation < -2) return 'dusk'
  return climbing ? 'morning' : 'evening'
}
