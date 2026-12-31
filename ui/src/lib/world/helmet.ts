// A road helmet: a thin shell with ribs from front to back and vents cut
// between them. The grid it is made of follows the edges of the vents, so that
// they are crisp with few triangles.
import * as THREE from 'three'
import { lerp } from './util'

const SHELL = '#252a2f'
/** The sides of a vent, and what little shows inside. */
const WALL = '#101315'
const INSIDE = '#030404'

/** Its middle, and half its length: metres forward of the rider's own middle. */
const [MIDDLE, HALF] = [0.372, 0.142]
const [WIDE, TALL, DEEP] = [0.1, 0.122, 0.015]

/** Lanes of vents: how far round from the top, and half how wide, radians. */
const LANES = [-1.12, -0.58, 0, 0.58, 1.12].map((at) => [at, Math.abs(at) > 1 ? 0.15 : 0.19])
/** Where the vents of a lane start and end, 0 at the front and 1 at the back. */
const VENTS = [
  [0.2, 0.46],
  [0.54, 0.84],
]
/** How far the walls of a vent slope, as shares of the same two things. */
const [SLOPE, STEP] = [0.045, 0.018]

/** `t` from front to back, `round` from the top, `sunk` metres into it. */
function on(t: number, round: number, sunk: number): THREE.Vector3 {
  const along = Math.cos(Math.PI * t)
  const size = (1 - Math.abs(along) ** 2.5) ** 0.45
  // Up off the brow, over the ears and down behind.
  const rim = lerp(1.607, 1.553, t ** 1.3)
  // Widest behind the ears.
  const wide = WIDE * size * lerp(0.95, 1.03, t) - sunk
  const tall = TALL * size * lerp(1.0, 1.08, t) - sunk
  return new THREE.Vector3(MIDDLE + along * (HALF - sunk * 0.5), rim + Math.max(0, tall) * Math.cos(round), Math.max(0, wide) * Math.sin(round))
}

/** The shell, in its colours; no smooth shading across the edge of a vent. */
export function helmetOf(): THREE.BufferGeometry {
  // Rows from front to back, closer together where a vent starts or ends.
  const rows: { t: number; open: number; sunk: boolean }[] = [0, 0.03, 0.08, 0.14, 0.5, 0.9, 0.96, 1].map((t) => ({ t, open: 0.45, sunk: false }))
  for (const [from, to] of VENTS)
    for (let i = 0; i <= 5; i++) {
      const s = i / 5
      const t = lerp(from + STEP, to - STEP, s)
      // Pointed at the front and blunter behind.
      const open = 0.45 + 0.55 * Math.sin(Math.PI * Math.min(1, 0.12 + 0.74 * s))
      rows.push({ t, open, sunk: true })
      if (i === 0) rows.push({ t: from, open, sunk: false })
      if (i === 5) rows.push({ t: to, open, sunk: false })
    }
  rows.sort((a, b) => a.t - b.t)

  /** Across a row: how far round, and whether it is the floor of a vent. */
  const across = (open: number): [round: number, floor: boolean][] => [
    [-Math.PI / 2, false],
    ...LANES.flatMap(([at, half]): [number, boolean][] => {
      const h = half * open
      return [[at - h, false], [at - h + SLOPE, true], [at, true], [at + h - SLOPE, true], [at + h, false]]
    }),
    [Math.PI / 2, false],
  ]
  const grid = rows.map(({ t, open, sunk }) => {
    const row = across(open).map(([round, floor]) => ({ at: on(t, round, floor && sunk ? DEEP : 0), low: floor && sunk }))
    // Its edge is thick, and turns in to the head.
    const under = (p: THREE.Vector3) => ({ at: new THREE.Vector3(MIDDLE + (p.x - MIDDLE) * 0.86, p.y - 0.007, p.z * 0.76), low: false })
    return [under(row[0].at), ...row, under(row[row.length - 1].at)]
  })

  const [at, colours]: number[][] = [[], []]
  const paint = [SHELL, WALL, INSIDE].map((c) => new THREE.Color(c).toArray())
  const count = grid[0].length
  for (let i = 0; i + 1 < grid.length; i++)
    for (let k = 0; k + 1 < count; k++) {
      const four = [grid[i][k], grid[i][k + 1], grid[i + 1][k + 1], grid[i + 1][k]]
      const low = four.filter((p) => p.low).length
      const edge = k === 0 || k === count - 2
      const colour = paint[low === 4 ? 2 : low || edge ? 1 : 0]
      for (const j of [0, 2, 1, 0, 3, 2]) {
        at.push(...four[j].at.toArray())
        colours.push(...colour)
      }
    }
  const g = new THREE.BufferGeometry()
  g.setAttribute('position', new THREE.Float32BufferAttribute(at, 3))
  g.setAttribute('color', new THREE.Float32BufferAttribute(colours, 3))
  g.setAttribute('normal', new THREE.Float32BufferAttribute(smoothed(at, colours), 3))
  g.setIndex(Array.from({ length: at.length / 3 }, (_, i) => i))
  return g
}

/** Smooth over each colour, with an edge between one and the next. */
function smoothed(at: number[], colours: number[]): number[] {
  const sums = new Map<string, THREE.Vector3>()
  const keys: string[] = []
  const [a, b, c] = [new THREE.Vector3(), new THREE.Vector3(), new THREE.Vector3()]
  for (let i = 0; i < at.length; i += 9) {
    ;[a, b, c].forEach((v, j) => v.fromArray(at, i + j * 3))
    const flat = b.clone().sub(a).cross(c.clone().sub(a))
    for (const [j, v] of [a, b, c].entries()) {
      const key = [...v.toArray().map((x) => Math.round(x * 1e5)), colours[i + j * 3]].join()
      keys.push(key)
      sums.set(key, (sums.get(key) ?? new THREE.Vector3()).add(flat))
    }
  }
  for (const v of sums.values()) v.normalize()
  return keys.flatMap((k) => sums.get(k)!.toArray())
}
