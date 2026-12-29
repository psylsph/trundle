// Where the map camera goes while riding. Pure, so it can be unit-tested.

export type LonLat = [number, number]

/** Eye height above the road in first person, metres. */
export const EYE_M = 3
export const FP_PITCH = 85
export const TILT = { min: 30, max: 75, step: 5, initial: 55 }

const M_PER_DEG = 111_320
const rad = (deg: number) => (deg * Math.PI) / 180

export function clampTilt(deg: number): number {
  return Number.isFinite(deg) ? Math.min(TILT.max, Math.max(TILT.min, deg)) : TILT.initial
}

/** The point `metres` from `from` on a compass bearing. */
function offset(from: LonLat, bearing: number, metres: number): LonLat {
  return [
    from[0] + (metres * Math.sin(rad(bearing))) / (M_PER_DEG * Math.cos(rad(from[1]))),
    from[1] + (metres * Math.cos(rad(bearing))) / M_PER_DEG,
  ]
}

/**
 * MapLibre orbits the camera round its centre point. To put the eye at the
 * rider, the centre has to be ahead of them by exactly the camera's ground
 * distance; centring on the rider leaves the eye far behind, swinging off the
 * road on every bend.
 */
export function firstPersonCamera(
  rider: LonLat,
  bearing: number,
  viewportHeight: number,
  groundElevation: number,
) {
  const distance = EYE_M / Math.cos(rad(FP_PITCH))
  const ahead = distance * Math.sin(rad(FP_PITCH))
  const cosLat = Math.cos(rad(rider[1]))
  const center = offset(rider, bearing, ahead)
  // MapLibre's default 36.87° field of view puts the camera 1.5 viewport
  // heights (in pixels) from the centre; pick the zoom that makes that
  // `distance` metres.
  const metresPerPixel = distance / (1.5 * Math.max(1, viewportHeight))
  const zoom = Math.log2((40_075_016.7 * cosLat) / (512 * metresPerPixel))
  // Camera altitude is elevation + distance·cos(pitch) = elevation + EYE_M.
  return { center, zoom, pitch: FP_PITCH, bearing, elevation: groundElevation }
}

/**
 * Screen row for the rider on the 2D and 3D maps: low, to show more road
 * ahead, but clear of the junction sign along the bottom.
 */
export function riderRow(viewportHeight: number): number {
  return Math.max(0.5 * viewportHeight, Math.min(0.72 * viewportHeight, viewportHeight - 165))
}

/**
 * The point to centre on so the rider shows at `riderRow`. Camera padding
 * would do this, but MapLibre's sky ignores it and leaves a hole under the
 * horizon.
 */
export function followCentre(
  rider: LonLat,
  bearing: number,
  viewportHeight: number,
  pitch: number,
  zoom: number,
): LonLat {
  const below = riderRow(viewportHeight) - viewportHeight / 2
  const camera = 1.5 * viewportHeight
  // Ground distance, in screen pixels at the centre, that appears `below` it.
  const pixels =
    (below * camera) / (camera * Math.cos(rad(pitch)) + below * Math.sin(rad(pitch)) || 1)
  const cosLat = Math.cos(rad(rider[1]))
  const metres = (pixels * 40_075_016.7 * cosLat) / (512 * 2 ** zoom)
  return offset(rider, bearing, metres)
}

/** What the camera is following, or showing. */
export interface View {
  lon: number
  lat: number
  bearing: number
  pitch: number
  zoom: number
  ground: number
  /** How fast the view is turning, degrees a second. */
  spin?: number
}

/** Seconds for each part to cover about two thirds of a change. */
const LAG = { place: 0.12, look: 0.15, ground: 0.3 }

/**
 * How briskly the view swings round, per second: a map turning whole is harder
 * to watch than the view from the saddle, which must also keep to the road.
 */
export const SWING = { map: 2.4, street: 3.6 }
/** The fastest it ever turns, degrees a second. */
export const MAX_SPIN = 70

/**
 * Turn like a damped spring: gathering speed, then settling without passing
 * the mark. Easing out alone starts every corner with a snap.
 */
function swing(turn: number, spin: number, rate: number, dt: number) {
  const pull = (spin - rate * turn) * dt
  const fade = Math.exp(-rate * dt)
  const by = turn + (pull - turn) * fade
  const most = MAX_SPIN * dt
  if (Math.abs(by) > most) return { by: Math.sign(by) * most, spin: Math.sign(by) * MAX_SPIN }
  return { by, spin: (spin - rate * pull) * fade }
}

/**
 * One animation frame of the camera closing on `to`. The ride arrives 20 times
 * a second and headings change in steps; drawing those directly jolts.
 * Returns `from` itself once there is nothing left to move.
 */
export function glide(from: View | null, to: View, dt: number, rate = SWING.map): View {
  // Start, or a jump too far to fly (teleport, carried-on ride).
  if (!from || Math.hypot((to.lon - from.lon) * 70_000, (to.lat - from.lat) * M_PER_DEG) > 150)
    return { ...to, spin: 0 }
  const turn = ((((to.bearing - from.bearing) % 360) + 540) % 360) - 180
  const settled =
    Math.abs(to.lon - from.lon) < 1e-7 &&
    Math.abs(to.lat - from.lat) < 1e-7 &&
    Math.abs(turn) < 0.05 &&
    Math.abs(from.spin ?? 0) < 0.2 &&
    Math.abs(to.pitch - from.pitch) < 0.05 &&
    Math.abs(to.zoom - from.zoom) < 0.002 &&
    Math.abs(to.ground - from.ground) < 0.05
  if (settled) return from
  const step = (a: number, b: number, lag: number) => a + (b - a) * (1 - Math.exp(-dt / lag))
  const { by, spin } = swing(turn, from.spin ?? 0, rate, dt)
  return {
    lon: step(from.lon, to.lon, LAG.place),
    lat: step(from.lat, to.lat, LAG.place),
    bearing: (from.bearing + by + 360) % 360,
    spin,
    pitch: step(from.pitch, to.pitch, LAG.look),
    zoom: step(from.zoom, to.zoom, LAG.look),
    ground: step(from.ground, to.ground, LAG.ground),
  }
}
