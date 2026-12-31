// Parked cars, standing where `parking.ts` put them.
import * as THREE from 'three'
import { mergeGeometries, toCreasedNormals } from 'three/addons/utils/BufferGeometryUtils.js'
import { CAR, CARS, PAINTS, type CarKind } from './parking'
import { clamp, lerp, type Point } from './util'

const GLASS: Point = [0.016, 0.02, 0.024]
const BLACK: Point = [0.012, 0.012, 0.013]
const RUBBER: Point = [0.02, 0.02, 0.021]
const PAINT: Point = [1, 1, 1]
const METAL: Point = [0.24, 0.245, 0.25]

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

/** A smooth line through points, which never goes beyond them. */
function through(xs: number[], ys: number[]) {
  const slope = xs.slice(1).map((x, i) => (ys[i + 1] - ys[i]) / (x - xs[i]))
  const lean = xs.map((_, i) => {
    const [a, b] = [slope[i - 1] ?? slope[i], slope[i] ?? slope[i - 1]]
    return a * b <= 0 ? 0 : (2 * a * b) / (a + b)
  })
  return (i: number, t: number) => {
    const h = xs[i + 1] - xs[i]
    const [t2, t3] = [t * t, t * t * t]
    return (2 * t3 - 3 * t2 + 1) * ys[i] + (t3 - 2 * t2 + t) * h * lean[i] + (3 * t2 - 2 * t3) * ys[i + 1] + (t3 - t2) * h * lean[i + 1]
  }
}

/** No two ribs are further apart than this, metres. */
const RIB_M = 0.14

/** More ribs between those given, so that the car is rounded and not all flats. */
function rounded(ribs: Rib[]): Rib[] {
  const xs = ribs.map((r) => r.x)
  const line = (of: (r: Rib) => number) => through(xs, ribs.map(of))
  const [sill, waist, top] = [line((r) => r.sill), line((r) => r.waist), line((r) => r.top)]
  const wide = [0, 1, 2].map((k) => line((r) => r.wide[k]))
  return ribs.flatMap((r, i) => {
    if (i === ribs.length - 1) return [r]
    const count = Math.ceil((r.x - ribs[i + 1].x) / RIB_M)
    return Array.from({ length: count }, (_, n) => {
      const t = n / count
      const w = wide.map((of) => of(i, t)) as Rib['wide']
      return { ...r, x: lerp(r.x, ribs[i + 1].x, t), sill: sill(i, t), waist: waist(i, t), top: top(i, t), wide: w }
    })
  })
}

/** Which points of a `row` are the bottom of the paint, the waist, the top of
 * the windows and the edge of the roof. */
const [SKIRT, WAIST, HEAD, ROOF] = [2, 6, 8, 10]

/** Up one side of a rib, `z` being 1 or -1, to the middle of the top. */
const row = ({ x, sill, waist, top, wide: [a, b, c] }: Rib, z: number): Point[] => {
  const low = sill + 0.16
  const at = (y: number, out: number): Point => [x, y, z * out]
  // Fuller below the windows than at them, so that light runs along it.
  const flank = [0.3, 0.6, 0.85, 1].map((t) => at(lerp(low, waist, t), lerp(a, b - 0.022, t) + 0.024 * Math.sin(Math.PI * t)))
  const pane = (t: number) => [lerp(waist, top, t), lerp(b - 0.022, c, t) + 0.012 * Math.sin(Math.PI * t)] as const
  const [y, out] = pane(0.88)
  const crown = lerp(0.02, 0.035, clamp((top - waist) / 0.1, 0, 1))
  const over = (t: number) => at(top + crown * (1 - t * t), c * t)
  const edge = over(0.9)
  return [
    at(sill, a * 0.94), at(sill + 0.05, a * 0.985), at(low, a),
    ...flank,
    at(...pane(0.45)), at(y, out),
    // Round the edge of the roof.
    at(y / 4 + top / 2 + edge[1] / 4, out / 4 + c / 2 + (c * 0.9) / 4), edge,
    over(0.6), over(0.3), over(0),
  ]
}

/** Up the side of a car where `x` is, a little proud of it. */
function sideAt(ribs: Rib[], x: number, z: number): Point[] {
  const i = ribs.findIndex((r) => r.x <= x)
  const [p, q] = [row(ribs[i - 1], z), row(ribs[i], z)]
  const t = (ribs[i - 1].x - x) / (ribs[i - 1].x - ribs[i].x)
  return p.map((a, k) => [x, lerp(a[1], q[k][1], t), lerp(a[2], q[k][2], t) + z * 0.005])
}

