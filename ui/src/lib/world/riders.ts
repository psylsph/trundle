// The other riders on the road: friends, and the ghost of an earlier ride.
import * as THREE from 'three'
import { mergeGeometries } from 'three/addons/utils/BufferGeometryUtils.js'
import { faceOf, lumps } from './face'
import { helmetOf } from './helmet'
import { fleeting } from './shade'
import { clamp, lerp } from './util'

/** Someone to draw: where their wheels are, in metres and radians. */
export interface Seen {
  name: string
  colour: string
  ghost: boolean
  e: number
  n: number
  up: number
  heading: number
  pitch: number
  /** Turns of the pedals a minute, if known; otherwise they turn while moving. */
  cadence?: number
  /** Waving: 1 with the right hand, -1 with the left. */
  wave?: number
  /** Seen through their own eyes, which are here: only a waving arm shows. */
  own?: boolean
}

/** Seconds to close two thirds of a gap, as for the rider's own eyes. */
const LAG = 0.12
const TURN_LAG = 0.2
/** Further than this in one go is a skip. */
const JUMP = 50
const WHEEL = 0.34
const CRANK = 0.17
/** Turns of the pedals a second: 85 rpm. */
const CADENCE = 1.42

export type Spot = [number, number, number]
// Forward, up and to the right of the point midway between the wheels.
const HIP: Spot = [-0.13, 1.0, 0.1]
const ELBOW: Spot = [0.385, 1.13, 0.225]
const SHOULDER: Spot = [0.22, 1.335, 0.14]
/** The wrist: the hand reaches on from it, over the brake hood. */
const WRIST: Spot = [0.555, 1.052, 0.21]
/** Where the stem holds the bars, and how far out the hoods are. */
const CLAMP: Spot = [0.53, 1.0, 0]
const HOOD = 0.205
const HUB: Spot = [0, 0.27, 0.1]
const REAR: Spot = [-0.42, WHEEL, 0]
const FRONT: Spot = [0.58, WHEEL, 0]
const THIGH = 0.45
const SHIN = 0.45

const SKIN = '#c98f6a'
const DARK = '#15191c'
const TAPE = '#1b1f22'
const METAL = '#7d868b'
const GLOVE = '#23292d'

/** The knee: where a thigh from `hip` meets a shin from `foot`, bent forwards. */
export function knee(hip: [number, number], foot: [number, number]): [number, number] {
  const [dx, dy] = [foot[0] - hip[0], foot[1] - hip[1]]
  const d = Math.min(Math.hypot(dx, dy), THIGH + SHIN - 0.001)
  const along = (THIGH ** 2 - SHIN ** 2 + d * d) / (2 * d)
  const out = Math.sqrt(Math.max(0, THIGH ** 2 - along ** 2))
  const [ux, uy] = [dx / d, dy / d]
  return [hip[0] + ux * along - uy * out, hip[1] + uy * along + ux * out]
}

export function painted(g: THREE.BufferGeometry, colour: string): THREE.BufferGeometry {
  const c = new THREE.Color(colour)
  const count = g.getAttribute('position').count
  const colours = new Float32Array(count * 3)
  for (let i = 0; i < count; i++) c.toArray(colours, i * 3)
  g.setAttribute('color', new THREE.BufferAttribute(colours, 3))
  g.deleteAttribute('uv')
  return g
}

const UP = new THREE.Vector3(0, 1, 0)
const between = (a: THREE.Vector3, b: THREE.Vector3) =>
  new THREE.Matrix4().compose(
    a.clone().add(b).multiplyScalar(0.5),
    new THREE.Quaternion().setFromUnitVectors(UP, b.clone().sub(a).normalize()),
    new THREE.Vector3(1, 1, 1),
  )

/** A rounded rod from `a` to `b`. */
export function rod(a: Spot, b: Spot, r: number, colour: string, sides = 6) {
  const [p, q] = [new THREE.Vector3(...a), new THREE.Vector3(...b)]
  const g = new THREE.CapsuleGeometry(r, p.distanceTo(q), 2, sides)
  return painted(g.applyMatrix4(between(p, q)), colour)
}
export const ball = (at: Spot, size: Spot, colour: string) =>
  painted(new THREE.SphereGeometry(1, 12, 8).scale(...size).translate(...at), colour)
/** A ring of a shape: its middle, and half its size front to back and side to side. */
export type Ring = [at: Spot, deep: number, wide: number]

