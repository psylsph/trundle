// What the ride screen says while the 3D ground is being drawn.
import { render } from '@testing-library/svelte'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'

import Ride from './Ride.svelte'

const hills = vi.hoisted(() => ({
  done: (() => {}) as (info: unknown) => void,
  fail: (() => {}) as (why: string) => void,
}))

vi.mock('@tauri-apps/api/core', () => ({ convertFileSrc: (path: string) => path }))
// The map itself needs WebGL.
vi.mock('./MapView.svelte', () => ({ default: () => ({}) }))
vi.mock('./MiniMap.svelte', () => ({ default: () => ({}) }))
vi.mock('./bridge', async (original) => ({
  ...(await original<typeof import('./bridge')>()),
  demTiles: () =>
    new Promise((resolve, reject) => {
      hills.done = resolve
      hills.fail = reject
    }),
  mapOverlays: async () => ({ geojson: { features: [] }, missing: 0, problem: null }),
}))

beforeEach(() => vi.useFakeTimers())
afterEach(() => vi.useRealTimers())

const ride = () =>
  render(Ride, {
    frame: null,
    info: { name: 'Sim', sim: true } as never,
    geojson: null,
    onFinish: () => {},
    onMapGrown: () => {},
  })

it('says the hills are being drawn until they are there', async () => {
  const screen = ride()
  await vi.advanceTimersByTimeAsync(10)
  expect(screen.getByTestId('doing').textContent).toContain('Drawing the Hills')
  hills.done({ tiles_dir: '/hills', max_zoom: 14, tiles: 3 })
  await vi.advanceTimersByTimeAsync(10)
  expect(screen.queryByTestId('doing')).toBeNull()
})

it('says so when they cannot be drawn', async () => {
  const screen = ride()
  hills.fail('disk full')
  await vi.advanceTimersByTimeAsync(10)
  expect(screen.getByTestId('hills-banner').textContent).toContain('could not be drawn')
})
