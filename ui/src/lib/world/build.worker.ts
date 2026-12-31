// Builds scenery away from the page, so that the ride never waits for it.
import { buildHills, type BuiltHills } from './hills'
import { buildSquare, parse, type Built } from './square'
import type { Mesh } from './util'

export type Job = { id: number; kind: 'square' | 'hills'; x: number; y: number; day: number; bytes: ArrayBuffer }
export type Done = { id: number } & (
  | { square: Built }
  | { hills: BuiltHills }
  | { problem: string }
)

const buffers = (m: Mesh) => Object.values(m).map((a: Mesh[keyof Mesh]) => a.buffer as ArrayBuffer)

function work({ id, kind, x, y, day, bytes }: Job): [Done, Transferable[]] {
  if (kind === 'hills') {
    const hills = buildHills(new Float32Array(bytes), x, y, day)
    return [
      { id, hills },
      [...buffers(hills.ground), hills.picture.buffer, hills.trees.buffer as ArrayBuffer],
    ]
  }
  const square = buildSquare(parse(bytes), x, y, day)
  const plants = square.cells.flatMap((c) => [c.trees, c.hedge, c.grass, c.parsley, c.flowers, c.clipped, c.shrubs])
  return [
    { id, square },
    [
      square.picture,
      ...buffers(square.ground),
      ...Object.values(square.parts).flatMap(buffers),
      ...plants.map((a) => a.buffer as ArrayBuffer),
      ...[square.animals, square.cars, square.walks, square.roofs].map((a) => a.buffer as ArrayBuffer),
    ],
  ]
}

const post = (done: Done, moved: Transferable[]) =>
  (self as unknown as { postMessage(m: Done, t: Transferable[]): void }).postMessage(done, moved)

self.onmessage = ({ data }: MessageEvent<Job>) => {
  try {
    post(...work(data))
  } catch (e) {
    post({ id: data.id, problem: String(e) }, [])
  }
}
