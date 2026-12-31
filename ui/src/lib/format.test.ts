import { describe, expect, it } from 'vitest'

import { areaName, closestBearing, dataSize, describeHeart, describeRide, fileLabel, formatDistance, formatSpeed, mToKm, mpsToKmh, readFtp, readMaxHeart, trainingLoad } from './format'

describe('describeRide', () => {
  it('sums a ride up in one line', () => {
    const ride = {
      file: '1.ride',
      started_unix_ms: 1,
      simulated: false,
      demo: false,
      trainer: 'KICKR CORE',
      duration_s: 2465.9,
      distance_m: 12340,
      climbing_m: 119.6,
      average_power_w: 181.7,
      average_heart_rate_bpm: null,
      route: null,
    }
    expect(describeRide(ride)).toBe('12.34 km in 41:05, 120 m climbed, 182 W average')
    expect(describeRide({ ...ride, average_heart_rate_bpm: 141.6 })).toBe(
      '12.34 km in 41:05, 120 m climbed, 182 W average, 142 bpm average',
    )
  })
})

describe('closestBearing', () => {
  it('goes the short way round north', () => {
    expect(closestBearing([170, 350], 5)).toBe(350)
    expect(closestBearing([10, 190], 355)).toBe(10)
    expect(closestBearing([], 90)).toBe(0)
  })
})

describe('describeHeart', () => {
  it('shows the reading, or why there is none', () => {
    expect(describeHeart({ bpm: 142, connected: true, name: 'strap' })).toBe('142 bpm')
    expect(describeHeart({ bpm: null, connected: true, name: 'strap' })).toBe('No Pulse Yet')
    expect(describeHeart({ bpm: null, connected: false, name: null })).toBe(
      'Looking for Heart Rate',
    )
    expect(describeHeart({ bpm: null, connected: false, name: 'strap' })).toContain('Reconnecting')
  })
})

describe('fileLabel', () => {
  it('is the local start time', () => {
    expect(fileLabel(new Date(2026, 0, 5, 9, 7).getTime())).toBe('2026-01-05-0907')
  })
})

describe('mpsToKmh', () => {
  it('converts m/s to km/h rounded to one decimal', () => {
    expect(mpsToKmh(8.3333)).toBe(30)
    expect(mpsToKmh(2.7778)).toBe(10)
    expect(mpsToKmh(0)).toBe(0)
  })
})

describe('mToKm', () => {
  it('converts metres to km rounded to two decimals', () => {
    expect(mToKm(1234)).toBe(1.23)
    expect(mToKm(999)).toBe(1)
    expect(mToKm(0)).toBe(0)
  })
})

describe('formatSpeed', () => {
  it('formats with one decimal and unit', () => {
    expect(formatSpeed(8.3333)).toBe('30.0 km/h')
    expect(formatSpeed(0)).toBe('0.0 km/h')
  })
})

describe('formatDistance', () => {
  it('formats with two decimals and unit', () => {
    expect(formatDistance(1234)).toBe('1.23 km')
    expect(formatDistance(500)).toBe('0.50 km')
  })
})

describe('training load', () => {
  it('is 100 for an hour at FTP, and grows with the square of the power', () => {
    expect(trainingLoad(3600, 200, 200)).toBeCloseTo(100)
    expect(trainingLoad(7200, 100, 200)).toBeCloseTo(50)
  })
  it('takes a believable FTP and nothing else', () => {
    expect(['240', 199.6].map(readFtp)).toEqual([240, 200])
    expect([null, '', 'lots', 20, 2400].map(readFtp)).toEqual([null, null, null, null, null])
  })
})

describe('readMaxHeart', () => {
  it('takes a believable maximum and nothing else', () => {
    expect(['185', 200, '184.6'].map(readMaxHeart)).toEqual([185, 200, 185])
    expect([null, '', 'fast', 60, 300].map(readMaxHeart)).toEqual([null, null, null, null, null])
  })
})

describe('downloaded maps', () => {
  it('names an area by where it is from home', () => {
    const area = {
      id: 'a', kind: 'away' as const, away: [41.6, 44] as [number, number], bytes: 1, km2: 1,
      fetched_at: null, on_map: false, tiles: [], routes: [],
    }
    expect(areaName(area)).toBe('42 km North-East of Home')
    expect(areaName({ ...area, kind: 'home' })).toBe('Round Home')
    expect(areaName({ ...area, on_map: true })).toBe('Added as You Rode')
    expect(areaName({ ...area, away: null })).toBe('Not Near a Home')
  })

  it('gives sizes in the unit that suits', () => {
    expect([dataSize(1.64e9), dataSize(3.2e8), dataSize(10)]).toEqual(['1.6 GB', '320 MB', '1 MB'])
  })
})
