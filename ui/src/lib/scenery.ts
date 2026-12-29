// Trees and hedges as simple extrusions, built only round the rider. Placement
// comes from a hash of the position, so a place looks the same every ride.
// OpenStreetMap hedges are not downloaded: these are decoration, lining roads
// wherever there is no building.
import type { LonLat } from './camera'

type Kind = 'hedge' | 'tree' | 'road' | 'shadow'

export interface Feature {
  type: 'Feature'
  // `height` is the drawing order for `road`, metres for the rest.
  properties: { kind: Kind; base: number; height: number; color: string }
  geometry: { type: 'Polygon'; coordinates: LonLat[][] }
}

export interface SourceFeature {
  properties: Record<string, unknown>
  geometry: { type: string; coordinates: unknown }
}

type XY = [number, number]
interface Road {
  a: XY
  b: XY
  half: number
  lined: boolean
  rough: boolean
}

export const RADIUS_M = 300
const MAX_TREES = 700
const MAX_HEDGES = 1600
const CELL = 50
/** Shadows fall north-east: the map's sun is in the south-west. */
const SHADE = 'rgba(15, 30, 45, 0.34)'
const cast = (points: XY[], metres: number): XY[] => points.map(([x, y]) => [x + metres, y + metres])
const M_PER_DEG = 111_320

/** Half the drawn road width in metres, by class. */
const HALF: Record<string, number> = {
  motorway: 5.5,
  trunk: 4,
  primary: 4,
  secondary: 3.5,
  tertiary: 3,
  track: 1.5,
  bridleway: 1.5,
  service: 1.8,
  footway: 1,
  cycleway: 1,
  path: 1,
  steps: 1,
}
const UNLINED = new Set(['motorway', 'service', 'footway', 'cycleway', 'path', 'steps'])

function hash(x: number, y: number, salt: number): number {
  let h = Math.imul(Math.round(x), 374761393) ^ Math.imul(Math.round(y), 668265263) ^ salt
  h = Math.imul(h ^ (h >>> 13), 1274126177)
  return ((h ^ (h >>> 16)) >>> 0) / 4294967296
}

class Grid<T> {
  private cells = new Map<string, T[]>()
  add(x0: number, y0: number, x1: number, y1: number, item: T) {
    for (let i = Math.floor(x0 / CELL); i <= Math.floor(x1 / CELL); i++)
      for (let j = Math.floor(y0 / CELL); j <= Math.floor(y1 / CELL); j++) {
        const key = `${i},${j}`
        const cell = this.cells.get(key)
        if (cell) cell.push(item)
        else this.cells.set(key, [item])
      }
  }
  near([x, y]: XY, r: number): Set<T> {
    const found = new Set<T>()
    for (let i = Math.floor((x - r) / CELL); i <= Math.floor((x + r) / CELL); i++)
      for (let j = Math.floor((y - r) / CELL); j <= Math.floor((y + r) / CELL); j++)
        for (const item of this.cells.get(`${i},${j}`) ?? []) found.add(item)
    return found
  }
}

function distanceToRoad([x, y]: XY, { a, b }: Road): number {
  const dx = b[0] - a[0]
  const dy = b[1] - a[1]
  const len2 = dx * dx + dy * dy
  const t = len2 ? Math.max(0, Math.min(1, ((x - a[0]) * dx + (y - a[1]) * dy) / len2)) : 0
  return Math.hypot(x - a[0] - t * dx, y - a[1] - t * dy)
}

function inRing([x, y]: XY, ring: XY[]): boolean {
  let inside = false
  for (let i = 0, j = ring.length - 1; i < ring.length; j = i++) {
    const [xi, yi] = ring[i]
    const [xj, yj] = ring[j]
    if (yi > y !== yj > y && x < ((xj - xi) * (y - yi)) / (yj - yi) + xi) inside = !inside
  }
  return inside
}

