// The live world of the first- and third-person views: squares of scenery that come and go round the
// rider, and the hills beyond them.
import * as THREE from 'three'
import type { Done, Job } from './build.worker'
import BuildWorker from './build.worker?worker'
import { CLEARING, geometry, picture, SAMPLES, wind } from './draw'
import { farTrees, treeMaterial, treeShade } from './far-trees'
import { lightOn, type Hour } from './hour'
import { createAnimals } from './animals'
import { createBirds } from './birds'
import { createCars } from './cars'
import { createFigures, type Figure } from './figures'
import { createLeaves } from './leaves'
import { createMarks } from './marks'
import { WINDOWS } from './facades'
import { createMaterials, ground, NEAR } from './materials'
import { distanceTo, squaresNear } from './near'
import { draw as drawPeople, readWalks, walkersOn, type Walker } from './people'
import { createPlants } from './plants'
import { createRiders, type Seen } from './riders'
import { lookOf, shadeOf, type Look } from './season'
import { isWide } from './shade'
import { createSky } from './sky'
import { CELL, HEDGE, TREE, TUFT, type Built, type Cell } from './square'
import { TRAIL } from '../trail'
import type { StretchMark } from '../types'
import { createPost } from './post'
import { createFalling } from './falling'
import { EYE_M } from './eye'
import { buildRibbon, type Way } from './ribbon'
import { hash, SQUARE } from './util'
import { createMirror, MIRRORED } from './mirror'
import { ROOF, setRoofs } from './shelter'
import { SNOW } from './snow'
import { airNow, PUDDLES, puddles, RAIN, WET, type Air, type Weather } from './weather'

/** `glow`: round bright things, when it is dark enough to need it. `corners`:
 * shade in them. `soft`: how blurred the edges of shadows are.
 * `pixels`: the most drawn at once, however big the window.
 * `grass`: how far it is whole, and gone. It sinks into the ground between, which
 * looks like growing unless it is far off and slow; `tufts`, the share of them
 * drawn, pays for the distance. `drops`: of rain in the air, or flakes of snow. */
export const LEVELS = {
  low: { glow: false, corners: false, soft: 1, ratio: 0.8, pixels: 1.1e6, shadow: 1024, radius: 30, far: 150, tree: [28, 42], hedge: [22, 34], grass: [20, 65], tufts: 0.3, drops: 1800 },
  medium: { glow: true, corners: false, soft: 1, ratio: 1, pixels: 2.2e6, shadow: 2048, radius: 48, far: 240, tree: [36, 54], hedge: [34, 50], grass: [28, 80], tufts: 0.5, drops: 3500 },
  high: { glow: true, corners: true, soft: 2.5, ratio: 2, pixels: Infinity, shadow: 4096, radius: 95, far: 300, tree: [95, 125], hedge: [80, 110], grass: [40, 110], tufts: 1, drops: 7000 },
}
export type Level = keyof typeof LEVELS

/** Squares this near are built, and those further than this let go, metres. */
const BUILD_M = 800
const DROP_M = 1100
/** Squares being fetched and built at once. */
const AT_ONCE = 3
/** The hills are laid again once the rider is this far from their middle. */
const RELAY_M = 1500
/** Cells of whole plants built in one frame; more would be felt. */
const CELLS_A_FRAME = 2

/** Leaves overlap many times over seen from the sun, so this share of them
 * casts much the same shadow, in far less time. */
const SHADE_LEAVES = 0.25
const SHADE_HEDGE = 0.4

/** In third person, leaves this near the camera are out of the way: as far as
 * the bike. */
const CLEAR_M = 6

/** Where the scenery comes from. */
export interface Supply {
  square: (x: number, y: number) => Promise<ArrayBuffer>
  hills: (e: number, n: number) => Promise<ArrayBuffer>
}

/** Where to look from: metres east, north and up, and radians. */
export interface Eye {
  e: number
  n: number
  up: number
  /** Anticlockwise from east. */
  heading: number
  /** Upwards. */
  pitch: number
}

interface Plot {
  x: number
  y: number
  group: THREE.Group
  cells: (Cell & { planted: THREE.Group | null })[]
  people: Walker[]
  roofs: Float32Array[]
}

