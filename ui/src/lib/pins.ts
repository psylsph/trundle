/** Places picked for a made-up route to pass through. */
import type { Point } from './places'
import type { RouteWish } from './types'

export interface Pin {
  /** On a road, `[lon, lat]`. */
  at: Point
  /** That road's name. */
  name: string
}

/** Further from any road than this is not on the map, metres. */
export const OFF_ROAD_M = 500
/** As many as one route may have; the shell checks this too. */
export const MOST_PINS = 10

/** How far round a start away from home its map has to reach for such a route. */
export function mapRadiusKm({ metres, shape }: RouteWish): number {
  const reach = metres / 1000 / (shape === 'loop' ? 4 : 1.3)
  return Math.min(10, Math.max(4, Math.ceil(reach)))
}

const M_PER_DEGREE = 111_200

export interface Roads {
  features: { properties: { name: string }; geometry: { coordinates: Point[] } }[]
}

/** The nearest place on any road, or null if there is none near. */
export function onRoad(roads: Roads, [lon, lat]: Point): Pin | null {
  const k = Math.cos((lat * Math.PI) / 180)
  let near = OFF_ROAD_M / M_PER_DEGREE
  let pin: Pin | null = null
  for (const { properties, geometry } of roads.features) {
    const line = geometry.coordinates
    for (let i = 1; i < line.length; i++) {
      // In degrees of latitude, from the place asked for.
      const [x, y] = [(line[i - 1][0] - lon) * k, line[i - 1][1] - lat]
      const [dx, dy] = [(line[i][0] - line[i - 1][0]) * k, line[i][1] - line[i - 1][1]]
      const long = dx * dx + dy * dy
      const t = long ? Math.min(1, Math.max(0, -(x * dx + y * dy) / long)) : 0
      const off = Math.hypot(x + t * dx, y + t * dy)
      if (off >= near) continue
      near = off
      pin = {
        at: [
          line[i - 1][0] + t * (line[i][0] - line[i - 1][0]),
          line[i - 1][1] + t * (line[i][1] - line[i - 1][1]),
        ],
        name: properties.name === 'unnamed' ? 'Unnamed Road' : properties.name,
      }
    }
  }
  return pin
}
