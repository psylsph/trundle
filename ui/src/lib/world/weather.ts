// What the weather is doing, as far as it can be seen and heard. The ride itself
// feels the same in all of it.
import { clamp, hash, lerp, smooth } from './util'

/** Each 0 to 1. */
export interface Air {
  /** How much of the sky one grey cloud covers. */
  cover: number
  /** How hard it rains. */
  rain: number
  /** How hard it snows, and how much lies. */
  snow: number
  /** How thick the mist is. */
  mist: number
  /** How wet the roads are. */
  wet: number
}

const DRY: Air = { cover: 0, rain: 0, snow: 0, mist: 0, wet: 0 }
export const AIR = {
  clear: DRY,
  // Thin enough for a weak sun and soft shadows.
  cloudy: { ...DRY, cover: 0.82 },
  mist: { ...DRY, cover: 0.92, mist: 1, wet: 0.3 },
  rain: { ...DRY, cover: 1, rain: 1, wet: 1 },
  snow: { ...DRY, cover: 1, snow: 1, wet: 0.55 },
} satisfies Record<string, Air>

type Spell = keyof typeof AIR
/** `changeable`: cloud, then sun or a shower, then cloud again. */
export type Weather = Spell | 'changeable'

/** Seconds: a spell of cloud, one of sun or rain, how long one takes to turn
 * into the next, and how long a road takes to dry. */
const CLOUD_S = 120
const OTHER_S = 240
const TURN_S = 75
const DRYING_S = 240
const STEP_S = 15

/** One spell of sun and one of rain in every four, in either order, with cloud
 * between. */
function spell(i: number): Spell {
  if (i % 2 === 0) return 'cloudy'
  const sunFirst = hash(Math.floor(i / 4), 0, 170) < 0.5
  return (i % 4 === 1) === sunFirst ? 'clear' : 'rain'
}

function changing(seconds: number): { from: Air; to: Air; share: number } {
  const both = CLOUD_S + OTHER_S
  const [pair, into] = [Math.floor(seconds / both), seconds % both]
  const second = into >= CLOUD_S
  const i = pair * 2 + (second ? 1 : 0)
  return { from: AIR[spell(Math.max(0, i - 1))], to: AIR[spell(i)], share: smooth(0, TURN_S, second ? into - CLOUD_S : into) }
}

/** What it is like `seconds` after some moment long ago. */
export function airAt(weather: Weather, seconds: number): Air {
  if (weather !== 'changeable') return AIR[weather]
  const { from, to, share } = changing(seconds)
  const now = { ...DRY }
  for (const k of Object.keys(now) as (keyof Air)[]) now[k] = lerp(from[k], to[k], share)
  // Roads stay wet for a while.
  for (let ago = 0; ago < DRYING_S && ago <= seconds; ago += STEP_S) {
    const then = changing(seconds - ago)
    now.wet = Math.max(now.wet, lerp(then.from.rain, then.to.rain, then.share) * (1 - ago / DRYING_S))
  }
  return now
}

/** One sky for all there is to see and hear, and another each time the app starts. */
const START_S = Math.random() * 100_000
export const airNow = (weather: Weather): Air => airAt(weather, START_S + performance.now() / 1000)

/** How wet everything is, 0 to 1: for whatever lies out in it. */
export const WET = { value: 0 }
/** How hard it rains, for the rings in puddles. */
export const RAIN = { value: 0 }
/** How much of the puddles there is. They outlast the rain. */
export const PUDDLES = { value: 0 }
export const puddles = ({ wet, snow }: Air) => clamp((wet - 0.35) / 0.4, 0, 1) * (1 - snow)

/** Diffuse colour of wet things: darker. `most`: what is left of it. */
export const soak = (most: number) => `diffuseColor.rgb *= mix(1., ${most.toFixed(2)}, wet);`
