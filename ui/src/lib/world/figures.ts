// People on foot and horses, made of a few smooth shapes and walked along by the
// graphics card: every one of a kind is the same mesh in other clothes.
import * as THREE from 'three'
import { mergeGeometries } from 'three/addons/utils/BufferGeometryUtils.js'
import { faceOf, lumps, type Lump } from './face'
import { ball, painted, rod, skin, type Spot } from './riders'
import { fleeting } from './shade'
import type { Point } from './util'

/** Which of a figure's own colours a part takes; `fixed` for the part's. */
const PICK = { fixed: 0, coat: 1, legs: 2, skin: 3, hair: 4 }
type Pick = keyof typeof PICK

/** How a limb swings: how far, the joint it hangs from, and how far through the
 * stride it is, radians. Then how far its lower half bends, and at what joint. */
interface Limb {
  swing: number
  at: [number, number]
  phase: number
  bend?: number
  knee?: [number, number]
}

function worn(pick: Pick, parts: THREE.BufferGeometry[], limb?: Limb): THREE.BufferGeometry {
  const g = mergeGeometries(parts)
  const count = g.getAttribute('position').count
  const each = (name: string, v: number[]) =>
    g.setAttribute(name, new THREE.Float32BufferAttribute(Array.from({ length: count }, () => v).flat(), v.length))
  const { swing = 0, at = [0, 0], phase = 0, bend = 0, knee = [0, -9] } = limb ?? {}
  each('pick', [PICK[pick]])
  each('limb', [swing, ...at, phase])
  each('bend', [bend, ...knee])
  return g
}
const WHITE = '#ffffff'

/** `brows`: unless a hat hides them. */
function faced(at: Spot, size: Spot, brows = true) {
  const face = faceOf(at, size)
  const of = (all: Lump[], colour = WHITE) => lumps(all).map((g) => painted(g, colour))
  return [
    worn('skin', of(face.flesh)),
    worn('fixed', [...of(face.whites, '#e9e6e0'), ...of(face.pupils, '#1d1714'), ...of(face.mouth, '#8a5044')]),
    ...(brows ? [worn('hair', of(face.brows))] : []),
  ]
}

/** Metres walked in one whole stride of two steps. */
const STRIDE = { person: 1.45, horse: 2, dog: 0.62 }
export type Kind = 'man' | 'woman' | 'dog' | 'horse'
const strideOf = (kind: Kind) => STRIDE[kind === 'man' || kind === 'woman' ? 'person' : kind]
/** Radians of the stride for each metre. */
export const pace = (kind: Kind) => (2 * Math.PI) / strideOf(kind)

