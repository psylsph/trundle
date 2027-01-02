// Unit conversion helpers for the UI.
//
// Convention (implementation-plan §1): the engine speaks metres and
// metres/second internally; the UI converts to km/h and km at the edges.
// These helpers are the single place those conversions happen.

import type { Blocks, HeartStatus, LeftOff, RideSummary, SavedArea } from './types'

/** Metres per second to km/h, rounded to one decimal place. */
export function mpsToKmh(mps: number): number {
  return Math.round(mps * 3.6 * 10) / 10
}

/** Metres to km, rounded to two decimal places. */
export function mToKm(m: number): number {
  return Math.round((m / 1000) * 100) / 100
}

/** Format a speed for display, e.g. `formatSpeed(8.333)` → `"30.0 km/h"`. */
export function formatSpeed(mps: number): string {
  return `${mpsToKmh(mps).toFixed(1)} km/h`
}

/** Format a distance for display, e.g. `formatDistance(1234)` → `"1.23 km"`. */
export function formatDistance(m: number): string {
  return `${mToKm(m).toFixed(2)} km`
}
/** Ride time as h:mm:ss, or m:ss under an hour. */
export function formatDuration(seconds: number): string {
  const s = Math.max(0, Math.floor(seconds))
  const h = Math.floor(s / 3600)
  const m = Math.floor((s % 3600) / 60)
  const ss = String(s % 60).padStart(2, '0')
  return h > 0 ? `${h}:${String(m).padStart(2, '0')}:${ss}` : `${m}:${ss}`
}

/** One line about a ride, e.g. `"12.34 km in 41:05, 120 m climbed, 182 W average"`. */
export function describeRide(r: RideSummary): string {
  const time = formatDuration(r.duration_s)
  const said = (n: number | null, unit: string) => (n === null ? null : `${Math.round(n)} ${unit}`)
  return [
    r.distance_m === null ? time : `${formatDistance(r.distance_m)} in ${time}`,
    said(r.climbing_m, 'm climbed'),
    said(r.average_power_w, 'W average'),
    said(r.average_heart_rate_bpm, 'bpm average'),
  ]
    .filter(Boolean)
    .join(', ')
}

/** Where a route was left, and how much of it is to come. */
export const describeLeftOff = (l: LeftOff): string =>
  `You stopped ${formatDistance(l.gone_m)} along this route on ${dayOf(l.started_unix_ms)}, with ${formatDistance(l.left_m)} to go.`

/** Heart rate for the ride screen, or why there is none. */
export function describeHeart(h: HeartStatus): string {
  if (h.bpm !== null) return `${h.bpm} bpm`
  if (h.connected) return 'No Pulse Yet'
  return h.name ? 'Heart Rate Lost, Reconnecting' : 'Looking for Heart Rate'
}

/** Heart rate zones 1 to 5, easy to flat out; all take dark text. */
export const ZONE_COLOURS = ['#b9c6cc', '#4ba9f5', '#4fcf74', '#ffb020', '#ff5f4e']

/** A maximum heart rate as typed, or null if it cannot be one. */
export function readMaxHeart(typed: unknown): number | null {
  const bpm = Math.round(Number(typed))
  return bpm >= 100 && bpm <= 230 ? bpm : null
}

/** An FTP in watts as typed, or null if it cannot be one. */
export function readFtp(typed: unknown): number | null {
  const watts = Math.round(Number(typed))
  return watts >= 50 && watts <= 600 ? watts : null
}

/** Training load: an hour at FTP is 100. */
export function trainingLoad(seconds: number, weightedW: number, ftpW: number): number {
  return (seconds / 3600) * (weightedW / ftpW) ** 2 * 100
}

/** How many there are, e.g. "2,162 rides". */
export const count = (n: number, one: string, many = `${one}s`) =>
  `${n.toLocaleString('en-GB')} ${n === 1 ? one : many}`

