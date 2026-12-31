// Whoever and whatever else is out: parked cars, walkers, birds, other traffic.
import { describe, expect, it } from 'vitest'
import type { Frame } from '../types'
import { birdAt, flockOver } from './birds'
import { faceOf, type Lump } from './face'
import { Line } from './line'
import { CAR, CARS, PAINTS, parkAlong, walksAlong, type Street } from './parking'
import { readWalks, walkersOn, whereAt } from './people'
import { Traffic } from './traffic'

const street = (over: Partial<Street> = {}): Street => ({
  pts: [[0, 0, 50], [200, 0, 60]],
  half: 2.7,
  lift: 0.05,
  pavement: [true, true],
  ...over,
})
/** Another road joins here, and a drive there. */
const onRoad = (x: number, y: number) => Math.abs(y) < 2.8 || Math.abs(x - 100) < 3
const isDrive = (x: number, y: number) => Math.abs(x - 40) < 1.5 && y > 4 && y < 6
const ground = (corner = [0, 0]) => ({ corner, wanted: () => true, onRoad, isDrive })
const rows = (list: number[], each: number) =>
  Array.from({ length: list.length / each }, (_, i) => list.slice(i * each, (i + 1) * each))
/** A lot of different streets. */
const many = Array.from({ length: 40 }, (_, i) => rows(parkAlong(street(), ground([i * 240, 0])), CAR)).flat()

describe('parked cars', () => {
  it('leave a rider room, and junctions and drives clear', () => {
    expect(many.length).toBeGreaterThan(60)
    for (const [x, y] of many) {
      // Half a car is 0.96 m with a van.
      expect(Math.abs(y) - 0.96).toBeGreaterThan(1.9)
      expect(Math.abs(x - 100)).toBeGreaterThan(8)
      if (y > 0) expect(Math.abs(x - 40)).toBeGreaterThan(3.4)
    }
  })

  it('stand on the hill, along the road, with their kerbside wheels up', () => {
    for (const [x, y, z, turn, pitch, roll, kind, paint] of many) {
      const forwards = Math.cos(turn) > 0
      expect(Math.abs(Math.sin(turn))).toBeCloseTo(0)
      expect(z).toBeCloseTo(50 + x / 20 + 0.11, 1)
      expect(pitch).toBeCloseTo((forwards ? 1 : -1) * Math.atan(0.05), 3)
      // The car's left is up if that is where the kerb is.
      expect(roll > 0).toBe(forwards === y > 0)
      expect(CARS[kind] && PAINTS[paint]).toBeTruthy()
    }
  })

  it('do not overlap, and are the same every ride', () => {
    const cars = rows(parkAlong(street(), ground()), CAR)
    cars.forEach((a, i) =>
      cars.slice(i + 1).forEach((b) => expect(Math.hypot(a[0] - b[0], a[1] - b[1])).toBeGreaterThan(5)),
    )
    expect(rows(parkAlong(street(), ground()), CAR)).toEqual(cars)
  })

  it('are not left on narrow lanes, or where there is no pavement', () => {
    expect(parkAlong(street({ half: 2.3 }), ground())).toEqual([])
    expect(parkAlong(street({ pavement: [false, false] }), ground())).toEqual([])
  })
})

describe('people on foot', () => {
  const list = walksAlong(street({ pavement: [true, false] }), () => true, onRoad)
  const walks = readWalks(new Float32Array(list), 1000, 2000)

  it('have a pavement each side of a turning, on the side that has one', () => {
    expect(walks).toHaveLength(2)
    for (const { pts } of walks)
      for (const [e, n] of pts) {
        expect(n).toBeCloseTo(2000 + 4.18, 2)
        expect(onRoad(e - 1000, n - 2000)).toBe(false)
      }
  })

  it('walk up it and back without a jump, facing where they go', () => {
    const [walk] = walks
    const walker = { ...walkersOn(walk, 0)[0], walk, from: 0, speed: 1.4 }
    let last = whereAt(walker, 0)
    for (let t = 0.1; t < 200; t += 0.1) {
      const now = whereAt(walker, t)
      const [de, dn] = [now.e - last.e, now.n - last.n]
      expect(Math.hypot(de, dn)).toBeLessThan(0.2)
      if (now.walking && last.walking) expect(de * Math.cos(now.heading) + dn * Math.sin(now.heading)).toBeGreaterThan(-0.01)
      last = now
    }
  })

  it('wrap up in winter', () => {
    const coats = (winter: number) =>
      walks.flatMap((w) => walkersOn(w, winter)).map((w) => w.clothes[0].reduce((a, b) => a + b))
    expect(coats(0).length).toBeGreaterThan(0)
    const mean = (all: number[]) => all.reduce((a, b) => a + b) / all.length
    expect(mean(coats(1))).toBeLessThan(mean(coats(0)))
  })
})