/** One smooth skin over `rings`, closed at both ends. */
export function skin(rings: Ring[], colour: string, sides = 14, steps = 3) {
  const path = new THREE.CatmullRomCurve3(rings.map(([at]) => new THREE.Vector3(...at)))
  const sizes = new THREE.CatmullRomCurve3(rings.map(([, d, w]) => new THREE.Vector3(d, w, 0)))
  const count = (rings.length - 1) * steps
  const [at, index]: number[][] = [[], []]
  for (let i = 0; i <= count; i++) {
    const [mid, size] = [path.getPoint(i / count), sizes.getPoint(i / count)]
    const on = path.getTangent(i / count)
    const side = new THREE.Vector3(0, 0, 1).addScaledVector(on, -on.z).normalize()
    const out = side.clone().cross(on)
    for (let k = 0; k < sides; k++) {
      const a = (k / sides) * 2 * Math.PI
      const p = mid.clone().addScaledVector(out, Math.cos(a) * size.x)
      at.push(...p.addScaledVector(side, Math.sin(a) * size.y).toArray())
      if (i === count) continue
      const [here, next] = [i * sides + k, i * sides + ((k + 1) % sides)]
      index.push(here, next, here + sides, next, next + sides, here + sides)
    }
  }
  for (const [end, first] of [
    [rings[0][0], 0],
    [rings[rings.length - 1][0], count * sides],
  ] as [Spot, number][]) {
    const tip = at.push(...end) / 3 - 1
    for (let k = 0; k < sides; k++) {
      const pair = [first + k, first + ((k + 1) % sides)]
      index.push(tip, ...(first ? pair : pair.reverse()))
    }
  }
  const g = new THREE.BufferGeometry()
  g.setAttribute('position', new THREE.Float32BufferAttribute(at, 3))
  g.setIndex(index)
  g.computeVertexNormals()
  return painted(g, colour)
}
const other = ([x, y, z]: Spot): Spot => [x, y, -z]
const middle = ([x, y]: Spot): Spot => [x, y, 0]

type Side = (p: Spot) => Spot

/** A bent tube through `points`. */
const tube = (points: Spot[], r: number, colour: string, steps: number, sides = 7) =>
  painted(
    new THREE.TubeGeometry(new THREE.CatmullRomCurve3(points.map((p) => new THREE.Vector3(...p))), steps, r, sides),
    colour,
  )

/** Half of a set of drop bars, with its brake. */
function barOf(on: Side) {
  const z = HOOD
  const [x, y] = CLAMP
  return [
    // Out along the top, round to the front, down and back to the end.
    tube(
      (
        [
          [x, y, 0],
          [x, y, 0.09],
          [x + 0.004, y, 0.165],
          [x + 0.035, y, 0.198],
          [x + 0.075, y - 0.005, z],
          [x + 0.103, y - 0.04, z],
          [x + 0.092, y - 0.09, z + 0.005],
          [x + 0.05, y - 0.122, z + 0.01],
          [x - 0.03, y - 0.13, z + 0.012],
        ] as Spot[]
      ).map(on),
      0.0145,
      TAPE,
      22,
    ),
    ball(on([x - 0.031, y - 0.13, z + 0.012]), [0.008, 0.016, 0.016], METAL),
    // The hood, its horn at the front, and the lever.
    skin(
      [
        [on([x + 0.06, y + 0.005, z]), 0.014, 0.014],
        [on([x + 0.095, y + 0.014, z]), 0.018, 0.016],
        [on([x + 0.135, y + 0.03, z]), 0.017, 0.015],
        [on([x + 0.155, y + 0.052, z]), 0.012, 0.012],
      ],
      '#0c0e10',
      8,
      2,
    ),
    tube(
      (
        [
          [x + 0.142, y + 0.018, z],
          [x + 0.153, y - 0.03, z + 0.003],
          [x + 0.143, y - 0.085, z + 0.007],
        ] as Spot[]
      ).map(on),
      0.0065,
      METAL,
      6,
      5,
    ),
  ]
}

