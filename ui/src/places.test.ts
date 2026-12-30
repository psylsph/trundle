import { describe, expect, it } from 'vitest'
import { britain, fit, labels, whereabouts, type Point, type Town } from './lib/places'

const home: Point = [-1.5, 52]
const towns: Town[] = [
  ['Bigton', -1.5, 52.5, 90_000],
  ['Smallham', -1.501, 52.501, 900],
  ['Elsewhere', -1.2, 52.5, 800],
]

describe('where a route is', () => {
  it('is said by the nearest place and the way from home', () => {
    expect(whereabouts([-1.505, 52.505], home, towns)).toBe('Near Smallham, 56 km North of Home')
    expect(whereabouts([-1.5, 52.001], home, towns)).toBe('Starts at Home')
    expect(whereabouts([-1.44, 52], home, [])).toBe('4.1 km East of Home')
    expect(whereabouts([-1.2, 52.51], null, towns)).toBe('Near Elsewhere')
  })

  it('is drawn north up with everything in view, and never too close', () => {
    const line: Point[] = [[-1.6, 51.9], [-1.4, 52.1]]
    const view = fit(line, 400, 300, 10)
    const [[ax, ay], [bx, by]] = line.map(view.at)
    expect(ax).toBeLessThan(bx)
    expect(ay).toBeGreaterThan(by)
    for (const v of [ax, bx]) expect(v > 0 && v < 400).toBe(true)
    for (const v of [ay, by]) expect(v > 0 && v < 300).toBe(true)
    expect(fit([home], 400, 300, 10).km).toBeCloseTo(10)
    expect(fit([], 400, 300, 10).at([-1.5, 52.5])).toEqual([200, 150])
  })

  it('names the bigger of two towns too close together', () => {
    const view = fit(towns.map((t): Point => [t[1], t[2]]), 400, 300, 10)
    expect(labels(towns, view, 400, 300).map((l) => l.name)).toEqual(['Bigton', 'Elsewhere'])
  })

  it('comes from a map kept with the app', async () => {
    const { coast, roads, towns } = await britain()
    expect(coast.length && roads.length).toBeTruthy()
    expect(towns[0][0]).toBe('London')
    expect(whereabouts([-1.6, 50.82], null, towns)).toBe('Near Brockenhurst')
  })
})
