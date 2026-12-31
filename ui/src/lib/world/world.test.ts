import { describe, expect, it } from 'vitest'
import * as THREE from 'three'
import { buildBridge, corners, roofOf } from './bridges'
import { ROOFS, setRoofs } from './shelter'
import { HEADROOM, offRoad, sweep } from './clear'
import { boxes, buildHouses, clearOf, joined, stepped } from './houses'
import { chaseOf, fromChase, fromView, heightAhead, keepLeft, nextLevel, toView } from './eye'
import { patch } from './hills'
import { hourAt, sunAt } from './hour'
import { along, headings } from './join'
import { leftOf, Line } from './line'
import { buildCorner, cornersOf } from './corners'
import { buildGarden, plotsOf, waysOf, within, type Garden, type Place } from './gardens'
import { helmetOf } from './helmet'
import { knee } from './riders'
import { teachShadows } from './shade'
import type { Companion, Frame } from '../types'
import { buildLamps, lampsAlong } from './lamps'
import { liftOf } from './ranks'
import { levelled, parse, skinOf, type Road } from './square'
import { LAYER_U, styleOf } from './styles'
import { clamp, hash, Mesher, rng } from './util'
import { distanceTo, squaresNear } from './near'
import { buildPavement } from './pavement'
import { buildRibbon, stretch } from './ribbon'

const road = (over: Partial<Road>): Road => ({
  id: 1,
  cls: 'unclassified',
  rough: false,
  bridge: false,
  pavement: [false, false],
  pts: [
    [0, 100, 50],
    [240, 100, 50],
  ],
  ...over,
})
const SIDE = 73

describe('squares round the rider', () => {
  it('come nearest first and cover everything within reach', () => {
    const near = squaresNear(490_100, 210_100, 500)
    expect(near[0]).toEqual([Math.floor(490_100 / 240), Math.floor(210_100 / 240)])
    const d = near.map(([x, y]) => distanceTo(x, y, 490_100, 210_100))
    expect(d).toEqual([...d].sort((a, b) => a - b))
    for (let a = 0; a < 6.28; a += 0.1) {
      const [e, n] = [490_100 + 499 * Math.cos(a), 210_100 + 499 * Math.sin(a)]
      expect(near).toContainEqual([Math.floor(e / 240), Math.floor(n / 240)])
    }
  })

  it('are read from the bytes Rust sends', () => {
    const json = new TextEncoder().encode('{"roads":[],"shapes":[] }   ')
    const bytes = new Uint8Array(4 + json.length + 8)
    new DataView(bytes.buffer).setUint32(0, json.length, true)
    bytes.set(json, 4)
    bytes.set(new Uint8Array(new Float32Array([1.5, -2]).buffer), 4 + json.length)
    const source = parse(bytes.buffer)
    expect(source.roads).toEqual([])
    expect([...source.heights]).toEqual([1.5, -2])
  })
})

describe('the ground', () => {
  const hill = new Float32Array(SIDE * SIDE).fill(60)
  const flat = (r: Road) => levelled({ roads: [r], shapes: [], heights: hill })

  it('is levelled to a road and left alone further off', () => {
    const { height } = flat(road({}))
    expect(height(120, 100)).toBeCloseTo(49.78, 1)
    expect(height(120, 140)).toBe(60)
    expect(hill[0]).toBe(60)
  })

  it('slopes from one road to another beside it, with no step', () => {
    const at = (y: number, h: number) => road({ pts: [[0, y, h], [240, y, h]] })
    const roads = [at(100, 50), at(118, 54)]
    const { height } = levelled({ roads, shapes: [], heights: new Float32Array(SIDE * SIDE).fill(52) })
    expect(height(120, 100)).toBeCloseTo(49.78, 0)
    expect(height(120, 118)).toBeCloseTo(53.78, 0)
    for (let y = 98; y < 120; y += 4)
      expect(Math.abs(height(120, y + 4) - height(120, y))).toBeLessThan(2.2)
  })

  it('carries on below a bridge', () => {
    expect(flat(road({ bridge: true })).height(120, 100)).toBe(60)
  })
})

describe('where roads meet', () => {
  const [w, e, side] = [
    road({ id: 1, pts: [[0, 0, 0], [50, 0, 0]] }),
    // Drawn towards the meeting place, as the first is.
    road({ id: 2, pts: [[90, 30, 0], [50, 0, 0]] }),
    road({ id: 3, cls: 'service', pts: [[50, 0, 0], [100, 0, 0]] }),
  ]
  const heading = headings([side, w, e], (r) => (r.cls === 'service' ? 1 : 3))

  it('one that runs on as another is cut along the same line', () => {
    const [a, b] = [heading(w, 1), heading(e, 1)]
    expect(a[0]).toBeCloseTo(-b[0])
    expect(a[1]).toBeCloseTo(-b[1])
    // Half way round the bend.
    expect(Math.atan2(a[1], a[0])).toBeCloseTo(Math.atan2(30, 40) / 2)
  })

  it('a lesser road and a loose end stay as they are', () => {
    expect(heading(side, 0)).toEqual(along(side.pts, 0))
    expect(heading(w, 0)).toEqual([1, 0])
  })
})

