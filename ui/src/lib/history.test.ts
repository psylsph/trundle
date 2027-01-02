import { describe, expect, it } from 'vitest'
import { describeRide } from './format'
import { hasDistance, recorded } from './graph'
import { describeFound, describeOrigin, inYear, leftOut, yearsOf } from './history'
import type { Found, GraphPoint, RideSummary } from './types'

const at = (year: number) => new Date(year, 5, 1).getTime()
const nothing: Found = {
  new: 0, no_file: 0, first_unix_ms: null, last_unix_ms: null, here: 0, twice: 0, other: 0, failed: [],
}
const ride: RideSummary = {
  file: '1.fit', started_unix_ms: at(2020), simulated: false, demo: false, trainer: '', duration_s: 1800,
  distance_m: null, climbing_m: null, average_power_w: null, average_heart_rate_bpm: 131, route: null,
  imported: { kind: 'indoor', name: null, source: 'Garmin' },
}

describe('what was found', () => {
  it('counts the new rides and the years they span', () => {
    const found = { ...nothing, new: 2162, first_unix_ms: at(2019), last_unix_ms: at(2026) }
    expect(describeFound(found)).toBe('2,162 new rides, from 2019 to 2026.')
    expect(describeFound({ ...found, new: 1, last_unix_ms: at(2019) })).toBe('1 new ride, from 2019.')
    expect(describeFound(nothing)).toBe('There are no rides in there.')
    expect(describeFound({ ...nothing, here: 3 })).toBe('Every ride in there is here already.')
  })

  it('says what is left out only when something is', () => {
    expect(leftOut(nothing)).toEqual([])
    const lines = leftOut({ ...nothing, new: 1, here: 1, twice: 2, other: 224, no_file: 1 })
    expect(lines).toHaveLength(4)
    expect(lines[0]).toBe('1 ride is here already.')
    expect(lines[2]).toBe('224 activities were not on a bike.')
  })
})

describe('a ride from elsewhere', () => {
  it('leaves out what it did not record', () => {
    expect(describeRide(ride)).toBe('30:00, 131 bpm average')
    const bare: GraphPoint = {
      time_s: 0, distance_m: null, at: null, height_m: null, speed_mps: null, power_w: null, cadence_rpm: null, heart_rate_bpm: 130,
    }
    expect(hasDistance([bare])).toBe(false)
    expect(recorded([bare]).map((m) => m.name)).toEqual(['Heart Rate'])
  })

  it('says where it is from', () => {
    expect(describeOrigin(ride)).toBe('Indoors, From Garmin')
    expect(describeOrigin({ ...ride, imported: { kind: 'outdoor', name: 'Loop', source: null } })).toBe('From a File')
    expect(describeOrigin({ ...ride, imported: null })).toBeNull()
  })

  it('is listed under its year', () => {
    const rides = [2026, 2026, 2019].map((y) => ({ ...ride, started_unix_ms: at(y) }))
    expect(yearsOf(rides)).toEqual([2026, 2019])
    expect(inYear(rides, 2026)).toHaveLength(2)
  })
})
