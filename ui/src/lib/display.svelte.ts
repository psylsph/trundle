// How the ride looks, chosen before it or during it, and kept.
import { keep } from './choices'
import { fullScreen } from './bridge'
import { savedPowerWindow } from './power'
import type { Loudness } from './sound'
import type { Hour } from './world/hour'
import type { Season } from './world/season'
import type { Weather } from './world/weather'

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

/** What grows in the detailed scenery: chosen, or as it is today. */
export type TimeOfYear = Season | 'now'
export const YEAR: [TimeOfYear, string][] = [
  ['now', 'As It Is Outside'],
  ['spring', 'Spring'],
  ['summer', 'Summer'],
  ['autumn', 'Autumn'],
  ['winter', 'Winter'],
]

/** In the detailed scenery: only how it looks and sounds. */
export const SKIES: [Weather, string][] = [
  ['clear', 'Clear'],
  ['cloudy', 'Cloudy'],
  ['mist', 'Mist'],
  ['rain', 'Rain'],
  ['snow', 'Snow'],
  ['changeable', 'Changeable'],
]

/** Wind, tyres and freewheel: how loud, if at all. */
export const SOUNDS: [Loudness, string][] = [
  ['off', 'Off'],
  ['quiet', 'Quiet'],
  ['normal', 'Normal'],
  ['loud', 'Loud'],
]

/** How Take Me Home picks its roads. */
export type HomeBy = 'short' | 'quiet'
export const HOME_BY: [HomeBy, string][] = [
  ['short', 'Shortest Way'],
  ['quiet', 'Quiet Roads'],
]

const time = localStorage.getItem('timeOfDay')
// Not 'sounds': 0.1.6 wrote 'off' there for riders who never chose it.
const sounds = localStorage.getItem('rideSounds')
const season = localStorage.getItem('timeOfYear')
const weather = localStorage.getItem('weather')
const detail = localStorage.getItem('sceneryDetail')

export const display = $state({
  /** Seconds of power to average on screen; 0 is off. */
  powerWindow: savedPowerWindow(localStorage.getItem('powerWindow')),
  /** What the first-person view is drawn with. */
  scenery: localStorage.getItem('scenery') === 'detailed' ? 'detailed' : 'simple',
  detail: DETAILS.find(([d]) => d === detail)?.[0] ?? 'auto',
  time: TIMES.find(([t]) => t === time)?.[0] ?? 'day',
  season: YEAR.find(([s]) => s === season)?.[0] ?? 'now',
  weather: SKIES.find(([w]) => w === weather)?.[0] ?? 'clear',
  sounds: SOUNDS.find(([s]) => s === sounds)?.[0] ?? 'quiet',
  /** Share of the true gradient the trainer gives, percent; kept by the shell. */
  feel: 50,
  homeBy: (localStorage.getItem('homeBy') === 'quiet' ? 'quiet' : 'short') as HomeBy,
  full: localStorage.getItem('fullScreen') === 'true',
})

export function keepDisplay() {
  keep('powerWindow', String(display.powerWindow))
  keep('scenery', display.scenery)
  keep('sceneryDetail', display.detail)
  keep('timeOfDay', display.time)
  keep('timeOfYear', display.season)
  keep('weather', display.weather)
  keep('rideSounds', display.sounds)
  keep('homeBy', display.homeBy)
}

/** Fill the screen or not; with no choice, the other of the two. */
export async function fillScreen(on: boolean | null) {
  try {
    display.full = await fullScreen(on)
    keep('fullScreen', String(display.full))
  } catch {
    // The window stays as it was, and the menu says so.
    display.full = false
  }
}
