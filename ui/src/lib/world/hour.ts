// The light at different times of day. Colours are linear.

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
  /** How lit up windows and street lamps are, 0 to 1. */
  lamps: number
}

export const LIGHTS: Record<Hour, Light> = {
  morning: {
    azimuth: 105, elevation: 17,
    sun: [1, 0.8, 0.56], power: 3.9,
    zenith: [0.13, 0.3, 0.64], rim: [0.76, 0.77, 0.78],
    sky: [0.72, 0.8, 0.98], soil: [0.34, 0.3, 0.2], ambient: 2.1,
    haze: 0.00034, exposure: 1.2, lamps: 0,
  },
  day: {
    azimuth: 235, elevation: 34,
    sun: [1, 0.9, 0.74], power: 4.2,
    zenith: [0.1, 0.27, 0.68], rim: [0.66, 0.76, 0.86],
    sky: [0.76, 0.82, 0.96], soil: [0.36, 0.32, 0.2], ambient: 2.5,
    haze: 0.00016, exposure: 1.25, lamps: 0,
  },
  evening: {
    azimuth: 282, elevation: 11,
    sun: [1, 0.6, 0.3], power: 4,
    zenith: [0.11, 0.21, 0.48], rim: [0.86, 0.6, 0.42],
    sky: [0.68, 0.68, 0.9], soil: [0.36, 0.27, 0.17], ambient: 1.7,
    haze: 0.0002, exposure: 1.25, lamps: 0.25,
  },
  dusk: {
    // The last of the light, from where the sun went down.
    azimuth: 305, elevation: 14,
    sun: [0.9, 0.5, 0.42], power: 0.28,
    zenith: [0.018, 0.038, 0.11], rim: [0.2, 0.15, 0.19],
    sky: [0.45, 0.55, 1], soil: [0.2, 0.18, 0.2], ambient: 0.62,
    haze: 0.00022, exposure: 1.5, lamps: 1,
  },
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
