import { beforeEach, expect, it, vi } from 'vitest'

import { keep, restoreChoices } from './choices'

const store = vi.hoisted(() => ({ json: null as string | null, broken: false }))
vi.mock('@tauri-apps/api/core', () => ({
  invoke: async (cmd: string, args?: { json: string }) => {
    if (store.broken) throw new Error('no store')
    if (cmd === 'keep_choices') store.json = args!.json
    return store.json
  },
}))

beforeEach(() => {
  localStorage.clear()
  Object.assign(store, { json: null, broken: false })
})

it('brings choices back in a copy of the app that never saw them', async () => {
  keep('maxHeart', '182')
  keep('tilt', '65')
  keep('tilt', null)
  localStorage.clear()
  // Another copy's older choice gives way; one never kept stays.
  localStorage.setItem('maxHeart', '170')
  localStorage.setItem('minimap', '3')
  await restoreChoices()
  expect({ ...localStorage }).toEqual({ maxHeart: '182', minimap: '3' })
})

it('does without the store', async () => {
  store.broken = true
  keep('maxHeart', '182')
  await restoreChoices()
  expect(localStorage.getItem('maxHeart')).toBe('182')
})
