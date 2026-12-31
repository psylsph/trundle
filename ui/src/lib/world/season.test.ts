import { describe, expect, it } from 'vitest'
import { createAnimals } from './animals'
import { canopy, cropOn, dayOf, FLOCK, flock, grazing, lambs, lookOf, SEASONS, shadeOf, sward } from './season'
import { LIGHTS, lightOn, type Hour } from './hour'
import { AIR, airAt, puddles, type Air } from './weather'
import { inside } from './util'

const NEITHER = { winter: 0, summer: 0 }
const year = Array.from({ length: 366 }, (_, day) => day)

describe('the time of year', () => {
  it('is counted from the date it is given', () => {
    expect(dayOf(new Date(2027, 0, 1))).toBe(0)
    expect(dayOf(new Date(2026, 6, 16, 23, 59))).toBe(SEASONS.summer)
    expect(dayOf(new Date(2028, 11, 31))).toBe(365)
  })

  it('trees bud, fill out, turn and go bare', () => {
    const { spring, summer, autumn, winter } = SEASONS
    const oak = (day: number) => lookOf(day).leaves.oak
    expect(oak(winter).amount).toBe(0)
    expect(oak(spring).amount).toBeGreaterThan(0.5)
    expect(oak(spring).amount).toBeLessThan(1)
    expect([oak(summer).amount, oak(summer).turned]).toEqual([1, 0])
    expect(oak(autumn).turned).toBeGreaterThan(0.8)
    expect(oak(autumn).hues[0][0]).toBeLessThan(50)
  })

  it('never jumps from one day to the next, New Year included', () => {
    const numbers = (day: number) => {
      const look = lookOf(day)
      const { oak, ash, thorn } = look.leaves
      return [oak, ash, thorn].flatMap((l) => [l.amount, l.turned * l.amount]).concat(look.grass[0] / 30, look.grass[1], look.verge, look.blooms, look.litter, look.may, look.winter)
    }
    for (const day of year.slice(1)) {
      // Mowing takes a few days, and is quicker than growing.
      const steps = numbers(day).map((v, i) => Math.abs(v - numbers(day - 1)[i]))
      expect(Math.max(...steps), `day ${day}`).toBeLessThan(0.13)
      for (const v of numbers(day)) expect(Number.isFinite(v)).toBe(true)
    }
    numbers(365).forEach((v, i) => expect(v).toBeCloseTo(numbers(0)[i], 1))
    // Leaves on the ground stay brown.
    expect([lookOf(365), lookOf(0)].map((l) => l.leaves.oak.turned)).toEqual([1, 1])
  })

  it('leaves summer as it was drawn before there were seasons', () => {
    const look = lookOf(SEASONS.summer)
    expect(sward(look, [76, 31, 35])).toEqual([76, 31, 35])
    expect(look.leaves.oak.hues[0]).toEqual([80, 32, 28])
    expect(look.verge).toBe(1)
    expect(look.falling).toBe(1)
    expect(canopy(look).map(Math.round)).toEqual([79, 28, 17])
    expect(shadeOf(1.1, look.differ)).toEqual([1.1, 1.1, 1.1])
  })

  it('the sun is lower and weaker in winter', () => {
    const at = (day: number) => lightOn('day', lookOf(day), AIR.clear)
    expect(at(120)).toEqual(LIGHTS.day)
    expect(at(SEASONS.winter).elevation).toBeLessThan(20)
    expect(at(SEASONS.winter).power).toBeLessThan(LIGHTS.day.power * 0.75)
  })

  it('and higher and stronger in summer, under a bluer sky', () => {
    const [spring, summer] = [120, SEASONS.summer].map((day) => lightOn('day', lookOf(day), AIR.clear))
    expect(summer.elevation).toBeGreaterThan(45)
    expect(summer.power).toBeGreaterThan(spring.power * 1.2)
    expect(summer.zenith[2] / summer.zenith[0]).toBeGreaterThan(spring.zenith[2] / spring.zenith[0])
    // One season at a time, and no jump from day to day.
    for (const day of year) {
      const [a, b] = [lookOf(day), lookOf((day + 1) % 365)]
      expect(a.winter * a.summer).toBe(0)
      expect(Math.abs(a.summer - b.summer)).toBeLessThan(0.05)
    }
  })

  it('rain takes the sun and the distance away, at any hour', () => {
    for (const hour of Object.keys(LIGHTS) as Hour[]) {
      const [dry, wet] = [lightOn(hour, NEITHER, AIR.clear), lightOn(hour, NEITHER, AIR.rain)]
      expect(wet.power).toBeLessThan(dry.power * 0.2)
      expect(wet.haze).toBeGreaterThan(dry.haze * 2)
      expect(Math.max(...wet.rim)).toBeLessThan(Math.max(...dry.rim))
      // Grey, whatever the sky was before.
      expect(Math.max(...wet.zenith) / Math.min(...wet.zenith)).toBeLessThan(1.2)
    }
  })

  it('snow makes it lighter than rain, with less to see', () => {
    const [wet, white] = [lightOn('day', { winter: 1, summer: 0 }, AIR.rain), lightOn('day', { winter: 1, summer: 0 }, AIR.snow)]
    expect(white.rim[1]).toBeGreaterThan(wet.rim[1])
    expect(white.soil[1]).toBeGreaterThan(wet.soil[1])
    expect(white.haze).toBeGreaterThan(wet.haze)
  })

  it('mist hides the most, and cloud next to nothing', () => {
    const { clear, cloudy, rain, snow, mist } = AIR
    const [none, dull, wet, white, thick] = [clear, cloudy, rain, snow, mist].map((air) => lightOn('day', NEITHER, air))
    expect(thick.haze).toBeGreaterThan(2 * Math.max(wet.haze, white.haze))
    expect(dull.haze).toBeLessThan(wet.haze / 2)
    // A weak sun, and lighter than when it rains.
    expect(dull.power).toBeGreaterThan(wet.power * 1.5)
    expect(dull.power).toBeLessThan(none.power / 2)
    expect(dull.zenith[1]).toBeGreaterThan(wet.zenith[1])
  })

  it('changeable weather has sun, cloud and showers, and never jumps', () => {
    const hours = Array.from({ length: 6 * 3600 }, (_, s) => airAt('changeable', s))
    const share = (is: (a: Air) => boolean) => hours.filter(is).length / hours.length
    expect(share((a) => a.rain > 0.9)).toBeGreaterThan(0.15)
    expect(share((a) => a.cover < 0.1)).toBeGreaterThan(0.15)
    expect(share((a) => a.rain < 0.1 && a.cover > 0.7)).toBeGreaterThan(0.2)
    for (let s = 1; s < hours.length; s++)
      for (const k of ['cover', 'rain', 'wet'] as const) expect(Math.abs(hours[s][k] - hours[s - 1][k])).toBeLessThan(0.03)
    // Never sun one moment and rain the next, and puddles outlast a shower.
    expect(share((a) => a.rain > 0.05 && a.cover < 0.8)).toBe(0)
    expect(share((a) => a.rain < 0.01 && puddles(a) > 0.2)).toBeGreaterThan(0.02)
    expect(airAt('rain', 5000)).toBe(AIR.rain)
    expect(puddles(AIR.snow) + puddles(AIR.mist)).toBe(0)
  })

  it('fields are ploughed, green, gold, then stubble', () => {
    const stages = year.map((day) => cropOn(day, 0, 0.5))
    const order = stages.filter((s, i) => s !== stages[i - 1])
    expect(order).toEqual(['shoots', 'green', 'gold', 'stubble', 'plough', 'shoots'])
    // Nothing is ripe in winter, and pasture is always pasture.
    for (let kind = 0; kind < 1; kind += 0.05) expect(['gold', 'rape', 'green']).not.toContain(cropOn(15, kind, 0.5))
    expect(new Set(year.map((day) => cropOn(day, 0.99, 0.2)))).toEqual(new Set(['pasture']))
  })
})