/** Builds things in the background, handing each back to whoever asked. */
class Builder {
  private worker = new BuildWorker()
  private waiting = new Map<number, (d: Done) => void>()
  private count = 0
  constructor(private day: number) {
    this.worker.onmessage = ({ data }: MessageEvent<Done>) => {
      this.waiting.get(data.id)?.(data)
      this.waiting.delete(data.id)
    }
    this.worker.onerror = (e) => {
      for (const [id, done] of this.waiting) done({ id, problem: e.message || 'worker failed' })
      this.waiting.clear()
    }
  }
  run(kind: Job['kind'], x: number, y: number, bytes: ArrayBuffer): Promise<Done> {
    const job: Job = { id: ++this.count, kind, x, y, day: this.day, bytes }
    return new Promise((done) => {
      this.waiting.set(job.id, done)
      this.worker.postMessage(job, [bytes])
    })
  }
  stop() {
    this.worker.terminate()
  }
}

/** What shows in puddles, by material. */
const TALL = ['walls', 'barn', 'roofs', 'barnRoof', 'trim', 'clipped', 'hedge']
/** What has tarmac on it. */
const ROADS = ['main', 'lined', 'plain', 'corner']

export class World {
  private way: Way = []
  private painted: { mesh: THREE.Mesh; e: number; n: number; gone: number } | null = null
  private paint = new THREE.MeshBasicMaterial({
    color: TRAIL,
    // Faint enough for the road's own surface and shadows to show through.
    transparent: true,
    opacity: 0.45,
    depthWrite: false,
    side: THREE.DoubleSide,
    toneMapped: false,
    polygonOffset: true,
    polygonOffsetFactor: -4,
    polygonOffsetUnits: -4,
  })
  private renderer: THREE.WebGLRenderer
  private post: ReturnType<typeof createPost> | null = null
  private size: [number, number] = [1, 1]
  /** How much bright things glow, at this hour. */
  private glow = 0
  /** The bike's own light, for the dark. */
  private torch = new THREE.SpotLight(0xffeed2, 70, 55, 0.4, 0.75, 1.5)
  private scene = new THREE.Scene()
  private camera = new THREE.PerspectiveCamera(62, 1, 0.25, 14_000)
  private sky: ReturnType<typeof createSky>
  private plants: ReturnType<typeof createPlants>
  private look: Look
  private materials: ReturnType<typeof createMaterials>
  private animals = createAnimals()
  private cars = createCars()
  private figures = createFigures(this.scene, [['man', 40], ['woman', 40], ['dog', 20], ['horse', 1]])
  private birds: ReturnType<typeof createBirds>
  private behind: THREE.Material
  private beyond: THREE.Material
  private treeShade: THREE.ShaderMaterial
  private leaves: ReturnType<typeof createLeaves>
  private falling = { rain: createFalling('rain'), snow: createFalling('snow') }
  private riders = createRiders(this.scene)
  private marks = createMarks(this.scene)
  private mirror: ReturnType<typeof createMirror>
  private squares: Builder
  private hillsBuilder: Builder
  private plots = new Map<string, Plot>()
  /** Asked for and not here yet, by place. */
  private asked = new Set<string>()
  /** Not to be had until the map changes. */
  private failed = new Set<string>()
  /** Built, waiting for a frame to be put on the graphics card. */
  private arrived: { key: string; x: number; y: number; built: Built }[] = []
  /** Placed before the map last changed: still shown, but wanted again. */
  private stale = new Set<string>()
  private edition = 0
  private hills: { group: THREE.Group; e: number; n: number } | null = null
  private hillsAsked = false
  private hillsStale = false
  /** The world's middle, so that places near the rider are small numbers. */
  private origin: [number, number] | null = null
  /** It is dark: the birds have gone, and most of the people. */
  private asleep = false
  private hour: Hour = 'day'
  private weather: Weather = 'clear'
  private air: Air = airNow('clear')
  /** What it was like when mirrors were last made, and when that was. */
  private mirrored = { air: this.air, at: 0 }
  /** The map is ready to be asked for squares. */
  private open = false
  private gone = false

