import { describe, expect, it } from 'vitest'
import { rollingAverage, savedPowerWindow } from './power'

describe('rolling power', () => {
  it('averages only the last few seconds', () => {
    const avg = rollingAverage(3)
    avg(0, 1000)
    avg(2, 100)
    expect(avg(4, 200)).toBe(150)
  })

  it('shows the raw reading when off', () => {
    const avg = rollingAverage(0)
    avg(0, 100)
    expect(avg(0.05, 300)).toBe(300)
  })

  it('defaults to 3 seconds', () => {
    expect(savedPowerWindow(null)).toBe(3)
    expect(savedPowerWindow('7')).toBe(3)
    expect(savedPowerWindow('10')).toBe(10)
  })
})