/** A gloved hand over the hood: fingers down its outside, thumb round the inside. */
function handOf(on: Side) {
  const [x, y, z] = WRIST
  const finger = (k: number) => {
    // The first is furthest forward, and the longest reach to the lever.
    const back = k * 0.019
    const root: Spot = [x + 0.097 - back, y - 0.006, z + 0.022]
    const bend: Spot = [x + 0.106 - back, y - 0.028, z + 0.031]
    const tip: Spot = [x + 0.108 - back, y - 0.06 + k * 0.004, z + 0.018]
    return [rod(on(root), on(bend), 0.0105, GLOVE), rod(on(bend), on(tip), 0.009, SKIN)]
  }
  return [
    // The cuff and the back of the hand, flat and a little wider at the knuckles.
    skin(
      [
        [on([x - 0.018, y + 0.006, z]), 0.027, 0.029],
        [on([x + 0.02, y + 0.004, z]), 0.021, 0.032],
        [on([x + 0.06, y, z + 0.002]), 0.019, 0.036],
        [on([x + 0.098, y - 0.006, z + 0.002]), 0.013, 0.03],
      ],
      GLOVE,
      10,
      2,
    ),
    ...[0, 1, 2, 3].flatMap(finger),
    rod(on([x + 0.03, y - 0.004, z - 0.026]), on([x + 0.062, y - 0.02, z - 0.034]), 0.012, GLOVE),
    rod(on([x + 0.062, y - 0.02, z - 0.034]), on([x + 0.086, y - 0.036, z - 0.026]), 0.0095, SKIN),
  ]
}

const sideOf = (k: number): Side => (p) => (k ? other(p) : p)

/** An arm down to the bars: the right, then the left. */
function armOf(k: number, colour: string) {
  const on = sideOf(k)
  return mergeGeometries([
    // The sleeve starts inside the shirt, so the shoulder is round.
    skin(
      [
        [on([0.17, 1.34, 0.1]), 0.05, 0.05],
        [on([0.24, 1.335, 0.15]), 0.07, 0.064],
        [on([0.3, 1.265, 0.192]), 0.06, 0.054],
        [on([0.345, 1.195, 0.216]), 0.052, 0.049],
      ],
      colour,
      10,
    ),
    skin(
      [
        [on([0.32, 1.24, 0.206]), 0.04, 0.04],
        [on(ELBOW), 0.037, 0.036],
        [on([0.46, 1.07, 0.225]), 0.036, 0.034],
        [on(WRIST), 0.024, 0.026],
      ],
      SKIN,
      8,
    ),
    ...handOf(on),
  ])
}

/** The two halves of an arm that waves, each up from its joint, and the open
 * hand on the second with its palm forwards. */
const UPPER = Math.hypot(...ELBOW.map((v, k) => v - SHOULDER[k]))
const FORE = 0.235
function wavingArm(colour: string) {
  const upper = [
    skin([[[0, -0.03, 0], 0.056, 0.056], [[0, 0.05, 0], 0.062, 0.06], [[0, UPPER * 0.72, 0], 0.052, 0.05]], colour, 10),
    skin([[[0, UPPER * 0.6, 0], 0.041, 0.041], [[0, UPPER, 0], 0.038, 0.037], [[0, UPPER + 0.02, 0], 0.03, 0.03]], SKIN, 8),
  ]
  const y = FORE
  const fingers = [-0.03, -0.01, 0.01, 0.03].flatMap((z, i) => {
    const long = [0.062, 0.075, 0.072, 0.052][i]
    const at = (d: number): Spot => [0.004 + d * 0.12, y + 0.09 + d, z * (1 + d * 5)]
    return [rod(at(0), at(long * 0.5), 0.0105, GLOVE), rod(at(long * 0.5), at(long), 0.009, SKIN)]
  })
  const lower = [
    skin([[[0, -0.02, 0], 0.03, 0.03], [[0, 0.02, 0], 0.038, 0.037], [[0, 0.09, 0], 0.037, 0.035], [[0, y, 0], 0.024, 0.027]], SKIN, 10),
    skin([[[0, y - 0.025, 0], 0.031, 0.034], [[0, y + 0.02, 0], 0.024, 0.031], [[0, y + 0.06, 0], 0.017, 0.041], [[0, y + 0.1, 0], 0.012, 0.038]], GLOVE, 10, 2),
    ...fingers,
    // The thumb, on the side of the head.
    rod([0.006, y + 0.03, -0.028], [0.012, y + 0.062, -0.056], 0.012, GLOVE),
    rod([0.012, y + 0.062, -0.056], [0.016, y + 0.088, -0.066], 0.0095, SKIN),
  ]
  return [mergeGeometries(upper), mergeGeometries(lower)]
}