describe('animals', () => {
  it('lambs come in spring and grow, and cattle winter indoors', () => {
    expect([lambs(SEASONS.winter), lambs(SEASONS.autumn)]).toEqual([0, 0])
    expect(lambs(150)).toBeGreaterThan(lambs(90))
    expect(grazing(SEASONS.winter, 0.6)).toBeNull()
    expect(grazing(SEASONS.summer, 0.6)).toBe('friesian')
    expect(grazing(SEASONS.winter, 0.2)).toBe('sheep')
  })

  it('stand in the same place all year, near the middle of their patch', () => {
    const patches = Array.from({ length: 40 }, (_, i) => [4200 + i, 1300 - i])
    let ewes = 0
    for (const [i, j] of patches) {
      const spring = flock(i, j, false, true)
      expect(spring.filter((a) => !a.mine)).toEqual(flock(i, j, false, false))
      ewes += spring.filter((a) => !a.mine).length
      // As far as `square.ts` looks for flocks from next door.
      for (const { x, y } of spring) {
        const off = [x - i * FLOCK, y - j * FLOCK]
        for (const v of off) {
          expect(v).toBeGreaterThan(-30)
          expect(v).toBeLessThan(FLOCK + 30)
        }
      }
    }
    expect(ewes).toBeGreaterThan(100)
  })

  it('are drawn a mesh for each kind', () => {
    const list = new Float32Array([1, 2, 30, 1, 0, 0, 5, 6, 30, 0.5, 0, 1, 9, 9, 30, 1, 0, 0])
    expect(createAnimals().stand(list).map((m) => m.count)).toEqual([2, 1])
    expect(createAnimals().stand(new Float32Array())).toEqual([])
  })

  it('are kept inside fields with dents in them', () => {
    const field = [[0, 0], [100, 0], [100, 100], [50, 20], [0, 100]]
    expect(inside(field, 10, 50)).toBe(true)
    expect(inside(field, 50, 60)).toBe(false)
    expect(inside(field, 120, 50)).toBe(false)
  })
})
