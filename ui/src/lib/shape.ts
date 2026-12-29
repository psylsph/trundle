/** SVG path data for routes and profiles. */

const path = (points: [number, number][]) =>
  points.map(([x, y], i) => `${i ? 'L' : 'M'}${x.toFixed(2)} ${y.toFixed(2)}`).join('')

/** A `[lon, lat]` line fitted into a 100 × 100 box, north up, true to shape.
 * `part` of it is drawn alone, but where it lies in the whole. */
export function outline(line: [number, number][], part = line): string {
  if (line.length === 0) return ''
  // A degree of longitude is shorter than one of latitude.
  const k = Math.cos((line[0][1] * Math.PI) / 180)
  const xs = line.map((p) => p[0] * k)
  const ys = line.map((p) => p[1])
  const [minX, maxX] = [Math.min(...xs), Math.max(...xs)]
  const [minY, maxY] = [Math.min(...ys), Math.max(...ys)]
  const scale = 100 / (Math.max(maxX - minX, maxY - minY) || 1)
  const left = (100 - (maxX - minX) * scale) / 2
  const top = (100 - (maxY - minY) * scale) / 2
  return path(part.map(([x, y]) => [left + (x * k - minX) * scale, top + (maxY - y) * scale]))
}

/** `[distance, height]` in a 100 × 30 box. A flat road stays looking flat. */
export function profilePath(profile: [number, number][]): string {
  if (profile.length === 0) return ''
  const end = profile[profile.length - 1][0] - profile[0][0] || 1
  const heights = profile.map((p) => p[1])
  const low = Math.min(...heights)
  const span = Math.max(Math.max(...heights) - low, 20)
  return path(
    profile.map(([d, h]) => [((d - profile[0][0]) / end) * 100, 28 - ((h - low) / span) * 26]),
  )
}
