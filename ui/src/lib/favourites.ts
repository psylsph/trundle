/** Saved routes the rider has starred, by the name of their files. */
import { keep } from './choices'

const KEY = 'favouriteRoutes'

export function readFavourites(): string[] {
  try {
    const kept: unknown = JSON.parse(localStorage.getItem(KEY) ?? '[]')
    return Array.isArray(kept) ? kept.filter((n) => typeof n === 'string') : []
  } catch {
    return []
  }
}

/** Star a route or take its star away; gives and keeps the new list. */
export function setFavourite(names: string[], name: string, on: boolean): string[] {
  const others = names.filter((n) => n !== name)
  const now = on ? [...others, name] : others
  keep(KEY, JSON.stringify(now))
  return now
}
