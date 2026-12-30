// Trees, hedges and grass, all made here from leaf pictures.
import * as THREE from 'three'
import { canvas, cutout, geometry, picture, plant, type Pen } from './draw'
import { sward, type Leaf, type Look } from './season'
import { lerp, Mesher, rng, type Point } from './util'

/** Bare twigs, forking outwards from the middle. */
function twigs(seed: number, g: Pen, size: number) {
  const r = rng(seed + 100)
  g.lineCap = 'round'
  const grow = (x: number, y: number, a: number, long: number, thick: number) => {
    const [tx, ty] = [x + Math.cos(a) * long, y + Math.sin(a) * long]
    g.strokeStyle = `hsl(${30 + r() * 12} ${6 + r() * 6}% ${17 + r() * 15}%)`
    g.lineWidth = thick
    g.beginPath()
    g.moveTo(x, y)
    const bow = (r() - 0.5) * long * 0.3
    g.quadraticCurveTo((x + tx) / 2 - Math.sin(a) * bow, (y + ty) / 2 + Math.cos(a) * bow, tx, ty)
    g.stroke()
    if (thick < 1.5) return
    for (const side of [-1, 1]) grow(tx, ty, a + side * (0.2 + r() * 0.5), long * (0.68 + r() * 0.2), thick * 0.72)
    if (r() < 0.25) grow((x + tx) / 2, (y + ty) / 2, a + (r() < 0.5 ? -1 : 1) * (0.5 + r() * 0.5), long * 0.6, thick * 0.6)
  }
  for (let i = 0; i < 3; i++) grow(size / 2, size / 2, i * 2.094 + r() * 1.2, size * 0.16, 3.8)
}

interface Spray {
  n?: number
  size?: number
  len?: Point
  thin?: number
  /** How many of them are out, 0 to 1. */
  amount?: number
  turned?: number
  /** White flowers among them, 0 to 1. */
  may?: number
}

function leaves(seed: number, hues: Point[], { n = 150, size = 256, len = [13, 22], thin = 0.55, amount = 1, turned = 0, may = 0 }: Spray = {}) {
  const r = rng(seed)
  const [c, g] = canvas(size)
  if (amount < 1) twigs(seed, g, size)
  for (let i = 0; i < Math.round(n * amount); i++) {
    const a = r() * Math.PI * 2
    const d = Math.sqrt(r()) * size * 0.42
    const l = len[0] + r() * (len[1] - len[0])
    const [h, s, v] = hues[Math.floor(r() * hues.length)]
    // Later leaves lie on top and catch more light.
    const light = v * (0.62 + 0.5 * (i / n)) + r() * 5
    g.save()
    g.translate(size / 2 + Math.cos(a) * d, size / 2 + Math.sin(a) * d)
    g.rotate(r() * Math.PI * 2)
    g.fillStyle = `hsl(${h + r() * 12 - 6} ${s}% ${light}%)`
    g.beginPath()
    g.ellipse(0, 0, l / 2, (l / 2) * thin, 0, 0, Math.PI * 2)
    g.fill()
    g.restore()
  }
  for (let i = 0; i < 9 * may; i++) {
    const a = r() * Math.PI * 2
    const d = Math.sqrt(r()) * size * 0.4
    for (let k = 0; k < 9; k++) {
      g.fillStyle = `hsl(52 ${14 + r() * 10}% ${78 + r() * 14}%)`
      g.beginPath()
      g.arc(size / 2 + Math.cos(a) * d + (r() - 0.5) * 20, size / 2 + Math.sin(a) * d + (r() - 0.5) * 20, 2.6 + r() * 1.6, 0, 7)
      g.fill()
    }
  }
  const leaf = [[58, 124], [82, 82], [34, 30]].map(([green, gold]) => lerp(green, gold, turned))
  return cutout(c, g, [62, 58, 52].map((v, k) => Math.round(lerp(v, leaf[k], amount))))
}