/** Which way each half points, on the bars and held up. */
const way = (a: Spot, b: Spot) => new THREE.Vector3(...b).sub(new THREE.Vector3(...a)).normalize()
const DOWN = [way(SHOULDER, ELBOW), way(ELBOW, WRIST)]
const RAISED = [new THREE.Vector3(0.55, -0.12, 0.62).normalize(), new THREE.Vector3(0.2, 0.96, 0.16).normalize()]
/** Seconds to raise a hand most of the way, and its beat, radians a second. */
const RAISE_S = 0.18
const BEAT = 11

const STRAP = '#0b0d0e'
/** The helmet, what holds it on, and the dial that tightens it. */
function helmet() {
  const strap = (z: number) => {
    const under: Spot = [0.4, 1.5, z * 0.071]
    return [
      tube([[0.445, 1.6, z * 0.086], [0.425, 1.55, z * 0.081], under], 0.0036, STRAP, 5, 4),
      tube([[0.325, 1.585, z * 0.088], [0.36, 1.54, z * 0.084], under], 0.0036, STRAP, 5, 4),
      tube([under, [0.412, 1.466, z * 0.05], [0.42, 1.446, 0]], 0.0036, STRAP, 6, 4),
    ]
  }
  return [
    helmetOf(),
    ...strap(1),
    ...strap(-1),
    // Round the back of the head.
    tube([[0.33, 1.57, -0.078], [0.296, 1.55, -0.05], [0.28, 1.543, 0], [0.296, 1.55, 0.05], [0.33, 1.57, 0.078]], 0.007, STRAP, 12, 5),
    ball([0.275, 1.543, 0], [0.01, 0.017, 0.017], '#2b3035'),
  ]
}

/** Everything else that keeps still on the bike. */
export function bodyOf(colour: string) {
  const [hub, head, saddle]: Spot[] = [middle(HUB), [0.44, 0.88, 0], [-0.17, 0.93, 0]]
  // Lower than the middle of the head, to look out from under the helmet.
  const { flesh, mouth, glasses } = faceOf([0.385, 1.545, 0], [0.1, 0.12, 0.08])
  const face = [
    ...lumps(flesh).map((g) => painted(g, SKIN)),
    ...lumps(mouth).map((g) => painted(g.translate(-0.013, 0, 0), '#8e4a40')),
    ...lumps(glasses).map((g) => painted(g, '#0d1013')),
  ]
  return mergeGeometries([
    // The bike.
    rod(hub, head, 0.024, DARK),
    rod(hub, saddle, 0.02, DARK),
    rod([-0.14, 0.82, 0], head, 0.02, DARK),
    rod(REAR, hub, 0.014, DARK),
    rod(REAR, [-0.14, 0.82, 0], 0.012, DARK),
    rod(FRONT, head, 0.018, DARK),
    rod([0.44, 0.92, 0], CLAMP, 0.018, DARK),
    rod([CLAMP[0], CLAMP[1], -0.03], [CLAMP[0], CLAMP[1], 0.03], 0.021, DARK, 8),
    rod([-0.29, 0.95, 0], [-0.06, 0.95, 0], 0.045, DARK),
    // The rider.
    skin(
      [
        [[-0.235, 0.98, 0], 0.05, 0.07],
        [[-0.19, 1.01, 0], 0.115, 0.155],
        [[-0.13, 1.06, 0], 0.118, 0.158],
        [[-0.09, 1.1, 0], 0.09, 0.13],
      ],
      DARK,
    ),
    // The shirt: over the hips, in at the waist, out to the shoulders.
    skin(
      [
        [[-0.13, 1.075, 0], 0.128, 0.166],
        [[-0.05, 1.16, 0], 0.118, 0.152],
        [[0.05, 1.25, 0], 0.118, 0.164],
        [[0.15, 1.325, 0], 0.113, 0.19],
        [[0.235, 1.38, 0], 0.088, 0.186],
        [[0.285, 1.42, 0], 0.062, 0.108],
        [[0.305, 1.455, 0], 0.052, 0.058],
      ],
      colour,
      18,
    ),
    ...barOf(sideOf(0)),
    ...barOf(sideOf(1)),
    skin(
      [
        [[0.26, 1.4, 0], 0.045, 0.05],
        [[0.315, 1.465, 0], 0.044, 0.047],
        [[0.36, 1.53, 0], 0.046, 0.048],
      ],
      SKIN,
      10,
    ),
    ball([0.385, 1.565, 0], [0.1, 0.12, 0.08], SKIN),
    ...face,
    ...helmet(),
  ])
}

