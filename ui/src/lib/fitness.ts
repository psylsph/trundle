/** The Fitness screen: what is made of every ride, by day, month and year. */
import type { FitnessRide } from './types'

/** Days since 1970 by the rider's own clock, so that an evening ride is on its own day. */
export function dayNumber(unixMs: number): number {
  const d = new Date(unixMs)
  return dayAt(d.getFullYear(), d.getMonth(), d.getDate())
}

/** The number of a day; months count from nought and may run over. */
export const dayAt = (year: number, month: number, day = 1) => Date.UTC(year, month, day) / 864e5

const dateOf = (day: number) => new Date(day * 864e5)
const say = (day: number, how: Intl.DateTimeFormatOptions) =>
  dateOf(day).toLocaleDateString('en-GB', { timeZone: 'UTC', ...how })
export const dayName = (day: number) => say(day, { day: 'numeric', month: 'short', year: 'numeric' })
export const yearOf = (day: number) => dateOf(day).getUTCFullYear()

/** How a day stands. All three are loads a day. */
export interface Standing {
  day: number
  /** The mean load of about six weeks. */
  fitness: number
  /** The mean load of about a week. */
  fatigue: number
  /** Yesterday's fitness less yesterday's fatigue: how rested the rider starts the day. */
  form: number
}

/** Every day from the first ride to `today`. */
export function standings(rides: FitnessRide[], today: number): Standing[] {
  const loads = new Map<number, number>()
  for (const r of rides) {
    const day = dayNumber(r.started_unix_ms)
    loads.set(day, (loads.get(day) ?? 0) + (r.load ?? 0))
  }
  if (!loads.size) return []
  const all: Standing[] = []
  let [fitness, fatigue] = [0, 0]
  for (let day = Math.min(...loads.keys()); day <= today; day++) {
    const form = fitness - fatigue
    const load = loads.get(day) ?? 0
    fitness += (load - fitness) / 42
    fatigue += (load - fatigue) / 7
    all.push({ day, fitness, fatigue, form })
  }
  return all
}

export interface Band {
  name: string
  /** Form from here up to the next one. */
  from: number
  colour: string
  meaning: string
}

/** From the most tired up. */
export const BANDS: Band[] = [
  { name: 'Overreaching', from: -Infinity, colour: '#ee5a4a', meaning: 'Rest soon: this much for long makes you ill or slower.' },
  { name: 'Tired', from: -30, colour: '#c98500', meaning: 'Hard training, which is what makes you fitter.' },
  { name: 'Steady', from: -10, colour: '#9db4bf', meaning: 'Enough to stay as you are.' },
  { name: 'Fresh', from: 5, colour: '#1fa38a', meaning: 'Rested, and ready for a hard ride.' },
]

export const bandOf = (form: number): Band => BANDS.findLast((b) => form >= b.from) ?? BANDS[0]

/** A year, every year, or the last twelve months, this one among them. */
export type Span = number | 'all' | 'lately'

/** The first day of a span and the last, which is never after today. */
export function daysOf(span: Span, first: number, today: number): [number, number] {
  if (span === 'all') return [first, today]
  if (span === 'lately') return [dayAt(yearOf(today), dateOf(today).getUTCMonth() - 11), today]
  return [dayAt(span, 0), Math.min(today, dayAt(span, 11, 31))]
}

export const within = (rides: FitnessRide[], [from, to]: [number, number]) =>
  rides.filter((r) => {
    const day = dayNumber(r.started_unix_ms)
    return day >= from && day <= to
  })

/** The rides of a month or a year. */
export interface Period {
  label: string
  name: string
  rides: FitnessRide[]
}

/** A span in parts: all time in years, anything else in months. Empty ones are there too. */
export function periodsOf(rides: FitnessRide[], span: Span, [from, to]: [number, number]): Period[] {
  const parts: Period[] = []
  const add = (start: number, next: number, label: string, name: string) =>
    parts.push({ label, name, rides: within(rides, [start, next - 1]) })
  if (span === 'all') {
    for (let y = yearOf(from); y <= yearOf(to); y++) add(dayAt(y, 0), dayAt(y + 1, 0), `${y}`, `${y}`)
    return parts
  }
  const [year, month] = [yearOf(from), dateOf(from).getUTCMonth()]
  for (let m = month; m < month + 12; m++) {
    const start = dayAt(year, m)
    add(start, dayAt(year, m + 1), say(start, { month: 'short' }), say(start, { month: 'long', year: 'numeric' }))
  }
  return parts
}

export type Measure = 'distance' | 'time' | 'climbing'

/** What is added up, in the unit it is shown in. */
export const MEASURES: Record<Measure, { name: string; unit: string; of: (r: FitnessRide) => number | null }> = {
  distance: { name: 'Distance', unit: 'km', of: (r) => r.distance_m === null ? null : r.distance_m / 1000 },
  time: { name: 'Time', unit: 'hours', of: (r) => r.duration_s / 3600 },
  climbing: { name: 'Climbing', unit: 'm', of: (r) => r.climbing_m },
}

export const total = (rides: FitnessRide[], m: Measure) =>
  rides.reduce((sum, r) => sum + (MEASURES[m].of(r) ?? 0), 0)

/** The mean over every second there was a heart rate, and the highest. */
export function heartOf(rides: FitnessRide[]): { average: number | null; highest: number | null } {
  let [beats, seconds, highest] = [0, 0, 0]
  for (const r of rides) {
    beats += (r.average_bpm ?? 0) * r.heart_s
    seconds += r.heart_s
    highest = Math.max(highest, r.highest_bpm ?? 0)
  }
  return { average: seconds ? beats / seconds : null, highest: highest || null }
}

/** `[day, total by then]`: at the start, after each day with a ride, and at the end. */
export function runningTotal(rides: FitnessRide[], m: Measure, [from, to]: [number, number]): [number, number][] {
  const line: [number, number][] = [[from, 0]]
  let sum = 0
  for (const r of within(rides, [from, to])) {
    sum += MEASURES[m].of(r) ?? 0
    const day = dayNumber(r.started_unix_ms)
    if (line.length > 1 && line[line.length - 1][0] === day) line[line.length - 1][1] = sum
    else line.push([day, sum])
  }
  if (line[line.length - 1][0] < to) line.push([to, sum])
  return line
}

/** What a line of those stood at, or null before it starts and after it ends. */
export function totalAt(line: [number, number][], day: number): number | null {
  if (day < line[0][0] || day > line[line.length - 1][0]) return null
  return line.findLast(([d]) => d <= day)?.[1] ?? null
}

/** Names to write under a graph of these days: months if they fit, else years. */
export function marksOf([from, to]: [number, number]): { at: number; label: string }[] {
  const marks = []
  const years = to - from > 800
  const end = dateOf(to)
  for (let m = 0; ; m++) {
    const at = years ? dayAt(yearOf(from) + m, 0) : dayAt(yearOf(from), dateOf(from).getUTCMonth() + m)
    if (at > end.getTime() / 864e5) return marks
    if (at >= from) marks.push({ at, label: say(at, years ? { year: 'numeric' } : { month: 'short' }) })
  }
}

export const whole = (n: number) => Math.round(n).toLocaleString('en-GB')