describe('what is on it', () => {
  it('roads look like what they are made of', () => {
    expect(skinOf(road({ cls: 'primary_link' }))).toBe('main')
    expect(skinOf(road({ cls: 'cycleway' }))).toBe('plain')
    expect(skinOf(road({ cls: 'unclassified', rough: true }))).toBe('track')
    expect(skinOf(road({ cls: null }))).toBe('plain')
  })

  it('an L-shaped house is two boxes under roofs above its walls', () => {
    const ring = [
      [0, 0],
      [12, 0],
      [12, 6],
      [6, 6],
      [6, 12],
      [0, 12],
    ]
    expect(boxes(ring).found).toHaveLength(2)
    const parts: Record<string, Mesher> = {}
    buildHouses([ring], [0, 0], () => 100, (name) => (parts[name] ??= new Mesher()))
    const heights = parts.roofs.p.filter((_, i) => i % 3 === 1)
    expect(Math.min(...heights)).toBeGreaterThan(102)
    expect(Math.max(...heights)).toBeLessThan(112)
  })

  it('no window or door is cut in half where a wing or the house next door meets the wall', () => {
    const tee = [[0, 0], [14, 0], [14, 7], [9.5, 7], [9.5, 13], [4.5, 13], [4.5, 7], [0, 7]]
    const main = [[0, 0], [14, 0], [14, 7], [0, 7]]
    const next = [[4.5, 7], [9.5, 7], [9.5, 13], [4.5, 13]]
    for (const rings of [[tee], [main, next]])
      for (let seed = 0; seed < 40; seed++) {
        const parts: Record<string, Mesher> = {}
        // The road is on the wing's side, so that is where the door goes.
        const doors: number[][] = []
        buildHouses(rings, [seed * 31, 0], () => 0, (n) => (parts[n] ??= new Mesher()), () => [7, 60], (_, at) => doors.push(at))
        const { p, u } = parts.walls
        let seen = 0
        for (let v = 0; v < p.length / 3; v += 4) {
          const at = [0, 1, 2, 3].map((k) => v + k)
          if (Math.floor(u[v * 2] / LAYER_U) % 2 || !at.every((k) => Math.abs(-p[k * 3 + 2] - 7) < 0.05)) continue
          const xs = at.map((k) => p[k * 3])
          seen++
          expect(Math.min(...xs) >= 9.3 || Math.max(...xs) <= 4.7, `house ${seed}: ${xs}`).toBe(true)
          // Whole windows only.
          const across = Math.abs(u[at[1] * 2] - u[v * 2])
          expect(across).toBeCloseTo(Math.round(across))
        }
        expect(seen).toBeGreaterThan(0)
        const onWall = doors.filter((d) => Math.abs(d[1] - 7) < 0.05)
        expect(onWall.length).toBeGreaterThan(0)
        for (const [x] of onWall) expect(x < 4 || x > 10).toBe(true)
      }
  })

  it('houses on a hill have no window below the ground, and step down it', () => {
    const slope = (x: number) => 100 + x / 10
    const terrace = [
      [0, 0],
      [30, 0],
      [30, 7],
      [0, 7],
    ]
    const parts: Record<string, Mesher> = {}
    buildHouses([terrace], [0, 0], slope, (name) => (parts[name] ??= new Mesher()))
    const wall = parts.walls
    // Pictures with a window in them are the even ones.
    const open = (i: number) => Math.floor(wall.u[(i / 3) * 2] / LAYER_U) % 2 === 0
    const windows = wall.p.flatMap((_, i) => (i % 3 === 0 && open(i) ? [i] : []))
    expect(windows.length).toBeGreaterThan(0)
    for (const i of windows)
      expect(wall.p[i + 1]).toBeGreaterThanOrEqual(slope(wall.p[i]) - 0.002)
    // Plain wall fills the rest, into the ground.
    expect(Math.min(...wall.p.filter((_, i) => i % 3 === 1))).toBeCloseTo(99.6)

    expect(stepped([0, 0, 40, 8], slope)).toHaveLength(4)
    expect(stepped([0, 0, 8, 40], slope)).toHaveLength(1)
    expect(stepped([0, 0, 40, 8], () => 7)).toHaveLength(1)
  })

  const box = (x: number, y: number, w: number, d: number) => [[x, y], [x + w, y], [x + w, y + d], [x, y + d]]
  const built = (rings: number[][][], corner = [0, 0]) => {
    const parts: Record<string, Mesher> = {}
    buildHouses(rings, corner, () => 0, (name) => (parts[name] ??= new Mesher()), () => [0, -50])
    return parts
  }

  it('every kind of house has roofs that shed water and walls below them', () => {
    const seen = new Set<string>()
    for (let i = 0; i < 400; i++) {
      const at = [480_000 + i * 97, 110_000 + i * 53]
      const { roofs, walls } = built([box(0, 0, 11, 6)], at)
      const style = styleOf(hash(at[0], at[1], 77) * 1e9, at, 0, true)
      seen.add(`${style.roof} ${style.gable === 1}`).add(style.ground)
      for (const m of [roofs, walls]) expect(m.p.every(Number.isFinite) && m.n.every(Number.isFinite)).toBe(true)
      // Tiles face up, and nothing of the wall shows above the ridge but a chimney.
      const top = Math.max(...roofs.p.filter((_, k) => k % 3 === 1))
      expect(top).toBeGreaterThan(4)
      const over = walls.p.flatMap((_, k) => (k % 3 === 1 && walls.p[k] > top ? [Math.hypot(walls.p[k - 1] - 5.5, walls.p[k + 1] + 3)] : []))
      expect(Math.max(0, ...over)).toBeLessThan(6)
      // Faces are the right way round for their light.
      for (let k = 0; k < roofs.i.length; k += 3) {
        const [a, b, c] = [0, 1, 2].map((n) => roofs.p.slice(roofs.i[k + n] * 3, roofs.i[k + n] * 3 + 3))
        const [p, q] = [b, c].map((v) => v.map((x, n) => x - a[n]))
        const cross = [p[1] * q[2] - p[2] * q[1], p[2] * q[0] - p[0] * q[2], p[0] * q[1] - p[1] * q[0]]
        const n = roofs.n.slice(roofs.i[k] * 3, roofs.i[k] * 3 + 3)
        expect(cross.reduce((s, v, j) => s + v * n[j], 0)).toBeGreaterThan(-1e-9)
      }
    }
    for (const kind of ['thatch true', 'thatch false', 'mossy true', 'timber', 'flint', 'old']) expect(seen).toContain(kind)
  })

  it('there are bungalows and town houses, but no terrace is on one floor', () => {
    const tops = (ring: number[][], at: number[]) => {
      // The top of the highest picture with a window in it.
      const { walls } = built([ring, ...Array.from({ length: 8 }, (_, k) => box(k * 5, 30, 4, 4))], at)
      const open = walls.p.flatMap((y, i) => (i % 3 === 1 && Math.floor(walls.u[((i - 1) / 3) * 2] / LAYER_U) % 2 === 0 ? [y] : []))
      return Math.round(Math.max(...open) * 10) / 10
    }
    const [homes, terraces] = [new Set<number>(), new Set<number>()]
    for (let i = 0; i < 300; i++) {
      const at = [480_000 + i * 137, 110_000 + i * 211]
      homes.add(tops(box(0, 0, 11, 7), at))
      terraces.add(tops(box(0, 0, 40, 8), at))
    }
    expect(homes).toContain(2.6)
    expect(homes).toContain(5.1)
    expect(homes).toContain(7.6)
    expect(terraces).not.toContain(2.6)
  })

  it('a street is built alike, and a terrace all of a piece', () => {
    const at = (x: number, y: number) => styleOf(hash(x, y, 77) * 1e9, [x, y], 12, false)
    const street = Array.from({ length: 12 }, (_, i) => at(481_000 + i * 4, 110_500))
    const roofs = street.map((s) => `${s.roof} ${s.ground}`)
    const most = Math.max(...roofs.map((a) => roofs.filter((b) => a === b).length))
    expect(most).toBeGreaterThan(6)
    expect(new Set(street.map((s) => s.tint.join())).size).toBeGreaterThan(6)
    const [a, b, alone] = joined([box(0, 0, 6, 8), box(6, 0, 6, 8), box(20, 0, 6, 8)])
    expect(a).toEqual(b)
    expect(alone).not.toEqual(a)
  })

  it('a long building among homes is a terrace with a door each, but a barn on its own', () => {
    const terrace = box(0, 0, 50, 8)
    const homes = [0, 12, 24, 36].flatMap((x) => [box(x, 20, 9, 8), box(x, 34, 9, 8)])
    const doors = (parts: Record<string, Mesher>) => parts.trim?.p.length ?? 0
    const [together, alone] = [built([terrace, ...homes]), built([terrace])]
    expect(together.barn).toBeUndefined()
    expect(doors(together) - doors(built(homes))).toBeGreaterThan(8 * 4 * 3 * 3)
    expect(alone.barn ?? alone.walls).toBeDefined()
    expect(doors(alone)).toBeLessThan(200)
  })

  it('made-up fields stay where they are', () => {
    expect(patch(490_000, 210_000)).toEqual(patch(490_000, 210_000))
  })
})

