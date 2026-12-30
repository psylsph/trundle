// Parked cars, standing where `parking.ts` put them.
import * as THREE from 'three'
import { mergeGeometries, toCreasedNormals } from 'three/addons/utils/BufferGeometryUtils.js'
import { CAR, CARS, PAINTS, type CarKind } from './parking'
import { lerp, type Point } from './util'

const GLASS: Point = [0.016, 0.02, 0.024]
const BLACK: Point = [0.012, 0.012, 0.013]
const PAINT: Point = [1, 1, 1]
const METAL: Point = [0.42, 0.43, 0.44]

/** What a part is made of: lacquered in the car's own paint, or else of its own
 * colour, dull or shiny. */
const [LACQUER, DULL, SHINY] = [0, 1, 2]

function dyed(g: THREE.BufferGeometry, colour: Point, own = DULL) {
  const flat = g.index ? g.toNonIndexed() : g
  const count = flat.getAttribute('position').count
  flat.setAttribute('color', new THREE.Float32BufferAttribute(Array.from({ length: count }, () => colour).flat(), 3))
  flat.setAttribute('own', new THREE.Float32BufferAttribute(new Float32Array(count).fill(own), 1))
  flat.deleteAttribute('uv')
  return flat
}

/** Across the car at one place along it: how high its waist and top are, and
 * how far out it is at the sill, the waist and the top. */
interface Rib {
  x: number
  sill: number
  waist: number
  top: number
  wide: [number, number, number]
  /** What is behind it, down the side and over the top. */
  side: 'glass' | 'paint'
  over: 'glass' | 'paint'
}

function shell(ribs: Rib[]) {
  const [at, colour, own]: number[][] = [[], [], []]
  const quad = (points: Point[], c: Point) => {
    for (const k of [0, 1, 2, 0, 2, 3]) {
      at.push(...points[k])
      colour.push(...c)
      own.push(c === PAINT ? LACQUER : c === GLASS ? SHINY : DULL)
    }
  }
  const row = ({ x, sill, waist, top, wide: [a, b, c] }: Rib, z: number): Point[] => [
    [x, sill, z * a * 0.94],
    [x, sill + 0.16, z * a],
    // Fuller below the windows than at them, so that light runs along it.
    [x, lerp(sill + 0.16, waist, 0.55), z * (Math.max(a, b) + 0.018)],
    [x, waist, z * (b - 0.022)],
    [x, top, z * c],
    [x, top + (top > waist + 0.1 ? 0.035 : 0.02), 0],
  ]
  for (let i = 1; i < ribs.length; i++)
    for (const z of [1, -1]) {
      // From the front backwards.
      const [p, q] = [row(ribs[i - 1], z), row(ribs[i], z)]
      const { side, over } = ribs[i - 1]
      const paint = [BLACK, PAINT, PAINT, side === 'glass' ? GLASS : PAINT, over === 'glass' ? GLASS : PAINT]
      paint.forEach((c, k) => {
        const face = [p[k], q[k], q[k + 1], p[k + 1]]
        quad(z > 0 ? face.reverse() : face, c)
      })
    }
  // Underneath, or light would come through it.
  const [front, back] = [ribs[0], ribs[ribs.length - 1]].map((r) => r.x)
  const [y, z] = [ribs[3].sill, ribs[3].wide[0] * 0.94]
  quad([[front, y, z], [back, y, z], [back, y, -z], [front, y, -z]], BLACK)
  // The two ends.
  for (const [rib, isFront] of [[ribs[0], true], [ribs[ribs.length - 1], false]] as const) {
    const [l, r] = [row(rib, 1), row(rib, -1)]
    for (let k = 0; k < 5; k++) {
      const face = [l[k], r[k], r[k + 1], l[k + 1]]
      quad(isFront ? face : face.reverse(), k ? PAINT : BLACK)
    }
  }
  const g = new THREE.BufferGeometry()
  g.setAttribute('position', new THREE.Float32BufferAttribute(at, 3))
  g.setAttribute('color', new THREE.Float32BufferAttribute(colour, 3))
  g.setAttribute('own', new THREE.Float32BufferAttribute(own, 1))
  g.computeVertexNormals()
  return toCreasedNormals(g, 0.62)
}

interface Shape {
  ribs: Rib[]
  axles: [front: number, rear: number]
  /** Half its width where the wheels are. */
  wide: number
  wheel: number
  /** Heights of the lights at each end, and where the ends are. */
  lights: [number, number]
  /** Along the side: the lines round its doors. */
  doors: number[]
  mirror: number
}

