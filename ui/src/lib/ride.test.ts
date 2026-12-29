import { describe, expect, it } from 'vitest'
import { stripPieces } from './elevation'
import { areaDownload, areaDownloadGb, compassName, formatDuration, parseLatLon } from './format'
import { exitsLeftToRight, exitStep } from './keys'
import type { JunctionView } from './types'

const exit = (dev_deg: number, uturn = false) => ({
  segment: 0,
  dir: 'Forward',
  name: null,
  dev_deg,
  uturn,
})

const junction = (over: Partial<JunctionView> = {}): JunctionView => ({
  node: 1,
  // Ranked as the engine sends them: straight on, right, left, back.
  exits: [exit(2), exit(-90), exit(90), exit(179, true)],
  chosen: null,
  locked: false,
  distance_m: 80,
  roundabout: false,
  default_exit: 0,
  dead_end: false,
  ...over,
})

describe('junction choice', () => {
  it('orders exits left to right, without the U-turn', () => {
    expect(exitsLeftToRight(junction())).toEqual([2, 0, 1])
  })

  it('steps left and right from the default', () => {
    expect(exitStep(junction(), -1)).toEqual({ kind: 'selectExit', index: 2 })
    expect(exitStep(junction(), 1)).toEqual({ kind: 'selectExit', index: 1 })
  })

  it('keeps the way back as the last roundabout exit', () => {
    expect(exitsLeftToRight(junction({ roundabout: true }))).toEqual([2, 0, 1, 3])
  })

  it('does nothing once locked', () => {
    expect(exitStep(junction({ locked: true }), 1)).toBeNull()
  })
})

describe('ride helpers', () => {
  it('draws one coloured piece per sample with its grade', () => {
    const pieces = stripPieces(
      [
        [0, 100],
        [20, 101],
        [40, 101],
      ],
      1000,
      1000,
      90,
    )
    expect(pieces).toHaveLength(2)
    expect(pieces[0].grade_pct).toBeCloseTo(5)
    expect(pieces[1].grade_pct).toBe(0)
  })

  it('formats time, bearings and typed coordinates', () => {
    expect(formatDuration(3725)).toBe('1:02:05')
    expect(formatDuration(65)).toBe('1:05')
    expect(compassName(350)).toBe('North')
    expect(compassName(225)).toBe('South-West')
    expect(parseLatLon(' 54.394, -3.258 ')).toEqual({ lat: 54.394, lon: -3.258 })
    expect(parseLatLon('CA20 1EX')).toBeNull()
    expect(areaDownloadGb(10)).toBeGreaterThan(1.5)
  })

  it('says what is left to download, not the whole area', () => {
    expect(areaDownload(25, null, false)).toBe('About 9.1 GB to download, once.')
    expect(areaDownload(25, { total: 350, missing: 284 }, false)).toBe(
      'About 7.4 GB still to download; 1.7 GB is already here.',
    )
    expect(areaDownload(10, { total: 66, missing: 0 }, false)).toContain('nothing to download')
    expect(areaDownload(10, { total: 66, missing: 0 }, true)).toBe('About 1.7 GB to download again.')
  })
})