/** Index an area once; the returned function lists the scenery round a point. */
export function createScenery(roads: SourceFeature[], overlays: SourceFeature[]) {
  const first = (roads[0]?.geometry.coordinates as LonLat[] | undefined)?.[0] ?? [0, 0]
  const kx = M_PER_DEG * Math.cos((first[1] * Math.PI) / 180)
  const xy = ([lon, lat]: LonLat): XY => [(lon - first[0]) * kx, (lat - first[1]) * M_PER_DEG]
  const lonlat = ([x, y]: XY): LonLat => [first[0] + x / kx, first[1] + y / M_PER_DEG]

  const roadGrid = new Grid<Road>()
  for (const f of roads) {
    const cls = String(f.properties.class).replace(/_link$/, '')
    const pts = (f.geometry.coordinates as LonLat[]).map(xy)
    for (let i = 1; i < pts.length; i++) {
      const [a, b] = [pts[i - 1], pts[i]]
      const road = {
        a,
        b,
        rough: f.properties.rough === true,
        half: HALF[cls] ?? 2.75,
        lined: !UNLINED.has(cls),
      }
      roadGrid.add(
        Math.min(a[0], b[0]),
        Math.min(a[1], b[1]),
        Math.max(a[0], b[0]),
        Math.max(a[1], b[1]),
        road,
      )
    }
  }

  const buildings = new Grid<XY>()
  const woods = new Grid<XY[]>()
  const footprints = new Grid<XY[]>()
  for (const f of overlays) {
    const kind = f.properties.kind
    if (kind !== 'building' && kind !== 'wood' && kind !== 'bridge') continue
    if (f.geometry.type !== 'Polygon') continue
    const ring = (f.geometry.coordinates as LonLat[][])[0].map(xy)
    const xs = ring.map((p) => p[0])
    const ys = ring.map((p) => p[1])
    const [w, s, e, n] = [Math.min(...xs), Math.min(...ys), Math.max(...xs), Math.max(...ys)]
    if (kind === 'wood') woods.add(w, s, e, n, ring)
    else {
      const c: XY = [(w + e) / 2, (s + n) / 2]
      buildings.add(c[0], c[1], c[0], c[1], c)
      footprints.add(w, s, e, n, ring)
    }
  }

  const clearOfRoads = (p: XY, margin: number) =>
    [...roadGrid.near(p, 20)].every((r) => distanceToRoad(p, r) >= r.half + margin)
  const clearOfBuildings = (p: XY, r: number) =>
    [...buildings.near(p, r)].every((b) => Math.hypot(b[0] - p[0], b[1] - p[1]) >= r)

  function prism(
    kind: Kind,
    corners: XY[],
    base: number,
    height: number,
    color: string,
  ): Feature {
    const ring = corners.map(lonlat)
    return {
      type: 'Feature',
      properties: { kind, base, height, color },
      geometry: { type: 'Polygon', coordinates: [[...ring, ring[0]]] },
    }
  }

  const around = ([x, y]: XY, r: number, sides: number): XY[] =>
    Array.from({ length: sides }, (_, i) => {
      const a = (i / sides) * 2 * Math.PI
      return [x + r * Math.cos(a), y + r * Math.sin(a)]
    })

  function tree(p: XY): Feature[] {
    const size = 0.65 + hash(p[0], p[1], 11) * 0.55
    const leaf = ['#4f8a3c', '#62994a', '#3f7a3a'][Math.floor(hash(p[0], p[1], 13) * 3)]
    return [
      prism('shadow', around([p[0] + 2.6 * size, p[1] + 2.6 * size], 2.8 * size, 7), 0, 3, SHADE),
      prism('tree', around(p, 0.35 * size, 4), 0, 2.4 * size, '#7a5a3a'),
      prism('tree', around(p, 2.6 * size, 7), 2.2 * size, 5.2 * size, leaf),
      prism('tree', around(p, 1.6 * size, 7), 5.2 * size, 7 * size, leaf),
    ]
  }

  /**
   * The road itself, to true width: verge edge and tarmac. No centre line: it
   * breaks into crawling dots in the distance.
   */
  function surface(road: Road): Feature[] {
    const { a, b, half, rough } = road
    const len = Math.hypot(b[0] - a[0], b[1] - a[1])
    if (len < 0.1) return []
    const [ux, uy] = [(b[0] - a[0]) / len, (b[1] - a[1]) / len]
    const strip = (length: number, w: number): XY[] => {
      const p = (d: number, out: number): XY => [a[0] + ux * d - uy * out, a[1] + uy * d + ux * out]
      return [p(0, -w), p(length, -w), p(length, w), p(0, w)]
    }
    const tarmac = rough ? '#b49a74' : '#767b80'
    const edge = rough ? '#8f7a58' : '#e8e8e0'
    // Round both ends so bends and junctions join up.
    const parts = [
      prism('road', strip(len, half + 0.25), 0, 0, edge),
      prism('road', around(a, half + 0.25, 8), 0, 0, edge),
      prism('road', around(b, half + 0.25, 8), 0, 0, edge),
      prism('road', strip(len, half), 0, 1, tarmac),
      prism('road', around(a, half, 8), 0, 1, tarmac),
      prism('road', around(b, half, 8), 0, 1, tarmac),
    ]
    return parts
  }

  return (centre: LonLat): Feature[] => {
    const c = xy(centre)
    const from = (p: XY) => Math.hypot(p[0] - c[0], p[1] - c[1])
    const trees: XY[] = []
    const hedges: { at: number; feature: Feature }[] = []
    const surfaces = [...roadGrid.near(c, RADIUS_M)].flatMap(surface)

    for (const road of roadGrid.near(c, RADIUS_M)) {
      if (!road.lined) continue
      const { a, b, half } = road
      const len = Math.hypot(b[0] - a[0], b[1] - a[1])
      const pieces = Math.max(1, Math.round(len / 5))
      if (len < 1) continue
      const [ux, uy] = [(b[0] - a[0]) / len, (b[1] - a[1]) / len]
      for (let i = 0; i < pieces; i++) {
        for (const side of [1, -1]) {
          const offset = (d: number, out: number): XY => [
            a[0] + ux * d - uy * side * out,
            a[1] + uy * d + ux * side * out,
          ]
          const [d0, d1] = [(i * len) / pieces, ((i + 1) * len) / pieces]
          const mid = offset((d0 + d1) / 2, half + 1.8)
          if (from(mid) > RADIUS_M) continue
          // Gaps come in ~30 m stretches, like field gates and open verges.
          const hedged = hash(mid[0] / 30, mid[1] / 30, 3) < 0.75
          const ends = [offset(d0, half + 1.8), mid, offset(d1, half + 1.8)]
          if (hedged && clearOfBuildings(mid, 20) && ends.every((p) => clearOfRoads(p, 1))) {
            const out = half + 1.8
            const foot = [
              offset(d0, out - 0.6),
              offset(d1, out - 0.6),
              offset(d1, out + 0.6),
              offset(d0, out + 0.6),
            ]
            hedges.push({
              at: from(mid),
              feature: prism('shadow', cast(foot, 0.9), 0, 3, SHADE),
            })
            hedges.push({
              at: from(mid),
              feature: prism(
                'hedge',
                foot,
                0,
                1 + hash(mid[0] / 25, mid[1] / 25, 5) * 0.6,
                hash(mid[0] / 20, mid[1] / 20, 7) < 0.5 ? '#6b9a44' : '#80ab50',
              ),
            })
          }
          const verge = offset((d0 + d1) / 2, half + 5)
          if (
            hash(verge[0], verge[1], 9) < 0.09 &&
            clearOfRoads(verge, 3) &&
            clearOfBuildings(verge, 12)
          )
            trees.push(verge)
        }
      }
    }

    // Woods: a jittered 9 m grid, fixed to the ground.
    const step = 9
    const reach = RADIUS_M * 0.8
    const near = [...woods.near(c, reach)]
    for (let i = Math.floor((c[0] - reach) / step); i <= (c[0] + reach) / step; i++)
      for (let j = Math.floor((c[1] - reach) / step); j <= (c[1] + reach) / step; j++) {
        const p: XY = [(i + hash(i, j, 1) * 0.8) * step, (j + hash(i, j, 2) * 0.8) * step]
        if (from(p) <= reach && near.some((ring) => inRing(p, ring)) && clearOfRoads(p, 3))
          trees.push(p)
      }

    const shade = [...footprints.near(c, RADIUS_M * 0.8)].map((ring) =>
      prism('shadow', cast(ring.slice(0, -1), 3), 0, 3, SHADE),
    )

    // Over the limit, the nearest win.
    return [
      ...surfaces,
      ...shade,
      ...hedges
        .sort((p, q) => p.at - q.at)
        .slice(0, MAX_HEDGES)
        .map((h) => h.feature),
      ...trees
        .sort((p, q) => from(p) - from(q))
        .slice(0, MAX_TREES)
        .flatMap(tree),
    ]
  }
}