  constructor(
    host: HTMLElement,
    private supply: Supply,
    private onProblem: (problem: string) => void,
    private level: Level,
    hour: Hour,
    /** Of the year, for the season (`season.ts`). */
    day: number,
    weather: Weather,
  ) {
    this.look = lookOf(day)
    this.materials = createMaterials(this.look)
    this.leaves = createLeaves(this.look)
    this.birds = createBirds(this.scene, day)
    this.squares = new Builder(day)
    this.hillsBuilder = new Builder(day)
    this.renderer = new THREE.WebGLRenderer({
      antialias: level !== 'low',
      powerPreference: 'high-performance',
    })
    this.renderer.shadowMap.enabled = true
    this.renderer.shadowMap.type = THREE.PCFShadowMap
    this.renderer.toneMapping = THREE.ACESFilmicToneMapping
    host.append(this.renderer.domElement)
    this.sky = createSky(this.scene, this.renderer)
    this.mirror = createMirror(this.renderer, this.scene)
    this.torch.layers.enable(MIRRORED)
    this.scene.add(this.leaves.mesh, this.falling.rain.mesh, this.falling.snow.mesh, this.torch, this.torch.target)
    this.plants = createPlants(this.renderer, this.look)
    this.behind = treeMaterial(this.plants, this.look, false)
    this.beyond = treeMaterial(this.plants, this.look, true)
    this.treeShade = treeShade(this.plants)
    this.setHour(hour, weather)
    this.setLevel(level)
  }

  /** Set up what is done to the whole picture, or leave it out altogether. */
  private polish() {
    const { glow, corners } = LEVELS[this.level]
    const wanted = corners || (glow && this.glow > 0)
    const smooth = wanted ? this.level !== 'low' : this.renderer.getContextAttributes().antialias
    SAMPLES.value = smooth ? 1 : 0
    if (!wanted) {
      this.post?.dispose()
      this.post = null
      return
    }
    if (!this.post) {
      this.post = createPost(this.renderer, this.scene, this.camera, this.level !== 'low')
      this.post.resize(...this.size, this.renderer.getPixelRatio())
    }
    this.post.set({ corners, glow: this.glow })
  }

  /** Go on to what the weather is like by now. Little and often, it does not show. */
  drift() {
    this.air = airNow(this.weather)
    this.sky.setHour(this.hour, this.look, this.air)
    this.soak()
    // Mirrors take longer, so now and then.
    const [{ air, at }, now] = [this.mirrored, performance.now()]
    const turned = Math.max(...(['cover', 'rain', 'wet'] as const).map((k) => Math.abs(air[k] - this.air[k])))
    if (turned > 0.12 && now - at > 6000) this.reflect()
  }

  private reflect() {
    const { open, street } = this.sky.reflect()
    this.mirrored = { air: this.air, at: performance.now() }
    const parts = this.materials.parts as Record<string, THREE.MeshStandardMaterial>
    parts.walls.envMap = open
    this.cars.material.envMap = street
    // Not where it stays dry: mirrors take time to draw. But not only once it is
    // wet if it may rain, or the first shower would stop the ride for a moment.
    const wanted = this.air.wet > 0 || this.weather === 'changeable'
    for (const name of ROADS) parts[name].envMap = wanted ? street : null
  }

  /** Change the time of day, or the weather. */
  setHour(hour: Hour, weather: Weather) {
    ;[this.hour, this.weather, this.air] = [hour, weather, airNow(weather)]
    const { lamps, exposure } = lightOn(hour, this.look, this.air)
    this.sky.setHour(hour, this.look, this.air)
    this.soak()
    this.reflect()
    this.asleep = hour === 'dusk'
    WINDOWS.lit.value = lamps
    const { lamp, pool } = this.materials.parts as Record<string, THREE.MeshBasicMaterial>
    lamp.color.setRGB(1, 0.62, 0.3).multiplyScalar(lamps > 0 ? 1 + lamps * 7 : 0.75)
    pool.color.setRGB(0.3, 0.17, 0.07).multiplyScalar(lamps * 0.8)
    pool.visible = lamps > 0
    this.torch.visible = lamps === 1
    this.glow = lamps > 0 ? 0.12 + 0.2 * lamps : 0
    this.polish()
    // Paint does not shine in the dark.
    this.paint.color.set(TRAIL).multiplyScalar(lamps === 1 ? 0.45 : Math.min(1, 1.25 / exposure))
  }

  /** As much rain and snow in the air as this level has. */
  private fall() {
    const { drops } = LEVELS[this.level]
    for (const kind of ['rain', 'snow'] as const) this.falling[kind].set(this.air[kind], drops)
  }