/** The front half is much the same on every small car. */
function shapeOf(kind: CarKind): Shape {
  const rib = (x: number, waist: number, top: number, wide: Rib['wide'], side: Rib['side'] = 'paint', over: Rib['over'] = 'paint'): Rib =>
    ({ x, sill: 0.24, waist, top, wide, side, over })
  const w = 0.88
  const nose = [
    rib(2.04, 0.6, 0.64, [0.66, 0.66, 0.5]),
    rib(1.93, 0.68, 0.73, [0.82, 0.8, 0.62]),
    rib(1.62, 0.78, 0.83, [w, 0.86, 0.7]),
    rib(1.02, 0.88, 0.94, [w, w, 0.74], 'paint', 'glass'),
  ]
  const cabin = (back: Rib[], end: number) => [
    ...nose,
    // Up the windscreen: a pillar, then the windows, with others between them.
    rib(0.86, 0.9, 1.05, [w, w, 0.72], 'glass', 'glass'),
    rib(0.3, 0.92, 1.4, [w, w, 0.6], 'glass'),
    rib(-0.16, 0.92, 1.45, [w, w, 0.6]),
    rib(-0.25, 0.92, 1.45, [w, w, 0.6], 'glass'),
    rib(end, 0.94, 1.43, [w, w, 0.6]),
    ...back,
  ]
  if (kind === 'hatch')
    return {
      ribs: cabin([rib(-1.42, 0.96, 1.38, [w, 0.87, 0.58], 'paint', 'glass'), rib(-1.82, 0.97, 1.02, [0.86, 0.82, 0.62]), rib(-1.96, 0.7, 0.92, [0.76, 0.76, 0.6])], -1.05),
      axles: [1.3, -1.24], wide: w, wheel: 0.31, lights: [0.63, 0.82], doors: [0.92, -0.2, -1.1], mirror: 0.72,
    }
  if (kind === 'estate')
    return {
      ribs: cabin([
        rib(-1.12, 0.94, 1.44, [w, w, 0.6], 'glass'),
        rib(-1.72, 0.96, 1.42, [w, 0.87, 0.59]),
        rib(-2.02, 0.97, 1.38, [w, 0.86, 0.58], 'paint', 'glass'),
        rib(-2.3, 0.97, 1.02, [0.85, 0.82, 0.66]),
        rib(-2.4, 0.7, 0.92, [0.76, 0.76, 0.6]),
      ], -1.03),
      axles: [1.3, -1.42], wide: w, wheel: 0.32, lights: [0.63, 0.86], doors: [0.92, -0.2, -1.08], mirror: 0.72,
    }
  // A van: tall, short in the nose and with no windows behind the doors.
  const v = 0.96
  return {
    ribs: [
      rib(2.35, 0.72, 0.78, [0.8, 0.78, 0.6]),
      rib(2.22, 0.9, 0.97, [0.92, 0.9, 0.74]),
      rib(1.72, 1.08, 1.14, [v, 0.95, 0.82], 'paint', 'glass'),
      rib(1.56, 1.1, 1.3, [v, 0.95, 0.82], 'glass', 'glass'),
      rib(1.02, 1.12, 1.86, [v, 0.95, 0.78], 'glass'),
      rib(0.5, 1.12, 1.93, [v, 0.95, 0.8]),
      rib(-0.9, 1.12, 1.95, [v, 0.95, 0.82]),
      rib(-2.42, 1.12, 1.92, [v, 0.94, 0.82]),
      rib(-2.5, 1.12, 1.84, [0.9, 0.9, 0.78]),
    ],
    axles: [1.5, -1.5], wide: v, wheel: 0.34, lights: [0.84, 0.95], doors: [1.6, 0.44, -0.75], mirror: 1.45,
  }
}