describe('a pavement', () => {
  const north = road({ pavement: [true, false], pts: [[0, 100, 50], [20, 100, 50]] })
  const pointsOf = (m: Mesher) => m.p.flatMap((_, i) => (i % 3 ? [] : [m.p.slice(i, i + 3)]))
  const built = (onRoad: (x: number, y: number) => boolean) => {
    const [m, grass] = [new Mesher(), new Mesher()]
    buildPavement(north, 2.7, 0.05, { isIn: () => true, onRoad, height: () => 49.4 }, m, grass)
    return { m, grass, points: pointsOf(m) }
  }

  it('is a kerb above the road, on its own side only', () => {
    const { points } = built(() => false)
    // North is -z.
    for (const [, , z] of points) expect(-z).toBeGreaterThanOrEqual(102.2)
    expect(Math.max(...points.map((p) => p[1]))).toBeGreaterThan(50.12)
    expect(Math.min(...points.map((p) => p[1]))).toBeLessThan(50.05)
  })

  it('faces up, and out over the road', () => {
    const { m: paving, grass } = built(() => false)
    for (const m of [paving, grass])
      for (let i = 0; i < m.i.length; i += 3) {
        const [a, b, c] = [0, 1, 2].map((k) => m.p.slice(m.i[i + k] * 3, m.i[i + k] * 3 + 3))
        const [u, v] = [b, c].map((q) => q.map((w, k) => w - a[k]))
        const n = m.n.slice(m.i[i] * 3, m.i[i] * 3 + 3)
        const face = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]]
        expect(face[0] * n[0] + face[1] * n[1] + face[2] * n[2]).toBeGreaterThan(0)
      }
  })

  it('has grass sloping from its back down to lower ground', () => {
    const { grass, points } = built(() => false)
    const heights = pointsOf(grass).map((p) => p[1])
    expect(Math.min(...heights)).toBeCloseTo(49.37)
    expect(Math.max(...heights)).toBeCloseTo(50.15)
    // The paving itself never hangs below the road.
    expect(Math.min(...points.map((p) => p[1]))).toBeGreaterThan(49.9)
  })

  it('drops to the road at the mouth of another, and leaves it clear', () => {
    // One that joins at a slant: its near edge is further on at the back.
    const { points } = built((x, y) => x > 8 + (y - 102.7) && x < 14)
    expect(points.filter(([x]) => x > 10.3 && x < 13.4)).toEqual([])
    const ends = (z: number) => {
      const strip = points.filter((p) => Math.abs(-p[2] - z) < 0.01 && p[0] < 11)
      return strip.reduce((a, b) => (b[0] > a[0] ? b : a))
    }
    const [kerb, back] = [ends(102.83), ends(104.45)]
    expect(kerb[0]).toBeCloseTo(9.1, 0)
    expect(back[0]).toBeCloseTo(10.05, 0)
    for (const end of [kerb, back]) expect(end[1]).toBeLessThan(50.1)
  })
})

