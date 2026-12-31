import { describe, expect, it } from 'vitest'
import { backdrop, seasonNow } from './backdrop'

describe('the picture behind the start screen', () => {
  it('goes by the calendar unless a season or wet weather is chosen', () => {
    const month = (m: number) => seasonNow(new Date(2026, m - 1, 15))
    expect([12, 1, 2, 3, 5, 6, 8, 9, 11].map(month)).toEqual([
      'winter', 'winter', 'winter', 'spring', 'spring', 'summer', 'summer', 'autumn', 'autumn',
    ])
    const january = new Date(2026, 0, 1)
    expect(backdrop('now', 'clear', january)).toBe('winter')
    expect(backdrop('summer', 'mist', january)).toBe('summer')
    expect(backdrop('summer', 'snow', january)).toBe('snow')
    expect(backdrop('now', 'rain', january)).toBe('rain')
  })
})