/** 1.75 m tall, arms by the sides, one foot before the other as they walk. */
function person(woman: boolean) {
  const slim = woman ? 0.9 : 1
  const side = (k: number) => {
    const s = k ? -1 : 1
    const on = (x: number, y: number, z: number): Spot => [x, y, z * s]
    const phase = k * Math.PI
    const leg: Limb = { swing: 0.4, at: [0, 0.92], phase, bend: 0.85, knee: [0.01, 0.5] }
    // The arm goes with the other leg, bent a little.
    const arm: Limb = { swing: 0.36, at: [0, 1.4], phase: phase + Math.PI }
    return [
      worn('legs', [skin([[on(0, 0.95, 0.08), 0.085, 0.08], [on(0.01, 0.72, 0.085), 0.078, 0.072], [on(0.012, 0.5, 0.085), 0.058, 0.056], [on(-0.005, 0.3, 0.085), 0.056, 0.052], [on(-0.01, 0.09, 0.085), 0.05, 0.046]], WHITE, 9, 2)], leg),
      worn('fixed', [skin([[on(-0.075, 0.05, 0.085), 0.03, 0.036], [on(0, 0.055, 0.085), 0.05, 0.044], [on(0.09, 0.035, 0.09), 0.033, 0.044], [on(0.17, 0.025, 0.09), 0.018, 0.028]], woman ? '#d8d4cc' : '#2c2622', 8, 2)], leg),
      worn('coat', [ball(on(-0.004, 1.372, 0.158 * slim), [0.066, 0.064, 0.066], WHITE), skin([[on(-0.004, 1.37, 0.17 * slim), 0.058, 0.05], [on(-0.02, 1.24, 0.22 * slim), 0.052, 0.046], [on(-0.02, 1.13, 0.23 * slim), 0.045, 0.041], [on(0.06, 0.92, 0.23 * slim), 0.036, 0.034]], WHITE, 9, 2)], arm),
      worn('skin', [ball(on(0.085, 0.86, 0.225 * slim), [0.035, 0.055, 0.025], WHITE)], arm),
    ]
  }
  const head: Spot = [0.025, 1.64, 0]
  return mergeGeometries([
    ...side(0),
    ...side(1),
    worn('legs', [skin([[[0, 0.86, 0], 0.09, 0.14], [[0, 0.95, 0], 0.11, 0.165 ], [[0, 1.04, 0], 0.1, 0.145]], WHITE, 12, 2)]),
    worn('coat', [
      skin([[[0, woman ? 0.8 : 0.9, 0], 0.125, 0.175], [[0, 0.98, 0], 0.122, 0.168], [[0.005, 1.12, 0], 0.112, 0.152 * slim], [[0.01, 1.28, 0], 0.122, 0.178 * slim], [[0, 1.41, 0], 0.09, 0.175 * slim], [[0, 1.475, 0], 0.056, 0.075]], WHITE, 14, 3),
    ]),
    worn('skin', [rod([0, 1.45, 0], [0.012, 1.56, 0], 0.048, WHITE, 8), ball(head, [0.095, 0.118, 0.076], WHITE)]),
    ...faced(head, [0.095, 0.118, 0.076]),
    worn('hair', woman
      ? [ball([0.002, 1.675, 0], [0.1, 0.1, 0.088], WHITE), skin([[[-0.06, 1.7, 0], 0.05, 0.07], [[-0.085, 1.6, 0], 0.045, 0.078], [[-0.085, 1.47, 0], 0.032, 0.066], [[-0.07, 1.4, 0], 0.014, 0.04]], WHITE, 9, 2)]
      : [ball([0.001, 1.685, 0], [0.1, 0.088, 0.085], WHITE)]),
  ])
}

function dog() {
  const leg = (x: number, z: number, phase: number, knee: number) =>
    worn('coat', [rod([x, 0.34, z], [x - 0.01, knee, z], 0.032, WHITE, 6), rod([x - 0.01, knee, z], [x, 0.03, z], 0.02, WHITE, 6)],
      { swing: 0.42, at: [x, 0.36], phase, bend: 0.6, knee: [x - 0.01, knee] })
  return mergeGeometries([
    worn('coat', [
      skin([[[-0.31, 0.42, 0], 0.04, 0.04], [[-0.24, 0.41, 0], 0.09, 0.085], [[0, 0.4, 0], 0.095, 0.085], [[0.2, 0.41, 0], 0.115, 0.095], [[0.3, 0.46, 0], 0.07, 0.06]], WHITE, 10, 2),
      skin([[[0.24, 0.46, 0], 0.075, 0.06], [[0.36, 0.6, 0], 0.055, 0.05]], WHITE, 8, 2),
      ball([0.4, 0.62, 0], [0.085, 0.065, 0.06], WHITE),
      ball([0.49, 0.595, 0], [0.06, 0.032, 0.03], WHITE),
      skin([[[-0.29, 0.45, 0], 0.025, 0.025], [[-0.4, 0.55, 0], 0.02, 0.02], [[-0.44, 0.66, 0], 0.01, 0.01]], WHITE, 6, 2),
    ]),
    worn('hair', [1, -1].map((s) => ball([0.365, 0.6, 0.06 * s], [0.03, 0.055, 0.014], WHITE))),
    worn('fixed', [ball([0.55, 0.605, 0], [0.014, 0.014, 0.016], '#101010')]),
    // The feet of one side after the other's.
    leg(-0.22, 0.055, 0, 0.17), leg(-0.22, -0.055, Math.PI, 0.17),
    leg(0.2, 0.055, Math.PI / 2, 0.19), leg(0.2, -0.055, 1.5 * Math.PI, 0.19),
  ])
}

