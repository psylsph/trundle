// Holding a power instead of feeling the hills (ERG): which power.
import { keep } from './choices'
import { readFtp } from './format'
import type { HoldView } from './types'

export const HOLD_STEP_W = 5
const LEAST_W = 30

/** What to hold first: as last time, else an easy share of FTP. */
export function firstHold(): number {
  const last = Number(localStorage.getItem('holdPower'))
  if (last >= LEAST_W) return last
  const ftp = readFtp(localStorage.getItem('ftp'))
  return ftp ? Math.round((ftp * 0.6) / HOLD_STEP_W) * HOLD_STEP_W : 120
}

/** One step harder or easier, no further than twice FTP; and remembered. */
export function nextHold(now: number, steps: number): number {
  const most = 2 * (readFtp(localStorage.getItem('ftp')) ?? 300)
  const watts = Math.min(most, Math.max(LEAST_W, now + steps * HOLD_STEP_W))
  keep('holdPower', String(watts))
  return watts
}

/** What the trainer is doing about it. */
export const HOLD_WORDS: Record<HoldView['phase'], string> = {
  waiting: 'Pedal to Start',
  building: 'Building Up',
  holding: 'Holding',
  relief: 'Easier Until Your Legs Are Back',
  follow: 'Your Trainer Cannot Hold This: Follow It Yourself',
}