/** When a ride started, e.g. "29 Dec 2026, 10:48". */
export function rideDate(unixMs: number): string {
  return new Date(unixMs).toLocaleString('en-GB', { dateStyle: 'medium', timeStyle: 'short' })
}

/** A date without its time, e.g. "29 Dec 2026". */
export function dayOf(unixMs: number): string {
  return new Date(unixMs).toLocaleDateString('en-GB', { dateStyle: 'medium' })
}

/** Local start time for a file name, e.g. "2026-12-29-1048". */
export function fileLabel(unixMs: number): string {
  const d = new Date(unixMs)
  const two = (n: number) => String(n).padStart(2, '0')
  return (
    `${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())}` +
    `-${two(d.getHours())}${two(d.getMinutes())}`
  )
}

/** The one of `bearings` nearest to `wanted`, going the short way round. */
export function closestBearing(bearings: number[], wanted: number): number {
  const off = (b: number) => Math.abs(((b - wanted + 540) % 360) - 180)
  return bearings.reduce((best, b) => (off(b) < off(best) ? b : best), bearings[0] ?? 0)
}

/** A compass bearing in words. */
export function compassName(deg: number): string {
  const names = ['North', 'North-East', 'East', 'South-East', 'South', 'South-West', 'West', 'North-West']
  return names[((Math.round(deg / 45) % 8) + 8) % 8]
}

export function areaName({ kind, away, on_map }: SavedArea): string {
  if (kind === 'home') return 'Round Home'
  if (kind === 'roads_only') return 'Roads Without Hills'
  if (!away) return 'Not Near a Home'
  // All round home, more or less, so far as the map has grown.
  if (on_map) return 'Added as You Rode'
  return `${Math.round(away[0])} km ${compassName(away[1])} of Home`
}

export function dataSize(bytes: number): string {
  const mb = bytes / 1e6
  return mb >= 1000 ? `${(mb / 1000).toFixed(1)} GB` : `${Math.max(1, Math.round(mb))} MB`
}

/** Rough download for an area: 26 MB per 2.5 km block touching the circle. */
export function areaDownloadGb(radiusKm: number): number {
  return (Math.PI * (radiusKm + 1.4) ** 2 * (26 / 6.25)) / 1000
}

/** What choosing an area will download; `blocks` once its place is known. */
export function areaDownload(
  radiusKm: number,
  blocks: Blocks | null,
  again: boolean,
  /** Before the place is known: whether the map of England is still to come. */
  noEngland = false,
): string {
  const gb = (n: number) => `${Math.max(0.1, (n * 26) / 1000).toFixed(1)} GB`
  if (blocks && again) {
    return `About ${gb(blocks.total)} of height data to download again, and up to 1.7 GB for a newer map of England.`
  }
  const england = 'the map of England, 1.7 GB, which every later map uses too'
  if (!blocks) {
    const size = `About ${areaDownloadGb(radiusKm).toFixed(1)} GB of height data to download, once.`
    return noEngland ? `${size} First comes ${england}.` : size
  }
  if (!blocks.missing) {
    return blocks.england
      ? `Still to download: ${england}.`
      : 'Already on this computer: nothing to download.'
  }
  const here = blocks.total - blocks.missing
  const size = `About ${gb(blocks.missing)} of height data still to download${here ? `; ${gb(here)} is already here` : ''}.`
  return blocks.england ? `${size} First comes ${england}.` : size
}

/** "lat, lon" typed straight in, or null if it is something else. */
export function parseLatLon(text: string): { lat: number; lon: number } | null {
  const m = /^\s*(-?\d+(?:\.\d+)?)\s*,\s*(-?\d+(?:\.\d+)?)\s*$/.exec(text)
  if (!m) return null
  const [lat, lon] = [Number(m[1]), Number(m[2])]
  return Math.abs(lat) <= 90 && Math.abs(lon) <= 180 ? { lat, lon } : null
}