/** A riding horse 1.6 m at the shoulder, and whoever is on it. */
function horse() {
  const leg = (x: number, z: number, phase: number, hind: boolean) => {
    const top = hind ? 1.05 : 0.98
    const knee: [number, number] = [x + (hind ? -0.09 : 0.01), hind ? 0.56 : 0.5]
    const limb: Limb = { swing: 0.34, at: [x, top], phase, bend: hind ? 0.75 : 1.05, knee }
    const [kx, ky] = knee
    return [
      worn('coat', [
        skin([[[x + (hind ? 0.02 : 0), top + 0.1, z * 0.8], hind ? 0.19 : 0.12, 0.09], [[x + (hind ? 0.04 : 0), top - 0.16, z], hind ? 0.13 : 0.085, 0.07], [[kx, ky, z], 0.055, 0.05]], WHITE, 9, 3),
        rod([kx, ky, z], [x, 0.17, z], 0.034, WHITE, 7),
      ], limb),
      worn('fixed', [skin([[[x, 0.18, z], 0.04, 0.04], [[x + 0.03, 0.09, z], 0.045, 0.045], [[x + 0.05, 0.01, z], 0.066, 0.058]], '#241d18', 8, 2)], limb),
    ]
  }
  const riderSide = (k: number) => {
    const on = (x: number, y: number, z: number): Spot => [x, y, k ? -z : z]
    return [
      worn('fixed', [
        // Jodhpurs, then a long boot in the stirrup.
        skin([[on(-0.06, 1.72, 0.08), 0.09, 0.08], [on(0.14, 1.66, 0.24), 0.08, 0.07], [on(0.29, 1.47, 0.3), 0.06, 0.055]], '#cfc4a8', 9, 3),
        skin([[on(0.29, 1.49, 0.3), 0.056, 0.05], [on(0.22, 1.25, 0.31), 0.05, 0.046], [on(0.16, 1.02, 0.31), 0.04, 0.038]], '#15120f', 9, 2),
        skin([[on(0.1, 0.99, 0.31), 0.03, 0.035], [on(0.2, 0.99, 0.31), 0.036, 0.04], [on(0.31, 0.97, 0.31), 0.02, 0.03]], '#15120f', 7, 2),
        ball(on(-0.05, 2.17, 0.155), [0.064, 0.064, 0.066], '#d9f21a'),
        skin([[on(-0.05, 2.165, 0.17), 0.056, 0.05], [on(-0.03, 2.05, 0.23), 0.05, 0.045], [on(0.04, 1.94, 0.23), 0.044, 0.04], [on(0.29, 1.92, 0.09), 0.032, 0.03]], '#d9f21a', 9, 3),
        ball(on(0.32, 1.92, 0.07), [0.045, 0.035, 0.03], '#1a1613'),
        // The reins.
        rod(on(0.33, 1.92, 0.06), on(0.86, 1.81, 0.135), 0.008, '#1d1612', 4),
        rod(on(0.86, 1.81, 0.135), on(1.42, 1.7, 0.07), 0.008, '#1d1612', 4),
        // And the bridle, up from the bit and round the nose.
        rod(on(1.42, 1.7, 0.066), on(1.14, 2.08, 0.085), 0.011, '#1d1612', 4),
        rod(on(1.33, 1.8, 0.078), on(1.41, 1.87, 0.0), 0.011, '#1d1612', 4),
      ]),
    ]
  }
  return mergeGeometries([
    worn('coat', [
      skin([[[-0.86, 1.22, 0], 0.13, 0.1], [[-0.72, 1.23, 0], 0.3, 0.24], [[-0.42, 1.2, 0], 0.33, 0.28], [[0, 1.16, 0], 0.32, 0.29], [[0.4, 1.18, 0], 0.34, 0.26], [[0.66, 1.22, 0], 0.24, 0.19], [[0.76, 1.24, 0], 0.12, 0.1]], WHITE, 16, 3),
      skin([[[0.46, 1.3, 0], 0.26, 0.15], [[0.76, 1.56, 0], 0.2, 0.11], [[1.02, 1.86, 0], 0.145, 0.085], [[1.14, 2.02, 0], 0.11, 0.08]], WHITE, 12, 3),
      skin([[[1.06, 2.06, 0], 0.08, 0.07], [[1.18, 2.0, 0], 0.125, 0.095], [[1.36, 1.82, 0], 0.09, 0.07], [[1.5, 1.67, 0], 0.068, 0.058], [[1.56, 1.6, 0], 0.045, 0.045]], WHITE, 11, 3),
      ...[1, -1].map((s) => skin([[[1.08, 2.1, 0.045 * s], 0.026, 0.024], [[1.09, 2.18, 0.052 * s], 0.026, 0.022], [[1.1, 2.26, 0.05 * s], 0.006, 0.006]], WHITE, 6, 2)),
    ]),
    worn('hair', [
      skin([[[1.13, 2.13, 0], 0.03, 0.035], [[0.95, 2.02, 0], 0.05, 0.035], [[0.72, 1.79, 0], 0.06, 0.035], [[0.48, 1.55, 0], 0.03, 0.03]], WHITE, 7, 3),
      skin([[[-0.84, 1.36, 0], 0.045, 0.045], [[-0.97, 1.22, 0], 0.07, 0.06], [[-0.99, 0.9, 0], 0.08, 0.07], [[-0.95, 0.6, 0], 0.03, 0.035]], WHITE, 8, 3),
    ]),
    ...leg(-0.62, 0.15, 0, true),
    ...leg(0.5, 0.14, Math.PI / 2, false),
    ...leg(-0.62, -0.15, Math.PI, true),
    ...leg(0.5, -0.14, 1.5 * Math.PI, false),
    worn('fixed', [
      skin([[[-0.33, 1.5, 0], 0.03, 0.2], [[-0.1, 1.49, 0], 0.035, 0.23], [[0.15, 1.51, 0], 0.035, 0.18]], '#2a1a10', 10, 2),
      // Sitting in it; in hi-vis, with a riding hat.
      ball([-0.1, 1.6, 0], [0.16, 0.12, 0.18], '#cfc4a8'),
      skin([[[-0.1, 1.6, 0], 0.13, 0.17], [[-0.09, 1.76, 0], 0.125, 0.165], [[-0.07, 1.94, 0], 0.115, 0.16], [[-0.05, 2.12, 0], 0.12, 0.185], [[-0.05, 2.23, 0], 0.085, 0.165], [[-0.045, 2.3, 0], 0.055, 0.07]], '#d9f21a', 14, 3),
      ball([-0.01, 2.53, 0], [0.13, 0.095, 0.105], '#14161a'),
    ]),
    worn('skin', [rod([-0.04, 2.27, 0], [-0.02, 2.4, 0], 0.045, WHITE, 8), ball([0, 2.45, 0], [0.09, 0.115, 0.076], WHITE)]),
    ...faced([0, 2.435, 0], [0.09, 0.115, 0.076], false),
    ...riderSide(0),
    ...riderSide(1),
  ])
}

