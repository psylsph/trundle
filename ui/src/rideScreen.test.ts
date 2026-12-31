// The ride screen: which view is up, and being taken home.
import { fireEvent, render } from '@testing-library/svelte'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import { display } from './lib/display.svelte'
import Ride from './lib/Ride.svelte'
import type { Frame, RideCmd, RouteStatus } from './lib/types'

const seen = vi.hoisted(() => ({ map: {} as Record<string, unknown>,
  world: {} as Record<string, unknown>, worlds: 0, sent: [] as unknown[],
  // What the map waits for: what is saved, then the download; and the hills.
  slow: [false, false],
  go: () => {},
  missing: 0,
  stretches: [] as unknown[],
  hills: null as Promise<void> | null,
}))
const way = vi.hoisted(() => ({ distance_m: 900, line: [[-1, 51]] }))

// jsdom cannot draw a map; what it was told is what matters.
vi.mock('./lib/MapView.svelte', () => ({
  default: (_: unknown, props: Record<string, unknown>) => {
    seen.map = props
  },
}))
vi.mock('./lib/world/World.svelte', () => ({
  default: (_: unknown, props: Record<string, unknown>) => {
    seen.world = props
    seen.worlds++
  },
}))
vi.mock('@tauri-apps/api/core', () => ({ convertFileSrc: (p: string) => p, invoke: vi.fn() }))
vi.mock('./lib/bridge', () => ({
  demTiles: async () => {
    if (seen.hills) await seen.hills
    return { tiles_dir: '', max_zoom: 14 }
  },
  mapOverlays: async (download: boolean) => {
    if (seen.slow[+download]) await new Promise<void>((done) => (seen.go = done))
    return { geojson: { features: [] }, missing: download ? 0 : seen.missing, problem: null }
  },
  homeLine: async () => way,
  rideStretches: async () => seen.stretches,
  skipAhead: async (to: unknown) => {
    seen.sent.push(to)
    return [4000, 3000]
  },
  saveFeel: async (pct: number) => {
    seen.sent.push(pct)
  },
  fullScreen: async (on: boolean | null) => on ?? true,
  rideCommand: async (cmd: RideCmd) => {
    seen.sent.push(cmd)
  },
}))

const route = { distance_m: 5000, climbing_m: 0, matched_pct: 100, line: [], profile: [], own_m: 0, own: [], to_start_m: null }

const riding: RouteStatus = { on_route: true, done: false, remaining_m: 4000 }
const ended: RouteStatus = { on_route: true, done: true, remaining_m: 0 }

function frame(home?: RouteStatus, along = riding, cooldown_left_s?: number): Frame {
  return {
    snap: {
      position: [0, 0],
      heading: 0,
      speed: 5,
      power: 150,
      cadence: 80,
      gradient_ahead: 0,
      distance: 100,
      shelter: 0,
      junction: null,
      route: along,
      home,
      cooldown_left_s,
      trainer: { connected: true, simulated: true },
    },
    position_wgs84: [-1, 51],
    bearing_deg: 0,
    ahead: [],
    road: [],
    elapsed_s: 10,
    end_of_map: null,
    map_loading: false,
    map_version: 0,
    home_version: home ? 1 : 0,
    company: [],
    stretch: null,
    hold: null,
    debug: { paused: false, braking: false },
    tel: { power_w: 150, cadence_rpm: 80, speed_mps: 5, connected: true },
    trainer_problem: null,
    record_problem: null,
    heart: null,
    simulated: true,
    time_scale: 1,
  } as unknown as Frame
}

function ride(home?: RouteStatus, along?: RouteStatus, cooldown?: number) {
  const onFinish = vi.fn()
  const screen = render(Ride, {
    frame: frame(home, along, cooldown),
    info: { name: 'Sim', simulated: true },
    geojson: null,
    route,
    onFinish,
    onMapGrown: () => {},
  })
  return { ...screen, onFinish }
}

beforeEach(() => {
  seen.sent = []
})

