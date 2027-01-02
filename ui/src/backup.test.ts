// The Backup screen, and what the start and setup screens say of it.
import { fireEvent, render } from '@testing-library/svelte'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import App from './App.svelte'
import type { BackupStatus } from './lib/types'

const off: BackupStatus = {
  available: true,
  on: false,
  working: null,
  done: 0,
  total: 0,
  last_unix_ms: null,
  covers: null,
  simulated: false,
  share: true,
  arrived: 0,
  problem: null,
  urgent: false,
}
const on = { ...off, on: true, last_unix_ms: 0 }

const world = vi.hoisted(() => ({
  status: null as unknown,
  setUp: true,
  calls: [] as string[],
  signsIn: true,
  rides: [] as unknown[],
  brings: { rides: 2, routes: 1, rider: false, failed: [] as string[] },
}))

vi.mock('./lib/bridge', async (original) => ({
  ...(await original<typeof import('./lib/bridge')>()),
  appInfo: async () => ({
    setup: world.setUp ? { mass_kg: 95, radius_km: 5, home: { lat: 51, lon: -1, bearing_deg: 0 } } : null,
    draft: null,
    has_area: world.setUp,
    feel_pct: 50,
    unfinished: [],
  }),
  listRoutes: async () => [],
  listRides: async () => world.rides,
  savedAreas: async () => ({ areas: [], home: null, england: null }),
  backupStatus: async () => world.status,
  backupSignIn: async () => {
    world.calls.push('sign in')
    if (world.signsIn) world.status = { ...on }
    return world.signsIn
  },
  backupNow: async () => {
    world.calls.push('send')
    return { rides: 1, routes: 0, arrived: { rides: 3, routes: 2 } }
  },
  backupRestore: async () => {
    world.calls.push('restore')
    return world.brings
  },
  backupCancel: async () => {
    world.calls.push('cancel')
  },
  backupChoose: async (simulated: boolean, share: boolean) => {
    world.calls.push(`simulated ${simulated}, share ${share}`)
  },
  backupOff: async () => {
    world.calls.push('off')
    world.status = { ...off }
  },
}))

beforeEach(() => {
  localStorage.clear()
  world.status = { ...off }
  world.setUp = true
  world.calls = []
  world.signsIn = true
  world.rides = []
  world.brings = { rides: 2, routes: 1, rider: false, failed: [] }
})

async function open() {
  const screen = render(App)
  await fireEvent.click(await screen.findByText('Backup'))
  return screen
}