const COATS = ['coat', 'trousers', 'flesh', 'hair'] as const
/** Coat, trousers, skin and hair; or for an animal its coat and mane. Linear. */
export type Clothes = [Point, Point, Point, Point]
/** One to draw, at a place in the picture. */
export interface Figure {
  x: number
  y: number
  z: number
  turn: number
  pitch: number
  /** How far through the stride, radians. */
  step: number
  size: number
  clothes: Clothes
}

const VARS = `
  attribute float pick; attribute vec4 limb; attribute vec3 bend; attribute float step;
  attribute vec3 coat; attribute vec3 trousers; attribute vec3 flesh; attribute vec3 hair;
  vec2 about(vec2 p, vec2 c, float a){ p -= c; float s = sin(a), k = cos(a); return c + vec2(p.x * k - p.y * s, p.x * s + p.y * k); }`
/** `drop`: how much the body sinks as the legs part, metres for each radian². */
const walk = (drop: string) => `
  float stride = step + limb.w;
  float lower = 1. - smoothstep(-.03, .03, position.y - bend.z);
  if (bend.x > 0.) transformed.xy = about(transformed.xy, bend.yz, -bend.x * lower * max(0., cos(stride)));
  if (limb.x > 0.) transformed.xy = about(transformed.xy, limb.yz, limb.x * sin(stride));
  transformed.y -= ${drop} * sin(step) * sin(step);`