/** The line down the edge of a door, lying on the side of the car. */
function seam(ribs: Rib[], x: number, z: number) {
  const at = sideAt(ribs, x, z).slice(SKIRT, WAIST + 1)
  const flat: number[] = []
  for (let k = 1; k < at.length; k++) {
    const [[, y0, z0], [, y1, z1]] = [at[k - 1], at[k]]
    const [l, m] = [x - z * 0.007, x + z * 0.007]
    flat.push(l, y0, z0, m, y0, z0, m, y1, z1, l, y0, z0, m, y1, z1, l, y1, z1)
  }
  const g = new THREE.BufferGeometry()
  g.setAttribute('position', new THREE.Float32BufferAttribute(flat, 3))
  g.computeVertexNormals()
  return dyed(g, BLACK)
}

/** How far the two ends bulge, metres, and in how many steps across. */
const [BULGE, ACROSS] = [0.062, 10]

function shell(ribs: Rib[]) {
  const [at, colour, own]: number[][] = [[], [], []]
  const quad = (points: Point[], c: Point) => {
    for (const k of [0, 1, 2, 0, 2, 3]) {
      at.push(...points[k])
      colour.push(...c)
      own.push(c === PAINT ? LACQUER : c === GLASS ? SHINY : DULL)
    }
  }
  for (let i = 1; i < ribs.length; i++)
    for (const z of [1, -1]) {
      // From the front backwards.
      const [p, q] = [row(ribs[i - 1], z), row(ribs[i], z)]
      const { side, over } = ribs[i - 1]
      for (let k = 0; k < p.length - 1; k++) {
        const pane = (k >= WAIST && k < HEAD && side === 'glass') || (k >= ROOF && over === 'glass')
        const face = [p[k], q[k], q[k + 1], p[k + 1]]
        quad(z > 0 ? face.reverse() : face, k < SKIRT ? BLACK : pane ? GLASS : PAINT)
      }
    }
  // Underneath, or light would come through it.
  const [front, back] = [ribs[0], ribs[ribs.length - 1]].map((r) => r.x)
  const { sill: y, wide } = ribs[ribs.length >> 1]
  const z = wide[0] * 0.94
  quad([[front, y, z], [back, y, z], [back, y, -z], [front, y, -z]], BLACK)
  // The two ends.
  for (const [rib, way] of [[ribs[0], 1], [ribs[ribs.length - 1], -1]] as const) {
    const line = row(rib, 1)
    const [low, high] = [line[0][1], line[line.length - 1][1]]
    const on = (k: number, n: number): Point => {
      const [x, y, z] = line[k]
      const [u, v] = [(2 * n) / ACROSS - 1, (2 * (y - low)) / (high - low) - 1]
      return [x + way * BULGE * (1 - u ** 4) * (1 - v ** 4), y, z * u]
    }
    for (let k = 0; k < line.length - 1; k++)
      for (let n = 0; n < ACROSS; n++) {
        const face = [on(k, n), on(k, n + 1), on(k + 1, n + 1), on(k + 1, n)]
        quad(way > 0 ? face.reverse() : face, k < SKIRT ? BLACK : PAINT)
      }
  }
  const g = new THREE.BufferGeometry()
  g.setAttribute('position', new THREE.Float32BufferAttribute(at, 3))
  g.setAttribute('color', new THREE.Float32BufferAttribute(colour, 3))
  g.setAttribute('own', new THREE.Float32BufferAttribute(own, 1))
  g.computeVertexNormals()
  return toCreasedNormals(g, 0.75)
}

interface Shape {
  ribs: Rib[]
  axles: [front: number, rear: number]
  /** Half its width where the wheels are. */
  wide: number
  wheel: number
  /** Height of the lights at the back. */
  light: number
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
      axles: [1.3, -1.24], wide: w, wheel: 0.31, light: 0.82, doors: [0.92, -0.2, -1.1], mirror: 0.72,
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
      axles: [1.3, -1.42], wide: w, wheel: 0.32, light: 0.86, doors: [0.92, -0.2, -1.08], mirror: 0.72,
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
    axles: [1.5, -1.5], wide: v, wheel: 0.34, light: 0.95, doors: [1.6, 0.44, -0.75], mirror: 1.45,
  }
}

