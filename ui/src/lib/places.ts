/** Where in the country a route is: drawn on a small map, and in words. */
import { compassName } from './format'

export type Point = [number, number]
/** Name, longitude, latitude and people, biggest first. */
export type Town = [string, number, number, number]

/** The coast, main roads and towns, kept with the app (README has the sources). */
export interface Britain {
  coast: Point[][]
  roads: Point[][]
  towns: Town[]
}

export const NO_MAP: Britain = { coast: [], roads: [], towns: [] }

export async function britain(): Promise<Britain> {
  return JSON.parse((await import('./britain.json?raw')).default)
}

const KM_PER_DEGREE = 111.2

/** East and north of `a` to `b`, in km. */
function offset(a: Point, b: Point): Point {
  const k = Math.cos((((a[1] + b[1]) / 2) * Math.PI) / 180)
  return [(b[0] - a[0]) * k * KM_PER_DEGREE, (b[1] - a[1]) * KM_PER_DEGREE]
}

export function kmApart(a: Point, b: Point): number {
  return Math.hypot(...offset(a, b))
}

/** A route this near home starts there, km. */
const AT_HOME_KM = 0.5
/** Towns further than this are not near, km. */
const NEAR_KM = 15

/** Where a place is: "Near Burley, 52 km South-West of Home". */
export function whereabouts(at: Point, home: Point | null, towns: Town[]): string {
  const said: string[] = []
  let near = NEAR_KM
  let town = ''
  for (const [name, lon, lat] of towns) {
    const km = Math.hypot(...offset(at, [lon, lat]))
    if (km < near) [near, town] = [km, name]
  }
  if (town) said.push(`Near ${town}`)
  if (home) {
    const [e, n] = offset(home, at)
    const km = Math.hypot(e, n)
    if (km < AT_HOME_KM) return 'Starts at Home'
    const bearing = (Math.atan2(e, n) * 180) / Math.PI
    said.push(`${km < 10 ? km.toFixed(1) : Math.round(km)} km ${compassName(bearing)} of Home`)
  }
  return said.join(', ')
}

export interface View {
  /** From `[lon, lat]` to pixels. */
  at: (p: Point) => Point
  /** Kilometres across. */
  km: number
}

/** A view `width` × `height` pixels with all the points in it, north up, and
 * at least `leastKm` across. */
export function fit(points: Point[], width: number, height: number, leastKm: number): View {
  const all = points.length ? points : ([[-1.5, 52.5]] as Point[])
  let [west, east, south, north] = [Infinity, -Infinity, Infinity, -Infinity]
  for (const [x, y] of all) {
    west = Math.min(west, x)
    east = Math.max(east, x)
    south = Math.min(south, y)
    north = Math.max(north, y)
  }
  const middle: Point = [(west + east) / 2, (south + north) / 2]
  const [w, h] = offset([west, south], [east, north])
  // Room round the edge, for names.
  const perKm = 0.8 * Math.min(width / Math.max(w, leastKm * 0.8), height / Math.max(h, 1))
  const k = Math.cos((middle[1] * Math.PI) / 180)
  return {
    at: ([x, y]) => [
      width / 2 + (x - middle[0]) * k * KM_PER_DEGREE * perKm,
      height / 2 - (y - middle[1]) * KM_PER_DEGREE * perKm,
    ],
    km: width / perKm,
  }
}

export interface Label {
  name: string
  x: number
  y: number
  /** The name goes to the left of its dot, for want of room. */
  left: boolean
}

const LETTER = 7
const LINE = 16

/** The biggest towns in view whose names do not run into each other. */
export function labels(towns: Town[], { at }: View, width: number, height: number, most = 24): Label[] {
  const placed: { box: number[]; label: Label }[] = []
  for (const [name, lon, lat] of towns) {
    if (placed.length >= most) break
    const [x, y] = at([lon, lat])
    if (x < 6 || x > width - 6 || y < LINE || y > height - LINE) continue
    const long = name.length * LETTER + 10
    const left = x + long > width
    const box = [left ? x - long : x - 4, y - LINE / 2, left ? x + 4 : x + long, y + LINE / 2]
    const clear = placed.every(
      ({ box: b }) => box[2] < b[0] || box[0] > b[2] || box[3] < b[1] || box[1] > b[3],
    )
    if (box[0] >= 0 && clear) placed.push({ box, label: { name, x, y, left } })
  }
  return placed.map((p) => p.label)
}

export function path(points: Point[], { at }: View): string {
  return points
    .map((p, i) => {
      const [x, y] = at(p)
      return `${i ? 'L' : 'M'}${x.toFixed(1)} ${y.toFixed(1)}`
    })
    .join('')
}
