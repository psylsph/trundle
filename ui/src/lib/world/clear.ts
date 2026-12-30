// The last word on what may stand where: nothing solid is left on a road,
// whatever made it and whatever the map says.
import type { Mesher } from './util'

/** Anything whose underside is higher than this can be ridden under, metres. */
export const HEADROOM = 3
/** What lies flat on the ground is no obstacle. */
const FLAT = 0.12
const EVERY = 0.4

type OnRoad = (x: number, y: number) => boolean

/** The meshes a rider would ride into. Bridges are not among them. */
export const SOLID = ['walls', 'barn', 'roofs', 'barnRoof', 'trim', 'clipped', 'hedge']

/** Take every triangle that is in a rider's way out of a mesh; how many were. */
export function sweep(mesh: Mesher, onRoad: OnRoad, height: (x: number, y: number) => number): number {
  const { p, i } = mesh
  const kept: number[] = []
  for (let t = 0; t < i.length; t += 3) {
    const [a, b, c] = [i[t] * 3, i[t + 1] * 3, i[t + 2] * 3]
    if (!inTheWay(p, a, b, c, onRoad, height)) kept.push(i[t], i[t + 1], i[t + 2])
  }
  const gone = (i.length - kept.length) / 3
  if (gone) mesh.i = kept
  return gone
}

function inTheWay(p: number[], a: number, b: number, c: number, onRoad: OnRoad, height: (x: number, y: number) => number) {
  const side = (m: number, n: number) => Math.hypot(p[m] - p[n], p[m + 1] - p[n + 1], p[m + 2] - p[n + 2])
  const count = Math.max(1, Math.ceil(Math.max(side(a, b), side(b, c), side(c, a)) / EVERY))
  for (let j = 0; j <= count; j++)
    for (let k = 0; k <= count - j; k++) {
      const [u, v] = [j / count, k / count]
      const at = (n: number) => p[a + n] * (1 - u - v) + p[b + n] * u + p[c + n] * v
      const [x, y] = [at(0), -at(2)]
      if (!onRoad(x, y)) continue
      const above = at(1) - height(x, y)
      if (above > FLAT && above < HEADROOM) return true
    }
  return false
}

/** The plants of a list, `size` numbers each, that are not on a road. */
export function offRoad(list: number[], size: number, onRoad: OnRoad): number[] {
  const kept: number[] = []
  for (let n = 0; n < list.length; n += size)
    if (!onRoad(list[n], list[n + 1])) kept.push(...list.slice(n, n + size))
  return kept
}