describe('a corner', () => {
  // A side road going north from a street that runs east, in two pieces.
  const pavement: [boolean, boolean] = [true, true]
  const west = road({ id: 1, pavement, pts: [[-60, 0, 50], [0, 0, 50]] })
  const east = road({ id: 2, pavement, pts: [[0, 0, 50], [60, 0, 50]] })
  const side = road({ id: 3, pavement, pts: [[0, 0, 50], [0, 60, 50]] })
  const rules = { half: () => 2.7, lift: () => 0.05, heading: headings([west, east, side], () => 1) }
  const { corners, cuts } = cornersOf([west, east, side], rules)

  it('is made on each side of a side road, and not across the street', () => {
    expect(corners).toHaveLength(2)
    expect(cuts(east)![1]).toEqual([0, 0])
    expect(cuts(east)![0][0]).toBeCloseTo(2.7 + 4.5)
    expect(cuts(side)!.map((c) => c[1])).toEqual([0, 0])
  })

  it('goes round in a curve from one kerb to the other', () => {
    const { kerb } = corners.find((c) => c.kerb[3].p[0] > 0)!
    const [first, last] = [kerb[0].p, kerb.at(-1)!.p]
    expect([first[0], first[1]].map((v) => +v.toFixed(3))).toEqual([7.2, 2.7])
    expect([last[0], last[1]].map((v) => +v.toFixed(3))).toEqual([2.7, 7.2])
    for (const { p, land } of kerb) {
      expect(Math.hypot(p[0] - 7.2, p[1] - 7.2)).toBeCloseTo(4.5, 1)
      // The pavement is on the inside of it.
      expect(land[0] * (7.2 - p[0]) + land[1] * (7.2 - p[1])).toBeGreaterThan(4.3)
    }
  })

  it('joins on to the pavements that lead to it, leaving no gap', () => {
    const meshOf = (build: (m: Mesher) => void) => {
      const m = new Mesher()
      build(m)
      return m.p.flatMap((_, i) => (i % 3 ? [] : [m.p.slice(i, i + 3)]))
    }
    const ground = { isIn: () => true, onRoad: () => false, height: () => 49.8 }
    const straight = meshOf((m) => buildPavement(east, 2.7, 0.05, { ...ground, cuts: cuts(east) }, m, new Mesher()))
    const round = meshOf((m) => corners.forEach((c) => buildCorner(c, ground, new Mesher(), m, new Mesher())))
    const ends = straight.filter(([x, y, z]) => z < 0 && x < 7.3 && y > 50.1)
    expect(ends.length).toBeGreaterThan(2)
    for (const e of ends) expect(Math.min(...round.map((q) => Math.hypot(...q.map((v, k) => v - e[k]))))).toBeLessThan(0.01)
  })

  it('faces up', () => {
    const [tar, paving, grass] = [new Mesher(), new Mesher(), new Mesher()]
    for (const c of corners) buildCorner(c, { onRoad: () => false, height: () => 49.8 }, tar, paving, grass)
    for (const m of [tar, paving, grass])
      for (let i = 0; i < m.i.length; i += 3) {
        const [a, b, c] = [0, 1, 2].map((k) => m.p.slice(m.i[i + k] * 3, m.i[i + k] * 3 + 3))
        const n = m.n.slice(m.i[i] * 3, m.i[i] * 3 + 3)
        const [u, v] = [b, c].map((q) => q.map((w, k) => w - a[k]))
        const face = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]]
        expect(face[0] * n[0] + face[1] * n[1] + face[2] * n[2]).toBeGreaterThan(-1e-6)
      }
  })

  it('follows the edge of a road that bends away, with no grass between', () => {
    const bent = { ...side, pts: [[0, 0, 50], [0, 4, 50], [1, 8, 50], [3, 12, 50], [6, 16, 50], [20, 30, 50]] }
    const all = [west, east, bent]
    const { corners } = cornersOf(all, { ...rules, heading: headings(all, () => 1) })
    const { tarmac } = corners.find((c) => c.kerb[3].p[0] < 0)!
    // Its left edge, a little way up.
    for (const [x, y] of [[-2.65, 3.5], [-2.3, 6]]) expect(tarmac.some((p) => Math.hypot(p[0] - x, p[1] - y) < 1.2)).toBe(true)
  })

  it('lies over both roads where they climb and bend', () => {
    // Up the street, and the side road drops away and turns up again.
    const up = { ...east, pts: [[0, 0, 50], [6, 0, 50.6], [12, 0, 51.6], [60, 0, 56]] }
    const down = { ...side, pts: [[0, 0, 50], [0, 5, 49.8], [1, 10, 49.2], [4, 16, 49.4], [20, 40, 50]] }
    const all = [west, up, down]
    const { corners } = cornersOf(all, { ...rules, heading: headings(all, () => 1) })
    const tar = new Mesher()
    for (const c of corners) buildCorner(c, { onRoad: () => false, height: () => 48 }, tar, new Mesher(), new Mesher())
    const at = (k: number) => tar.p.slice(tar.i[k] * 3, tar.i[k] * 3 + 3)
    let looked = 0
    for (let i = 0; i < tar.i.length; i += 3) {
      const [x, y, z] = [0, 1, 2].map((k) => (at(i)[k] + at(i + 1)[k] + at(i + 2)[k]) / 3)
      // The street, as `square.ts` lays it: lower at its edges.
      if (x < 0 || Math.abs(z) > 2.6) continue
      // Not the drop under its edges.
      const [u, v] = [1, 2].map((k) => at(i + k).map((q, n) => q - at(i)[n]))
      if (Math.abs(u[2] * v[0] - u[0] * v[2]) < 1e-6) continue
      const [a, b] = [[0, 50], [6, 50.6], [12, 51.6], [60, 56]].flatMap((p, k, l) => (l[k + 1] && x >= p[0] && x < l[k + 1][0] ? [p, l[k + 1]] : []))
      looked++
      expect(y).toBeGreaterThan(a[1] + ((b[1] - a[1]) * (x - a[0])) / (b[0] - a[0]) + 0.05 - (0.05 * Math.abs(z)) / 2.7)
    }
    expect(looked).toBeGreaterThan(20)
  })

  it('brings a side road up to the one it joins', () => {
    // It leaves at a slant, down hill, from a street that climbs.
    const up = { ...east, pts: [[0, 0, 50], [60, 0, 54]] }
    const under = { ...side, pts: [[0, 0, 50], [30, 30, 47]] }
    const all = [{ ...west, pts: [[-60, 0, 46], [0, 0, 50]] }, up, under]
    const { corners } = cornersOf(all, { ...rules, heading: headings(all, () => 1) })
    expect(corners).toHaveLength(2)
    for (const { mouth, level } of corners) {
      // From the street's edge down to the side road, never in a step.
      const lines = mouth[0].map((_, m) => mouth.map((row) => level(row[m][0], row[m][1])))
      for (const line of lines) for (let k = 1; k < line.length; k++) expect(Math.abs(line[k] - line[k - 1])).toBeLessThan(0.25)
      for (const [x, y] of mouth[0]) expect(level(x, y)).toBeGreaterThanOrEqual(50 + (x * 4) / 60)
    }
  })

  it('starts a side road at the edge of the one it joins, under its ramp', () => {
    const all = [west, east, side]
    const { hidden, corners } = cornersOf(all, { ...rules, heading: headings(all, () => 1) })
    expect(hidden(east)).toEqual([0, 0])
    const [from, to] = hidden(side)
    expect(to).toBe(0)
    // Out from under it, and the ramp goes on past there on both sides.
    expect(from).toBeGreaterThan(2)
    expect(corners.map((c) => c.mouth.at(-1)![0][1] > from + 0.4)).toEqual([true, true])
  })

  it('has a short road to itself, unless there is another at its far end', () => {
    const link = { ...east, pts: [[0, 0, 50], [8, 0, 50]] }
    const on = { ...east, id: 4, pts: [[8, 0, 50], [60, 0, 50]] }
    const taken = (y: number) => {
      const all = [west, link, on, side, { ...side, id: 5, pts: [[8, 0, 50], [8, y, 50]] }]
      return cornersOf(all, { ...rules, heading: headings(all, () => 1) }).cuts(link)![0][0]
    }
    expect(taken(-60)).toBeGreaterThan(7)
    expect(taken(60)).toBeLessThan(4)
  })

  it('comes down to a road with no pavement, and leaves a short one alone', () => {
    const bare = { ...side, pavement: [false, false] as [boolean, boolean] }
    const one = cornersOf([west, east, bare], { ...rules, heading: headings([west, east, bare], () => 1) })
    for (const { kerb } of one.corners) expect(kerb.map((s) => s.paved).sort()[0]).toBe(0)
    const stub = { ...side, pts: [[0, 0, 50], [0, 3.5, 50]] }
    expect(cornersOf([west, east, stub], { ...rules, heading: headings([west, east, stub], () => 1) }).corners).toEqual([])
  })
})

describe('the route on the road', () => {
  // North 20 m, east 20 m, climbing; the corner is there twice, once for each road.
  const way = [
    [0, 0, 50, 0],
    [0, 20, 52, 20],
    [0, 20, 52, 20],
    [20, 20, 54, 40],
  ]

  it('starts at the rider and stops where asked', () => {
    expect(stretch(way, 10, 30)).toEqual([
      [0, 10, 51, 10],
      [0, 20, 52, 20],
      [10, 20, 53, 30],
    ])
    expect(stretch(way, 40, 90)).toEqual([])
  })

  it('is a narrow strip just above the road, from behind the bike', () => {
    expect(buildRibbon(way, 25)!.n).toBeCloseTo(5)
    const { mesh, e, n } = buildRibbon(way, 10)!
    expect([e, n]).toEqual([0, 0])
    const [x, y, z] = mesh.position
    expect(x).toBeCloseTo(-0.2)
    expect(y).toBeCloseTo(50.15)
    expect(z).toBeCloseTo(0)
    expect(Math.max(...mesh.index)).toBe(mesh.position.length / 3 - 1)
    expect(buildRibbon(way, 40)).toBeNull()
    expect(buildRibbon([], 0)).toBeNull()
  })
})

