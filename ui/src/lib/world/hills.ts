// The country beyond the squares: real hills under made-up fields and woods.
import { canopy, cropColour, cropOn, lookOf, sward, type Crop } from './season'
import { TREE } from './square'
import { hash, lerp, Mesher, type Mesh } from './util'

/** Spacing of the heights, and how many each way from the middle (`scene.rs`). */
const STEP = 40
const CELLS = 200
const SIDE = 2 * CELLS + 1
/** Half the width of it all, metres. */
const REACH = STEP * CELLS
const PIXELS = 1600
/** How far off trees are worth drawing. */
const TREES = 5000

export interface BuiltHills {
  ground: Mesh
  /** Red, green, blue and alpha; north is at the top. */
  picture: Uint8ClampedArray<ArrayBuffer>
  size: number
  trees: Float32Array
}

/** Which made-up field a place is in, and how far from its edge. */
export function patch(x: number, y: number) {
  // The nearest of some scattered points owns it.
  const S = 260
  const [ci, cj] = [Math.floor(x / S), Math.floor(y / S)]
  let [d0, d1, id] = [1e9, 1e9, 0]
  for (let b = cj - 1; b <= cj + 1; b++)
    for (let a = ci - 1; a <= ci + 1; a++) {
      const d = Math.hypot((a + hash(a, b, 1)) * S - x, (b + hash(a, b, 2)) * S - y)
      if (d < d0) [d1, d0, id] = [d0, d, hash(a, b, 5)]
      else if (d < d1) d1 = d
    }
  return { id, edge: d1 - d0 }
}
const isWood = (id: number) => id > 0.74

/** Red, green and blue, 0..255. */
function rgb(h: number, s: number, l: number): number[] {
  const k = (n: number) => (n + h / 30) % 12
  const a = (s / 100) * Math.min(l / 100, 1 - l / 100)
  return [0, 8, 4].map((n) => 255 * (l / 100 - a * Math.max(-1, Math.min(k(n) - 3, 9 - k(n), 1))))
}

/** `cx`, `cy`: the middle in the world, metres. `day`: of the year. */
export function buildHills(heights: Float32Array, cx: number, cy: number, day: number): BuiltHills {
  const look = lookOf(day)
  const picture = new Uint8ClampedArray(PIXELS * PIXELS * 4)
  const of = ([h, s, l]: number[]) => rgb(h, s, l)
  const wood = of(canopy(look))
  // Worked out once for each crop, not for every dot.
  const crops = new Map<Crop, number[]>()
  const cropped = (id: number) => {
    const crop = cropOn(day, (id * 97) % 1, (id * 31) % 1)
    const known = crops.get(crop) ?? of(cropColour(look, crop))
    crops.set(crop, known)
    return known
  }
  for (let j = 0; j < PIXELS; j++)
    for (let i = 0; i < PIXELS; i++) {
      const x = cx - REACH + (i / PIXELS) * 2 * REACH
      const y = cy + REACH - (j / PIXELS) * 2 * REACH
      const { id, edge } = patch(x, y)
      const colour =
        isWood(id) || edge < 9
          ? wood
          : id > 0.4
            ? cropped(id)
            : of(sward(look, [81 + id * 18, 34, 32 + id * 12]))
      picture.set([...colour, 255], (j * PIXELS + i) * 4)
    }

  const at = (i: number, j: number) =>
    heights[Math.min(SIDE - 1, Math.max(0, j)) * SIDE + Math.min(SIDE - 1, Math.max(0, i))]
  const m = new Mesher()
  for (let j = 0; j < SIDE; j++)
    for (let i = 0; i < SIDE; i++) {
      const n = [at(i - 1, j) - at(i + 1, j), 2 * STEP, at(i, j + 1) - at(i, j - 1)]
      const l = Math.hypot(...n)
      m.vert(
        [i * STEP - REACH, at(i, j), REACH - j * STEP],
        n.map((v) => v / l),
        [i / (SIDE - 1), 1 - j / (SIDE - 1)],
      )
    }
  for (let j = 0; j < SIDE - 1; j++)
    for (let i = 0; i < SIDE - 1; i++) {
      const a = j * SIDE + i
      m.i.push(a, a + 1, a + SIDE, a + 1, a + SIDE + 1, a + SIDE)
    }

  const height = (x: number, y: number) => {
    const [u, v] = [(x + REACH) / STEP, (y + REACH) / STEP]
    const [i, j] = [Math.floor(u), Math.floor(v)]
    return lerp(
      lerp(at(i, j), at(i + 1, j), u - i),
      lerp(at(i, j + 1), at(i + 1, j + 1), u - i),
      v - j,
    )
  }
  const trees: number[] = []
  const GRID = 24
  for (let j = Math.floor((cy - TREES) / GRID); j * GRID < cy + TREES; j++)
    for (let i = Math.floor((cx - TREES) / GRID); i * GRID < cx + TREES; i++) {
      const x = (i + hash(i, j, 21)) * GRID
      const y = (j + hash(i, j, 22)) * GRID
      if (Math.hypot(x - cx, y - cy) > TREES) continue
      const { id, edge } = patch(x, y)
      // Woods, and trees here and there along the hedges.
      if (!isWood(id) && !(edge < 14 && hash(i, j, 23) < 0.35)) continue
      const scale = 0.9 + 0.5 * hash(i, j, 24)
      const [lx, ly] = [x - cx, y - cy]
      trees.push(lx, ly, height(lx, ly) - 0.5, scale, 0, Math.floor(hash(i, j, 25) * 4))
    }
  if (trees.length % TREE) throw new Error('trees out of step')
  return { ground: m.build(), picture, size: PIXELS, trees: new Float32Array(trees) }
}
