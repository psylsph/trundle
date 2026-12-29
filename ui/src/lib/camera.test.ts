import { describe, expect, it } from 'vitest'
import { clampTilt, EYE_M, firstPersonCamera, followCentre, glide, riderRow, TILT } from './camera'

describe('first-person camera', () => {
  it('centres ahead of the rider so the eye sits on them', () => {
    const cam = firstPersonCamera([-1, 51], 90, 600, 120)
    const east = (cam.center[0] - -1) * 111_320 * Math.cos((51 * Math.PI) / 180)
    expect(east).toBeCloseTo(EYE_M * Math.tan((85 * Math.PI) / 180), 1)
    expect(cam.center[1]).toBeCloseTo(51, 9)
    expect(cam.elevation).toBe(120)
  })

  it('puts the rider low, but above the junction sign', () => {
    expect(riderRow(800) / 800).toBeCloseTo(0.72, 2)
    expect(riderRow(560)).toBe(395)
    expect(riderRow(300)).toBe(150)
  })

  it('centres further ahead of the rider the more the map is tilted', () => {
    const north = (pitch: number) => followCentre([-1, 51], 0, 600, pitch, 16)[1] - 51
    expect(north(0)).toBeGreaterThan(0)
    expect(north(60)).toBeGreaterThan(north(0))
  })

  it('turns gradually, the short way, and settles', () => {
    const to = { lon: -1, lat: 51, bearing: 10, pitch: 0, zoom: 16, ground: 0 }
    let view = glide({ ...to, bearing: 350 }, to, 1 / 60)
    expect(view.bearing).toBeGreaterThan(350)
    expect(view.bearing).toBeLessThan(352)
    for (let i = 0; i < 600; i++) view = glide(view, to, 1 / 60)
    expect(view.bearing).toBeCloseTo(10, 0)
    expect(glide(view, to, 1 / 60)).toBe(view)
  })

  it('jumps rather than flies to a far place', () => {
    const at = { lon: -1, lat: 51, bearing: 0, pitch: 0, zoom: 16, ground: 0 }
    expect(glide(at, { ...at, lat: 51.1 }, 1 / 60).lat).toBe(51.1)
  })

  it('keeps the tilt in range', () => {
    expect(clampTilt(99)).toBe(TILT.max)
    expect(clampTilt(NaN)).toBe(TILT.initial)
  })
})