describe('the eye', () => {
  it('survives the smoothing, and sits on the left', () => {
    const v = toView({ e: 490_000, n: 210_000, up: 80, heading: Math.PI / 2, pitch: 0.05 })
    const eye = fromView(v, keepLeft(null, 'paved', 0))
    // Riding north, left is west.
    expect(eye.e).toBeCloseTo(490_000 - 1.15, 3)
    expect(eye.n).toBeCloseTo(210_000, 3)
    expect(eye.up).toBeCloseTo(81.62)
    expect(eye.pitch).toBeCloseTo(0.05)
    expect(Math.cos(eye.heading)).toBeCloseTo(0)
  })

  it('drifts to the middle off road, and back on tarmac', () => {
    let left = keepLeft(null, 'paved', 0)
    let last = left
    for (let t = 0; t < 4; t += 0.05) {
      left = keepLeft(left, 'gravel', 0.05)
      expect(last - left).toBeLessThan(0.06)
      last = left
    }
    expect(left).toBeLessThan(0.05)
    expect(keepLeft(left, 'paved', 9)).toBeCloseTo(1.15, 2)
    expect(keepLeft(null, 'ground', 0)).toBe(0)
  })

  it('reads heights between the points ahead', () => {
    const ahead: [number, number][] = [
      [0, 10],
      [20, 14],
    ]
    expect([0, 5, 50].map((d) => heightAhead(ahead, d))).toEqual([10, 11, 14])
    expect(heightAhead([], 5)).toBe(0)
  })

  it('asks for less detail only when frames are slow', () => {
    expect(nextLevel('high', 60)).toBe('high')
    expect(nextLevel('high', 25)).toBe('medium')
    expect(nextLevel('low', 10)).toBe('low')
  })
})

describe('a railway bridge', () => {
  // With spare points along one side, and closed, as they come.
  const ring = [[0, 0], [0, 1], [0, 2], [0, 5], [20, 5], [20, 0], [0, 0]]
  const built = (kind: 'wall' | 'deck' | 'parapet') => {
    const parts: Record<string, Mesher> = {}
    buildBridge({ part: kind, ring, z: [59, 61.3] }, (name) => (parts[name] ??= new Mesher()))
    return parts
  }

  it('has four corners', () => {
    expect(corners(ring)).toHaveLength(4)
  })

  it('keeps the rain off what is under its deck', () => {
    const z: [number, number] = [59, 61.3]
    const roof = roofOf({ part: 'deck', ring, z }, [1000, 2000])
    expect(roof.slice(0, 2)).toEqual([1010, 2002.5])
    expect(Math.abs(roof[2])).toBeCloseTo(1)
    expect(roof.slice(4)).toEqual([10, 2.5, 59, 61.3])
    expect(roofOf({ part: 'wall', ring, z }, [0, 0])).toEqual([])
    // Nearest first, and only those near enough to see under.
    const at = (e: number) => new Float32Array([e, 0, 0, 1, 9, 2, 5, 6])
    setRoofs([at(500), at(90), at(20)], [0, 0], (e, n) => [e, -n])
    const { roofAt, roofSize } = ROOFS
    expect(roofAt.value.map((v) => v.x).slice(0, 2)).toEqual([20, 90])
    expect(roofAt.value[0].w).toBe(-1)
    expect(roofSize.value.map((v) => v.x)).toEqual([9, 9, 0])
  })

  it('stands in the ground and keeps clear of the road', () => {
    const up = (m: Mesher) => m.p.filter((_, i) => i % 3 === 1)
    expect(Math.min(...up(built('wall').walls))).toBeLessThan(59)
    expect(Math.min(...up(built('deck').trim))).toBe(59)
    const { trim, walls } = built('parapet')
    expect([Math.min(...up(trim)), Math.max(...up(trim))]).toEqual([59, 61.3])
    expect(Math.min(...up(walls))).toBeCloseTo(60.2)
  })

  it('is of materials there are, each face wound to be seen from outside', () => {
    for (const way of [ring, [...ring].reverse()])
      for (const kind of ['wall', 'deck', 'parapet'] as const) {
        const parts: Record<string, Mesher> = {}
        buildBridge({ part: kind, ring: way, z: [59, 61.3] }, (name) => (parts[name] ??= new Mesher()))
        for (const [name, { p, n, u, i }] of Object.entries(parts)) {
          expect(['walls', 'trim']).toContain(name)
          // All of one picture, however long the wall.
          if (name === 'walls') expect(new Set(u.filter((_, k) => k % 2 === 0).map((v) => Math.floor(v / LAYER_U))).size).toBe(1)
          for (let k = 0; k < i.length; k += 3) {
            const [a, b, c] = [0, 1, 2].map((v) => p.slice(i[k + v] * 3, i[k + v] * 3 + 3))
            const [e, f] = [b, c].map((v) => v.map((x, m) => x - a[m]))
            const cross = [e[1] * f[2] - e[2] * f[1], e[2] * f[0] - e[0] * f[2], e[0] * f[1] - e[1] * f[0]]
            const normal = n.slice(i[k] * 3, i[k] * 3 + 3)
            expect(cross.reduce((s, v, m) => s + v * normal[m], 0)).toBeGreaterThan(0)
          }
        }
      }
  })

  it('faces outwards', () => {
    const { p, n } = built('deck').trim
    for (let i = 0; i < p.length; i += 3) {
      if (n[i + 1]) continue
      // From the middle, at 10 east and 2.5 north.
      expect((p[i] - 10) * n[i] + (p[i + 2] + 2.5) * n[i + 2]).toBeGreaterThan(0)
    }
  })
})

describe('the line ridden', () => {
  /** Ride east, then turn north at the origin, a metre at a time. */
  const ride = (line: Line, way: (d: number) => [number, number], from: number, to: number) => {
    const out = []
    for (let d = from; d <= to; d++) {
      const [p, q] = [way(d), way(d + 0.01)]
      const road = Array.from({ length: 13 }, (_, k) => [...way(d + 2 * k), 50])
      const heading = Math.atan2(q[1] - p[1], q[0] - p[0])
      out.push({ d, ...line.at({ snap: { position: p, heading, speed: 7 }, road, company: [] } as unknown as Frame) })
    }
    return out
  }

  it('is the road itself where that is straight', () => {
    for (const { d, e, n, heading } of ride(new Line(), (d) => [d, 0], 0, 40)) {
      expect(e).toBeCloseTo(d)
      expect(n).toBeCloseTo(0)
      expect(heading).toBeCloseTo(0)
    }
  })

  it('rounds a right angle, looking into it first', () => {
    const seen = ride(new Line(), (d) => (d < 0 ? [d, 0] : [0, d]), -40, 40)
    const at = (d: number) => seen.find((s) => s.d === d)!
    expect(at(-25).heading).toBeCloseTo(0)
    expect(at(-3).heading).toBeGreaterThan(0.5)
    expect(at(10).heading).toBeCloseTo(Math.PI / 2)
    // Never off the tarmac, and never a jerk.
    expect(Math.hypot(at(0).e, at(0).n)).toBeLessThan(2.1)
    seen.slice(1).forEach((s, i) => {
      expect(s.heading - seen[i].heading).toBeGreaterThan(-1e-9)
      expect(s.heading - seen[i].heading).toBeLessThan(0.2)
      expect(Math.hypot(s.e - seen[i].e, s.n - seen[i].n)).toBeLessThan(1.01)
    })
  })

  it('goes by the ride when that turns round or skips', () => {
    const line = new Line()
    const back = ride(line, (d) => (d < 0 ? [d, 0] : [-d, 0]), -20, 20)
    expect(back.every((s) => Number.isFinite(s.e + s.heading))).toBe(true)
    expect(Math.abs(back.at(-1)!.heading)).toBeCloseTo(Math.PI)
    expect(ride(line, (d) => [500, d], 0, 0)[0]).toMatchObject({ e: 500, n: 0 })
  })
})