function wheelOf() {
  const spokes = Array.from({ length: 7 }, (_, i) => {
    const a = (i / 7) * Math.PI
    const [x, y] = [Math.cos(a) * WHEEL, Math.sin(a) * WHEEL]
    return rod([-x, -y, 0], [x, y, 0], 0.003, '#8d979c', 3)
  })
  return mergeGeometries([
    painted(new THREE.TorusGeometry(WHEEL - 0.016, 0.016, 6, 28), DARK),
    painted(new THREE.TorusGeometry(WHEEL - 0.045, 0.012, 4, 28), '#5b6468'),
    ...spokes,
  ])
}

interface Rider {
  group: THREE.Group
  /** Shapes of this rider's own, in their colours. */
  own: THREE.BufferGeometry[]
  /** The right arm, then the left; and one to wave in place of either. */
  arms: THREE.Mesh[]
  waving: THREE.Group
  /** How far up it is, and for how long. */
  wave: number
  time: number
  wheels: THREE.Mesh[]
  /** Thigh, shin and shoe of the right leg, then the left. */
  legs: THREE.Mesh[][]
  light: THREE.Mesh
  at: Seen
  spin: number
  pedal: number
  lean: number
}

export function createRiders(scene: THREE.Scene) {
  const solid = new THREE.MeshStandardMaterial({ vertexColors: true, roughness: 0.7 })
  const ghostly = new THREE.MeshStandardMaterial({
    color: 0xdfeeff,
    emissive: 0x9fc4e8,
    emissiveIntensity: 0.5,
    transparent: true,
    opacity: 0.62,
  })
  const red = new THREE.MeshBasicMaterial({ color: new THREE.Color(5, 0.12, 0.08) })
  const wheel = wheelOf()
  const thigh = mergeGeometries([
    rod([0, 0.02, 0], [0, 0.3, 0], 0.075, DARK, 8),
    rod([0, 0.28, 0], [0, THIGH, 0], 0.056, SKIN, 8),
  ])
  const shin = mergeGeometries([
    rod([0, 0, 0], [0, 0.26, 0], 0.052, SKIN, 8),
    rod([0, 0.24, 0], [0, SHIN, 0], 0.036, '#f4f7f8', 8),
  ])
  const shoe = rod([-0.07, -0.03, 0], [0.12, -0.05, 0], 0.036, '#f4f7f8')
  const lamp = new THREE.SphereGeometry(0.028, 8, 6)
  const shared = [wheel, thigh, shin, shoe, lamp]
  const riders = new Map<string, Rider>()

  function add(who: Seen): Rider {
    const material = who.ghost ? ghostly : solid
    const group = new THREE.Group()
    // Turned to the road first, then up the hill, then into the bend.
    group.rotation.order = 'YZX'
    const mesh = (g: THREE.BufferGeometry, at: Spot = [0, 0, 0]) => {
      const m = new THREE.Mesh(g, material)
      m.position.set(...at)
      m.castShadow = !who.ghost
      fleeting(m)
      group.add(m)
      return m
    }
    const own = [bodyOf(who.colour), armOf(0, who.colour), armOf(1, who.colour), ...wavingArm(who.colour)]
    mesh(own[0])
    const arms = [mesh(own[1]), mesh(own[2])]
    const waving = new THREE.Group()
    waving.add(mesh(own[3]), mesh(own[4]))
    group.add(waving)
    const wheels = [mesh(wheel, REAR), mesh(wheel, FRONT)]
    const legs = [0, 1].map(() => [mesh(thigh), mesh(shin), mesh(shoe)])
    const light = new THREE.Mesh(lamp, red)
    light.position.set(-0.24, 0.84, 0)
    group.add(light)
    scene.add(group)
    // No two in step.
    const pedal = who.name.length * 1.7 + who.name.charCodeAt(0)
    return { group, own, arms, waving, wave: 0, time: 0, wheels, legs, light, at: { ...who }, spin: 0, pedal, lean: 0 }
  }

  function remove(name: string, r: Rider) {
    scene.remove(r.group)
    for (const g of r.own) g.dispose()
    riders.delete(name)
  }

  /** Raise a hand from the bars, or put it back. */
  function hail(r: Rider, dt: number) {
    const wanted = r.at.wave ?? 0
    // One hand comes down before the other goes up.
    const to = wanted * r.wave < 0 ? 0 : wanted
    r.wave = lerp(r.wave, to, 1 - Math.exp(-dt / RAISE_S))
    if (!to && Math.abs(r.wave) < 0.02) r.wave = 0
    r.time = r.wave ? r.time + dt : 0
    const up = Math.abs(r.wave)
    r.waving.visible = up > 0
    r.arms.forEach((arm, k) => (arm.visible = !up || r.wave > 0 !== (k === 0)))
    if (r.at.own) for (const part of r.group.children) part.visible = part === r.waving && up > 0
    if (!up) return
    // The left is the right in a mirror.
    r.waving.scale.z = Math.sign(r.wave)
    const [upper, lower] = r.waving.children
    // Nobody's arm has a shadow without the rest of them.
    for (const part of [upper, lower]) part.castShadow = !r.at.own && !r.at.ghost
    const [one, two] = DOWN.map((from, k) => from.clone().lerp(RAISED[k], up).normalize())
    two.z += 0.3 * up * Math.sin(r.time * BEAT)
    upper.position.set(...SHOULDER)
    upper.quaternion.setFromUnitVectors(UP, one)
    lower.position.copy(upper.position).addScaledVector(one, UPPER)
    lower.quaternion.setFromUnitVectors(UP, two.normalize())
  }

  function pose(r: Rider) {
    r.wheels.forEach((w) => (w.rotation.z = -r.spin))
    r.legs.forEach(([upper, lower, foot], k) => {
      const z = k ? -HIP[2] : HIP[2]
      const a = r.pedal + k * Math.PI
      const ankle: [number, number] = [
        HUB[0] + CRANK * Math.cos(a) - 0.05,
        HUB[1] - CRANK * Math.sin(a) + 0.09,
      ]
      const [x, y] = knee([HIP[0], HIP[1]], ankle)
      const bone = (m: THREE.Mesh, from: [number, number], to: [number, number]) => {
        m.position.set(from[0], from[1], z)
        m.rotation.z = Math.atan2(to[1] - from[1], to[0] - from[0]) - Math.PI / 2
      }
      bone(upper, [HIP[0], HIP[1]], [x, y])
      bone(lower, [x, y], ankle)
      foot.position.set(ankle[0], ankle[1], z)
      foot.rotation.z = -0.25 - 0.2 * Math.sin(a)
    })
  }

  return {
    /** Draw everyone in `seen` and nobody else. */
    draw(seen: Seen[], dt: number, dark: boolean, spot: (e: number, n: number) => [number, number]) {
      for (const [name, r] of riders)
        if (!seen.some((who) => who.name === name)) remove(name, r)
      for (const who of seen) {
        let r = riders.get(who.name)
        if (!r) riders.set(who.name, (r = add(who)))
        const from = r.at
        if (who.own || Math.hypot(who.e - from.e, who.n - from.n) > JUMP) r.at = { ...who }
        else {
          // All at one rate, height too, or their wheels would leave a slope.
          const t = 1 - Math.exp(-dt / LAG)
          const turn = Math.atan2(
            Math.sin(who.heading - from.heading),
            Math.cos(who.heading - from.heading),
          )
          const by = turn * (1 - Math.exp(-dt / TURN_LAG))
          r.at = {
            ...who,
            e: lerp(from.e, who.e, t),
            n: lerp(from.n, who.n, t),
            up: lerp(from.up, who.up, t),
            pitch: lerp(from.pitch, who.pitch, t),
            heading: from.heading + by,
          }
          const went = Math.hypot(r.at.e - from.e, r.at.n - from.n)
          const speed = dt > 0 ? went / dt : 0
          r.spin = (r.spin + went / WHEEL) % (2 * Math.PI)
          const turns = who.cadence === undefined ? (speed > 0.6 ? CADENCE : 0) : who.cadence / 60
          r.pedal = (r.pedal + dt * turns * 2 * Math.PI) % (2 * Math.PI)
          const wanted = dt > 0 ? clamp((speed * by) / dt / 9.81, -0.35, 0.35) : 0
          r.lean = lerp(r.lean, wanted, 1 - Math.exp(-dt / 0.25))
        }
        const [x, z] = spot(r.at.e, r.at.n)
        r.group.position.set(x, r.at.up, z)
        r.group.rotation.set(-r.lean + 0.012 * Math.sin(r.pedal), r.at.heading, r.at.pitch)
        for (const part of r.group.children) part.visible = true
        r.light.visible = dark && !who.ghost
        pose(r)
        hail(r, dt)
      }
    },
    dispose() {
      for (const [name, r] of riders) remove(name, r)
      for (const g of shared) g.dispose()
      for (const m of [solid, ghostly, red]) m.dispose()
    },
  }
}
