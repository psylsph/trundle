/** Rides brought in from elsewhere, in words. */
import type { Found, RideSummary } from './types'

const year = (ms: number) => new Date(ms).getFullYear()
const count = (n: number, one: string, many: string) =>
  `${n.toLocaleString('en-GB')} ${n === 1 ? one : many}`

/** What there is to bring in. */
export function describeFound(f: Found): string {
  if (!f.new) return f.here ? 'Every ride in there is here already.' : 'There are no rides in there.'
  const [from, to] = [year(f.first_unix_ms ?? 0), year(f.last_unix_ms ?? 0)]
  const when = from === to ? `from ${from}` : `from ${from} to ${to}`
  return `${count(f.new, 'new ride', 'new rides')}, ${when}.`
}

/** What is not brought in, and why; a line for each. */
export function leftOut(f: Found): string[] {
  return [
    f.here && f.new ? `${count(f.here, 'ride is', 'rides are')} here already.` : '',
    f.twice
      ? `${count(f.twice, 'recording is', 'recordings are')} left out, as another device recorded the same ride more fully.`
      : '',
    f.other ? `${count(f.other, 'activity was', 'activities were')} not on a bike.` : '',
    f.no_file ? `${count(f.no_file, 'ride has', 'rides have')} figures only, with no map or graphs.` : '',
  ].filter(Boolean)
}

const KINDS = { outdoor: null, indoor: 'Indoors', virtual: 'Virtual', e_bike: 'E-Bike' }

/** What kind of ride it was and where it is from; null for an ordinary one of Trundle's. */
export function describeOrigin(r: RideSummary): string | null {
  if (r.simulated) return 'Simulated'
  if (r.demo) return 'Demo Village'
  if (!r.imported) return null
  return [KINDS[r.imported.kind], r.imported.source ? `From ${r.imported.source}` : 'From a File']
    .filter(Boolean)
    .join(', ')
}

/** The years there are rides in, latest first. `rides` are in that order. */
export function yearsOf(rides: RideSummary[]): number[] {
  return [...new Set(rides.map((r) => year(r.started_unix_ms)))]
}

export const inYear = (rides: RideSummary[], wanted: number | undefined) =>
  rides.filter((r) => year(r.started_unix_ms) === wanted)
