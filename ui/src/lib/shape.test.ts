import { describe, expect, it } from 'vitest'

import { outline, profilePath } from './shape'

describe('outline', () => {
  it('puts north at the top and keeps the shape', () => {
    expect(
      outline([
        [0, 0],
        [0, 1],
      ]),
    ).toBe('M50.00 100.00L50.00 0.00')
  })

  it('draws a part where it lies in the whole', () => {
    const line: [number, number][] = [
      [0, 0],
      [0, 1],
    ]
    expect(outline(line, [[0, 0.5]])).toBe('M50.00 50.00')
  })

  it('copes with nothing', () => {
    expect(outline([])).toBe('')
    expect(profilePath([])).toBe('')
  })
})

describe('profilePath', () => {
  it('does not stretch a flat road into mountains', () => {
    expect(
      profilePath([
        [0, 10],
        [100, 11],
      ]),
    ).toBe('M0.00 28.00L100.00 26.70')
  })
})
