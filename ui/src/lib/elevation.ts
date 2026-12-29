// Geometry of the elevation-ahead strip, kept out of the component for tests.

export interface StripPiece {
  /** SVG polygon points in a `width` × `height` box. */
  points: string
  grade_pct: number
}

/** Smallest height range drawn, metres, so flat road looks flat. */
export const MIN_SPAN_M = 30

/** Vertical window the strip draws into: bottom elevation and height range. */
export interface Scale {
  lo: number
  span: number
}

export function stripPieces(
  ahead: [number, number][],
  horizonM: number,
  width: number,
  height: number,
  scale?: Scale,
): StripPiece[] {
  if (ahead.length < 2) return []
  const elevs = ahead.map((p) => p[1])
  const autoLo = Math.min(...elevs)
  const { lo, span } = scale ?? {
    lo: autoLo,
    span: Math.max(MIN_SPAN_M, Math.max(...elevs) - autoLo),
  }
  const x = (d: number) => ((d / horizonM) * width).toFixed(1)
  const y = (e: number) => (height - 4 - ((e - lo) / span) * (height - 8)).toFixed(1)
  return ahead.slice(1).map(([d1, e1], i) => {
    const [d0, e0] = ahead[i]
    return {
      points: `${x(d0)},${height} ${x(d0)},${y(e0)} ${x(d1)},${y(e1)} ${x(d1)},${height}`,
      grade_pct: d1 > d0 ? ((e1 - e0) / (d1 - d0)) * 100 : 0,
    }
  })
}

/** Green downhill and flat, then warmer as it steepens. */
export function gradeColour(pct: number): string {
  if (pct < 1) return '#3d7a5a'
  if (pct < 4) return '#8a9a3c'
  if (pct < 7) return '#c99a2e'
  if (pct < 10) return '#d9662b'
  return '#c0362c'
}
