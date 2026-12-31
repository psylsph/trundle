import { describe, expect, it } from 'vitest'
import { bandOf, heard, mixOf, ratchet, type Heard } from './sound'
import type { Frame } from './types'
import { AIR } from './world/weather'

const at = (speed: number, over: Partial<Heard> = {}) =>
  mixOf({ speed, coasting: false, surface: 'paved', rain: 0, snow: 0, ...over })

describe('ride sounds', () => {
  it('are silent standing still', () => {
    for (const surface of ['paved', 'fineGravel', 'gravel', 'ground'] as const) {
      const { wind, tyre, loose, clicks } = at(0, { coasting: true, surface })
      expect([wind, tyre, loose, clicks]).toEqual([0, 0, 0, 0])
    }
  })

  it('have wind that takes over from the tyres with speed', () => {
    expect(at(4).wind).toBeLessThan(at(4).tyre)
    expect(at(15).wind).toBeGreaterThan(at(15).tyre)
    expect(at(15).windHz).toBeGreaterThan(at(4).windHz)
  })

  it('have rain, and tyres that hiss in it, but not while paused', () => {
    expect(at(0, { rain: 1 }).rain).toBeGreaterThan(0)
    expect(at(8).rain).toBe(0)
    expect(at(8, { rain: 1 }).tyreHz).toBeGreaterThan(2 * at(8).tyreHz)
    const frame = (paused: boolean) =>
      ({ snap: { speed: 7, surface: 'paved' }, tel: { power_w: 180 }, debug: { paused } }) as unknown as Frame
    expect([heard(frame(false), AIR.rain).rain, heard(frame(true), AIR.rain).rain]).toEqual([1, 0])
  })

  it('are softer on snow, which crunches', () => {
    expect(at(6, { snow: 1 }).loose).toBeGreaterThan(0)
    expect(at(6, { snow: 1 }).tyre).toBeLessThan(at(6).tyre)
    expect(at(6, { snow: 1 }).rain).toBe(0)
  })

  it('crunch on loose ground only', () => {
    expect(at(6).loose).toBe(0)
    expect(at(6, { surface: 'gravel' }).loose).toBeGreaterThan(at(6, { surface: 'ground' }).loose)
  })

  it('click when coasting, faster with speed', () => {
    expect(at(8).clicks).toBe(0)
    const [slow, fast] = [3, 9].map((v) => at(v, { coasting: true }).clicks)
    expect(fast / slow).toBeCloseTo(3)
    // Never played so far from its own speed that the click changes much.
    for (let v = 1; v < 17; v += 0.1) {
      const { clicks } = at(v, { coasting: true })
      const speeds = [12, 18, 27, 40, 60, 90, 135, 200].map((b) => clicks / b)
      expect(Math.abs(Math.log(speeds[bandOf(clicks)]))).toBeLessThan(0.23)
    }
  })

  it('come from the frame, and stop with a pause', () => {
    const frame = (power_w: number, paused: boolean) =>
      ({ snap: { speed: 7, surface: 'paved' }, tel: { power_w }, debug: { paused } }) as unknown as Frame
    expect(heard(frame(180, false))).toEqual({ speed: 7, coasting: false, surface: 'paved', rain: 0, snow: 0 })
    expect(heard(frame(0, false)).coasting).toBe(true)
    expect(heard(frame(0, true)).speed).toBe(0)
  })

  it('make a ratchet of the right number of clicks', () => {
    const rate = 24_000
    const samples = ratchet(rate, 20, 1)
    let [count, quiet] = [0, 0]
    for (const s of samples) {
      if (Math.abs(s) > 0.2 && quiet > rate / 100) count++
      quiet = Math.abs(s) > 0.2 ? 0 : quiet + 1
    }
    expect(samples.length).toBe(2 * rate)
    expect(count).toBeGreaterThanOrEqual(39)
    expect(count).toBeLessThanOrEqual(40)
  })
})
