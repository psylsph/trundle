/** The picture behind the start screen: one bend in the Peak District, taken from
 * a ride there, in the season and weather the rider has chosen. */
import autumn from '../assets/start/autumn.jpg'
import rain from '../assets/start/rain.jpg'
import snow from '../assets/start/snow.jpg'
import spring from '../assets/start/spring.jpg'
import summer from '../assets/start/summer.jpg'
import winter from '../assets/start/winter.jpg'
import type { TimeOfYear } from './display.svelte'
import type { Season } from './world/season'
import type { Weather } from './world/weather'

const PICTURES = { spring, summer, autumn, winter, rain, snow }

/** By the month, as the Met Office counts them. */
export function seasonNow(when: Date): Season {
  const seasons: Season[] = ['winter', 'spring', 'summer', 'autumn']
  return seasons[Math.floor(((when.getMonth() + 1) % 12) / 3)]
}

export function backdrop(season: TimeOfYear, weather: Weather, now: Date): keyof typeof PICTURES {
  if (weather === 'rain' || weather === 'snow') return weather
  return season === 'now' ? seasonNow(now) : season
}

export const picture = (name: keyof typeof PICTURES) => PICTURES[name]
