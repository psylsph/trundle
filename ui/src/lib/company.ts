// The other riders on the road: friends, and the ghost of an earlier ride.
import type { LonLat } from './camera'
import { formatDuration } from './format'
import type { Companion } from './types'

export const FRIENDS = [
  { value: 'none', label: 'Nobody', paces: [] },
  { value: 'easy', label: 'Robin, Easy (120 W)', paces: ['easy'] },
  { value: 'steady', label: 'Alex, Steady (170 W)', paces: ['steady'] },
  { value: 'brisk', label: 'Jo, Brisk (220 W)', paces: ['brisk'] },
  { value: 'all', label: 'All Three', paces: ['easy', 'steady', 'brisk'] },
  ...[3, 4, 5].map((n) => ({
    value: `match${n}`,
    label: `Group of ${n}, Match My Pace`,
    paces: Array<string>(n).fill('match'),
  })),
]

export function pacesOf(value: string): string[] {
  return FRIENDS.find((f) => f.value === value)?.paces ?? []
}

/** Jersey colours, none of them the rider's magenta or the route's purple. */
const JERSEYS: Record<string, string> = {
  Robin: '#e4572e',
  Alex: '#1769c2',
  Jo: '#12803f',
  Sam: '#f2b705',
  Kit: '#0fa3a3',
}
/** The rider, as drawn in third person. */
export const YOU = { name: 'You', colour: '#c4127e' }
export const jersey = (c: Companion) => (c.ghost ? '#f4f7f8' : (JERSEYS[c.name] ?? '#1769c2'))

/** Where they are, in words: a race goes by time, company by distance. */
export function describeGap(c: Companion): string {
  if (c.lead_s !== null) {
    const s = Math.round(Math.abs(c.lead_s))
    if (s === 0) return c.finished ? 'A dead heat' : 'Level with you'
    return `You ${c.finished ? 'finished' : 'are'} ${formatDuration(s)} ${c.lead_s > 0 ? 'ahead' : 'behind'}`
  }
  const m = Math.round(Math.abs(c.ahead_m))
  if (m < 3) return 'Beside you'
  return `${m} m ${c.ahead_m > 0 ? 'ahead' : 'behind'}`
}

/** Shelter worth telling the rider of. */
const FELT = 0.05
/** What riding behind them saves, or null for next to nothing. */
export const describeShelter = (shelter: number) =>
  shelter < FELT ? null : `Drafting, ${Math.round(shelter * 100)}% Less Wind`

/** Friends ride a little to one side, so they do not hide the road. */
const ASIDE_M = [-1.3, 1.3, -2.2, -1.3, 1.3]
/** Rider and bike, metres tall, as seen from the saddle. */
const TALL_M = 1.75
const M_PER_DEG = 111_320
const rad = (deg: number) => (deg * Math.PI) / 180

/** Where to draw them: friend `i` moved over to their side of the road. */
export function place(c: Companion, i: number): LonLat {
  const [lon, lat] = c.position_wgs84
  if (c.ghost) return [lon, lat]
  const side = ASIDE_M[i % ASIDE_M.length]
  const right = rad(c.bearing_deg + 90)
  return [
    lon + (side * Math.sin(right)) / (M_PER_DEG * Math.cos(rad(lat))),
    lat + (side * Math.cos(right)) / M_PER_DEG,
  ]
}

/**
 * Height in pixels of someone at `them`, from the saddle at `eye` looking along
 * `bearing`; 0 when they are nearer than `nearest` metres, out of view or a speck.
 */
export function sizeFromSaddle(
  eye: LonLat,
  bearing: number,
  them: LonLat,
  viewportHeight: number,
  nearest = 2.5,
): number {
  const east = (them[0] - eye[0]) * M_PER_DEG * Math.cos(rad(eye[1]))
  const north = (them[1] - eye[1]) * M_PER_DEG
  const depth = east * Math.sin(rad(bearing)) + north * Math.cos(rad(bearing))
  const across = east * Math.cos(rad(bearing)) - north * Math.sin(rad(bearing))
  if (depth < nearest || Math.abs(across) > depth * 1.5) return 0
  // MapLibre's default field of view: the picture is 1.5 of its heights away.
  const px = (1.5 * viewportHeight * TALL_M) / depth
  return px < 4 ? 0 : px
}

/** A rider seen from behind, for the view from the saddle. */
export function riderFromBehind(colour: string): string {
  return `<svg viewBox="0 0 60 105" width="100%" height="100%">
    <rect x="27" y="62" width="6" height="42" rx="3" fill="#1b2226"/>
    <path d="M20 58 L17 84 L23 85 L28 62 Z M40 58 L43 80 L37 81 L32 62 Z" fill="#20303a"/>
    <path d="M17 85h7v5h-7z M36 81h7v5h-7z" fill="#f4f7f8"/>
    <path d="M15 32 L8 54 L14 56 L21 40 Z M45 32 L52 54 L46 56 L39 40 Z" fill="${colour}"/>
    <path d="M6 53h10v4H6z M44 53h10v4H44z" fill="#1b2226"/>
    <path d="M15 30 Q30 18 45 30 L41 60 Q30 67 19 60 Z" fill="${colour}" stroke="#14232b" stroke-opacity=".35"/>
    <path d="M22 44h16v3H22z" fill="#fff" fill-opacity=".85"/>
    <circle cx="30" cy="14" r="9" fill="#d9a47d"/>
    <path d="M19 13 Q19 2 30 2 Q41 2 41 13 Q30 9 19 13 Z" fill="#14232b"/>
  </svg>`
}

/** The same rider from above, for the maps. */
export function riderFromAbove(colour: string): string {
  return `<svg viewBox="-20 -20 40 40" width="34" height="34"><path d="M0 -15 L11 12 L0 6 L-11 12 Z" fill="${colour}" stroke="#14232b" stroke-width="2.5" stroke-linejoin="round"/></svg>`
}