describe('faces', () => {
  it('are on the front of the head, the same on both sides', () => {
    const [at, size]: [number, number, number][] = [[0.02, 1.6, 0], [0.1, 0.12, 0.08]]
    const { whites, pupils, brows, mouth, flesh } = faceOf(at, size)
    for (const [l, r] of [whites, pupils, brows]) {
      expect(l.at).toEqual([r.at[0], r.at[1], -r.at[2]])
      expect(l.at[0]).toBeGreaterThan(0.08)
    }
    // The pupil shows in front of the white of the eye.
    const front = ({ at: p, size: s }: Lump) => p[0] + s[0]
    expect(front(pupils[0])).toBeGreaterThan(front(whites[0]))
    expect(brows[0].at[1]).toBeGreaterThan(whites[0].at[1])
    expect(mouth[0].at[1]).toBeLessThan(flesh[0].at[1])
  })
})

describe('birds', () => {
  const over = (day: number) =>
    Array.from({ length: 900 }, (_, i) => flockOver(i % 30, Math.floor(i / 30), day)).filter((f) => f !== null)

  it('come and go with the season', () => {
    const of = (day: number, bird: string) => over(day).filter((f) => f.bird === bird)
    expect(of(15, 'swallow')).toEqual([])
    expect(of(196, 'swallow').length).toBeGreaterThan(50)
    const crowd = (day: number) => Math.max(...of(day, 'rook').map((f) => f.count))
    expect(crowd(15)).toBeGreaterThan(crowd(196))
  })

  it('fly smoothly, over the trees or at least over a rider', () => {
    for (const flock of over(196).slice(0, 40))
      for (let k = 0; k < flock.count; k++)
        for (let t = 0; t < 60; t += 3) {
          const [a, b] = [birdAt(flock, k, t), birdAt(flock, k, t + 0.1)]
          expect(Math.hypot(b[0] - a[0], b[1] - a[1], b[2] - a[2])).toBeLessThan(3)
          expect(a[2]).toBeGreaterThan(3)
        }
  })
})