function carOf(kind: CarKind) {
  const { ribs: given, axles, wide, wheel, light, doors, mirror } = shapeOf(kind)
  const ribs = rounded(given)
  const [front, back] = [ribs[0].x, ribs[ribs.length - 1].x]
  const box = (size: Point, at: Point, colour: Point, own = DULL) =>
    dyed(new THREE.BoxGeometry(...(size as [number, number, number])).translate(at[0], at[1], at[2]), colour, own)
  const egg = (size: Point, at: Point, colour: Point, own: number) =>
    dyed(new THREE.SphereGeometry(1, 12, 8).scale(size[0], size[1], size[2]).translate(at[0], at[1], at[2]), colour, own)
  const disc = (r: number, x: number, z: number, thick: number, colour: Point, sides = 28, own = DULL) =>
    dyed(new THREE.CylinderGeometry(r, r, thick, sides).rotateX(Math.PI / 2).translate(x, wheel, z), colour, own)
  /** A tyre with round shoulders, and a wheel with five spokes in it. */
  const wheelAt = (x: number, s: number) => {
    const z = s * (wide - 0.055)
    const face = z + s * 0.1
    const tyre = [[0.66, 0.085], [0.8, 0.105], [0.95, 0.098], [1, 0.07], [1, -0.07], [0.9, -0.1]].map(([r, y]) => new THREE.Vector2(r * wheel, -y))
    const rim = [[0.69, 0.108], [0.65, 0.112], [0.58, 0.09], [0.57, 0.05]].map(([r, y]) => new THREE.Vector2(r * wheel, -y))
    const lathe = (line: THREE.Vector2[], sides: number, colour: Point, own: number) =>
      dyed(new THREE.LatheGeometry(line.reverse(), sides).rotateX(-s * Math.PI / 2).translate(x, wheel, z), colour, own)
    return [
      // The arch round it, which is also the dark behind the spokes.
      disc(wheel + 0.055, x, s * (wide - 0.045), 0.16, BLACK),
      lathe(tyre, 28, RUBBER, DULL),
      lathe(rim, 28, METAL, SHINY),
      ...Array.from({ length: 5 }, (_, i) =>
        dyed(new THREE.BoxGeometry(wheel * 0.17, wheel * 0.56, 0.02).translate(0, wheel * 0.33, 0).rotateZ((i / 5) * 2 * Math.PI).translate(x, wheel, face - s * 0.012), METAL, SHINY)),
      disc(wheel * 0.15, x, face - s * 0.012, 0.03, METAL, 14, SHINY),
    ]
  }
  const waist = ribs.find((r) => r.x < 0.5)!.waist
  return mergeGeometries([
    shell(ribs),
    ...[1, -1].flatMap((s) => [
      ...axles.flatMap((x) => wheelAt(x, s)),
      ...doors.map((x) => seam(ribs, x, s)),
      // A handle at the back of each door.
      ...doors.slice(1).map((x) => {
        const [, y, z] = sideAt(ribs, x + 0.14, s)[WAIST - 1]
        return box([0.17, 0.022, 0.03], [x + 0.14, y, z], PAINT, LACQUER)
      }),
      egg([0.07, 0.065, 0.105], [mirror, waist + 0.09, s * (wide + 0.045)], PAINT, LACQUER),
      egg([0.06, 0.075, 0.16], [front + 0.012, ribs[0].waist - 0.045, s * 0.47], [0.5, 0.52, 0.54], SHINY),
      egg([0.05, 0.13, 0.085], [back - 0.012, light, s * 0.62], [0.3, 0.006, 0.006], SHINY),
    ]),
    // Grille and plates: white in front and yellow behind.
    box([0.06, 0.1, 0.8], [front + 0.038, 0.38, 0], BLACK),
    box([0.03, 0.11, 0.5], [front + 0.06, 0.5, 0], [0.5, 0.5, 0.48]),
    box([0.03, 0.11, 0.5], [back - 0.06, 0.58, 0], [0.5, 0.35, 0.025]),
  ])
}

/** The sky already lights everything (`all` in `sky.ts`), so what cars reflect
 * must not light them too: twice over, their colours are blown out. */
const LIGHTS_TOO = 'irradiance += getIBLIrradiance( geometryNormal );'
const MIRROR_ONLY = THREE.ShaderChunk.lights_fragment_maps.replace(LIGHTS_TOO, '')
if (MIRROR_ONLY === THREE.ShaderChunk.lights_fragment_maps) throw new Error('Three.js has changed how it lights things')

export function createCars() {
  const shapes = CARS.map(carOf)
  const material = new THREE.MeshPhysicalMaterial({
    vertexColors: true,
    roughness: 0.5,
    clearcoat: 1,
    clearcoatRoughness: 0.03,
    // The lacquer shines: the colour under it hardly does, or it looks washed out.
    specularIntensity: 0.25,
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
      .replace('#include <lights_fragment_maps>', MIRROR_ONLY)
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