const bark = () => {
  const r = rng(5)
  const [c, g] = canvas(64, 256)
  g.fillStyle = '#6a5a48'
  g.fillRect(0, 0, 64, 256)
  for (let i = 0; i < 260; i++) {
    g.fillStyle = `rgba(${r() < 0.5 ? '40,32,24' : '150,136,116'},${0.15 + r() * 0.3})`
    g.fillRect(r() * 64, r() * 256, 1 + r() * 3, 10 + r() * 40)
  }
  return picture(c, { repeat: true })
}

function limb(m: Mesher, a: Point, b: Point, ra: number, rb: number, sides = 7) {
  const [A, B] = [new THREE.Vector3().fromArray(a), new THREE.Vector3().fromArray(b)]
  const dir = B.clone().sub(A)
  const up = Math.abs(dir.y) > dir.length() * 0.9 ? new THREE.Vector3(1, 0, 0) : new THREE.Vector3(0, 1, 0)
  const x = new THREE.Vector3().crossVectors(dir, up).normalize()
  const z = new THREE.Vector3().crossVectors(dir, x).normalize()
  const ring = (at: THREE.Vector3, rad: number, v: number) =>
    Array.from({ length: sides + 1 }, (_, i) => {
      const t = (i / sides) * Math.PI * 2
      const n = x.clone().multiplyScalar(Math.cos(t)).addScaledVector(z, Math.sin(t))
      return m.vert(at.clone().addScaledVector(n, rad).toArray(), n.toArray(), [i / sides, v])
    })
  const [lo, hi] = [ring(A, ra, 0), ring(B, rb, dir.length() / 3)]
  for (let i = 0; i < sides; i++) m.quad(lo[i], hi[i], hi[i + 1], lo[i + 1])
}

/** A card of leaves at `at`, facing any way, lit as part of a round crown. */
function card(
  m: Mesher,
  r: () => number,
  at: Point,
  size: number,
  centre: Point,
  shade: Point,
) {
  const q = new THREE.Quaternion().setFromEuler(new THREE.Euler(r() * 6.28, r() * 6.28, r() * 6.28))
  const n = new THREE.Vector3(at[0] - centre[0], at[1] - centre[1] + 0.25, at[2] - centre[2]).normalize()
  const id = [
    [-1, -1],
    [1, -1],
    [1, 1],
    [-1, 1],
  ].map(([x, y]) => {
    const p = new THREE.Vector3((x * size) / 2, (y * size) / 2, 0).applyQuaternion(q)
    return m.vert([at[0] + p.x, at[1] + p.y, at[2] + p.z], n.toArray(), [(x + 1) / 2, (y + 1) / 2], shade)
  })
  m.quad(id[0], id[1], id[2], id[3])
}

interface Habit {
  height: number
  spread: number
  trunk: number
  lobes: number
  cards: number
  size: number
  low?: number
  tall?: number
}

