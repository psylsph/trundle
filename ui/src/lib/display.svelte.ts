// How the ride looks, chosen before it or during it, and kept.
import { fullScreen } from './bridge'
import { savedPowerWindow } from './power'

/** How much scenery to draw: by itself as fast as this computer allows, or fixed. */
export type Detail = 'auto' | 'low' | 'medium' | 'high'
export const DETAILS: [Detail, string][] = [
  ['auto', 'Automatic'],
  ['low', 'Low'],
  ['medium', 'Medium'],
  ['high', 'High'],
]

const detail = localStorage.getItem('sceneryDetail')

export const display = $state({
  /** Seconds of power to average on screen; 0 is off. */
  powerWindow: savedPowerWindow(localStorage.getItem('powerWindow')),
  /** What the first-person view is drawn with. */
  scenery: localStorage.getItem('scenery') === 'detailed' ? 'detailed' : 'simple',
  detail: DETAILS.find(([d]) => d === detail)?.[0] ?? 'auto',
  full: localStorage.getItem('fullScreen') === 'true',
})

export function keepDisplay() {
  localStorage.setItem('powerWindow', String(display.powerWindow))
  localStorage.setItem('scenery', display.scenery)
  localStorage.setItem('sceneryDetail', display.detail)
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