describe('the camera behind the bike', () => {
  const frame = (at: number[], heading: number, road: number[][], speed = 0) =>
    ({
      snap: { position: at.slice(0, 2), heading, speed, surface: 'paved' },
      tel: { cadence_rpm: 80 },
      road,
      company: [],
    }) as unknown as Frame
  /** East to the corner at 0, then north. */
  const bend = (d: number) => (d < 0 ? [d, 0, 50] : [0, d, 50])
  const camera = (line: Line, f: Frame) => fromChase(toView(chaseOf(f, line)), 0)
  const at = (line: Line, d: number, speed = 0) => {
    const road = Array.from({ length: 20 }, (_, k) => bend(d + 2 * k))
    return camera(line, frame(bend(d), d < 0 ? 0 : Math.PI / 2, road, speed))
  }

  it('starts straight behind, above the road and looking down at the rider', () => {
    const eye = at(new Line(), -30)
    expect(eye.e).toBeCloseTo(-35.5, 1)
    expect(eye.n).toBeCloseTo(0)
    expect(eye.up).toBeCloseTo(52.5)
    expect(eye.pitch).toBeLessThan(0)
  })

  it('keeps near the road round a corner, with the rider in front of it', () => {
    const line = new Line()
    for (let d = -30; d <= 30; d += 0.5) {
      const eye = at(line, d)
      const off = eye.e < 0 && eye.n < 0 ? Math.abs(eye.n) : Math.min(Math.abs(eye.e), Math.abs(eye.n))
      expect(off).toBeLessThan(2.5)
    }
    expect(at(line, 30).heading).toBeCloseTo(Math.PI / 2)
  })

  it('turns round with the bike', () => {
    const line = new Line()
    const road = (d: number, way: number) =>
      Array.from({ length: 20 }, (_, k) => [d + way * 2 * k, 0, 50])
    for (let d = 0; d <= 20; d++) camera(line, frame([d, 0], 0, road(d, 1)))
    for (let d = 20; d >= 0; d--) {
      const eye = camera(line, frame([d, 0], Math.PI, road(d, -1)))
      expect(eye.e).toBeCloseTo(d + 5.5, 1)
    }
  })

  it('sees the rider on the left of the road, pedalling as they do', () => {
    const f = frame([0, 0], 0, [[0, 0, 50], [40, 0, 54]])
    const you = new Line().rider(f, 1.15)
    expect(you).toMatchObject({ name: 'You', cadence: 80, ghost: false })
    expect(you.n).toBeCloseTo(1.15)
    expect(Math.tan(you.pitch)).toBeGreaterThan(0.04)
  })
})

describe('other riders', () => {
  it('wear helmets that are the right way out and clear of the head, vents and all', () => {
    const g = helmetOf()
    const [at, out] = ['position', 'normal'].map((name) => g.getAttribute(name))
    const middle = [0.372, 1.58, 0]
    let above = 0
    for (let i = 0; i < at.count; i++) {
      const p = [at.getX(i), at.getY(i), at.getZ(i)]
      const n = [out.getX(i), out.getY(i), out.getZ(i)]
      expect(Math.hypot(...n)).toBeCloseTo(1, 3)
      // The rim turns in; all above it faces out.
      if (p[1] < 1.64) continue
      above++
      expect(n.reduce((sum, v, k) => sum + v * (p[k] - middle[k]), 0)).toBeGreaterThan(-0.05)
      // The head: as `bodyOf` draws it.
      expect(Math.hypot((p[0] - 0.385) / 0.1, (p[1] - 1.565) / 0.12, p[2] / 0.08)).toBeGreaterThan(1)
    }
    expect(above).toBeGreaterThan(500)
    expect(at.count / 3).toBeLessThan(1500)
  })

  const friend = (over: Partial<Companion>) =>
    ({ name: 'Alex', ghost: false, ahead_m: 20, ...over }) as Companion

  it('ride on the left, on the road, up its hills and round its corners', () => {
    // East for 20 m, climbing one in ten, then north.
    const road = Array.from({ length: 31 }, (_, k) => {
      const d = 2 * k
      return d < 20 ? [d, 0, d / 10] : [20, d - 20, d / 10]
    })
    const who = [friend({ ahead_m: 8 }), friend({ name: 'Jo', ahead_m: 40 })]
    const snap = { position: [0, 0], heading: 0, speed: 7, surface: 'paved' }
    const frame = { snap, road, company: who } as unknown as Frame
    const [alex, jo] = new Line().company(frame)
    expect(alex.e).toBeCloseTo(8, 1)
    expect(alex.n).toBeGreaterThan(0)
    expect(alex.up).toBeCloseTo(0.87)
    expect(Math.tan(alex.pitch)).toBeCloseTo(0.1)
    expect(jo.heading).toBeCloseTo(Math.PI / 2)
    expect(jo.e).toBeLessThan(20)
    expect(jo.n).toBeCloseTo(20)
  })

  it('have their wheels on the road as it is drawn, or on the route painted there', () => {
    const road = [[0, 0, 50], [30, 0, 50]]
    const heights = ['service', 'tertiary', 'trunk_link'].map((cls) => {
      const ways = [{ from: 0, id: 0, cls, one_way: false }]
      const up = (left: number, over = {}) =>
        new Line().rider({ snap: { position: [0, 0], heading: 0, speed: 7, surface: 'paved', ...over }, road, ways, tel: {}, company: [] } as unknown as Frame, left).up - 50
      const way = { on_route: true, done: false, remaining_m: 900 }
      expect(up(0)).toBeCloseTo(liftOf({ id: 0, cls }))
      expect(up(0)).toBeGreaterThan(up(1.15))
      expect(up(0.1, { route: way })).toBeCloseTo(0.15)
      expect(up(1.15, { route: way })).toBeCloseTo(up(1.15))
      return up(0)
    })
    expect(heights).toEqual([...heights].sort((a, b) => a - b))
  })

  it('are left out once behind or out of sight', () => {
    const road = [[0, 0, 0], [30, 0, 0]]
    const company = [-10, 25, 500].map((ahead_m) => friend({ ahead_m }))
    const snap = { position: [0, 0], heading: 0, speed: 7, surface: 'paved' }
    expect(new Line().company({ snap, road, company } as unknown as Frame)).toHaveLength(1)
  })

  it('pull out before they pass', () => {
    expect(leftOf(friend({ ahead_m: 20 }), 1)).toBeCloseTo(1.4)
    expect(leftOf(friend({ ahead_m: 1 }), 1)).toBeCloseTo(0.2)
  })

  it('go two by two in a group on the road, one in front to follow', () => {
    const left = (i: number, ahead_m: number) => leftOf(friend({ ahead_m, close: true }), i)
    // The rider's own line is 1.15 m out, and handlebars half a metre wide.
    expect(left(0, 4)).toBeCloseTo(1.15)
    expect(left(1, 4.3)).toBeLessThan(0.3)
    // Never through the rider.
    for (let i = 0; i < 5; i++) for (const d of [-1.5, 0, 1.5]) expect(left(i, d)).toBeLessThan(0.3)
  })

  it('leave the middle of a track to the rider, and stay out of the hedge', () => {
    for (let i = 0; i < 5; i++)
      for (const ahead_m of [0, 3, 20]) {
        const out = Math.abs(leftOf(friend({ ahead_m }), i, true))
        expect(out).toBeGreaterThan(0.5)
        expect(out).toBeLessThan(1)
      }
  })

  it('bend their knees forwards, never further than a leg is long', () => {
    for (let a = 0; a < 6.28; a += 0.3) {
      const foot: [number, number] = [0.17 * Math.cos(a) - 0.05, 0.36 - 0.17 * Math.sin(a)]
      const [x, y] = knee([-0.13, 1], foot)
      expect(Math.hypot(x + 0.13, y - 1)).toBeCloseTo(0.45)
      expect(Math.hypot(x - foot[0], y - foot[1])).toBeCloseTo(0.45, 1)
      expect(x).toBeGreaterThan(0)
    }
  })
})

