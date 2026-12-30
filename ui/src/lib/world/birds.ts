// Birds: rooks over the fields, swallows in summer and now and then a buzzard
// going round and round. Flocks belong to a place, so that riding on leaves
// them behind.
import * as THREE from 'three'
import { mergeGeometries } from 'three/addons/utils/BufferGeometryUtils.js'
import { skin } from './riders'
import { hash, smooth } from './util'

/** One flock at most to each piece of country this wide, metres. */
const PATCH = 320
const SEEN = 620
const MOST = 90

export type Bird = 'rook' | 'swallow' | 'buzzard'
interface Habit {
  /** Of a wing, metres. */
  wing: number
  /** Metres above the ground, a second, and round the middle of their place. */
  up: number
  speed: number
  round: number
  /** How far apart they fly. */
  apart: number
  /** Beats a second, and how much of the time is spent on them. */
  beat: number
  flaps: number
}
const HABITS: Record<Bird, Habit> = {
  rook: { wing: 0.45, up: 32, speed: 9, round: 75, apart: 14, beat: 3, flaps: 0.8 },
  swallow: { wing: 0.17, up: 9, speed: 11, round: 32, apart: 16, beat: 6, flaps: 0.55 },
  buzzard: { wing: 0.62, up: 62, speed: 8, round: 34, apart: 0, beat: 1.4, flaps: 0.06 },
}

export interface Flock {
  bird: Bird
  /** The middle of its place. */
  e: number
  n: number
  count: number
  luck: number
}

/** Whoever flies over patch `i`, `j` on a day of the year, if anyone. */
export function flockOver(i: number, j: number, day: number): Flock | null {
  const luck = (salt: number) => hash(i, j, salt)
  const summer = smooth(102, 118, day) * (1 - smooth(255, 272, day))
  const l = luck(120)
  const bird: Bird | null = l < 0.1 ? 'buzzard' : l < 0.1 + 0.4 * summer ? 'swallow' : l > 0.62 ? 'rook' : null
  if (!bird) return null
  // Rooks go about in crowds in winter.
  const crowd = bird === 'buzzard' ? 1 : bird === 'swallow' ? 4 + luck(121) * 5 : 4 + luck(121) * (8 + 16 * (1 - summer))
  return { bird, e: (i + 0.2 + 0.6 * luck(122)) * PATCH, n: (j + 0.2 + 0.6 * luck(123)) * PATCH, count: Math.floor(crowd), luck: luck(124) }
}

/** Where bird `k` of a flock is after `t` seconds, above the ground there. */
export function birdAt({ bird, e, n, luck }: Flock, k: number, t: number): [number, number, number] {
  const { up, speed, round, apart } = HABITS[bird]
  const own = (salt: number) => hash(k, Math.floor(luck * 9999), salt)
  // Round in loops that never quite repeat, all the birds much alike.
  const a = (t * speed) / round * (luck < 0.5 ? 1 : -1) + luck * 40 + (bird === 'swallow' ? own(130) * 6.28 : own(130) * 0.7)
  const wide = round * (1 + 0.35 * Math.sin(a * 0.37 + luck * 9))
  const drift = [Math.sin(t * 0.21 + own(131) * 6.28), Math.sin(t * 0.17 + own(132) * 6.28), Math.sin(t * 0.33 + own(133) * 6.28)]
  return [
    e + Math.cos(a) * wide + (own(134) - 0.5 + 0.3 * drift[0]) * apart,
    n + Math.sin(a) * wide * 0.8 + (own(135) - 0.5 + 0.3 * drift[1]) * apart,
    up + (own(136) - 0.5) * Math.min(up * 0.5, apart * 0.7) + drift[2] * Math.min(3, up * 0.2),
  ]
}

/** A bird a metre from its middle to the tip of a wing, facing along x. */
function shapeOf(bird: Bird) {
  const slim = bird === 'swallow' ? 0.75 : 1
  const body = skin([[[0.62, 0, 0], 0.02, 0.02], [[0.48, 0.02, 0], 0.075 * slim, 0.07 * slim], [[0.2, 0, 0], 0.12 * slim, 0.12 * slim], [[-0.2, 0, 0], 0.08 * slim, 0.09 * slim], [[-0.4, 0.01, 0], 0.03, 0.05]], '#ffffff', 7, 2)
  const at: number[] = []
  const tri = (...p: number[][]) => at.push(...p.flat())
  // Broad and square ended, or swept back to a point.
  const wing = bird === 'swallow'
    ? [[0.28, 0.06], [0.42, 0.4], [0.0, 1.05], [0.06, 0.45], [-0.02, 0.06]]
    : [[0.3, 0.08], [0.36, 0.5], [0.16, 1], [-0.12, 0.96], [-0.14, 0.5], [-0.16, 0.08]]
  for (const s of [1, -1])
    for (let i = 1; i < wing.length - 1; i++) tri(...[wing[0], wing[i], wing[i + 1]].map(([x, z]) => [x, 0.03, z * s]))
  if (bird === 'swallow') for (const s of [1, -1]) tri([-0.3, 0.01, 0.05 * s], [-0.3, 0.01, -0.02 * s], [-0.95, 0.01, 0.2 * s])
  else tri([-0.3, 0.01, 0.05], [-0.3, 0.01, -0.05], [-0.72, 0.01, 0.17], [-0.3, 0.01, -0.05], [-0.72, 0.01, -0.17], [-0.72, 0.01, 0.17])
  const flat = new THREE.BufferGeometry()
  flat.setAttribute('position', new THREE.Float32BufferAttribute(at, 3))
  flat.computeVertexNormals()
  const solid = body.toNonIndexed()
  solid.deleteAttribute('color')
  return mergeGeometries([solid, flat])
}
const COLOURS: Record<Bird, number> = { rook: 0x15151a, swallow: 0x1a2136, buzzard: 0x4a3524 }