function carOf(kind: CarKind) {
  const { ribs, axles, wide, wheel, lights, doors, mirror } = shapeOf(kind)
  const [front, back] = [ribs[0].x, ribs[ribs.length - 1].x]
  const box = (size: Point, at: Point, colour: Point, own = DULL) =>
    dyed(new THREE.BoxGeometry(...(size as [number, number, number])).translate(at[0], at[1], at[2]), colour, own)
  const disc = (r: number, x: number, z: number, thick: number, colour: Point, sides = 18, own = DULL) =>
    dyed(new THREE.CylinderGeometry(r, r, thick, sides).rotateX(Math.PI / 2).translate(x, wheel, z), colour, own)
  const waist = ribs.find((r) => r.x < 0.5)!.waist
  return mergeGeometries([
    shell(ribs),
    ...[1, -1].flatMap((s) => [
      ...axles.flatMap((x) => [
        // The arch, the tyre in it and the wheel in that.
        disc(wheel + 0.055, x, s * (wide - 0.045), 0.13, BLACK, 20),
        disc(wheel, x, s * (wide - 0.08), 0.21, [0.02, 0.02, 0.021]),
        disc(wheel * 0.66, x, s * (wide - 0.078), 0.215, METAL, 12, SHINY),
        disc(wheel * 0.2, x, s * (wide - 0.078), 0.225, [0.1, 0.1, 0.1], 8),
      ]),
      ...doors.map((x) => box([0.012, waist - 0.48, 0.05], [x, (waist + 0.4) / 2, s * (wide - 0.004)], BLACK)),
      box([0.14, 0.1, 0.17], [mirror, waist + 0.09, s * (wide + 0.04)], PAINT, LACQUER),
      box([0.1, 0.11, 0.3], [front - 0.1, lights[0] - 0.01, s * 0.54], [0.8, 0.82, 0.84], SHINY),
      box([0.08, 0.17, 0.2], [back + 0.05, lights[1], s * 0.62], [0.38, 0.008, 0.008], SHINY),
    ]),
    // Grille and plates: white in front and yellow behind.
    box([0.06, 0.12, 0.9], [front - 0.018, 0.4, 0], BLACK),
    box([0.03, 0.11, 0.5], [front + 0.012, 0.5, 0], [0.75, 0.75, 0.72]),
    box([0.03, 0.11, 0.5], [back - 0.012, 0.58, 0], [0.72, 0.5, 0.03]),
  ])
}

export function createCars() {
  const shapes = CARS.map(carOf)
  const material = new THREE.MeshPhysicalMaterial({
    vertexColors: true,
    roughness: 0.5,
    clearcoat: 1,
    clearcoatRoughness: 0.03,
    envMapIntensity: 1.25,
  })
  material.onBeforeCompile = (s) => {
    s.vertexShader = s.vertexShader
      .replace('#include <common>', '#include <common>\nattribute float own; varying float vOwn;')
      .replace(
        '#include <color_vertex>',
        `#include <color_vertex>
        vOwn = own;
        #ifdef USE_INSTANCING_COLOR
          vColor.rgb = mix(vColor.rgb, color.rgb, min(own, 1.));
        #endif`,
      )
    s.fragmentShader = s.fragmentShader
      .replace('#include <common>', '#include <common>\nvarying float vOwn;')
      .replace(
        '#include <lights_physical_fragment>',
        `#include <lights_physical_fragment>
        // No lacquer on rubber; and glass is a better mirror than paint.
        if (vOwn > .5) material.clearcoat = vOwn < 1.5 ? 0. : 1.;
        if (vOwn > 1.5) material.clearcoatF0 = vec3(.08);`,
      )
  }
  return {
    material,
    /** Those of one square, a mesh for each kind there is. */
    stand(list: Float32Array): THREE.InstancedMesh[] {
      const all = Array.from({ length: list.length / CAR }, (_, i) => list.subarray(i * CAR, (i + 1) * CAR))
      const [M, Q, one] = [new THREE.Matrix4(), new THREE.Quaternion(), new THREE.Vector3(1, 1, 1)]
      const [turned, colour] = [new THREE.Euler(0, 0, 0, 'YZX'), new THREE.Color()]
      return shapes.flatMap((shape, k) => {
        const some = all.filter((c) => c[6] === k)
        if (!some.length) return []
        const mesh = new THREE.InstancedMesh(shape, material, some.length)
        some.forEach(([x, y, z, turn, pitch, roll, , paint], i) => {
          M.compose(new THREE.Vector3(x, z, -y), Q.setFromEuler(turned.set(roll, turn, pitch)), one)
          mesh.setMatrixAt(i, M)
          // Most vans are white.
          const [r, g, b] = k === 2 && paint % 3 ? PAINTS[4] : PAINTS[paint]
          mesh.setColorAt(i, colour.setRGB(r, g, b))
        })
        mesh.castShadow = mesh.receiveShadow = true
        mesh.computeBoundingSphere()
        return [mesh]
      })
    },
    dispose() {
      for (const g of shapes) g.dispose()
      material.dispose()
    },
  }
}
