// What the start and setup screens say, and where their actions sit.
import { fireEvent, render } from '@testing-library/svelte'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import App from './App.svelte'
import Areas from './lib/Areas.svelte'
import { display } from './lib/display.svelte'
import type { RideOptions } from './lib/bridge'
import type { OpenRoute, Progress, RouteWish } from './lib/types'

vi.mock('./lib/bridge', async (original) => ({
  ...(await original<typeof import('./lib/bridge')>()),
  appInfo: async () => ({
    setup: { mass_kg: 95, radius_km: 5, home: { lat: 51, lon: -1, bearing_deg: 0 } },
    // An unfinished try at a bigger area.
    draft: { name: 'Bigger', lat: 51.5, lon: -1, mass_kg: 90, radius_km: 25 },
    has_area: home.map,
    feel_pct: 50,
    unfinished: [],
  }),
  saveMass: async () => {},
  saveFeel: async (pct: number) => {
    feels.push(pct)
  },
  prepareArea: async () => {
    home.made += 1
    return roads
  },
  saveSetup: async () => {
    home.map = home.made > 0
  },
  homeNow: async () => ({ road: 'Mill Lane', near: 'Ashby', position: [-1, 51], roads }),
  areaBlocks: async (_lat: number, _lon: number, km: number) => ({
    total: 66,
    missing: km > 5 ? 40 : 0,
    england: false,
  }),
  connect: async (options: RideOptions) => {
    asked.push(options)
    throw new Error('no trainer in tests')
  },
  savedAreas: async () => ({
    areas: [],
    home: null,
    england: kept.england ? { bytes: 1.7e9, fetched_at: 1.79e9, whole: true } : null,
  }),
  deleteEngland: async () => {
    kept.england = false
  },
  listRides: async () => [ride, ...pretend, ...elsewhere],
  importLook: async (on: (p: number) => void) => {
    on(40)
    return { new: 1, no_file: 0, first_unix_ms: 1.5e12, last_unix_ms: 1.5e12, here: 0, twice: 2, other: 0, failed: ['3_mill.fit: it is damaged'] }
  },
  importRides: async () => {
    elsewhere.push({
      ...ride, file: '5.fit', started_unix_ms: 1.5e12, trainer: '', climbing_m: null, average_power_w: null,
      imported: { kind: 'outdoor', name: 'Sunday With Friends', source: 'Garmin' },
    })
    return 1
  },
  importStop: async () => {},
  deleteSimulatedRides: async (files: string[]) => {
    const left = pretend.filter((r) => !files.includes((r as { file: string }).file))
    pretend.splice(0, pretend.length, ...left)
  },
  exportRide: async (file: string, _: string, trim: boolean) => {
    if (!trim) throw new Error('not private')
    return { path: `/tmp/${file}.fit`, name: 'Ashby Loop' }
  },
  openStrava: async () => {},
  fullScreen: async (on: boolean) => on,
  quit: async () => {
    quits.push(1)
  },
  rideDetail: async (file: string) => {
    const from = elsewhere.find((r) => r.file === file)
    const none = { max_power_w: null, weighted_power_w: null, average_cadence_rpm: null }
    return from ? { ...detail, ...from, ...none } : detail
  },
  rideGround: async () => null,
  listStretches: async (simulated: boolean) =>
    simulated
      ? []
      : [
          {
            name: 'Mill Lane Climb',
            kind: 'climb',
            length_m: 500,
            gain_m: 25,
            efforts: [
              { file: '0.ride', started_unix_ms: 0, time_s: 100 },
              { file: '1.ride', started_unix_ms: 86_400_000, time_s: 92 },
            ],
          },
        ],
  roadsRidden: async () => ({
    rides: 3,
    pretend: false,
    roads,
    start: [-1, 51],
    on: [[[-1, 51], [-1, 51.01]]],
    off: [],
    ridden_m: 1_100,
    roads_m: 22_000,
  }),
  listRoutes: async () =>
    saved.map((name) => ({
      name,
      title: titles.get(name) ?? name,
      distance_m: 42_000,
      saved_unix_ms: 0,
      line: [[-1.57, 50.82], [-1.6, 50.84]],
      ready: name !== 'Far',
    })),
  renameRoute: async (name: string, title: string) => {
    titles.set(name, title)
  },
  openKomoot: async () => {},
  stopDownloads: async () => {
    downloads.length = 0
  },
  nextDownload: async () => downloads.shift() ?? null,
  addRoute: async (file: string, gpx: string) => {
    const name = file.replace('.gpx', '')
    if (name === 'Far') return { name, title: name, preview: null, map: { total: 9, missing: 8, england: false }, gpx }
    saved.push(name)
    return { name, title: name, preview, map: name === 'Edge' ? { total: 9, missing: 0, england: false } : null }
  },
  saveRoute: async (route: OpenRoute) => {
    saved.push(route.name)
  },
  fetchRouteMap: async (route: OpenRoute, onProgress: (p: Progress) => void) => {
    if (fetched.length) {
      onProgress({ stage: 'waiting', done: 0, total: 1 })
      await new Promise<void>((done) => (turn.come = done))
    }
    onProgress({ stage: 'elevation', done: 2, total: 9 })
    fetched.push(route.gpx)
    if (fetched.length === 1) throw new Error('no internet')
    saved.push(route.name)
    return { ...route, preview, map: null }
  },
  planMap: async (away: boolean) => {
    maps.push(away)
    return { roads, start: [-1, 51] }
  },
  planAway: async (place: { name: string }, km: number) => {
    if (place.name.startsWith('Cardiff')) throw new Error('England only')
    maps.push(km)
    return { roads: far, start: [-1.5, 52.7] }
  },
  planLandmarks: async () => ({
    landmarks: [
      { name: 'Tea Pot', kind: 'cafe', at: [-0.93, 51.0005] },
      { name: 'Halt', kind: 'station', at: [-0.93, 51] },
    ],
    problem: null,
  }),
  planGround: async (_: boolean, download: boolean) => ({
    geojson: { features: [] },
    missing: download ? 0 : 3,
    problem: download ? 'no internet' : null,
  }),
  searchPlace: async (name: string) => [{ name: `${name}, England`, lat: name === 'Hill' ? 51.1 : 52.7, lon: name === 'Hill' ? -0.95 : -1.55 }],
  makeRoutes: async (wish: RouteWish, via: [number, number][], away: boolean) => {
    wishes.push(wish)
    aways.push(away)
    vias.push(via)
    if (wish.metres > 100_000) throw new Error('No route')
    const km = wish.metres / 1000
    return ['North', 'South'].map((n) => ({
      name: `${km} km ${wish.terrain} ${n} ${wishes.length}`,
      gpx: n,
      preview,
      new_m: wish.fill ? 10_400 : null,
      from_home_m: wish.fill ? 3_100 : null,
    }))
  },
  leftOff: async (name: string, simulated: boolean) =>
    name === 'Hills' && !simulated && stopped.gone
      ? { gone_m: stopped.gone, left_m: 30_100, started_unix_ms: 1.7e12 }
      : null,
  openRoute: async (name: string) => ({
    name,
    title: titles.get(name) ?? name,
    preview,
    map: null,
  }),
  deleteRoute: async (name: string) => {
    saved.splice(saved.indexOf(name), 1)
  },
}))