describe('the time of day', () => {
  it('follows the sun', () => {
    const at = (when: string) => sunAt(new Date(when), 52, -1.5)
    // Midsummer and midwinter noon, give or take the clock.
    expect(at('2026-06-21T12:08:00Z').elevation).toBeCloseTo(61.4, 0)
    expect(at('2026-12-21T12:04:00Z').elevation).toBeCloseTo(14.6, 0)
    expect(at('2026-06-21T08:00:00Z').climbing).toBe(true)
    expect(at('2026-06-21T18:00:00Z').climbing).toBe(false)
  })

  it('picks the light that fits', () => {
    const at = (when: string) => hourAt(new Date(when), 52, -1.5)
    expect(at('2026-12-21T12:00:00Z')).toBe('day')
    expect(at('2026-12-21T09:15:00Z')).toBe('morning')
    expect(at('2026-12-21T15:30:00Z')).toBe('evening')
    expect(at('2026-12-21T19:00:00Z')).toBe('dusk')
  })
})

describe('street lamps', () => {
  it('stand evenly along a road and clear of its ends', () => {
    expect(lampsAlong(20)).toEqual([])
    expect(lampsAlong(50)).toEqual([25])
    const many = lampsAlong(400)
    expect(many.length).toBe(11)
    expect(many[0]).toBeGreaterThan(9)
    expect(many.at(-1)).toBeLessThan(391)
  })

  it('light the road whichever way it bends or climbs', () => {
    const parts: Record<string, Mesher> = {}
    const pts = [[0, 0, 10], [30, 0, 13], [30, 60, 13]]
    buildLamps(pts, () => 3, () => true, () => 12, (name) => (parts[name] ??= new Mesher()))
    const { pool, lamp } = parts
    // Nowhere under the road, nor far above it.
    for (let i = 1; i < pool.p.length; i += 3) {
      expect(pool.p[i]).toBeGreaterThan(10.1)
      expect(pool.p[i]).toBeLessThan(13.3)
    }
    expect(Math.min(...lamp.p.filter((_, i) => i % 3 === 1))).toBeGreaterThan(15)
  })
})

describe('the light', () => {
  it('still finds its place in what Three.js lights things with', () => {
    teachShadows()
    const once = THREE.ShaderChunk.lights_fragment_begin
    expect(once).toContain('farShade')
    expect(once).toContain('underCloud(')
    expect(once).toContain('irradiance *= 1. +')
    teachShadows()
    expect(THREE.ShaderChunk.lights_fragment_begin).toBe(once)
  })
})