  /** Everything out in the rain is darker, and the roads are mirrors. */
  private soak() {
    const { rain, snow, wet } = this.air
    PUDDLES.value = puddles(this.air)
    ;[RAIN.value, SNOW.value, WET.value] = [rain, snow, wet]
    this.fall()
    const parts = this.materials.parts as Record<string, THREE.MeshStandardMaterial | undefined>
    // Hedges and houses would hide some of the sky.
    for (const name of ROADS) parts[name]!.envMapIntensity = 0.72 * Math.min(1, wet / 0.3)
    for (const [name, most] of Object.entries({ pavement: 0.74, path: 0.72, track: 0.6, roofs: 0.68, walls: 0.86 }))
      parts[name]?.color.setScalar(1 + (most - 1) * wet)
  }

  setLevel(level: Level) {
    // As much grass as this level has.
    if (LEVELS[level].tufts !== LEVELS[this.level].tufts)
      for (const plot of this.plots.values()) for (const c of plot.cells) this.uproot(plot, c)
    this.level = level
    const q = LEVELS[level]
    this.plants.FADE.value.fromArray(q.tree)
    this.plants.HEDGE.value.fromArray(q.hedge)
    this.plants.GRASS.value.fromArray(q.grass)
    this.sky.shadows(q.shadow, q.radius, q.soft, q.far)
    this.fall()
    // Its smoothing is fixed when it is made.
    this.post?.dispose()
    this.post = null
    this.polish()
  }

  resize(width: number, height: number) {
    const { ratio, pixels } = LEVELS[this.level]
    const most = Math.sqrt(pixels / Math.max(1, width * height))
    const wanted = this.level === 'high' ? Math.min(ratio, devicePixelRatio) : ratio
    this.renderer.setPixelRatio(Math.min(wanted, most))
    this.renderer.setSize(width, height)
    this.size = [width, height]
    this.post?.resize(width, height, this.renderer.getPixelRatio())
    this.camera.aspect = width / Math.max(1, height)
    this.camera.updateProjectionMatrix()
  }

  /** The map is open, or has more on it: build it all again, nearest first. */
  refresh(moreMap: boolean) {
    this.open = true
    this.edition++
    this.asked.clear()
    this.failed.clear()
    this.arrived = []
    for (const key of this.plots.keys()) this.stale.add(key)
    if (moreMap) this.hillsStale = true
  }

  /** True once the rider has ground and scenery round them. */
  get ready(): boolean {
    return NEAR.value.z > 100
  }

  stats() {
    const { triangles, calls } = this.renderer.info.render
    return { triangles, calls, squares: this.plots.size, near: NEAR.value.z, level: this.level }
  }

  /** Whether people live round here. */
  homes(e: number, n: number): boolean {
    for (const p of this.plots.values()) if (p.people.length && distanceTo(p.x, p.y, e, n) < 60) return true
    return false
  }

  /** Where a place is in the picture. */
  readonly spotOf = (e: number, n: number) => this.spot(e, n)

  /** `bike`: where the rider's own eyes are, if not looking through them. */
  draw(eye: Eye, dt: number, left: number, company: Seen[], bike = eye, horses: () => Figure[] = () => []) {
    const { e, n } = eye
    const here = this.origin
    // Far from where it was laid, positions lose their fine detail.
    if (!here || Math.hypot(e - here[0], n - here[1]) > 30_000) {
      this.clear()
      this.origin = [e, n].map((v) => Math.round(v / SQUARE) * SQUARE) as [number, number]
    }
    if (this.open) this.stream(e, n)
    const [x, z] = this.spot(e, n)
    wind.value += dt
    CLEARING.value = bike === eye ? 0 : CLEAR_M
    const [cos, sin] = [Math.cos(eye.heading), Math.sin(eye.heading)]
    const ahead = new THREE.Vector3(cos, 0, -sin)
    this.camera.position.set(x, eye.up, z)
    this.camera.lookAt(x + cos, eye.up + Math.tan(eye.pitch), z - sin)
    this.sky.follow(this.camera.position, ahead)
    for (const f of Object.values(this.falling)) f.follow(this.camera.position, ahead, dt)
    this.tend(e, n)
    if (Math.max(WET.value, SNOW.value) > 0) setRoofs(this.roofs(), [e, n], this.spotOf)
    this.paintWay(left)
    this.riders.draw(company, dt, WINDOWS.lit.value > 0, this.spotOf)
    this.marks.draw(eye, this.spotOf)
    const { value: t } = wind
    // The same all through changeable weather, or they would vanish in the road.
    const out = { rain: 0.4, snow: 0.4, changeable: 0.7, mist: 0.7, cloudy: 1, clear: 1 }[this.weather]
    const people = drawPeople(this.people(), t, eye, this.spotOf, (this.asleep ? 0.2 : 1 - 0.35 * this.look.winter) * out)
    for (const kind of ['man', 'woman', 'dog'] as const) this.figures.draw(kind, people[kind])
    this.figures.draw('horse', horses())
    this.birds.draw(eye, eye.up - 2, t, this.asleep || Math.max(this.air.rain, this.air.snow, this.air.mist) > 0.2, this.spotOf)
    const [bx, bz] = this.spot(bike.e, bike.n)
    const [bcos, bsin] = [Math.cos(bike.heading), Math.sin(bike.heading)]
    this.torch.position.set(bx, bike.up - 0.5, bz)
    this.torch.target.position.set(bx + bcos * 12, bike.up - 1.9 + Math.tan(bike.pitch) * 12, bz - bsin * 12)
    if (PUDDLES.value > 0.05 && this.level !== 'low') this.mirror.draw(this.camera, bike.up - EYE_M)
    else this.mirror.off()
    if (this.post) this.post.render()
    else this.renderer.render(this.scene, this.camera)
  }