// Nor can it draw a map; what it was told is what matters.
vi.mock('./lib/MapView.svelte', () => ({
  default: (_: unknown, props: Record<string, unknown>) => {
    map.props = props
  },
}))

// jsdom has no layout to watch.
vi.stubGlobal(
  'ResizeObserver',
  class {
    observe() {}
    unobserve() {}
    disconnect() {}
  },
)
const home = vi.hoisted(() => ({ map: true, made: 0 }))
const kept = vi.hoisted(() => ({ england: true }))
const turn = vi.hoisted(() => ({ come: () => {} }))
const fetched = vi.hoisted((): (string | undefined)[] => [])
const quits = vi.hoisted((): number[] => [])
const asked = vi.hoisted((): RideOptions[] => [])
const aways = vi.hoisted((): boolean[] => [])
const maps = vi.hoisted((): (boolean | number)[] => [])
const roads = vi.hoisted(() => ({
  features: [
    { properties: { name: 'Pub Lane' }, geometry: { coordinates: [[-1, 51], [-0.9, 51]] } },
    { properties: { name: 'unnamed' }, geometry: { coordinates: [[-1, 51.1], [-0.9, 51.1]] } },
  ],
}))
const far = vi.hoisted(() => ({
  features: [{ properties: { name: 'Far Lane' }, geometry: { coordinates: [[-1.6, 52.7], [-1.5, 52.7]] } }],
}))
const vias = vi.hoisted((): [number, number][][] => [])
const map = vi.hoisted(() => ({ props: {} as Record<string, unknown> }))
const wishes = vi.hoisted((): RouteWish[] => [])
const ride = vi.hoisted(() => ({
  file: '1.ride',
  started_unix_ms: 0,
  simulated: false,
  demo: false,
  trainer: 'KICKR CORE',
  duration_s: 3600,
  distance_m: 20_000,
  climbing_m: 250,
  average_power_w: 170,
  average_heart_rate_bpm: 140,
  route: null as string | null,
}))
const detail = vi.hoisted(() => ({
  ...ride,
  average_speed_mps: 5.6,
  max_speed_mps: 14,
  max_power_w: 640,
  weighted_power_w: 180,
  ftp_w: null as number | null,
  average_cadence_rpm: 82,
  max_heart_rate_bpm: 171,
  line: [
    [-1, 51],
    [-1.01, 51.01],
  ],
  graph: [0, 1, 2].map((i) => ({
    time_s: i * 60,
    distance_m: i * 400,
    at: [-1 - i / 200, 51 + i / 200],
    height_m: 100 + i * 15,
    speed_mps: 6,
    power_w: 200 + i * 10,
    cadence_rpm: null,
    heart_rate_bpm: 140,
  })),
}))

const feels = vi.hoisted((): number[] => [])
/** How far along the last real ride of Hills got. */
const stopped = vi.hoisted(() => ({ gone: 0 }))
/** Rides brought in. */
const elsewhere = vi.hoisted((): { file: string; [figure: string]: unknown }[] => [])
/** Simulated rides besides the real one. */
const pretend = vi.hoisted((): object[] => [])
const saved = vi.hoisted((): string[] => [])
const titles = vi.hoisted(() => new Map<string, string>())
const downloads = vi.hoisted((): { file: string; gpx: string }[] => [])
/** The route of each ride asked for. */
const preview = vi.hoisted(() => ({
  distance_m: 12_345,
  climbing_m: 210,
  matched_pct: 91.4,
  line: detail.line,
  profile: [[0, 100], [500, 130]],
  own_m: 0,
  own: [],
  to_start_m: null as number | null,
}))

/** Words that stay in lower case unless they start a label, and units. */
const SMALL = 'a an the and or but of to in on at for from with by as is'.split(' ')
const UNITS = 'kg km m s lat lon'.split(' ')

