// How wide each kind of road is drawn, and how high: bigger roads lie on top
// where they meet.
import { clamp } from './util'

/** What it takes to tell; a bigger thing with these will do. */
export interface Ranked {
  id: number
  cls: string | null
}

const HALF: Record<string, number> = {
  motorway: 5.5,
  trunk: 4,
  primary: 3.8,
  secondary: 3.3,
  tertiary: 2.9,
  unclassified: 2.3,
  residential: 2.7,
  service: 1.8,
  track: 1.5,
  bridleway: 1.2,
}
const RANK: Record<string, number> = {
  service: 1,
  residential: 2,
  living_street: 2,
  unclassified: 3,
  tertiary: 4,
  secondary: 5,
  primary: 6,
  trunk: 7,
  motorway: 8,
}
/** The sides of a road are this much lower than its middle. */
export const CAMBER = 0.05

export const classOf = (cls: string | null) => (cls ?? 'unclassified').replace(/_link$/, '')
export const isKnown = ({ cls }: Pick<Ranked, 'cls'>) => classOf(cls) in HALF
export const halfOf = ({ cls }: Pick<Ranked, 'cls'>) => HALF[classOf(cls)] ?? 1.2
export const rankOf = ({ cls }: Pick<Ranked, 'cls'>) => RANK[classOf(cls)] ?? 0
/** How far a road lies above its own height, so that crossing ones never tie. */
export const liftOf = (road: Ranked) => 0.02 + rankOf(road) * 0.014 + (road.id % 5) * 0.0015

/** The same `aside` metres from the middle of a road `half` as wide. */
export const surfaceAt = (lift: number, half: number, aside: number) =>
  lift - CAMBER * clamp(Math.abs(aside) / half, 0, 1)