function tree(seed: number, { height, spread, trunk, lobes, cards, size, low = 0.28, tall = 1 }: Habit) {
  const r = rng(seed)
  const [wood, leaf] = [new Mesher(), new Mesher()]
  const top = height * (low + 0.18)
  const lean = [(r() - 0.5) * 0.6, (r() - 0.5) * 0.6]
  limb(wood, [0, -0.6, 0], [lean[0], top, lean[1]], trunk * 1.25, trunk * 0.7)
  const centre = [0, height * (low + (1 - low) * 0.45), 0]
  const blobs: [Point, number][] = []
  for (let i = 0; i < lobes; i++) {
    const a = (i / lobes) * Math.PI * 2 + r() * 0.8
    const up = (i % 3) / 2
    const out = spread * (0.62 - 0.38 * up) * (0.8 + r() * 0.35)
    const at = [Math.cos(a) * out, height * (low + 0.16 + (0.6 - low * 0.5) * up * tall) + r() * 0.8, Math.sin(a) * out]
    blobs.push([at, spread * (0.5 + r() * 0.16)])
    limb(wood, [lean[0] * 0.8, top * (0.75 + r() * 0.25), lean[1] * 0.8], at, trunk * 0.45, trunk * 0.12, 5)
  }
  blobs.push([[0, height * (1 - 0.2), 0], spread * 0.5])
  blobs.push([centre, spread * 0.55])
  for (let i = 0; i < cards; i++) {
    const [at, rad] = blobs[i % blobs.length]
    // Mostly on the skin of each lobe, where leaves are.
    const v = new THREE.Vector3(r() - 0.5, r() - 0.5, r() - 0.5).normalize().multiplyScalar(rad * (0.72 + r() * 0.3))
    v.y *= 0.8
    const p = [at[0] + v.x, Math.max(height * low * 0.8, at[1] + v.y), at[2] + v.z]
    const depth = Math.min(1, Math.hypot(p[0], (p[1] - centre[1]) * 0.8, p[2]) / spread)
    const ao = (0.42 + 0.58 * depth) * (0.72 + 0.28 * Math.min(1, p[1] / height + 0.25))
    const warm = 0.94 + r() * 0.12
    card(leaf, r, p, size * (0.8 + r() * 0.5), centre, [ao * warm, ao, ao * 0.95])
  }
  return {
    wood: geometry(wood.build()),
    leaf: geometry(leaf.build()),
    // Half the width of the square that holds it from any side.
    half: Math.max(spread * 1.35, height * 0.64),
  }
}

export interface Kind {
  map: Leaf
  wood: THREE.BufferGeometry
  leaf: THREE.BufferGeometry
  half: number
}

/** Garden flowers of many colours over their leaves. */
function border(look: Look): THREE.Texture {
  const [r, [c, g]] = [rng(43), canvas(256, 256)]
  for (let i = 0; i < 420; i++) {
    const x = 128 + (r() - 0.5) * 226
    const top = 90 + ((x - 128) / 113) ** 2 * 90
    const y = top + r() * (256 - top)
    const [hue, sat, light] = sward(look, [78 + r() * 40, 26 + r() * 16, 15 + (1 - y / 256) * 24 + r() * 9])
    g.fillStyle = `hsl(${hue} ${sat}% ${light}%)`
    g.beginPath()
    g.ellipse(x, y, 4 + r() * 5, 9 + r() * 11, (r() - 0.5) * 1.8, 0, 7)
    g.fill()
  }
  const blooms = [[336, 62, 62], [350, 70, 48], [274, 42, 56], [52, 82, 60], [0, 0, 92], [222, 52, 58], [18, 80, 58]]
  for (let i = 0; i < Math.round(85 * look.blooms); i++) {
    const x = 128 + (r() - 0.5) * 210
    const top = 70 + ((x - 128) / 113) ** 2 * 95
    const y = top + r() ** 1.4 * 110
    // In clumps of a colour.
    const [h, s, l] = blooms[Math.floor(x / 37 + r() * 1.4) % blooms.length]
    const size = 4 + r() * 4.5
    for (let k = 0; k < 5; k++) {
      g.fillStyle = `hsl(${h} ${s}% ${l - 10 + r() * 16}%)`
      g.beginPath()
      g.arc(x + Math.cos(k * 1.257) * size * 0.6, y + Math.sin(k * 1.257) * size * 0.6, size * 0.62, 0, 7)
      g.fill()
    }
    g.fillStyle = 'hsl(48 60% 45%)'
    g.beginPath()
    g.arc(x, y, size * 0.3, 0, 7)
    g.fill()
  }
  return cutout(c, g, [70, 90, 48])
}

