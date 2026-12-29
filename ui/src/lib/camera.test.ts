import { describe, expect, it } from 'vitest'
import { clampTilt, EYE_M, firstPersonCamera, followCentre, glide, MAX_SPIN, riderRow, SWING, TILT } from './camera'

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
    expect(view.bearing).toBeLessThan(350.1)
    for (let i = 0; i < 600; i++) view = glide(view, to, 1 / 60)
    expect(view.bearing).toBeCloseTo(10, 0)
    expect(glide(view, to, 1 / 60)).toBe(view)
  })

  it.each(Object.entries(SWING))(
    'swings round a corner without a snap, a rush or an overshoot (%s)',
    (_, rate) => {
      const to = { lon: -1, lat: 51, bearing: 90, pitch: 0, zoom: 16, ground: 0 }
      const dt = 1 / 60
      let view = { ...to, bearing: 0, spin: 0 }
      let [speed, turned] = [0, 0]
      for (let i = 0; i < 300; i++) {
        const next = glide(view, to, dt, rate) as typeof view
        const now = (next.bearing - view.bearing) / dt
        expect(now).toBeGreaterThanOrEqual(-1e-6)
        expect(now).toBeLessThanOrEqual(MAX_SPIN + 1e-6)
        // Speed builds and fades: never a jolt between frames.
        expect(Math.abs(now - speed)).toBeLessThan(25)
        speed = now
        view = next
        if (view.bearing < 81) turned = i * dt
      }
      expect(view.bearing).toBeGreaterThan(89.8)
      expect(view.bearing).toBeLessThanOrEqual(90)
      // Nine tenths of the way round within two and a half seconds.
      expect(turned).toBeLessThan(2.5)
    },
  )

  it('turns the same however fast the screen draws', () => {
    const to = { lon: -1, lat: 51, bearing: 40, pitch: 0, zoom: 16, ground: 0 }
    const after = (fps: number) => {
      let view = { ...to, bearing: 0 }
      for (let i = 0; i < fps; i++) view = glide(view, to, 1 / fps)
      return view.bearing
    }
    expect(Math.abs(after(20) - after(60))).toBeLessThan(0.5)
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