/** Words in a label that should be capitalised and are not. */
function lowerCased(label: string): string[] {
  return (label.match(/[A-Za-z][A-Za-z']*/g) ?? []).filter(
    (w, i) => /^[a-z]/.test(w) && !UNITS.includes(w) && (i === 0 || !SMALL.includes(w)),
  )
}

/** Buttons, headings, options and field names; not sentences. */
function labels(root: HTMLElement): string[] {
  const whole = [...root.querySelectorAll('button, h1, h2, option')].map((e) => e.textContent)
  const fields = [...root.querySelectorAll('label')].map((e) =>
    [...e.childNodes]
      .filter((n) => n.nodeType === Node.TEXT_NODE)
      .map((n) => n.textContent)
      .join(' '),
  )
  return [...whole, ...fields].map((t) => (t ?? '').trim()).filter(Boolean)
}

async function start() {
  const screen = render(App)
  await screen.findByText('Rider and Home')
  return screen
}

async function setup() {
  const screen = await start()
  await fireEvent.click(screen.getByText('Rider and Home'))
  return screen
}

beforeEach(() => {
  localStorage.clear()
  saved.length = 0
  asked.length = 0
  feels.length = 0
  pretend.length = 0
})

describe('labels', () => {
  it('spots a label that is not in title case', () => {
    expect(lowerCased('Try the demo village')).toEqual(['demo', 'village'])
    expect(lowerCased('Ride from Home')).toEqual([])
  })

  it.each([
    ['start', start],
    ['setup', setup],
  ])('are in title case on the %s screen', async (_, open) => {
    const { container } = await open()
    const found = labels(container)
    expect(found.length).toBeGreaterThan(5)
    expect(found.filter((l) => lowerCased(l).length)).toEqual([])
  })
})

describe('setup screen', () => {
  it('ends with Cancel and Save, after every setting', async () => {
    const { container, getByTestId } = await setup()
    const controls = [...container.querySelectorAll('input, button')]
    expect(controls.slice(-2)).toEqual([getByTestId('cancel'), getByTestId('save-changes')])
  })

  it('says where home is, whatever other place was begun', async () => {
    const { findByText, getByTestId, getByText } = await setup()
    await findByText('Mill Lane')
    expect(getByTestId('home-now').textContent).toMatch(/Mill Lane, near Ashby, setting\s+off North/)
    expect(getByText('Move Home on the Map')).toBeTruthy()
    expect(getByTestId('known-place').textContent).toContain('Carry On with Bigger')
  })

  it('closes when saved, and says so', async () => {
    const screen = await setup()
    await fireEvent.click(screen.getByTestId('save-changes'))
    expect((await screen.findByTestId('settled')).textContent).toBe('Saved.')
    expect(screen.queryByTestId('no-area')).toBeNull()
    expect(home.made).toBe(0)
  })

  it('makes a deleted map again, and until then says why there is no riding', async () => {
    home.map = false
    try {
      const screen = render(App)
      await fireEvent.click(await screen.findByTestId('cancel'))
      expect((await screen.findByTestId('no-area')).textContent).toContain('has been deleted')
      expect(screen.getByTestId('ride-home')).toHaveProperty('disabled', true)
      await fireEvent.click(screen.getByText('Make the Map Again'))
      expect(screen.getByTestId('no-map')).toBeTruthy()
      await fireEvent.click(screen.getByText('Save and Make the Map'))
      expect((await screen.findByTestId('settled')).textContent).toContain('map round home is ready')
      expect(home.made).toBe(1)
      await vi.waitFor(() => expect(screen.getByTestId('ride-home')).toHaveProperty('disabled', false))
    } finally {
      Object.assign(home, { map: true, made: 0 })
    }
  })

  it('speaks of downloading a new home only once one is looked for', async () => {
    const screen = await setup()
    await screen.findByText('Mill Lane')
    expect(screen.queryByTestId('new-home')).toBeNull()
    await fireEvent.input(screen.getByTestId('home-query'), { target: { value: 'Derby' } })
    await fireEvent.click(screen.getByText('Search'))
    expect((await screen.findByTestId('new-home')).textContent).toContain('1.7 GB of height data')
  })

  it('says when saving will download the map', async () => {
    const { getByTestId, getByRole, getByText } = await setup()
    expect(getByTestId('save-changes').textContent?.trim()).toBe('Save')
    await fireEvent.click(getByRole('checkbox'))
    expect(getByTestId('save-changes').textContent?.trim()).toBe('Save and Make the Map')
    await vi.waitFor(() => expect(getByText(/of height data to download again/)).toBeTruthy())
  })
})

describe('ride summary', () => {
  it('opens from a past ride with its figures, in title case', async () => {
    const screen = await start()
    await fireEvent.click(screen.getByText('Past Rides'))
    await fireEvent.click(await screen.findByText('View'))
    await screen.findByText('Top Power')
    expect(screen.getByText('640 W')).toBeTruthy()
    expect(screen.getByText('171 bpm')).toBeTruthy()
    expect(labels(screen.container).filter((l) => lowerCased(l).length)).toEqual([])
    await fireEvent.click(screen.getByText('Done'))
    expect(screen.getByText('View')).toBeTruthy()
  })

  it('reads every graph at one place, and leaves out what was not recorded', async () => {
    const screen = await start()
    await fireEvent.click(screen.getByText('Past Rides'))
    await fireEvent.click(await screen.findByText('View'))
    const graphs = await screen.findByTestId('graphs')
    expect(graphs.textContent).toContain('Heart Rate')
    expect(graphs.textContent).not.toContain('Cadence')
    await fireEvent.keyDown(screen.getByRole('slider'), { key: 'End' })
    expect(screen.getByTestId('graph-at').textContent).toBe('2:00, 0.80 km')
    expect(graphs.textContent).toContain('220 W')
    await fireEvent.click(screen.getByText('By Distance'))
    expect(graphs.textContent).toContain('0.2 km')
    expect(localStorage.getItem('graphBy')).toBe('distance')
  })

  it('gives the training load for the FTP of the day, else for the one set now', async () => {
    const screen = await start()
    await fireEvent.click(screen.getByText('Past Rides'))
    const note = async () => {
      await fireEvent.click(await screen.findByText('View'))
      const text = (await screen.findByTestId('ftp-note')).textContent
      const load = screen.queryByText('Training Load')?.nextElementSibling?.textContent
      await fireEvent.click(screen.getByText('Done'))
      return [load, text?.match(/FTP of \d+ W|Rider and Home/)?.[0]]
    }
    expect(await note()).toEqual([undefined, 'Rider and Home'])
    localStorage.setItem('ftp', '200')
    expect(await note()).toEqual(['81', 'FTP of 200 W'])
    detail.ftp_w = 180
    expect(await note()).toEqual(['100', 'FTP of 180 W'])
    detail.ftp_w = null
    localStorage.removeItem('ftp')
  })
})

describe('exporting a ride', () => {
  it('has one way to do it, and says what the ride is called', async () => {
    const screen = await start()
    await fireEvent.click(screen.getByText('Past Rides'))
    await fireEvent.click(await screen.findByText('Export FIT'))
    expect((await screen.findByTestId('exported')).textContent).toContain('Ashby Loop')
    expect(screen.queryByText(/Indoor/)).toBeNull()
    await fireEvent.click(screen.getByText('View'))
    await fireEvent.click(await screen.findByText('Export FIT'))
    expect((await screen.findByTestId('exported')).textContent).toContain('Ashby Loop')
  })
})

describe('filling in the map', () => {
  it('is asked for with a tick, and says what is new and where it starts', async () => {
    const screen = await start()
    await fireEvent.click(await screen.findByTestId('fill'))
    await fireEvent.click(screen.getByText('Generate Route'))
    expect((await screen.findByTestId('route-note')).textContent).toBe(
      '10.40 km of it is on roads you have not ridden yet. It starts 3.10 km from home.',
    )
    expect(wishes.at(-1)).toMatchObject({ fill: true })
  })
})

describe('the menu', () => {
  const here = (screen: Awaited<ReturnType<typeof start>>) =>
    screen.container.querySelector('nav [aria-current=page]')?.textContent?.trim()

  it('stays on every main screen and says which it is', async () => {
    const screen = await start()
    expect(here(screen)).toBe('Ride')
    for (const [name, sign] of [
      ['Routes', 'Saved Routes'],
      ['Past Rides', 'Climbs and Sprints'],
      ['Saved Maps', '1.7 GB kept on this computer.'],
      ['Rider and Home', 'You'],
      ['Ride', 'Ride Now'],
    ]) {
      await fireEvent.click(screen.getByRole('button', { name }))
      await screen.findByText(sign)
      expect(here(screen)).toBe(name)
    }
  })

  it('makes way for a closer look, and comes back after', async () => {
    const screen = await start()
    await fireEvent.click(screen.getByText('Past Rides'))
    await fireEvent.click(await screen.findByText('View'))
    await screen.findByText('Top Power')
    expect(screen.queryByRole('navigation')).toBeNull()
    await fireEvent.click(screen.getByText('Done'))
    expect(here(screen)).toBe('Past Rides')
  })
})

describe('deleting simulated rides', () => {
  it('asks first, and is not offered for a real ride', async () => {
    for (const n of [7, 8, 9]) pretend.push({ ...ride, file: `${n}.ride`, simulated: true })
    const screen = await start()
    await fireEvent.click(screen.getByText('Past Rides'))
    // Three simulated and one real.
    expect((await screen.findAllByText('View')).length).toBe(4)
    expect(screen.getAllByText('Delete').length).toBe(3)
    await fireEvent.click(screen.getAllByText('Delete')[0])
    await fireEvent.click(screen.getByText('Keep'))
    expect(pretend.length).toBe(3)
    await fireEvent.click(screen.getAllByText('Delete')[0])
    await fireEvent.click(screen.getByText('Delete for Good'))
    await vi.waitFor(() => expect(screen.getAllByText('Delete').length).toBe(2))
    await fireEvent.click(screen.getByText('Delete All Simulated Rides'))
    expect(screen.getByText(/Delete all 2 simulated rides/)).toBeTruthy()
    await fireEvent.click(screen.getByText('Delete for Good'))
    await vi.waitFor(() => expect(screen.queryByText('Delete All Simulated Rides')).toBeNull())
    expect(screen.getAllByText('View').length).toBe(1)
  })
})

describe('importing rides', () => {
  it('shows what there is first, then lists the rides under their year', async () => {
    const screen = await start()
    await fireEvent.click(screen.getByText('Past Rides'))
    await fireEvent.click(await screen.findByText('Import Rides'))
    await fireEvent.click(screen.getByText('Choose Files'))
    expect((await screen.findByTestId('found')).textContent).toBe('1 new ride, from 2017.')
    expect(screen.getByText(/2 recordings are left out/)).toBeTruthy()
    expect(screen.getByText(/3_mill/)).toBeTruthy()
    expect(labels(screen.container).filter((l) => lowerCased(l).length)).toEqual([])
    expect(elsewhere).toHaveLength(0)
    await fireEvent.click(screen.getByText('Import 1 Ride'))
    expect((await screen.findByTestId('added')).textContent).toContain('1 ride brought in.')
    await fireEvent.click(screen.getByText('Done'))

    // The latest year is the one shown.
    await fireEvent.click(await screen.findByText('1970'))
    expect(screen.queryByText('Sunday With Friends')).toBeNull()
    await fireEvent.click(screen.getByText('2017'))
    expect(screen.getByText('From Garmin')).toBeTruthy()
    expect(screen.queryByText('Export FIT')).toBeNull()

    await fireEvent.click(screen.getByText('View'))
    await screen.findByText('Sunday With Friends')
    expect(screen.getByText('Average Heart Rate')).toBeTruthy()
    for (const gone of ['Top Power', 'Climbing', 'Race This Ride', 'Export FIT']) {
      expect(screen.queryByText(gone)).toBeNull()
    }
    elsewhere.length = 0
  })
})

describe('full screen', () => {
  it('has a button to close the app, which a window does not need', async () => {
    const screen = await start()
    expect(screen.queryByText('Quit Trundle')).toBeNull()
    display.full = true
    await fireEvent.click(await screen.findByText('Quit Trundle'))
    expect(quits).toHaveLength(1)
    display.full = false
    await vi.waitFor(() => expect(screen.queryByText('Quit Trundle')).toBeNull())
  })
})

describe('the ride button', () => {
  const choose = (el: HTMLElement, value: string) => fireEvent.change(el, { target: { value } })

  it('rides from home when there are no saved routes', async () => {
    const screen = await start()
    expect(screen.queryByTestId('route-choice')).toBeNull()
    await fireEvent.click(screen.getByText('Ride Now'))
    await screen.findByText('Error: no trainer in tests')
    expect(asked.map((a) => a.route)).toEqual([undefined])
  })

  it('follows a saved route in test mode, and keeps to it when another is added', async () => {
    saved.push('Hills')
    let screen = await start()
    await screen.findByTestId('route-choice')
    await fireEvent.click(screen.getByText('Ride Now'))
    await screen.findByText('Error: no trainer in tests')
    screen.unmount()

    saved.unshift('Newer')
    screen = await start()
    await screen.findByTestId('route-choice')
    await fireEvent.click(screen.getByText('Ride Now'))
    await screen.findByText('Error: no trainer in tests')
    expect(asked.map((a) => a.route)).toEqual(['Hills', 'Hills'])
  })

  it('starts from home when no route is chosen, and keeps the choice on the KICKR', async () => {
    saved.push('Hills')
    let screen = await start()
    await choose(await screen.findByTestId('route-choice'), '')
    screen.unmount()

    // Remembered, until another is chosen.
    screen = await start()
    expect(await screen.findByTestId('route-choice')).toHaveProperty('value', '')
    await choose(screen.getByTestId('route-choice'), 'Hills')

    await choose(screen.getByTestId('trainer'), 'kickr')
    expect(screen.getByTestId('route-choice')).toHaveProperty('value', 'Hills')
    await fireEvent.click(screen.getByText('Ride Now'))
    await screen.findByText('Error: no trainer in tests')
    expect(asked.map((a) => a.route)).toEqual(['Hills'])
  })

  it('starts from home on the KICKR until a route is chosen', async () => {
    saved.push('Hills')
    const screen = await start()
    await choose(screen.getByTestId('trainer'), 'kickr')
    expect(await screen.findByTestId('route-choice')).toHaveProperty('value', '')
    await fireEvent.click(screen.getByText('Ride Now'))
    await screen.findByText('Error: no trainer in tests')
    expect(asked.map((a) => a.route)).toEqual([undefined])
  })
})

describe('a route off the map', () => {
  // None of Far is on the map; part of Edge is, so it is saved already.
  it.each(['Far', 'Edge'])('can be kept without downloading anything: %s', async (name) => {
    const screen = await start()
    await fireEvent.click(screen.getByText('Routes'))
    const before = fetched.length
    const file = new File(['<gpx/>'], `${name}.gpx`)
    file.text = async () => '<gpx/>'
    await fireEvent.change(await screen.findByTestId('gpx-file'), { target: { files: [file] } })
    await screen.findByText('This Route Needs a Map')
    await fireEvent.click(screen.getByText('Save for Later'))
    expect(await screen.findAllByText(name)).toBeTruthy()
    expect(screen.queryByText('This Route Needs a Map')).toBeNull()
    expect(fetched).toHaveLength(before)
    expect(saved).toEqual([name])
    saved.length = 0
  })
})

describe('carrying on with a route', () => {
  it('is offered where the last ride of it stopped, on the same trainer', async () => {
    saved.push('Hills')
    stopped.gone = 42_300
    const screen = await start()
    await fireEvent.change(await screen.findByTestId('route-choice'), { target: { value: 'Hills' } })
    // That ride was on the KICKR.
    expect(screen.queryByTestId('left-off')).toBeNull()
    await fireEvent.change(screen.getByTestId('trainer'), { target: { value: 'kickr' } })
    expect((await screen.findByTestId('left-off')).textContent).toContain('with 30.10 km to go')
    await fireEvent.click(screen.getByText(/^Carry On from 42/))
    await screen.findByText('Error: no trainer in tests')
    expect(asked.at(-1)).toMatchObject({ route: 'Hills', startM: 42_300 })
    // From the beginning is still one press away.
    await fireEvent.click(screen.getByText('Ride Now'))
    await vi.waitFor(() => expect(asked).toHaveLength(2))
    expect(asked.at(-1)?.startM).toBeUndefined()
    await fireEvent.change(screen.getByTestId('route-choice'), { target: { value: '' } })
    expect(screen.queryByTestId('left-off')).toBeNull()
  })

  it('is offered when a route is opened too', async () => {
    saved.push('Hills')
    stopped.gone = 42_300
    localStorage.setItem('trainer', 'kickr')
    const screen = await start()
    await fireEvent.click(screen.getByText('Routes'))
    await fireEvent.click(await screen.findByText('Open'))
    await screen.findByText(/^You stopped 42/)
    expect(labels(screen.container).filter((l) => lowerCased(l).length)).toEqual([])
    await fireEvent.click(screen.getByText(/^Carry On from 42/))
    expect(asked.at(-1)).toMatchObject({ route: 'Hills', startM: 42_300 })
    stopped.gone = 0
  })
})

describe('company', () => {
  it('lists the climbs ridden, and says how this ride did on them', async () => {
    const screen = await start()
    await fireEvent.click(screen.getByText('Past Rides'))
    await fireEvent.click(screen.getByText('Climbs and Sprints'))
    const list = await screen.findByTestId('stretches')
    expect(list.textContent).toContain('500 m at 5.0%, ridden 2 times')
    expect(list.textContent).toContain('1:32')
    await fireEvent.click(screen.getByText('View Ride'))
    const results = await screen.findByTestId('results')
    expect(results.textContent).toContain('Mill Lane Climb')
    expect(results.textContent).toContain('New Best, by 8.0 s')
  })

  it('shows the roads ridden', async () => {
    const screen = await start()
    await fireEvent.click(screen.getByText('Past Rides'))
    await fireEvent.click(screen.getByText('Roads Ridden'))
    expect((await screen.findByTestId('ridden')).textContent).toContain('1.1 km of the 22 km')
    expect(labels(screen.container).filter((l) => lowerCased(l).length)).toEqual([])
    await fireEvent.click(screen.getByText('Rides'))
    await screen.findByText('Export FIT')
  })

  it('races a past ride with the friends chosen, and says why if it cannot', async () => {
    const screen = await start()
    await fireEvent.change(screen.getByTestId('friends'), { target: { value: 'all' } })
    await fireEvent.click(screen.getByText('Past Rides'))
    await fireEvent.click(await screen.findByText('View'))
    await screen.findByText('Top Power')
    await fireEvent.click(screen.getByText('Race This Ride'))
    expect((await screen.findByTestId('connect-error')).textContent).toContain('no trainer')
    expect(asked.at(-1)).toMatchObject({
      ghost: '1.ride',
      friends: ['easy', 'steady', 'brisk'],
      resume: null,
    })
  })
})

describe('rider and home', () => {
  it('keeps the heart rate, feel and way home when saved, and not when cancelled', async () => {
    const change = async (screen: Awaited<ReturnType<typeof setup>>, heart: string) => {
      const box = screen.getByTestId('max-heart') as HTMLInputElement
      await fireEvent.input(box, { target: { value: heart } })
      await fireEvent.change(box)
      await fireEvent.input(screen.getByTestId('ftp'), { target: { value: '240' } })
      await fireEvent.input(screen.getByTestId('feel'), { target: { value: '80' } })
      await fireEvent.change(screen.getByTestId('home-by'), { target: { value: 'quiet' } })
      return box
    }
    const screen = await setup()
    await change(screen, '185')
    await fireEvent.click(screen.getByTestId('cancel'))
    expect(localStorage.getItem('maxHeart')).toBeNull()
    expect([feels.length, display.homeBy]).toEqual([0, 'short'])

    await fireEvent.click(await screen.findByText('Rider and Home'))
    // One that cannot be is cleared.
    expect((await change(screen, '185185')).value).toBe('')
    await change(screen, '185')
    await fireEvent.click(screen.getByTestId('save-changes'))
    await screen.findByTestId('settled')
    expect(localStorage.getItem('maxHeart')).toBe('185')
    expect(localStorage.getItem('ftp')).toBe('240')
    expect(localStorage.getItem('homeBy')).toBe('quiet')
    expect(feels).toEqual([80])
    display.homeBy = 'short'
  })
})

describe('the start screen', () => {
  it('asks for a seed only with the simulated bike, and has no demo village', async () => {
    const screen = await start()
    expect(screen.getByTestId('seed')).toBeTruthy()
    await fireEvent.change(screen.getByTestId('trainer'), { target: { value: 'kickr' } })
    expect(screen.queryByTestId('seed')).toBeNull()
    expect(screen.queryByText(/Demo/)).toBeNull()
  })

  it('hides simulated rides if asked, and remembers', async () => {
    pretend.push({ ...ride, file: '2.ride', simulated: true })
    const screen = await start()
    await fireEvent.click(screen.getByText('Past Rides'))
    await vi.waitFor(() => expect(screen.getAllByText('View')).toHaveLength(2))
    await fireEvent.click(screen.getByTestId('hide-simulated'))
    expect(screen.getAllByText('View')).toHaveLength(1)
    expect(screen.queryByText('Simulated')).toBeNull()
    expect(localStorage.getItem('hideSimulated')).toBe('true')
  })
})

describe('routes', () => {
  it('are previewed when added, kept for later, and deleted only when confirmed', async () => {
    const screen = await start()
    await fireEvent.click(screen.getByText('Import or Open a Route'))
    const file = new File(['<gpx/>'], 'Loop.gpx')
    // jsdom's File has no `text`.
    file.text = async () => '<gpx/>'
    await fireEvent.change(screen.getByTestId('gpx-file'), { target: { files: [file] } })
    await screen.findByText('Ride This Route')
    // Part of it is off the map, and says so.
    expect(screen.getByTestId('unmatched').textContent).toContain('91%')
    await fireEvent.click(screen.getByText('Cancel'))

    // Back on the list, where it can be opened again.
    await fireEvent.click(await screen.findByText('Open'))
    await screen.findByText('Ride This Route')
    await fireEvent.click(screen.getByText('Cancel'))

    await fireEvent.click(await screen.findByText('Delete'))
    expect(labels(screen.container).filter((l) => lowerCased(l).length)).toEqual([])
    await fireEvent.click(screen.getByText('Keep'))
    expect(saved).toEqual(['Loop'])
    await fireEvent.click(screen.getByText('Delete'))
    await fireEvent.click(screen.getByText('Delete for Good'))
    await screen.findByText(/No saved routes yet/)
    expect(saved).toEqual([])
  })

  it('come first in the Route menu when starred, until the star is taken away or they are deleted', async () => {
    saved.push('New', 'Pub', 'Hills')
    const menu = (screen: { getByTestId: (id: string) => HTMLElement }) =>
      [...screen.getByTestId('route-choice').children].map((e) =>
        e instanceof HTMLOptGroupElement
          ? [e.label, ...[...e.children].map((o) => o.textContent)]
          : e.textContent,
      )
    let screen = await start()
    await screen.findByTestId('route-choice')
    expect(menu(screen)).toEqual(['New', 'Pub', 'Hills', 'None, Start from Home'])
    await fireEvent.click(screen.getByText('Import or Open a Route'))
    await fireEvent.click(await screen.findByLabelText('Favourite Hills'))
    expect(screen.getByLabelText('Favourite Hills').getAttribute('aria-pressed')).toBe('true')
    await fireEvent.click(screen.getByText('Ride'))
    const grouped = [['Favourites', 'Hills'], ['Other Routes', 'New', 'Pub'], 'None, Start from Home']
    expect(menu(screen)).toEqual(grouped)
    // The star changes the order only, not what is ridden.
    expect(screen.getByTestId('route-choice')).toHaveProperty('value', 'New')
    screen.unmount()

    screen = await start()
    await screen.findByTestId('route-choice')
    expect(menu(screen)).toEqual(grouped)
    await fireEvent.click(screen.getByText('Import or Open a Route'))
    await fireEvent.click(await screen.findByLabelText('Favourite Pub'))
    await fireEvent.click(screen.getByLabelText('Favourite Pub'))
    expect(localStorage.getItem('favouriteRoutes')).toBe('["Hills"]')
    await fireEvent.click(screen.getAllByText('Delete')[2])
    await fireEvent.click(screen.getByText('Delete for Good'))
    await vi.waitFor(() => expect(localStorage.getItem('favouriteRoutes')).toBe('[]'))
  })

  it('can be renamed, found on the map, and picked up from the browser', async () => {
    saved.push('a_1')
    try {
      const screen = await start()
      await fireEvent.click(screen.getByText('Import or Open a Route'))
      await fireEvent.click(await screen.findByText('Rename'))
      await fireEvent.input(screen.getByTestId('route-name'), { target: { value: 'Pub Run' } })
      await fireEvent.click(screen.getByText('Save'))
      expect((await screen.findAllByText('Pub Run')).length).toBeGreaterThan(0)
      await screen.findByText(/42\.00 km, Near Brockenhurst/)
      await fireEvent.click(screen.getByLabelText('Show Pub Run on the Map'))
      await fireEvent.click(screen.getByText('Show All Routes'))
      await fireEvent.click(screen.getByTestId('on-map'))
      expect(screen.getByText('Show All Routes')).toBeTruthy()
      expect(labels(screen.container).filter((l) => lowerCased(l).length)).toEqual([])

      await fireEvent.click(screen.getByText('My Komoot Routes'))
      await screen.findByTestId('looking')
      downloads.push({ file: 'New.gpx', gpx: '<gpx/>' })
      await screen.findByText('Ride This Route', {}, { timeout: 4000 })
      expect(saved).toEqual(['a_1', 'New'])
      // Still looking when that one has been seen, until told to stop.
      await fireEvent.click(screen.getByText('Cancel'))
      await screen.findByTestId('looking')
      await fireEvent.click(screen.getByText('Stop Looking'))
      expect(screen.queryByTestId('looking')).toBeNull()
    } finally {
      saved.length = 0
      titles.clear()
    }
  })

  it('off the map fetch their own, and only then are saved and ridden', async () => {
    const screen = await start()
    await fireEvent.click(screen.getByText('Import or Open a Route'))
    const add = async (name: string) => {
      const file = new File(['<gpx/>'], `${name}.gpx`)
      file.text = async () => '<gpx/>'
      await fireEvent.change(await screen.findByTestId('gpx-file'), { target: { files: [file] } })
    }
    await add('Far')
    expect((await screen.findByTestId('route-download')).textContent).toContain('0.2 GB')
    expect(labels(screen.container).filter((l) => lowerCased(l).length)).toEqual([])
    expect(screen.queryByText('Use the Part on My Map')).toBeNull()
    expect(saved).toEqual([])
    // A download that fails can be tried again.
    await fireEvent.click(screen.getByText('Make Its Map'))
    expect((await screen.findByTestId('route-map-error')).textContent).toContain('no internet')
    await fireEvent.click(screen.getByText('Make Its Map'))
    expect((await screen.findByTestId('progress')).textContent).toContain('Finishing other work')
    turn.come()
    await screen.findByText('Ride This Route')
    expect(fetched).toEqual(['<gpx/>', '<gpx/>'])
    expect(saved).toEqual(['Far'])
    await fireEvent.click(screen.getByText('Cancel'))

    // Partly on it: that part can be ridden as it is.
    await add('Edge')
    await fireEvent.click(await screen.findByText('Use the Part on My Map'))
    await screen.findByText('Ride This Route')
    saved.length = 0
  })

  it('away from home can be ridden to first, or started there', async () => {
    saved.push('Far')
    preview.to_start_m = 8400
    try {
      const screen = await start()
      const open = async () => {
        await fireEvent.click(screen.getByText('Import or Open a Route'))
        await fireEvent.click(await screen.findByText('Open'))
      }
      await open()
      await screen.findByText(/8\.40? km from your home/)
      await fireEvent.click(screen.getByText('Start There'))
      await fireEvent.click(await screen.findByText('Ride to the Start'))
      await screen.findByTestId('connect-error')
      expect(asked.slice(-2)).toMatchObject([
        { route: 'Far', fromHome: false },
        { route: 'Far', fromHome: true },
      ])
    } finally {
      preview.to_start_m = null
      saved.length = 0
    }
  })

  it('pass the places picked on the map', async () => {
    const screen = await start()
    await fireEvent.input(screen.getByTestId('route-km'), { target: { value: '30' } })
    await fireEvent.click(screen.getByTestId('places'))
    await screen.findByText('Places to Pass')
    await vi.waitFor(() => expect(map.props.onPick).toBeTypeOf('function'))
    const pick = map.props.onPick as (lon: number, lat: number) => void
    const move = map.props.onMovePin as (i: number, lon: number, lat: number) => void
    pick(-0.95, 51.001)
    await screen.findByText('Pub Lane')
    pick(-0.95, 51.05)
    expect((await screen.findByTestId('pin-error')).textContent).toContain('No road there')

    // By name, on the map.
    const find = async (name: string) => {
      await fireEvent.input(screen.getByTestId('pin-query'), { target: { value: name } })
      await fireEvent.click(screen.getByText('Search'))
      await fireEvent.click(await screen.findByText(`${name}, England`))
    }
    await find('Hill')
    await screen.findByText('Hill')
    await fireEvent.click(screen.getByLabelText('Move Hill Earlier'))
    move(1, -0.92, 51.001)
    move(1, -0.92, 51.05)
    await screen.findByText(/left where it was/)
    expect(labels(screen.container).filter((l) => lowerCased(l).length)).toEqual([])
    await fireEvent.click(screen.getByText('Done'))

    // The distance typed is still there, and the route is told of them.
    expect((screen.getByTestId('route-km') as HTMLInputElement).value).toBe('30')
    await fireEvent.click(screen.getByText('Generate Route'))
    await screen.findByText('Route Preview')
    expect(vias.at(-1)?.map((p) => p.map((v) => +v.toFixed(4)))).toEqual([
      [-0.95, 51.1],
      [-0.92, 51],
    ])
    await fireEvent.click(screen.getByText('Cancel'))
    await fireEvent.click(screen.getByText('Places to Pass: 2'))
    await fireEvent.click(await screen.findByText('Clear All'))
    await fireEvent.click(screen.getByText('Done'))
    await screen.findByText('Places to Pass')
    wishes.length = 0
  })

  it('pass landmarks, and start away from home on a map of their own', async () => {
    const screen = await start()
    const open = async () => {
      await fireEvent.click(screen.getByTestId('places'))
      await screen.findByText('Show on the Map')
    }
    await open()
    // Said, but nothing to wait for.
    expect((await screen.findByTestId('wanting')).textContent).toContain('no internet')
    const shown = () => (map.props.landmarks as { name: string }[]).map((l) => l.name)
    expect(shown()).toEqual(['Tea Pot'])
    await fireEvent.click(screen.getByLabelText('Stations'))
    expect(shown()).toEqual(['Tea Pot', 'Halt'])
    ;(map.props.onLandmark as (l: unknown) => void)((map.props.landmarks as unknown[])[0])
    await screen.findByText('Tea Pot')

    const go = async (name: string) => {
      await fireEvent.input(screen.getByTestId('pin-query'), { target: { value: name } })
      await fireEvent.click(screen.getByText('Search'))
      await fireEvent.click(await screen.findByText(`${name}, England`))
      expect((await screen.findByTestId('far')).textContent).toContain('km from home')
      expect(labels(screen.container).filter((l) => lowerCased(l).length)).toEqual([])
      await fireEvent.click(screen.getByTestId('start-there'))
    }
    // One that fails leaves everything as it was.
    await go('Cardiff')
    expect((await screen.findByTestId('pin-error')).textContent).toContain('England only')
    screen.getByText('Starts at Home')
    screen.getByText('Tea Pot')
    await go('Swadlincote')
    await screen.findByText('Starts in Swadlincote')
    expect(screen.queryByText('Tea Pot')).toBeNull()
    await fireEvent.click(screen.getByText('Done'))
    expect(screen.getByTestId('route-from').textContent).toContain('Swadlincote')
    await fireEvent.click(screen.getByText('Generate Route'))
    await screen.findByText('Route Preview')
    expect(aways.at(-1)).toBe(true)

    // The map is still that one, until sent home.
    await fireEvent.click(screen.getByText('Cancel'))
    await open()
    expect(maps.at(-1)).toBe(true)
    await fireEvent.click(await screen.findByText('Back to Home'))
    await screen.findByText('Starts at Home')
    expect(maps.at(-1)).toBe(false)
    await vi.waitFor(() => expect(screen.getByTestId('pins-done')).toHaveProperty('disabled', false))
    await fireEvent.click(screen.getByTestId('pins-done'))
    expect(screen.queryByTestId('route-from')).toBeNull()
    wishes.length = 0
  })

  it('are generated to order, looked through, and saved or ridden', async () => {
    const screen = await start()
    const km = screen.getByTestId('route-km')
    await fireEvent.input(km, { target: { value: '200' } })
    await fireEvent.click(screen.getByText('Generate Route'))
    expect((await screen.findByTestId('connect-error')).textContent).toContain('No route')
    await fireEvent.input(km, { target: { value: '30' } })
    await fireEvent.change(screen.getByTestId('terrain'), { target: { value: 'hilly' } })
    await fireEvent.change(screen.getByTestId('shape'), { target: { value: 'oneWay' } })
    await fireEvent.click(screen.getByTestId('off-road'))
    await fireEvent.click(screen.getByTestId('quiet'))
    await fireEvent.click(screen.getByText('Generate Route'))
    await screen.findByText('30 km hilly North 2')
    expect(wishes[1]).toMatchObject({
      metres: 30_000,
      terrain: 'hilly',
      shape: 'oneWay',
      offRoad: true,
      quiet: true,
    })
    expect(wishes[1].seed).not.toBe(wishes[0].seed)
    expect(labels(screen.container).filter((l) => lowerCased(l).length)).toEqual([])

    // The next one, and after the last, new ones.
    await fireEvent.click(screen.getByText('Show Another'))
    await screen.findByText('30 km hilly South 2')
    await fireEvent.click(screen.getByText('Show Another'))
    await screen.findByText('30 km hilly North 3')
    expect(wishes[2].seed).not.toBe(wishes[1].seed)
    // Only looking keeps nothing.
    expect(saved).toEqual([])

    await fireEvent.click(screen.getByText('Save for Later'))
    await screen.findAllByText('30 km hilly North 3')
    expect(saved).toEqual(['30 km hilly North 3'])
    await fireEvent.click(screen.getByText('Ride'))

    await fireEvent.click(screen.getByText('Generate Route'))
    await fireEvent.click(await screen.findByText('Ride This Route'))
    expect((await screen.findByTestId('connect-error')).textContent).toContain('no trainer')
    expect(asked.at(-1)).toMatchObject({ route: '30 km hilly North 4' })
    saved.length = 0
  })
})

describe('saved maps', () => {
  it('counts the map of England, and deletes it once that is confirmed', async () => {
    const screen = render(Areas, { props: { onMove: () => {} } })
    expect((await screen.findByTestId('england')).textContent).toContain('1.7 GB')
    expect(screen.getByText('1.7 GB kept on this computer.')).toBeTruthy()
    await fireEvent.click(screen.getByText('Delete'))
    expect(kept.england).toBe(true)
    await fireEvent.click(screen.getByText('Delete for Good'))
    await vi.waitFor(() => expect(screen.queryByTestId('england')).toBeNull())
    expect(kept.england).toBe(false)
    kept.england = true
  })
})