  dispose() {
    this.gone = true
    this.clear()
    this.unpaint()
    this.paint.dispose()
    this.sky.dispose()
    this.leaves.dispose()
    for (const f of Object.values(this.falling)) f.dispose()
    this.animals.dispose()
    this.cars.dispose()
    this.figures.dispose()
    this.birds.dispose()
    this.riders.dispose()
    this.marks.dispose()
    this.mirror.dispose()
    this.post?.dispose()
    this.squares.stop()
    this.hillsBuilder.stop()
    this.renderer.dispose()
    this.renderer.forceContextLoss()
    this.renderer.domElement.remove()
  }

  /** The route to paint on the road; empty for none. */
  follow(way: Way) {
    this.way = way
    this.unpaint()
  }

  /** The climbs and sprints to race. */
  setMarks(marks: StretchMark[]) {
    this.marks.set(marks)
  }

  /** `left`: metres of the route still to ride. */
  private paintWay(left: number) {
    const whole = this.way.at(-1)?.[3] ?? 0
    // Every few metres is often enough: it starts well behind the bike.
    const gone = Math.floor((whole - left) / 3) * 3
    if (this.painted?.gone !== gone) {
      this.unpaint()
      const built = left > 0 ? buildRibbon(this.way, gone) : null
      if (!built) return
      const mesh = new THREE.Mesh(geometry(built.mesh), this.paint)
      this.scene.add(mesh)
      this.painted = { mesh, e: built.e, n: built.n, gone }
    }
    const [x, z] = this.spot(this.painted.e, this.painted.n)
    this.painted.mesh.position.set(x, 0, z)
  }

  private unpaint() {
    if (!this.painted) return
    this.scene.remove(this.painted.mesh)
    this.painted.mesh.geometry.dispose()
    this.painted = null
  }

  private *people() {
    for (const p of this.plots.values()) yield* p.people
  }

  private *roofs() {
    for (const p of this.plots.values()) yield* p.roofs
  }

  private spot(e: number, n: number): [number, number] {
    const [oe, on] = this.origin ?? [0, 0]
    return [e - oe, on - n]
  }

  private clear() {
    for (const key of [...this.plots.keys()]) this.drop(key)
    this.edition++
    this.asked.clear()
    this.failed.clear()
    this.arrived = []
    this.stale.clear()
    this.removeHills()
    NEAR.value.z = 0
  }

  // ---- Squares ----
  private stream(e: number, n: number) {
    const next = this.arrived.shift()
    if (next) this.place(next)
    for (const [key, p] of this.plots) if (distanceTo(p.x, p.y, e, n) > DROP_M) this.drop(key)

    let near = BUILD_M
    for (const [x, y] of squaresNear(e, n, BUILD_M)) {
      const key = `${x},${y}`
      const placed = this.plots.has(key)
      if (!placed) near = Math.min(near, distanceTo(x, y, e, n))
      if (this.asked.has(key) || this.failed.has(key) || (placed && !this.stale.has(key))) continue
      if (this.asked.size < AT_ONCE) void this.fetch(key, x, y)
    }
    NEAR.value.set(...this.spot(e, n), near)

    const far = this.hills
    const off = far ? Math.hypot(far.e - e, far.n - n) : Infinity
    if ((off > RELAY_M || this.hillsStale) && !this.hillsAsked && this.plots.size > 8)
      void this.lay(e, n)
  }

