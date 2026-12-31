/** Roads ridden, in words and as something to draw. */
import type { RoadsRidden } from './types'

const km = (m: number) => {
  const n = m / 1000
  return n < 10 ? n.toFixed(1) : Math.round(n).toLocaleString('en-GB')
}

/** "You have ridden 84 km of the 1,210 km of road and path on your map: 6.9%." */
export function howMuch({ ridden_m, roads_m, off }: RoadsRidden): string {
  const share = (100 * ridden_m) / Math.max(roads_m, 1)
  const said = share < 0.1 ? 'under 0.1%' : `${share < 10 ? share.toFixed(1) : Math.floor(share)}%`
  const whole = `You have ridden ${km(ridden_m)} km of the ${km(roads_m)} km of road and path on your map: ${said}.`
  return off.length ? `${whole} Rides off the map are drawn too, but not counted.` : whole
}

/** Its lines for the map. */
export function riddenLines({ on, off }: Pick<RoadsRidden, 'on' | 'off'>) {
  return {
    type: 'FeatureCollection' as const,
    features: [...on, ...off].map((coordinates) => ({
      type: 'Feature' as const,
      properties: {},
      geometry: { type: 'LineString' as const, coordinates },
    })),
  }
}