export function createPlants(renderer: THREE.WebGLRenderer, look: Look) {
  const { oak, ash, thorn } = look.leaves
  const THORN = { n: 260, len: [8, 14] }
  const maps: Record<Leaf, THREE.Texture> = {
    oak: leaves(1, oak.hues, oak),
    ash: leaves(2, ash.hues, { ...ash, len: [10, 24], thin: 0.36 }),
    thorn: leaves(3, thorn.hues, { ...thorn, ...THORN, may: look.may }),
  }
  // Garden hedges and bushes keep theirs all year.
  const evergreen = leaves(3, [[76, 34, 24], [83, 32, 28], [70, 32, 22]], THORN)
  // Twigs cover less of each dot than leaves do.
  const bare = (leaf: Leaf) => look.leaves[leaf].amount < 0.6
  const cut = (leaf: Leaf) => lerp(0.16, 0.38, look.leaves[leaf].amount)
  const barks = bark()
  /** Cards of twigs overlap less than cards of leaves have to. */
  const some = (leaf: Leaf, cards: number) => Math.round(cards * lerp(0.6, 1, look.leaves[leaf].amount))
  const kinds: Kind[] = [
    { map: 'oak', ...tree(11, { height: 13, spread: 5.6, trunk: 0.42, lobes: 9, cards: some('oak', 460), size: 2.3 }) },
    { map: 'oak', ...tree(12, { height: 11, spread: 5.0, trunk: 0.36, lobes: 7, cards: some('oak', 400), size: 2.2, low: 0.22 }) },
    { map: 'ash', ...tree(13, { height: 15.5, spread: 4.4, trunk: 0.3, lobes: 9, cards: some('ash', 420), size: 2.1, low: 0.32, tall: 1.12 }) },
    { map: 'ash', ...tree(14, { height: 9, spread: 3.2, trunk: 0.2, lobes: 6, cards: some('ash', 260), size: 1.8, low: 0.25 }) },
    { map: 'thorn', ...tree(15, { height: 4.6, spread: 2.5, trunk: 0.12, lobes: 6, cards: some('thorn', 230), size: 1.35, low: 0.08 }) },
  ]
  // Where whole plants give way to pictures; the detail level moves these.
  const FADE = { value: new THREE.Vector2(95, 125) }
  const HEDGE = { value: new THREE.Vector2(80, 110) }
  const GRASS = { value: new THREE.Vector2(38, 62) }
  const wood = plant(new THREE.MeshLambertMaterial({ map: barks }), { sway: 0.004, going: 'thin', fade: FADE })
  const foliage = (leaf: Leaf) =>
    plant(new THREE.MeshLambertMaterial({ map: maps[leaf], alphaTest: cut(leaf), side: THREE.DoubleSide, vertexColors: true }), { sway: 0.008, going: 'leaves', fade: FADE, pictured: true })
  const leafy: Record<Leaf, THREE.Material> = { oak: foliage('oak'), ash: foliage('ash'), thorn: foliage('thorn') }

  // Each kind photographed from the side, for the ones far away.
  const SHOT = 256
  const shots = new THREE.WebGLRenderTarget(SHOT * kinds.length, SHOT * 2, { samples: 4, generateMipmaps: true, minFilter: THREE.LinearMipmapLinearFilter })
  {
    const scene = new THREE.Scene()
    const cam = new THREE.OrthographicCamera(-1, 1, 1, 0, -60, 60)
    const [tone, colour, alpha] = [renderer.toneMapping, renderer.getClearColor(new THREE.Color()), renderer.getClearAlpha()]
    renderer.toneMapping = THREE.NoToneMapping
    const { amount, turned } = oak
    const between = [[0.035, 0.12], [0.06, 0.055], [0.018, 0.012]].map(([a, b]) => amount * lerp(a, b, turned))
    renderer.setClearColor(new THREE.Color(between[0], between[1], between[2]), 0)
    renderer.setRenderTarget(shots)
    renderer.clear()
    kinds.forEach((k, i) => {
      for (const row of [0, 1]) {
        scene.clear()
        const group = new THREE.Group()
        group.add(new THREE.Mesh(k.wood, new THREE.MeshBasicMaterial({ map: barks, color: 0x9a9a9a })))
        // Twigs are thinner than a dot here: they add up, and the sky shows through.
        const see = bare(k.map) ? { transparent: true, depthWrite: false } : { alphaTest: cut(k.map) }
        group.add(new THREE.Mesh(k.leaf, new THREE.MeshBasicMaterial({ map: maps[k.map], ...see, side: THREE.DoubleSide, vertexColors: true })))
        group.rotation.y = row * 1.9
        scene.add(group)
        Object.assign(cam, { left: -k.half, right: k.half, bottom: -0.4, top: k.half * 2 - 0.4 })
        cam.updateProjectionMatrix()
        shots.viewport.set(i * SHOT, row * SHOT, SHOT, SHOT)
        shots.scissor.set(i * SHOT, row * SHOT, SHOT, SHOT)
        shots.scissorTest = true
        renderer.setRenderTarget(shots)
        renderer.autoClear = false
        renderer.render(scene, cam)
      }
    })
    renderer.autoClear = true
    renderer.setRenderTarget(null)
    renderer.setClearColor(colour, alpha)
    renderer.toneMapping = tone
  }

  // Hedge: 2.4 m of it, leaves on the outside of a box, about 1.5 m high.
  const hedge = (() => {
    const [m, r] = [new Mesher(), rng(31)]
    for (let i = 0; i < Math.round(120 * lerp(0.85, 1, thorn.amount)); i++) {
      const side = r()
      const x = (r() - 0.5) * 2.7
      let y = 0.1 + r() * 1.35
      let z: number
      let n: Point
      if (side < 0.38) [z, n] = [0.5 + r() * 0.12, [0, 0.35, 1]]
      else if (side < 0.76) [z, n] = [-0.5 - r() * 0.12, [0, 0.35, -1]]
      else [y, z, n] = [1.42 + r() * 0.22, (r() - 0.5) * 1.0, [0, 1, (r() - 0.5) * 0.8]]
      const ao = 0.42 + 0.58 * Math.min(1, y / 1.3)
      card(m, r, [x, y, z], 0.62 + r() * 0.3, [x - n[0], y - n[1], z - n[2]], [ao, ao, ao * 0.95])
    }
    return geometry(m.build())
  })()
  // The same clipped, for gardens: leaves just clear of the solid middle.
  const clipped = (() => {
    const [m, r] = [new Mesher(), rng(32)]
    for (let i = 0; i < 44; i++) {
      const side = r()
      const x = (r() - 0.5) * 2.3
      const at = side < 0.35 ? [x, 0.15 + r() * 1.1, 0.42] : side < 0.7 ? [x, 0.15 + r() * 1.1, -0.42] : [x, 1.3, (r() - 0.5) * 0.7]
      const n = side < 0.35 ? [0, 0.35, 1] : side < 0.7 ? [0, 0.35, -1] : [0, 1, 0]
      const ao = 0.5 + 0.5 * Math.min(1, at[1] / 1.1)
      card(m, r, at, 0.6 + r() * 0.2, at.map((v, k) => v - n[k]), [ao, ao, ao * 0.95])
    }
    return geometry(m.build())
  })()
  /** A round bush, 1 m high. */
  const shrub = (() => {
    const [m, r] = [new Mesher(), rng(33)]
    for (let i = 0; i < 46; i++) {
      const v = new THREE.Vector3(r() - 0.5, r() * 0.75 - 0.2, r() - 0.5).normalize().multiplyScalar(0.34 + r() * 0.14)
      const ao = 0.45 + 0.55 * Math.min(1, (v.y + 0.45) / 0.7)
      card(m, r, [v.x, v.y + 0.42, v.z], 0.4 + r() * 0.2, [0, 0.35, 0], [ao, ao, ao * 0.95])
    }
    return geometry(m.build())
  })()
  const outside = (map: THREE.Texture, alphaTest: number) =>
    plant(new THREE.MeshLambertMaterial({ map, alphaTest, side: THREE.DoubleSide, vertexColors: true }), { sway: 0.006, going: 'tuck', fade: HEDGE })
  const [hedgeLeaf, gardenLeaf] = [outside(maps.thorn, cut('thorn')), outside(evergreen, 0.38)]

  // Grass: three crossed cards of blades.
  const css = (...summer: number[]) => {
    const [h, s, l] = sward(look, summer)
    return `hsl(${h} ${s}% ${l}%)`
  }
  const seeded = look.parsley === 'seed'
  const blades = (seed: number, flowers: boolean) => {
    const r = rng(seed)
    const [c, g] = canvas(256, 256)
    for (let i = 0; i < 95; i++) {
      const x = 20 + r() * 216
      const h = 90 + r() * 140
      const bend = (r() - 0.5) * 70
      const light = 22 + r() * 22
      const shade = g.createLinearGradient(0, 256, 0, 256 - h)
      shade.addColorStop(0, css(78, 32, light * 0.6))
      shade.addColorStop(1, css(64 + r() * 22, 28 + r() * 14, light + 12))
      g.fillStyle = shade
      g.beginPath()
      g.moveTo(x - 3.5, 256)
      g.quadraticCurveTo(x - 2, 256 - h * 0.6, x + bend, 256 - h)
      g.quadraticCurveTo(x + 3, 256 - h * 0.6, x + 3.5, 256)
      g.fill()
    }
    if (flowers)
      for (let i = 0; i < 7; i++) {
        const [x, y] = [30 + r() * 196, 15 + r() * 70]
        g.strokeStyle = seeded ? 'hsl(36 28% 34%)' : 'hsl(88 30% 34%)'
        g.lineWidth = 2
        g.beginPath()
        g.moveTo(x, y)
        g.lineTo(x + (r() - 0.5) * 20, 256)
        g.stroke()
        for (let k = 0; k < 20; k++) {
          g.fillStyle = seeded ? `hsl(32 30% ${26 + r() * 14}%)` : `hsl(58 22% ${72 + r() * 14}%)`
          g.beginPath()
          g.arc(x + (r() - 0.5) * 34, y + (r() - 0.5) * 12, 1.7, 0, 7)
          g.fill()
        }
      }
    return cutout(c, g, [88, 110, 48])
  }
  const tuft = (w: number, h: number) => {
    const m = new Mesher()
    for (let i = 0; i < 3; i++) {
      const a = (i / 3) * Math.PI
      const [x, z] = [(Math.cos(a) * w) / 2, (Math.sin(a) * w) / 2]
      const [lo, hi] = [[0.62, 0.62, 0.6], [1, 1, 1]]
      m.quad(
        m.vert([-x, -0.05, -z], [0, 1, 0], [0, 0], lo),
        m.vert([x, -0.05, z], [0, 1, 0], [1, 0], lo),
        m.vert([x, h, z], [0, 1, 0], [1, 1], hi),
        m.vert([-x, h, -z], [0, 1, 0], [0, 1], hi),
      )
    }
    return geometry(m.build())
  }
  const grassy = (map: THREE.Texture) => plant(new THREE.MeshLambertMaterial({ map, alphaTest: 0.32, side: THREE.DoubleSide, vertexColors: true }), { sway: 0.11, going: 'sink', fade: GRASS })
  return {
    /** In the order of the kinds in `square.ts`. */
    kinds,
    /** For each kind, whether the sky shows through it. */
    bare: kinds.map((k) => bare(k.map)),
    wood,
    leafy,
    /** Side by side, two views of each. */
    shots: shots.texture,
    FADE,
    HEDGE,
    GRASS,
    hedge: { geometry: hedge, material: hedgeLeaf },
    clipped: { geometry: clipped, material: gardenLeaf },
    shrub: { geometry: shrub, material: gardenLeaf },
    grass: { geometry: tuft(0.95, 0.42), material: grassy(blades(41, false)) },
    parsley: { geometry: tuft(1.0, 0.85), material: grassy(blades(42, look.parsley !== 'none')) },
    flowers: { geometry: tuft(0.95, 0.75), material: plant(new THREE.MeshLambertMaterial({ map: border(look), alphaTest: 0.32, side: THREE.DoubleSide, vertexColors: true }), { sway: 0.05, going: 'sink', fade: GRASS }) },
  }
}