  private async fetch(key: string, x: number, y: number) {
    const { edition } = this
    this.asked.add(key)
    try {
      const bytes = await this.supply.square(x, y)
      const done = await this.squares.run('square', x * SQUARE, y * SQUARE, bytes)
      if (this.gone || edition !== this.edition) return
      if ('problem' in done) throw new Error(done.problem)
      if ('square' in done) this.arrived.push({ key, x, y, built: done.square })
    } catch (problem) {
      if (this.gone || edition !== this.edition) return
      this.asked.delete(key)
      this.failed.add(key)
      this.onProblem(String(problem))
    }
  }

  private place({ key, x, y, built }: { key: string; x: number; y: number; built: Built }) {
    this.drop(key)
    this.asked.delete(key)
    this.stale.delete(key)
    const [ox, oy] = [x * SQUARE, y * SQUARE]
    const group = new THREE.Group()
    const [px, pz] = this.spot(ox, oy)
    group.position.set(px, 0, pz)

    const colours = new THREE.Texture(built.picture)
    colours.colorSpace = THREE.SRGBColorSpace
    colours.flipY = false
    colours.generateMipmaps = true
    colours.minFilter = THREE.LinearMipmapLinearFilter
    colours.anisotropy = 8
    colours.needsUpdate = true
    // It is on the graphics card after this; let the copy here go.
    colours.onUpdate = () => built.picture.close()
    const land = new THREE.Mesh(
      geometry(built.ground),
      ground(colours, this.materials.detail, false),
    )
    land.receiveShadow = true
    group.add(land)
    for (const [name, m] of Object.entries(built.parts)) {
      const mesh = new THREE.Mesh(geometry(m), this.materials.parts[name])
      mesh.receiveShadow = true
      mesh.castShadow = !['main', 'lined', 'plain', 'corner', 'track', 'pavement', 'verge', 'path'].includes(name)
      if (TALL.includes(name)) mesh.layers.enable(MIRRORED)
      if (name === 'pool' || name === 'lamp') mesh.castShadow = mesh.receiveShadow = false
      group.add(mesh)
    }
    const trees = new Float32Array(built.cells.reduce((sum, c) => sum + c.trees.length, 0))
    let from = 0
    for (const c of built.cells) {
      trees.set(c.trees, from)
      from += c.trees.length
    }
    const behind = farTrees(trees, [ox, oy], this.plants, this.behind, this.treeShade)
    if (behind) group.add(behind)
    const cars = this.cars.stand(built.cars)
    for (const m of [...this.animals.stand(built.animals), ...cars]) group.add(m)
    for (const m of behind ? [behind, ...cars] : cars) m.layers.enable(MIRRORED)
    const people = readWalks(built.walks, ox, oy).flatMap((w) => walkersOn(w, this.look.winter))
    const roofs = Array.from({ length: built.roofs.length / ROOF }, (_, i) => built.roofs.subarray(i * ROOF, (i + 1) * ROOF))
    this.scene.add(group)
    this.sky.changed()
    this.plots.set(key, { x, y, group, cells: built.cells.map((c) => ({ ...c, planted: null })), people, roofs })
  }

  private drop(key: string) {
    const plot = this.plots.get(key)
    if (!plot) return
    for (const c of plot.cells) this.uproot(plot, c)
    this.scene.remove(plot.group)
    for (const o of plot.group.children) {
      if (!(o instanceof THREE.Mesh)) continue
      // Animals and cars share their shapes.
      if (o instanceof THREE.InstancedMesh) {
        o.dispose()
        continue
      }
      o.geometry.dispose()
      // Only the ground has a picture of its own.
      if (o.material instanceof THREE.MeshLambertMaterial && o === plot.group.children[0]) {
        o.material.map?.dispose()
        o.material.dispose()
      }
    }
    this.plots.delete(key)
    this.stale.delete(key)
  }