/** A horse at a walk nods and its tail swings, and whoever is on it rocks. */
const RIDDEN = `
  if (limb.x > 0.) {
    // Down again by as much as the swing lifts the hoof off the ground.
    transformed.y -= limb.z * (1. - cos(limb.x * sin(stride)));
  } else {
    float beat = 2. * step;
    float neck = smoothstep(.4, .95, position.x);
    float rider = smoothstep(1.5, 1.75, position.y) * (1. - smoothstep(.36, .48, position.x));
    float tail = (1. - smoothstep(-.95, -.84, position.x)) * max(0., 1.36 - position.y);
    transformed.xy = about(transformed.xy, vec2(.5, 1.35), neck * .085 * sin(beat));
    transformed.xy = about(transformed.xy, vec2(-.1, 1.55), rider * .06 * sin(beat + 2.));
    transformed.z += rider * .035 * sin(step) + tail * .22 * sin(step + 1.);
    transformed.y += .022 * cos(beat);
  }`

export function createFigures(scene: THREE.Scene, kinds: [Kind, number][]) {
  const stuff: { dispose(): void }[] = []
  const meshes = kinds.map(([kind, most]) => {
    const shape = kind === 'horse' ? horse() : kind === 'dog' ? dog() : person(kind === 'woman')
    const drop = kind === 'horse' || kind === 'dog' ? '.0' : '.07'
    const material = new THREE.MeshLambertMaterial({ vertexColors: true })
    // Their shadows walk as well.
    const dark = new THREE.MeshDepthMaterial()
    for (const m of [material, dark]) {
      m.onBeforeCompile = (s) => {
        s.vertexShader = s.vertexShader
          .replace('#include <common>', `#include <common>\n${VARS}`)
          .replace('#include <begin_vertex>', `#include <begin_vertex>\n${walk(drop)}${kind === 'horse' ? RIDDEN : ''}`)
          .replace(
            '#include <color_vertex>',
            `#include <color_vertex>
            vColor.rgb = pick < .5 ? color : pick < 1.5 ? coat : pick < 2.5 ? trousers : pick < 3.5 ? flesh : hair;`,
          )
      }
      m.customProgramCacheKey = () => `figure${drop}${kind === 'horse'}`
      stuff.push(m)
    }
    const mesh = new THREE.InstancedMesh(shape, material, most)
    const each = (name: string, size: number) => {
      const a = new THREE.InstancedBufferAttribute(new Float32Array(most * size), size)
      a.setUsage(THREE.DynamicDrawUsage)
      shape.setAttribute(name, a)
      return a
    }
    const step = each('step', 1)
    const clothes = COATS.map((name) => each(name, 3))
    mesh.customDepthMaterial = dark
    mesh.castShadow = mesh.receiveShadow = true
    fleeting(mesh)
    mesh.frustumCulled = false
    mesh.count = 0
    scene.add(mesh)
    stuff.push(shape, mesh)
    return { kind, most, mesh, step, clothes }
  })
  const [M, Q, at, size] = [new THREE.Matrix4(), new THREE.Quaternion(), new THREE.Vector3(), new THREE.Vector3()]
  const turned = new THREE.Euler(0, 0, 0, 'YZX')

  return {
    /** Draw these and no others of the kind. */
    draw(kind: Kind, all: Figure[]) {
      const m = meshes.find((one) => one.kind === kind)
      if (!m) return
      const { mesh, step, clothes } = m
      mesh.count = Math.min(all.length, m.most)
      mesh.visible = mesh.count > 0
      for (let i = 0; i < mesh.count; i++) {
        const f = all[i]
        M.compose(at.set(f.x, f.y, f.z), Q.setFromEuler(turned.set(0, f.turn, f.pitch)), size.setScalar(f.size))
        mesh.setMatrixAt(i, M)
        step.setX(i, f.step)
        clothes.forEach((a, k) => a.setXYZ(i, f.clothes[k][0], f.clothes[k][1], f.clothes[k][2]))
      }
      for (const a of [mesh.instanceMatrix, step, ...clothes]) a.needsUpdate = true
    },
    dispose() {
      for (const { mesh } of meshes) scene.remove(mesh)
      for (const thing of stuff) thing.dispose()
    },
  }
}
