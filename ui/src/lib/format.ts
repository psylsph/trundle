// Unit conversion helpers for the UI.
//
// Convention (implementation-plan §1): the engine speaks metres and
// metres/second internally; the UI converts to km/h and km at the edges.
// These helpers are the single place those conversions happen.

/** Metres per second to km/h, rounded to one decimal place. */
export function mpsToKmh(mps: number): number {
  return Math.round(mps * 3.6 * 10) / 10
}

/** Metres to km, rounded to two decimal places. */
export function mToKm(m: number): number {
  return Math.round((m / 1000) * 100) / 100
}

/** Format a speed for display, e.g. `formatSpeed(8.333)` → `"30.0 km/h"`. */
export function formatSpeed(mps: number): string {
  return `${mpsToKmh(mps).toFixed(1)} km/h`
}

/** Format a distance for display, e.g. `formatDistance(1234)` → `"1.23 km"`. */
export function formatDistance(m: number): string {
  return `${mToKm(m).toFixed(2)} km`
}