  // ---- Whole plants, close by ----
  private tend(e: number, n: number) {
    const q = LEVELS[this.level]
    const reach = Math.max(q.tree[1], q.grass[1])
    let trees = 0
    const wanted: { plot: Plot; cell: Plot['cells'][number]; d: number }[] = []
    for (const plot of this.plots.values()) {
      if (distanceTo(plot.x, plot.y, e, n) > reach + CELL) {
        for (const c of plot.cells) this.uproot(plot, c)
        continue
      }
      for (const cell of plot.cells) {
        const [x, y] = [plot.x * SQUARE + cell.x, plot.y * SQUARE + cell.y]
        const d = Math.hypot(x - e, y - n) - CELL * 0.71
        if (d < 25) trees += cell.trees.length / TREE
        if (d > reach + CELL) this.uproot(plot, cell)
        if (d < reach && !cell.planted) wanted.push({ plot, cell, d })
        if (!cell.planted) continue
        for (const m of cell.planted.children) m.visible = d < (m.userData.until as number[])[1]
      }
    }
    wanted.sort((a, b) => a.d - b.d)
    this.leaves.near(this.level === 'low' ? 0 : trees)
    for (const { plot, cell } of wanted.slice(0, CELLS_A_FRAME)) this.plant(plot, cell, [e, n])
  }

  private uproot(plot: Plot, cell: Plot['cells'][number]) {
    if (!cell.planted) return
    plot.group.remove(cell.planted)
    for (const m of cell.planted.children) (m as THREE.InstancedMesh).dispose()
    cell.planted = null
  }

  private plant(plot: Plot, cell: Plot['cells'][number], [e, n]: [number, number]) {
    const { plants } = this
    const q = LEVELS[this.level]
    const [ox, oy] = [plot.x * SQUARE, plot.y * SQUARE]
    const group = new THREE.Group()
    const M = new THREE.Matrix4()
    const Q = new THREE.Quaternion()
    const [at, size, up] = [new THREE.Vector3(), new THREE.Vector3(), new THREE.Vector3(0, 1, 0)]
    const colour = new THREE.Color()
    const many = (
      shape: THREE.BufferGeometry,
      material: THREE.Material,
      list: Float32Array[],
      until: number[],
      /** The share of its leaves that cast shadows; the first ones made. */
      cast: number,
      scaled: (o: Float32Array) => [number, number, number],
      tint?: (o: Float32Array) => [number, number, number],
    ) => {
      if (!list.length) return
      const mesh = new THREE.InstancedMesh(shape, material, list.length)
      list.forEach((o, i) => {
        M.compose(at.set(o[0], o[2], -o[1]), Q.setFromAxisAngle(up, o[4]), size.set(...scaled(o)))
        mesh.setMatrixAt(i, M)
        if (tint) mesh.setColorAt(i, colour.setRGB(...tint(o)))
      })
      mesh.castShadow = cast > 0
      if (cast > 0) {
        const some = Math.floor(((shape.index?.count ?? 0) * cast) / 6) * 6
        // Their pictures cast the far shadows, which outlast the plants.
        mesh.onBeforeShadow = (_, __, ___, sun) => {
          if (isWide(sun)) mesh.count = 0
          else if (cast < 1) shape.setDrawRange(0, some)
        }
        mesh.onAfterShadow = () => {
          mesh.count = list.length
          shape.setDrawRange(0, Infinity)
        }
      }
      mesh.receiveShadow = true
      mesh.computeBoundingSphere()
      mesh.userData.until = until
      group.add(mesh)
    }
    // Nearest the rider first, so that those behind are hidden before they
    // are drawn. They are planted from afar: the order holds all the way in.
    const off = (o: Float32Array) => Math.hypot(o[0] + ox - e, o[1] + oy - n)
    const split = (all: Float32Array, each: number) =>
      Array.from({ length: all.length / each }, (_, i) => all.subarray(i * each, (i + 1) * each))
        .map((o) => ({ o, d: off(o) }))
        .sort((a, b) => a.d - b.d)
        .map(({ o }) => o)
    const even = (o: Float32Array): [number, number, number] => [o[3], o[3], o[3]]

    const trees = split(cell.trees, TREE)
    plants.kinds.forEach((kind, i) => {
      const list = trees.filter((t) => t[5] === i)
      many(kind.wood, plants.wood, list, q.tree, 1, even)
      many(kind.leaf, plants.leafy[kind.map], list, q.tree, SHADE_LEAVES, even, (t) => {
        const [r, g, b] = shadeOf(0.84 + 0.32 * hash(t[0] + ox, t[1] + oy, 32), this.look.differ)
        return [r, g, b * 0.96]
      })
    })
    const { hedge, grass, parsley, flowers, clipped, shrub } = plants
    many(
      hedge.geometry,
      hedge.material,
      split(cell.hedge, HEDGE),
      q.hedge,
      SHADE_HEDGE,
      (h) => [1.05, h[3], h[5]],
      (h) => {
        const v = 0.85 + 0.3 * hash(h[0] + ox, h[1] + oy, 33)
        return [v, v, v]
      },
    )
    const blade = (t: Float32Array): [number, number, number] => {
      const v = 0.75 + 0.4 * hash((t[0] + ox) * 5, (t[1] + oy) * 5, 34)
      return [v * (t[5] ? 0.95 : 1.08), v, v * 0.9]
    }
    // The same ones each time, and wider where there are fewer.
    const some = (all: Float32Array) =>
      split(all, TUFT).filter((t) => hash((t[0] + ox) * 7, (t[1] + oy) * 7, 37) < q.tufts)
    const wide = q.tufts ** -0.25
    // Only what grows wild is let grow: `t[3]` is less in towns.
    const { verge, parsley: umbels } = this.look
    const tuft = (t: Float32Array): [number, number, number] => [t[3] * wide, t[3] * verge, t[3] * wide]
    // Nothing but leaves of it in winter, no taller than the grass.
    const stalk = (t: Float32Array): [number, number, number] =>
      [t[3] * wide, t[3] * (umbels === 'none' ? verge * 0.5 : Math.max(verge, 0.7)), t[3] * wide]
    many(grass.geometry, grass.material, some(cell.grass), q.grass, 0, tuft, blade)
    many(parsley.geometry, parsley.material, some(cell.parsley), q.grass, 0, stalk, blade)
    // Their solid middles cast the shadows.
    const leafy = (o: Float32Array): [number, number, number] => {
      const v = 0.85 + 0.3 * hash(o[0] + ox, o[1] + oy, 36)
      return [v, v, v * 0.92]
    }
    many(clipped.geometry, clipped.material, split(cell.clipped, HEDGE), q.hedge, 0, (h) => [1, h[3], h[5]], leafy)
    many(shrub.geometry, shrub.material, split(cell.shrubs, TUFT), q.hedge, SHADE_HEDGE, even, leafy)
    many(flowers.geometry, flowers.material, split(cell.flowers, TUFT), q.grass, 0, even, (t) => {
      const v = 0.85 + 0.3 * hash((t[0] + ox) * 5, (t[1] + oy) * 5, 35)
      return [v, v, v]
    })
    cell.planted = group
    plot.group.add(group)
  }

