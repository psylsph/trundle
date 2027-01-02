// What the Fitness screen makes of the rides, and the screen itself.
import { fireEvent, render } from '@testing-library/svelte'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import Fitness from './lib/Fitness.svelte'
import {
  bandOf,
  dayAt,
  dayNumber,
  daysOf,
  heartOf,
  marksOf,
  periodsOf,
  runningTotal,
  standings,
  totalAt,
  yearOf,
} from './lib/fitness'
import type { FitnessRide } from './lib/types'

const ride = (at: Date, over: Partial<FitnessRide> = {}): FitnessRide => ({
  file: `${at.getTime()}`,
  started_unix_ms: at.getTime(),
  duration_s: 3600,
  distance_m: 30_000,
  climbing_m: 200,
  outdoor: true,
  load: 100,
  load_from: 'heart_rate',
  average_bpm: 140,
  highest_bpm: 170,
  heart_s: 3600,
  ...over,
})

const world = vi.hoisted(() => ({ rides: [] as unknown[] }))
vi.mock('./lib/bridge', () => ({ fitness: async () => ({ rides: world.rides, threshold_bpm: 160 }) }))

describe('fitness, fatigue and form', () => {
  it('follow one ride as TrainingPeaks has them', () => {
    const [a, b, c] = standings([ride(new Date(2026, 5, 1, 22))], dayAt(2026, 5, 3))
    expect(a.day).toBe(dayAt(2026, 5, 1))
    expect([a.fitness, a.fatigue, a.form]).toEqual([100 / 42, 100 / 7, 0])
    // Form is of the day before; both fade with rest, fatigue the faster.
    expect(b.form).toBeCloseTo(100 / 42 - 100 / 7)
    expect(b.fitness).toBeCloseTo((100 / 42) * (41 / 42))
    expect(c.form).toBeGreaterThan(b.form)
  })

  it('settle at the load of every day, and count two rides in one', () => {
    const rides = Array.from({ length: 400 }, (_, i) => ride(new Date(2025, 0, 1 + i, 9), { load: 30 }))
    const twice = [...rides, ...rides.map((r) => ({ ...r, load: 20 }))]
    const last = standings(twice, dayAt(2025, 0, 400)).at(-1)!
    expect(last.fitness).toBeCloseTo(50, 1)
    expect(last.form).toBeCloseTo(0, 1)
    expect(standings([], 5)).toEqual([])
  })

  it('put form in words', () => {
    expect([20, 5, 0, -10, -11, -30, -31].map((f) => bandOf(f).name)).toEqual([
      'Fresh', 'Fresh', 'Steady', 'Steady', 'Tired', 'Tired', 'Overreaching',
    ])
  })
})

describe('months and years', () => {
  const today = dayAt(2027, 0, 2)
  it('cover the last twelve months, a year, or all', () => {
    const lately = daysOf('lately', 0, today)
    expect(lately).toEqual([dayAt(2026, 1), today])
    const months = periodsOf([ride(new Date(2026, 1, 28, 23, 30))], 'lately', lately)
    expect(months.map((m) => m.label).slice(0, 2)).toEqual(['Feb', 'Mar'])
    expect(months.map((m) => m.rides.length)).toEqual([1, ...Array(11).fill(0)])
    expect(months[11].name).toBe('January 2027')
    expect(daysOf(2024, 0, today)).toEqual([dayAt(2024, 0), dayAt(2024, 11, 31)])
    const all = daysOf('all', dayAt(2025, 6, 3), today)
    expect(periodsOf([], 'all', all).map((y) => y.label)).toEqual(['2025', '2026', '2027'])
    expect(marksOf(lately).map((m) => m.label)).toHaveLength(12)
    expect(marksOf([dayAt(2023, 5), today]).map((m) => m.label)).toEqual(['2024', '2025', '2026', '2027'])
  })

  it('weigh heart rates by time', () => {
    const at = new Date(2026, 1, 1)
    const heart = heartOf([
      ride(at, { average_bpm: 120, heart_s: 3000, highest_bpm: 150 }),
      ride(at, { average_bpm: 160, heart_s: 1000, highest_bpm: 181 }),
      ride(at, { average_bpm: null, heart_s: 0, highest_bpm: null }),
    ])
    expect(heart).toEqual({ average: 130, highest: 181 })
    expect(heartOf([])).toEqual({ average: null, highest: null })
  })

  it('add up as the days go by', () => {
    const rides = [3, 3, 5].map((d) => ride(new Date(2026, 0, d)))
    const line = runningTotal(rides, 'distance', [dayAt(2026, 0), dayAt(2026, 0, 9)])
    expect(line.map(([d, km]) => [d - dayAt(2026, 0), km])).toEqual([[0, 0], [2, 60], [4, 90], [8, 90]])
    expect([-1, 0, 3, 8, 9].map((d) => totalAt(line, dayAt(2026, 0) + d))).toEqual([null, 0, 60, 90, null])
  })
})

describe('the screen', () => {
  beforeEach(() => {
    const now = Date.now()
    world.rides = [
      ride(new Date(now - 800 * 864e5), { distance_m: null, load: null, load_from: null }),
      ride(new Date(now - 20 * 864e5), { outdoor: false, distance_m: 20_000, load_from: 'power' }),
      ride(new Date(now - 2 * 864e5)),
    ]
  })

  it('shows today, and what was ridden where', async () => {
    const screen = render(Fitness)
    const today = await screen.findByTestId('fitness-now')
    expect(today.textContent).toMatch(/Fitness Today\d[^]*Fatigue Today\d[^]*Form Today\s*-?\d+\s*(Steady|Tired)/)
    expect(screen.getByTestId('load-from').textContent?.replace(/\s+/g, ' ')).toContain(
      '1 ride has theirs from power, 1 from heart rate, and 1 had neither, so counts for nothing.',
    )
    const told = () => screen.getByTestId('bar-told').textContent
    expect(told()).toBe('50 km in 2 rides')
    await fireEvent.click(screen.getByText('Indoors', { selector: 'button' }))
    expect(told()).toBe('20 km in 1 ride')
    await fireEvent.click(screen.getByText('Time', { selector: 'button' }))
    expect(told()).toBe('1 hour in 1 ride')
  })

  it('covers all time, and says what was not recorded', async () => {
    const screen = render(Fitness)
    await screen.findByTestId('fitness-now')
    expect(screen.queryByTestId('unknown')).toBeNull()
    expect(screen.queryByTestId('ever-told')).toBeNull()
    await fireEvent.click(screen.getByText('All Time'))
    expect(screen.getByTestId('unknown').textContent).toContain('1 of these rides did not record distance')
    expect(screen.getByTestId('ever-told').textContent).toBe('50 km so far')
    const rows = [...screen.getByTestId('figures').querySelectorAll('tbody th')].map((e) => e.textContent)
    const first = yearOf(dayNumber((world.rides[0] as FitnessRide).started_unix_ms))
    expect(rows[0]).toBe(`${first}`)
    expect(screen.getByTestId('race-told').textContent).toContain('compare the years')
  })

  it('reads a graph with the keys', async () => {
    const screen = render(Fitness)
    const graph = await screen.findByLabelText('Form')
    await fireEvent.keyDown(graph, { key: 'End' })
    expect(screen.getByTestId('day-told').textContent).toMatch(/: Fitness \d+, Fatigue \d+, Form -?\d+ \(/)
  })

  it('says so with no rides', async () => {
    world.rides = []
    expect(await render(Fitness).findByText('No rides yet.', { exact: false })).toBeTruthy()
  })
})