export function createBirds(scene: THREE.Scene, day: number) {
  const kinds = (Object.keys(HABITS) as Bird[]).map((bird) => {
    const shape = shapeOf(bird)
    const wings = new THREE.InstancedBufferAttribute(new Float32Array(MOST), 1)
    wings.setUsage(THREE.DynamicDrawUsage)
    shape.setAttribute('lift', wings)
    const material = new THREE.MeshLambertMaterial({ color: COLOURS[bird], side: THREE.DoubleSide })
    material.onBeforeCompile = (s) => {
      s.vertexShader = s.vertexShader.replace('#include <common>', '#include <common>\nattribute float lift;').replace(
        '#include <begin_vertex>',
        `#include <begin_vertex>
        float reach = max(0., abs(position.z) - .06);
        // The tips lag behind.
        float raised = lift * (.75 + .5 * reach);
        transformed.y += reach * sin(raised);
        transformed.z -= sign(position.z) * reach * (1. - cos(raised));`,
      )
    }
    const mesh = new THREE.InstancedMesh(shape, material, MOST)
    mesh.frustumCulled = false
    mesh.count = 0
    scene.add(mesh)
    return { bird, mesh, wings }
  })
  /** The height of the land under each flock, as when it was first seen. */
  const ground = new Map<string, number>()
  const [M, Q, at, size] = [new THREE.Matrix4(), new THREE.Quaternion(), new THREE.Vector3(), new THREE.Vector3()]
  const turned = new THREE.Euler(0, 0, 0, 'YZX')

  return {
    /** `up`: the height of the land here. */
    draw(eye: { e: number; n: number }, up: number, t: number, asleep: boolean, spot: (e: number, n: number) => [number, number]) {
      for (const k of kinds) k.mesh.count = 0
      const [i0, j0] = [Math.floor(eye.e / PATCH), Math.floor(eye.n / PATCH)]
      for (let j = j0 - 2; j <= j0 + 2 && !asleep; j++)
        for (let i = i0 - 2; i <= i0 + 2; i++) {
          const flock = flockOver(i, j, day)
          const key = `${i},${j}`
          if (!flock || Math.hypot(flock.e - eye.e, flock.n - eye.n) > SEEN) {
            ground.delete(key)
            continue
          }
          if (!ground.has(key)) ground.set(key, up)
          // Over higher ground than that they are never under it.
          const low = Math.max(ground.get(key)!, up - 10)
          ground.set(key, low)
          const { wing, beat, flaps } = HABITS[flock.bird]
          const { mesh, wings } = kinds.find((k) => k.bird === flock.bird)!
          for (let k = 0; k < flock.count && mesh.count < MOST; k++) {
            const [a, b, c] = [-0.15, 0, 0.15].map((d) => birdAt(flock, k, t + d))
            const heading = Math.atan2(c[1] - a[1], c[0] - a[0])
            const [h0, h1] = [Math.atan2(b[1] - a[1], b[0] - a[0]), Math.atan2(c[1] - b[1], c[0] - b[0])]
            const turning = Math.atan2(Math.sin(h1 - h0), Math.cos(h1 - h0)) / 0.15
            const [x, z] = spot(b[0], b[1])
            // Leaning into the turn: the left wing down when going left.
            turned.set(-Math.atan((HABITS[flock.bird].speed * turning) / 9.81), heading, Math.atan((c[2] - a[2]) / (Math.hypot(c[0] - a[0], c[1] - a[1]) || 1)))
            M.compose(at.set(x, low + b[2], z), Q.setFromEuler(turned), size.setScalar(wing))
            mesh.setMatrixAt(mesh.count, M)
            const own = hash(k, i * 31 + j, 140)
            const busy = smooth(-0.15, 0.15, flaps - (0.5 + 0.5 * Math.sin(t * (0.7 + own) + own * 40)))
            wings.setX(mesh.count, 0.16 + busy * 0.75 * Math.sin((t * (0.9 + 0.2 * own) * beat + own) * 2 * Math.PI))
            mesh.count++
          }
        }
      for (const { mesh, wings } of kinds) {
        mesh.visible = mesh.count > 0
        mesh.instanceMatrix.needsUpdate = wings.needsUpdate = true
      }
    },
    dispose() {
      for (const { mesh } of kinds) {
        scene.remove(mesh)
        mesh.geometry.dispose()
        ;(mesh.material as THREE.Material).dispose()
        mesh.dispose()
      }
    },
  }
}