describe('others on the road', () => {
  /** A ride east along a straight road. */
  const frameAt = (e: number, surface = 'paved') =>
    ({
      snap: { position: [e, 0], heading: 0, speed: 8, surface, junction: null },
      road: Array.from({ length: 101 }, (_, i) => [e + i * 2, 0, 50]),
      company: [],
    }) as unknown as Frame
  /** Ride until someone has come and gone; where they were at each step. */
  function ride(luck: number[], { homes = false, surface = 'paved' } = {}) {
    let k = 0
    const traffic = new Traffic(() => luck[k++ % luck.length])
    const met: { d: number; left: number; aside: number; horse: boolean; turn: number }[] = []
    let e = 0
    for (let t = 0; t < 120; t += 0.05) {
      e += 0.4
      traffic.move(frameAt(e, surface), 0.05, homes)
      const [rider] = traffic.cyclists()
      const [horse] = traffic.horses((x, n) => [x, -n])
      const aside = traffic.aside(0)
      if (rider) met.push({ d: rider.e - e, left: rider.n, aside, horse: false, turn: rider.heading })
      else if (horse) met.push({ d: horse.x - e, left: -horse.z, aside, horse: true, turn: horse.turn })
      else if (met.length) break
    }
    return met
  }

  it('come towards the rider on their own side of the road', () => {
    const met = ride([0.5], { homes: true })
    expect(met[0].d).toBeGreaterThan(150)
    expect(met.at(-1)!.d).toBeLessThan(-30)
    for (const { left, turn, aside } of met) {
      expect(left).toBeLessThan(-0.8)
      expect(Math.cos(turn)).toBeCloseTo(-1)
      expect(aside).toBeCloseTo(0)
    }
  })

  it('are passed with room to spare when caught up with', () => {
    const met = ride([0.9])
    expect(met.length).toBeGreaterThan(100)
    expect(met[0].aside).toBeCloseTo(0)
    expect(met.at(-1)!.d).toBeLessThan(-30)
    // The rider is 1.15 m left of the middle on tarmac.
    const beside = met.filter(({ d }) => Math.abs(d) < 3)
    expect(beside.length).toBeGreaterThan(5)
    for (const { left, aside } of beside) expect(left - (1.15 + aside)).toBeGreaterThan(1.5)
    met.slice(1).forEach((m, i) => expect(Math.abs(m.aside - met[i].aside)).toBeLessThan(0.15))
  })

  it('wave as they go by, and are waved back to', () => {
    for (const [luck, ours] of [[0.5, 1], [0.9, -1]]) {
      const traffic = new Traffic(() => luck)
      const seen: number[][] = []
      for (let i = 0; i < 2400; i++) {
        traffic.move(frameAt(i * 0.4), 0.05, true)
        const [them] = traffic.cyclists()
        if (them) seen.push([them.e - i * 0.4, them.wave!, traffic.wave])
        else if (seen.length) break
      }
      // Not from far off, and not once they are well past.
      for (const [d, theirs, mine] of seen) if (Math.abs(d) > 60 || d < -10) expect([theirs, mine]).toEqual([0, 0])
      expect(seen.filter((s) => s[1] === 1).length).toBeGreaterThan(20)
      expect(seen.filter((s) => s[2] === ours).length).toBeGreaterThan(20)
      // They are first.
      expect(seen.findIndex((s) => s[1])).toBeLessThan(seen.findIndex((s) => s[2]))
    }
  })

  it('ride horses away from houses, and are given more room', () => {
    // A horse, and going the same way.
    const met = ride([0.3, 0.9])
    expect(met[0].horse).toBe(true)
    const least = Math.min(...met.map((m) => m.aside))
    expect(least).toBeLessThan(-2)
    expect(ride([0.3, 0.9], { homes: true })[0].horse).toBe(false)
  })

  it('are given what room there is on a track', () => {
    for (const { d, left, aside } of ride([0.5], { homes: true, surface: 'gravel' }))
      if (Math.abs(d) < 3) expect(Math.abs(left - aside)).toBeGreaterThan(1)
  })

  it('never come the wrong way along a one-way road, nor on horseback', () => {
    // Luck that brings a horse the other way. The one-way part is still to
    // come, or only just behind.
    for (const [from, to] of [[140, 600], [0, 60]]) {
      const traffic = new Traffic(() => 0.1)
      const faces: number[] = []
      for (let i = 0; i < 800; i++) {
        const e = i * 0.4
        const f = frameAt(e)
        const step = (x: number) => Math.max(0, Math.ceil((x - e) / 2))
        const ways = [
          { from: 0, id: 1, cls: 'primary', one_way: e >= from && e < to },
          { from: step(from), id: 2, cls: 'primary', one_way: e < to },
          { from: step(to), id: 3, cls: 'primary', one_way: false },
        ]
        traffic.move({ ...f, ways } as Frame, 0.05, false)
        const [them] = traffic.cyclists()
        if (them && e < to + 60) faces.push(Math.cos(them.heading))
        if (e < to) expect(traffic.horses((x, n) => [x, -n])).toEqual([])
      }
      expect(faces.length).toBeGreaterThan(0)
      expect(Math.min(...faces)).toBeGreaterThan(0.9)
    }
  })

  it('are passed smoothly, though frames come a third as often as pictures', () => {
    const traffic = new Traffic(() => 0.9)
    const line = new Line()
    const [aside, gap]: number[][] = [[], []]
    let f = frameAt(0)
    for (let i = 0; i < 60 * 90; i++) {
      const dt = 1 / 60
      if (i % 3 === 0) f = frameAt((i / 60) * 8)
      traffic.move(f, dt, true)
      line.move(f, dt)
      const [them] = traffic.cyclists()
      if (!them && aside.length) break
      if (!them) continue
      aside.push(traffic.aside(0))
      gap.push(them.e - line.at(f).e)
    }
    expect(Math.min(...aside)).toBeLessThan(-1.5)
    // How much the speed of it changes from one picture to the next.
    const jolt = (v: number[]) =>
      Math.max(...v.slice(2).map((x, i) => Math.abs(x - 2 * v[i + 1] + v[i])).slice(5))
    expect(jolt(aside)).toBeLessThan(0.004)
    expect(jolt(gap)).toBeLessThan(0.004)
  })

  it('are gone after a skip', () => {
    const traffic = new Traffic(() => 0.5)
    for (let i = 0; i < 400; i++) traffic.move(frameAt(i * 0.4), 0.05, true)
    expect(traffic.cyclists()).toHaveLength(1)
    traffic.move(frameAt(5000), 0.05, true)
    expect(traffic.cyclists()).toHaveLength(0)
    expect(traffic.aside(0)).toBe(0)
  })
})