describe('backup', () => {
  it('is not offered by a copy that cannot do it', async () => {
    world.status = { ...off, available: false }
    const screen = render(App)
    await screen.findByText('Rider and Home')
    expect(screen.queryByText('Backup')).toBeNull()
  })

  it('says what is sent before anyone signs in, then sends', async () => {
    const screen = await open()
    const button = await screen.findByText('Sign In with Google')
    expect(screen.container.textContent).toContain('your weight, heart rate, where home is')
    expect(world.calls).toEqual([])
    await fireEvent.click(button)
    expect((await screen.findByTestId('backup-said')).textContent).toBe(
      '1 ride and 0 routes sent to Google Drive. 3 rides and 2 routes came from your other computers.',
    )
    expect(world.calls).toEqual(['sign in', 'send'])
    expect((await screen.findByTestId('backup-last')).textContent).toContain('Last backed up on 1 Jan 1970')
  })

  it('says how much has a copy, once that is known', async () => {
    world.status = { ...on }
    const before = await open()
    await before.findByTestId('backup-last')
    expect(before.queryByTestId('backup-covers')).toBeNull()
    before.unmount()
    world.status = { ...on, covers: { rides: 2168, routes: 1 } }
    const screen = await open()
    const covers = (await screen.findByTestId('backup-covers')).textContent
    expect(covers?.replace(/\s+/g, ' ').trim()).toBe(
      '2,168 rides, 1 route and your settings are in Google Drive.',
    )
  })

  it('sends nothing when signing in is stopped', async () => {
    world.signsIn = false
    const screen = await open()
    await fireEvent.click(await screen.findByText('Sign In with Google'))
    await vi.waitFor(() => expect(world.calls).toEqual(['sign in']))
    expect(screen.queryByTestId('backup-said')).toBeNull()
  })

  it('can be stopped while it works', async () => {
    world.status = { ...on, working: 'backing_up', done: 3, total: 9 }
    const screen = await open()
    expect((await screen.findByTestId('backup-progress')).textContent).toContain('3 of 9 files')
    await fireEvent.click(screen.getByTestId('backup-cancel'))
    expect(world.calls).toEqual(['cancel'])
  })

  it('brings back what is missing and names what it could not', async () => {
    world.status = { ...on }
    world.brings.failed = ['9.ride: the ride is not whole']
    const screen = await open()
    await fireEvent.click(await screen.findByText('Restore'))
    expect((await screen.findByTestId('backup-said')).textContent).toBe(
      '2 rides and 1 route brought back.',
    )
    expect(screen.getByTestId('backup-failed').textContent).toContain('9.ride')
  })

  it('leaves simulated rides out and shares the rest until told otherwise', async () => {
    world.status = { ...on }
    const screen = await open()
    const box = (await screen.findByTestId('backup-simulated')) as HTMLInputElement
    expect(box.checked).toBe(false)
    await fireEvent.click(box)
    await vi.waitFor(() => expect(box.disabled).toBe(false))
    const share = screen.getByTestId('backup-share') as HTMLInputElement
    expect(share.checked).toBe(true)
    await fireEvent.click(share)
    expect(world.calls).toEqual(['simulated true, share true', 'simulated false, share false'])
  })

  it('adds rides from other computers to Past Rides while it is open', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true })
    try {
      world.status = { ...on }
      const screen = render(App)
      await fireEvent.click(await screen.findByText('Past Rides'))
      await vi.waitFor(() => expect(screen.queryByText('1 Jan 1970', { exact: false })).toBeNull())
      world.rides = [
        {
          file: '0.ride', started_unix_ms: 0, simulated: false, demo: false, trainer: 't', duration_s: 60,
          distance_m: 500, climbing_m: 0, average_power_w: 100, average_heart_rate_bpm: null, route: null,
        },
      ]
      world.status = { ...on, arrived: 1 }
      await vi.advanceTimersByTimeAsync(10_000)
      expect(await screen.findByText('1 Jan 1970', { exact: false })).toBeTruthy()
    } finally {
      vi.useRealTimers()
    }
  })

  it('turns off', async () => {
    world.status = { ...on }
    const screen = await open()
    await fireEvent.click(await screen.findByText('Turn Off'))
    await screen.findByText('Sign In with Google')
    expect(world.calls).toEqual(['off'])
  })

  it('is offered on a new computer, and leads on to making the map of home', async () => {
    world.setUp = false
    world.brings.rider = true
    const screen = render(App)
    await fireEvent.click(await screen.findByTestId('restore'))
    await fireEvent.click(await screen.findByTestId('sign-in-restore'))
    expect((await screen.findByTestId('backup-rider')).textContent).toContain('Your Saved Home')
    expect(world.calls).toEqual(['sign in', 'restore'])
    expect(screen.getByText('Continue')).toBeTruthy()
  })

  it('speaks up on the start screen only when the rider is needed', async () => {
    const problem = { said: 'Google wants you to sign in again.', sign_in: true, offline: false }
    world.status = { ...on, problem, urgent: false }
    const quiet = render(App)
    await quiet.findByText('Backup')
    expect(quiet.queryByTestId('backup-trouble')).toBeNull()
    quiet.unmount()
    world.status = { ...on, problem, urgent: true }
    const screen = render(App)
    const note = await screen.findByTestId('backup-trouble')
    expect(note.textContent).toContain('sign in again')
    await fireEvent.click(screen.getByText('Open Backup'))
    expect(await screen.findByText('Sign In Again')).toBeTruthy()
  })
})
