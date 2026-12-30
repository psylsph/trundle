// How the ride looks, chosen before it or during it, and kept.
import { fullScreen } from './bridge'
import { savedPowerWindow } from './power'
import type { Loudness } from './sound'
import type { Hour } from './world/hour'

/** How much scenery to draw: by itself as fast as this computer allows, or fixed. */
export type Detail = 'auto' | 'low' | 'medium' | 'high'
export const DETAILS: [Detail, string][] = [
  ['auto', 'Automatic'],
  ['low', 'Low'],
  ['medium', 'Medium'],
  ['high', 'High'],
]

/** The light in the detailed scenery: chosen, or as it is outside just now. */
export type TimeOfDay = Hour | 'now'
export const TIMES: [TimeOfDay, string][] = [
  ['day', 'Afternoon'],
  ['morning', 'Morning'],
  ['evening', 'Evening'],
  ['dusk', 'Dusk'],
  ['now', 'As It Is Outside'],
]

/** Wind, tyres and freewheel: how loud, if at all. */
export const SOUNDS: [Loudness, string][] = [
  ['off', 'Off'],
  ['quiet', 'Quiet'],
  ['normal', 'Normal'],
  ['loud', 'Loud'],
]

const time = localStorage.getItem('timeOfDay')
const sounds = localStorage.getItem('sounds')
const detail = localStorage.getItem('sceneryDetail')

export const display = $state({
  /** Seconds of power to average on screen; 0 is off. */
  powerWindow: savedPowerWindow(localStorage.getItem('powerWindow')),
  /** What the first-person view is drawn with. */
  scenery: localStorage.getItem('scenery') === 'detailed' ? 'detailed' : 'simple',
  detail: DETAILS.find(([d]) => d === detail)?.[0] ?? 'auto',
  time: TIMES.find(([t]) => t === time)?.[0] ?? 'day',
  sounds: SOUNDS.find(([s]) => s === sounds)?.[0] ?? 'off',
  full: localStorage.getItem('fullScreen') === 'true',
})

export function keepDisplay() {
  localStorage.setItem('powerWindow', String(display.powerWindow))
  localStorage.setItem('scenery', display.scenery)
  localStorage.setItem('sceneryDetail', display.detail)
  localStorage.setItem('timeOfDay', display.time)
  localStorage.setItem('sounds', display.sounds)
}

/** Fill the screen or not; with no choice, the other of the two. */
export async function fillScreen(on: boolean | null) {
  try {
    display.full = await fullScreen(on)
    localStorage.setItem('fullScreen', String(display.full))
  } catch {
    // The window stays as it was, and the menu says so.
    display.full = false
  }
}
