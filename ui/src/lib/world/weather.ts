// What the weather is doing, as far as it can be seen and heard. The ride itself
// feels the same in all of it.

export type Weather = 'clear' | 'rain' | 'snow'

/** Each 0 to 1. */
export interface Air {
  /** How much of the sky one grey cloud covers. */
  cover: number
  /** How hard it rains. */
  rain: number
  /** How hard it snows, and how much lies. */
  snow: number
  /** How wet the roads are. */
  wet: number
}

export const AIR: Record<Weather, Air> = {
  clear: { cover: 0, rain: 0, snow: 0, wet: 0 },
  rain: { cover: 1, rain: 1, snow: 0, wet: 1 },
  snow: { cover: 1, rain: 0, snow: 1, wet: 0.55 },
}

/** How wet everything is, 0 to 1: for whatever lies out in it. */
export const WET = { value: 0 }
/** How hard it rains, for the rings in puddles. */
export const RAIN = { value: 0 }

/** Diffuse colour of wet things: darker. `most`: what is left of it. */
export const soak = (most: number) => `diffuseColor.rgb *= mix(1., ${most.toFixed(2)}, wet);`
