// Which squares of scenery the rider needs.
import { SQUARE } from './util'

/** How far a place is from the nearest edge of a square, 0 inside it. */
export function distanceTo(x: number, y: number, e: number, n: number): number {
  const out = (v: number, corner: number) => Math.max(corner - v, 0, v - corner - SQUARE)
  return Math.hypot(out(e, x * SQUARE), out(n, y * SQUARE))
}

/** Every square within `reach` of a place, nearest first. */
export function squaresNear(e: number, n: number, reach: number): [number, number][] {
  const found: [number, number, number][] = []
  const range = (v: number) => [v - reach, v + reach].map((w) => Math.floor(w / SQUARE))
  const [[x0, x1], [y0, y1]] = [range(e), range(n)]
  for (let x = x0; x <= x1; x++)
    for (let y = y0; y <= y1; y++) {
      const d = distanceTo(x, y, e, n)
      if (d <= reach) found.push([x, y, d])
    }
  return found.sort((a, b) => a[2] - b[2]).map(([x, y]) => [x, y])
}