  // ---- The hills beyond ----
  private async lay(e: number, n: number) {
    this.hillsAsked = true
    this.hillsStale = false
    const [ce, cn] = [e, n].map((v) => Math.round(v / 40) * 40)
    try {
      const bytes = await this.supply.hills(ce, cn)
      const done = await this.hillsBuilder.run('hills', ce, cn, bytes)
      if (this.gone || !('hills' in done)) return
      const { ground: mesh, picture: pixels, size, trees } = done.hills
      const c = document.createElement('canvas')
      c.width = c.height = size
      c.getContext('2d')?.putImageData(new ImageData(pixels, size, size), 0, 0)
      const colours = picture(c)
      colours.flipY = false
      const group = new THREE.Group()
      const [px, pz] = this.spot(ce, cn)
      group.position.set(px, 0, pz)
      group.add(new THREE.Mesh(geometry(mesh), ground(colours, this.materials.detail, true)))
      const woods = farTrees(trees, [ce, cn], this.plants, this.beyond)
      if (woods) group.add(woods)
      this.removeHills()
      this.scene.add(group)
      this.hills = { group, e: ce, n: cn }
    } catch (problem) {
      // The ride goes on without them.
      console.warn('no hills:', problem)
    } finally {
      // Not at once after a failure: `hills` is still far off or missing.
      window.setTimeout(() => (this.hillsAsked = false), this.hills?.e === ce ? 0 : 20_000)
    }
  }

  private removeHills() {
    if (!this.hills) return
    this.scene.remove(this.hills.group)
    for (const o of this.hills.group.children as THREE.Mesh[]) {
      o.geometry.dispose()
      if (o.material instanceof THREE.MeshLambertMaterial) {
        o.material.map?.dispose()
        o.material.dispose()
      }
    }
    this.hills = null
  }
}