describe('ride screen', () => {
  it('marks the climbs and sprints to race on the map and the road', async () => {
    seen.stretches = [{ name: 'Mill Lane Climb', kind: 'climb', line: [], ends: [] }]
    const { getByTestId } = ride()
    await vi.waitFor(() => expect(seen.map.stretches).toEqual(seen.stretches))
    await fireEvent.click(getByTestId('view-tp'))
    await vi.waitFor(() => expect(seen.world.stretches).toEqual(seen.stretches))
  })

  it('starts from the saddle, and goes round the views with C', async () => {
    const { getByTestId } = ride()
    const chosen = () =>
      ['2d', '3d', 'tp', 'fp'].filter((v) => getByTestId(`view-${v}`).className === 'chosen')
    const views = [chosen()]
    for (let i = 0; i < 4; i++) {
      await fireEvent.keyDown(window, { code: 'KeyC' })
      views.push(chosen())
    }
    expect(views).toEqual([['fp'], ['2d'], ['3d'], ['tp'], ['fp']])
    expect(seen.sent).toEqual([])
  })

  it('counts down to a climb, races it, and gives the result', async () => {
    const { getByTestId, queryByTestId, rerender } = ride()
    expect(queryByTestId('stretch')).toBeNull()
    const card = async (over: object) => {
      const stretch = {
        name: 'Mill Lane Climb', kind: 'climb', length_m: 500, gain_m: 25,
        left_m: 148, time_s: 0, best_s: 100, lead_s: 0, phase: 'ahead', ...over,
      }
      const you = { name: 'Your Best', ghost: true, lead_s: 6, position_wgs84: [-1, 51] }
      await rerender({ frame: { ...frame(), stretch, company: [you] } as unknown as Frame })
      return getByTestId('stretch').textContent
    }
    const ahead = await card({})
    for (const said of ['In 150 m', '500 m at 5.0%', 'Your Best 1:40']) expect(ahead).toContain(said)
    const on = await card({ phase: 'on', left_m: 250, time_s: 46, lead_s: 6 })
    for (const said of ['0:46', '6 s Ahead', '250 m Left']) expect(on).toContain(said)
    // Told once, not again among the other riders.
    expect(getByTestId('company').textContent).not.toContain('Your Best')
    expect(await card({ phase: 'done', time_s: 92, lead_s: 8 })).toContain('New Best, by 8.0 s')
    expect(await card({ phase: 'done', time_s: 101, lead_s: -1 })).toContain('1.0 s off Your Best')
  })

  it('rides behind the bike in the detailed scenery, whatever 1st shows', async () => {
    Object.assign(seen, { world: {}, worlds: 0 })
    const { getByTestId, queryByTestId } = ride()
    await fireEvent.click(getByTestId('view-tp'))
    await vi.waitFor(() => expect(seen.world.chase).toBe(true))
    // The same world goes on when the view moves to the saddle.
    await fireEvent.keyDown(window, { code: 'KeyD' })
    getByTestId('time-of-day')
    // The weather changes in the same one.
    await fireEvent.change(getByTestId('weather'), { target: { value: 'rain' } })
    expect(localStorage.getItem('weather')).toBe('rain')
    expect(seen.worlds).toBe(1)
    await fireEvent.change(getByTestId('weather'), { target: { value: 'clear' } })
    // Another season is another world.
    await fireEvent.change(getByTestId('time-of-year'), { target: { value: 'autumn' } })
    await vi.waitFor(() => expect(seen.worlds).toBe(2))
    await fireEvent.change(getByTestId('time-of-year'), { target: { value: 'now' } })
    await vi.waitFor(() => expect(seen.worlds).toBe(3))
    await fireEvent.change(getByTestId('scenery'), { target: { value: 'detailed' } })
    await fireEvent.click(getByTestId('view-fp'))
    expect(seen.world.chase).toBe(false)
    expect(seen.worlds).toBe(3)
    await fireEvent.change(getByTestId('scenery'), { target: { value: 'simple' } })
    expect(seen.map.mode).toBe('fp')

    // Without it there is still the map.
    await fireEvent.click(getByTestId('view-tp'))
    await vi.waitFor(() => expect(seen.worlds).toBe(4))
    ;(seen.world.onProblem as (p: string) => void)('no graphics')
    await vi.waitFor(() => expect(queryByTestId('world-banner')).not.toBeNull())
    expect(seen.map.mode).toBe('3d')
  })

  it('shows heart rate and cadence large, the heart in its zone\'s colour', async () => {
    const at = (heart: object, heart_zone: number | null) => ({
      info: { name: 'Sim', simulated: true },
      geojson: null,
      route,
      onFinish: () => {},
      onMapGrown: () => {},
      frame: { ...frame(), heart, heart_zone } as unknown as Frame,
    })
    const strap = { bpm: 151, connected: true, name: 'Strap' }
    const { getByTestId, rerender } = render(Ride, at(strap, 3))
    expect(getByTestId('cadence').textContent).toBe('80')
    const cell = getByTestId('heart')
    expect(cell.textContent).toContain('151')
    expect(cell.textContent).toContain('Zone 3')
    const colour = cell.style.background
    expect(colour).not.toBe('')
    await rerender(at({ ...strap, bpm: 170 }, 5))
    expect(cell.style.background).not.toBe(colour)
    await rerender(at({ ...strap, bpm: null, connected: false }, null))
    expect(cell.style.background).toBe('')
    expect(cell.textContent).toContain('Finding Heart')
  })

  it('holds a power in place of the hills, by button or key', async () => {
    localStorage.setItem('ftp', '200')
    const { getByTestId, queryByTestId, rerender } = ride()
    expect(getByTestId('hold').textContent).toContain('Beta')
    await fireEvent.click(getByTestId('hold'))
    expect(seen.sent.pop()).toEqual({ kind: 'holdPower', watts: 120 })

    const now = frame()
    now.hold = { target_w: 120, phase: 'holding', ridden_s: 65 }
    await rerender({ frame: now })
    expect(queryByTestId('hold')).toBeNull()
    expect(getByTestId('hold-card').textContent).toMatch(/120.*Holding.*Beta.*1:05/s)
    // Two quick presses are two steps, though the ride has answered neither.
    await fireEvent.click(getByTestId('hold-harder'))
    await fireEvent.keyDown(window, { code: 'PageUp' })
    expect(seen.sent.pop()).toEqual({ kind: 'holdPower', watts: 130 })
    await fireEvent.click(getByTestId('hold-easier'))
    expect(seen.sent.pop()).toEqual({ kind: 'holdPower', watts: 125 })

    await fireEvent.keyDown(window, { code: 'KeyE' })
    expect(seen.sent.pop()).toEqual({ kind: 'holdPower', watts: null })
    await rerender({ frame: frame() })
    // The same again next time.
    await fireEvent.keyDown(window, { code: 'KeyE' })
    expect(seen.sent.pop()).toEqual({ kind: 'holdPower', watts: 125 })
    localStorage.clear()
  })

  it('hides a still pointer in full screen, until it moves', () => {
    const hidden = () => document.documentElement.classList.contains('no-pointer')
    const move = (screenX: number) => window.dispatchEvent(new MouseEvent('pointermove', { screenX, screenY: 5 }))
    vi.useFakeTimers()
    try {
      const inWindow = ride()
      vi.advanceTimersByTime(10_000)
      expect(hidden()).toBe(false)
      inWindow.unmount()

      display.full = true
      const { unmount } = ride()
      move(10)
      vi.advanceTimersByTime(2_000)
      expect(hidden()).toBe(false)
      vi.advanceTimersByTime(2_000)
      expect(hidden()).toBe(true)
      // Reported, but it has not moved.
      move(10)
      expect(hidden()).toBe(true)
      move(11)
      expect(hidden()).toBe(false)
      vi.advanceTimersByTime(4_000)
      expect(hidden()).toBe(true)
      // There again once the ride is over.
      unmount()
      expect(hidden()).toBe(false)
    } finally {
      display.full = false
      vi.useRealTimers()
    }
  })

  it('changes the display during the ride, and keeps it', async () => {
    const { getByTestId, queryByTestId, getByText } = ride()
    getByText('Watts, 3 s')
    await fireEvent.keyDown(window, { code: 'KeyD' })
    const power = getByTestId('power-window')
    power.focus()
    await fireEvent.change(power, { target: { value: '10' } })
    getByText('Watts, 10 s')
    expect(localStorage.getItem('powerWindow')).toBe('10')
    // The ride keys work again at once.
    expect(document.activeElement).not.toBe(power)

    await fireEvent.change(getByTestId('window'), { target: { value: 'full' } })
    await vi.waitFor(() => expect(localStorage.getItem('fullScreen')).toBe('true'))

    expect(queryByTestId('detail')).toBeNull()
    await fireEvent.change(getByTestId('scenery'), { target: { value: 'detailed' } })
    await fireEvent.change(getByTestId('detail'), { target: { value: 'high' } })
    expect(localStorage.getItem('sceneryDetail')).toBe('high')
    await fireEvent.change(getByTestId('scenery'), { target: { value: 'simple' } })

    expect(seen.sent).toEqual([])
    const feel = getByTestId('feel')
    await fireEvent.input(feel, { target: { value: '70' } })
    await fireEvent.change(feel)
    expect(seen.sent).toEqual([70])
    await fireEvent.change(getByTestId('home-by'), { target: { value: 'quiet' } })
    expect(localStorage.getItem('homeBy')).toBe('quiet')
    display.homeBy = 'short'

    await fireEvent.keyDown(window, { code: 'Escape' })
    expect(queryByTestId('display-settings')).toBeNull()
  })

  it('offers the way home, then shows it in place of the route', async () => {
    const before = ride()
    expect(seen.map.route).toBe(route)
    await fireEvent.click(before.getByText(/Take Me Home/))
    expect(seen.sent).toEqual([{ kind: 'goHome' }])
    display.homeBy = 'quiet'
    await fireEvent.keyDown(window, { code: 'KeyH' })
    expect(seen.sent[1]).toEqual({ kind: 'goHome', quiet: true })
    display.homeBy = 'short'
    before.unmount()

    const { getByText, getByTestId } = ride({ on_route: true, done: false, remaining_m: 850 })
    await vi.waitFor(() => expect(seen.map.route).toBe(way))
    expect(seen.map.remaining).toBe(850)
    expect(getByTestId('route-status').textContent).toContain('To Home')
    getByText(/Stop Going Home/)
  })

  it('offers to finish once home, or to ride on', async () => {
    const { getByText, queryByTestId, onFinish } = ride(ended)
    expect(queryByTestId('go-home')).toBeNull()
    await fireEvent.click(getByText('Keep Riding'))
    expect(seen.sent).toEqual([{ kind: 'goHome' }])
    await fireEvent.click(getByText('Finish the Ride'))
    expect(onFinish).toHaveBeenCalled()
  })
  it('skips ahead by button, key or a click on the map, and greys that out', async () => {
    const { getByText, getByTestId, queryByTestId } = ride()
    const pick = () => (seen.map.onPick as (lon: number, lat: number) => void)(-1, 51)
    pick()
    expect(seen.sent).toEqual([])
    await fireEvent.keyDown(window, { code: 'KeyN' })
    await vi.waitFor(() => expect(seen.map.skipped).toEqual([[4000, 3000]]))
    await fireEvent.click(getByTestId('skip'))
    await fireEvent.click(getByText('1 km'))
    await vi.waitFor(() => expect(queryByTestId('skip-choices')).toBeNull())
    await fireEvent.click(getByTestId('skip'))
    pick()
    expect(seen.sent).toEqual([
      { kind: 'junction' },
      { kind: 'metres', m: 1000 },
      { lon: -1, lat: 51 },
    ])
  })

  it('offers no skipping on the way home or once the route is done', () => {
    for (const screen of [ride(riding), ride(undefined, ended)]) {
      expect(screen.queryByTestId('skip')).toBeNull()
      screen.unmount()
    }
  })

  it('offers a choice at the end of a route, and drops it when riding on', async () => {
    const { getByText, queryByTestId, onFinish } = ride(undefined, ended)
    getByText('Finish the Ride')
    await fireEvent.click(getByText(/Cool Down/))
    expect(seen.sent).toEqual([{ kind: 'coolDown', on: true }])
    await fireEvent.click(getByText('Keep Riding'))
    expect(queryByTestId('end-banner')).toBeNull()
    expect(seen.sent).toHaveLength(1)
    expect(onFinish).not.toHaveBeenCalled()
  })

  it('counts a cool-down down, then finishes once by itself', async () => {
    const early = ride(undefined, ended, 61.2)
    expect(early.getByTestId('cooldown-banner').textContent).toContain('1:02 left')
    expect(early.onFinish).not.toHaveBeenCalled()
    await fireEvent.click(early.getByText('Keep Riding'))
    expect(seen.sent).toEqual([{ kind: 'coolDown', on: false }])
    await early.rerender({ frame: frame(undefined, ended, 0) })
    await early.rerender({ frame: frame(undefined, ended, 0) })
    expect(early.onFinish).toHaveBeenCalledTimes(1)
  })
})

describe('a map still filling in', () => {
  it('says what it is doing, one thing at a time, and then nothing', async () => {
    let drawn = () => {}
    Object.assign(seen, {
      slow: [true, true],
      missing: 3,
      hills: new Promise<void>((done) => (drawn = done)),
    })
    try {
      const screen = ride()
      const says = (words: string) =>
        vi.waitFor(() => expect(screen.getByTestId('doing').textContent).toContain(words))
      await says('Loading the Map')
      seen.go()
      await says('Drawing the Hills')
      drawn()
      await says('Adding Buildings and Woods')
      seen.go()
      await vi.waitFor(() => expect(screen.queryByTestId('doing')).toBeNull())
      // Tiles still being drawn.
      ;(seen.map.onBusy as (busy: boolean) => void)(true)
      await says('Loading the Map')
    } finally {
      Object.assign(seen, { slow: [false, false], missing: 0, hills: null })
    }
  })
})