describe('houses by the road', () => {
  it('are drawn in where they would stand on it', () => {
    // A road that cuts across a corner, and one that is well clear.
    const across = (x: number, y: number) => x + y > 14 && x + y < 20
    const b = clearOf([0, 0, 10, 8], across)
    expect(b).not.toBeNull()
    const [x0, y0, x1, y1] = b!
    for (let t = 0; t <= 1; t += 0.1)
      for (const [x, y] of [[x1, y0 + (y1 - y0) * t], [x0 + (x1 - x0) * t, y1]]) expect(across(x, y)).toBe(false)
    expect((x1 - x0) * (y1 - y0)).toBeGreaterThan(30)
    expect(clearOf([0, 0, 10, 8], (x) => x > 40)).toEqual([0, 0, 10, 8])
    expect(clearOf([0, 0, 10, 8], () => true)).toBeNull()
  })

  /** Anything a rider's height above a road, which is at zero. */
  const met = (parts: Record<string, Mesher>, on: (x: number, y: number) => boolean) => {
    let count = 0
    for (const { p, i } of Object.values(parts))
      for (let t = 0; t < i.length; t += 3)
        for (const [u, v] of [[0, 0], [1, 0], [0, 1], [0.5, 0.5], [0.5, 0], [0, 0.5], [0.33, 0.33], [0.1, 0.2], [0.7, 0.1]]) {
          const at = (n: number) => p[i[t] * 3 + n] * (1 - u - v) + p[i[t + 1] * 3 + n] * u + p[i[t + 2] * 3 + n] * v
          if (at(1) > 0.15 && at(1) < HEADROOM && on(at(0), -at(2))) count++
        }
    return count
  }

  it('leave every road open, however house and road lie', () => {
    let [drawn, moved, swept, all] = [0, 0, 0, 0]
    for (let seed = 0; seed < 400; seed++) {
      const r = rng(seed * 7919)
      // A slanting house, sometimes with a wing or a slanting wall.
      const [w, d, turn] = [6 + r() * 22, 5 + r() * 9, r() * 6.28]
      const [cut, lean] = [r() < 0.4 ? d * 0.5 : 0, r() < 0.4 ? r() * 4 : 0]
      const shape = cut
        ? [[0, 0], [w, 0], [w, cut], [w * 0.5, cut], [w * 0.5, d + 4], [0, d]]
        : [[0, 0], [w, 0], [w - lean, d], [lean * 0.4, d]]
      const ring = shape.map(([x, y]) => [
        (x - w / 2) * Math.cos(turn) - (y - d / 2) * Math.sin(turn),
        (x - w / 2) * Math.sin(turn) + (y - d / 2) * Math.cos(turn),
      ])
      // A road with a bend in it, going anywhere at all: often right through.
      const [half, way, off, bend] = [1.5 + r() * 2.5, r() * 6.28, r() * 14, r() * 2 - 1]
      const line = [-60, 0, 60].map((l) => {
        const a = way + (l > 0 ? bend : 0)
        return [Math.cos(a) * l - Math.sin(way) * off, Math.sin(a) * l + Math.cos(way) * off]
      })
      const far = (x: number, y: number) =>
        Math.min(
          ...[0, 1].map((k) => {
            const [a, b] = [line[k], line[k + 1]]
            const [dx, dy] = [b[0] - a[0], b[1] - a[1]]
            const t = clamp(((x - a[0]) * dx + (y - a[1]) * dy) / (dx * dx + dy * dy), 0, 1)
            return Math.hypot(x - a[0] - dx * t, y - a[1] - dy * t)
          }),
        )
      const build = (tooNear: (x: number, y: number) => boolean) => {
        const parts: Record<string, Mesher> = {}
        buildHouses([ring], [430_000 + seed * 31, 102_000], () => 0, (n) => (parts[n] ??= new Mesher()), () => line[1], undefined, tooNear)
        return parts
      }
      const on = (x: number, y: number) => far(x, y) < half
      if (met(build(() => false), on)) moved++
      const parts = build((x, y) => far(x, y) < half + 0.7)
      if (!Object.keys(parts).length) continue
      drawn++
      all += Object.values(parts).reduce((sum, m) => sum + m.i.length / 3, 0)
      for (const m of Object.values(parts)) swept += sweep(m, on, () => 0)
      expect(met(parts, on), `house ${seed}`).toBe(0)
    }
    // The test is worth something: many stood in the road to begin with, and
    // they made room by themselves, with next to nothing cut away.
    expect(moved).toBeGreaterThan(100)
    expect(drawn).toBeGreaterThan(250)
    expect(swept / all).toBeLessThan(0.001)
  })

  it('and nor does anything else stand there', () => {
    const wall = new Mesher()
    for (let x = -10; x < 10; x++)
      wall.quad(...([[x, 0], [x + 1, 0], [x + 1, 1.5], [x, 1.5]].map(([e, z]) => wall.vert([e, z, 0], [0, 0, 1])) as [number, number, number, number]))
    // One long piece, whose corners are all clear of the road.
    wall.quad(...([[-10, 0], [10, 0], [10, 1], [-10, 1]].map(([e, z]) => wall.vert([e, z, -4], [0, 0, 1])) as [number, number, number, number]))
    // Overhead, and flat on the ground.
    for (const z of [5, 0.02]) wall.quad(...([[-3, 0], [3, 0], [3, 3], [-3, 3]].map(([e, n]) => wall.vert([e, z, -n], [0, 1, 0])) as [number, number, number, number]))
    const on = (x: number) => Math.abs(x) < 2.5
    sweep(wall, on, () => 0)
    expect(met({ wall }, on)).toBe(0)
    expect(wall.i.length / 6).toBe(14 + 2)
    expect(offRoad([0, 0, 9, 5, 0, 9], 3, on)).toEqual([5, 0, 9])
  })
})

describe('gardens', () => {
  const house = (x: number, y: number, w = 9, d = 7) => [[x, y], [x + w, y], [x + w, y + d], [x, y + d]]
  // A road along y = 0, and three houses behind it, the first two joined.
  const place: Place = {
    corner: [430_080, 102_000],
    onWay: (_, y) => Math.abs(y) < 3,
    isWild: () => false,
    road: (x) => [x, 0],
  }
  const rings = [house(20, 12), house(29, 12), house(50, 12), house(80, 12, 4, 4)]

  it('share out the ground between houses, and none is for a shed', () => {
    const plots = plotsOf(rings, place)
    expect(plots).toHaveLength(3)
    // Every garden holds its own house, and no place is in two of them.
    plots.forEach((p, i) => expect(within(p.ring, rings[i][0][0] + 4.5, 15)).toBe(true))
    for (let x = 0; x < 100; x += 1.37)
      for (let y = -5; y < 50; y += 1.61)
        expect(plots.filter((p) => within(p.ring, x, y)).length).toBeLessThan(2)
    // They stop short of the road.
    for (const p of plots) for (const [, y] of p.ring) expect(y).toBeGreaterThan(3)
  })

  it('stay off the road and leave the way to the door open', () => {
    const parts: Record<string, Mesher> = {}
    const garden: Garden = {
      ...place,
      height: () => 10,
      onHouse: (x, y) => rings.some((r) => within(r, x, y)),
      onPath: () => false,
      part: (name) => (parts[name] ??= new Mesher()),
      fenced: new Set(),
      pave: () => {},
      hedge: () => {},
      flowers: () => {},
      shrub: () => {},
      tree: () => {},
    }
    const plots = plotsOf(rings, place)
    const doors = [24, 33, 54].map((x) => ({ at: [x, 12], out: [0, -1] }))
    plots.forEach((p, i) => buildGarden({ ...p, edge: 'wall' }, waysOf(p, [doors[i]], garden), garden))
    expect(parts.path.i.length).toBeGreaterThan(0)
    // What faces up is the right way out: its corners go anticlockwise.
    for (const { p, n, i } of Object.values(parts))
      for (let k = 0; k < i.length; k += 3) {
        const [a, b, c] = [0, 1, 2].map((j) => i[k + j] * 3)
        if (n[a + 1] < 0.9) continue
        const up = (p[b + 2] - p[a + 2]) * (p[c] - p[a]) - (p[b] - p[a]) * (p[c + 2] - p[a + 2])
        expect(up).toBeGreaterThan(0)
      }
    // The paths and drives reach the road all across, and go in under its edge.
    const near = parts.path.p.filter((_, k) => k % 3 === 2).map((z) => -z).filter((y) => y < 3)
    expect(near.length % 3).toBe(0)
    expect(near.length).toBeGreaterThanOrEqual(9)
    const { p } = parts.walls
    expect(p.length).toBeGreaterThan(0)
    for (let i = 0; i < p.length; i += 3) {
      const [x, y] = [p[i], -p[i + 2]]
      expect(Math.abs(y)).toBeGreaterThan(2.5)
      if (y < 6) for (const d of doors) expect(Math.abs(x - d.at[0])).toBeGreaterThan(0.6)
    }
  })
})
