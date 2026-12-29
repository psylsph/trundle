// What the start and setup screens say, and where their actions sit.
import { fireEvent, render } from '@testing-library/svelte'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import App from './App.svelte'

vi.mock('./lib/bridge', async (original) => ({
  ...(await original<typeof import('./lib/bridge')>()),
  appInfo: async () => ({
    setup: { mass_kg: 95, radius_km: 10, home: { lat: 51, lon: -1, bearing_deg: 0 } },
    draft: null,
    has_area: true,
    feel_pct: 50,
    unfinished: [],
  }),
  connect: async (options: { gpx: string | null }) => {
    ridden.push(options.gpx)
    throw 'no trainer here'
  },
  listRides: async () => [ride],
  rideDetail: async () => detail,
  listRoutes: async () => [...saved],
  addRoute: async (file: string, gpx: string) => {
    const name = file.replace('.gpx', '')
    saved.push(name)
    return { name, gpx, preview }
  },
  openRoute: async (name: string) => ({ name, gpx: `<gpx>${name}</gpx>`, preview }),
  deleteRoute: async (name: string) => {
    saved.splice(saved.indexOf(name), 1)
  },
}))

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
}))
const detail = vi.hoisted(() => ({
  ...ride,
  average_speed_mps: 5.6,
  max_speed_mps: 14,
  max_power_w: 640,
  average_cadence_rpm: 82,
  max_heart_rate_bpm: 171,
  line: [
    [-1, 51],
    [-1.01, 51.01],
  ],
  profile: [
    [0, 100],
    [500, 130],
  ],
}))

const saved = vi.hoisted((): string[] => [])
/** The route of each ride asked for. */
const ridden = vi.hoisted((): (string | null)[] => [])
const preview = vi.hoisted(() => ({
  distance_m: 12_345,
  climbing_m: 210,
  matched_pct: 91.4,
  line: detail.line,
  profile: detail.profile,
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
  await screen.findByText('Change Home, Weight or Area')
  return screen
}

async function setup() {
  const screen = await start()
  await fireEvent.click(screen.getByText('Change Home, Weight or Area'))
  return screen
}

beforeEach(() => {
  localStorage.clear()
  saved.length = 0
  ridden.length = 0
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

  it('says when saving will download the map', async () => {
    const { getByTestId, getByRole } = await setup()
    expect(getByTestId('save-changes').textContent?.trim()).toBe('Save')
    await fireEvent.click(getByRole('checkbox'))
    expect(getByTestId('save-changes').textContent?.trim()).toBe('Save and Download the Map')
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
})

describe('the ride button', () => {
  const choose = (el: HTMLElement, value: string) => fireEvent.change(el, { target: { value } })

  it('rides from home when there are no saved routes', async () => {
    const screen = await start()
    expect(screen.queryByTestId('test-route')).toBeNull()
    await fireEvent.click(screen.getByText('Ride from Home'))
    await screen.findByText('no trainer here')
    expect(ridden).toEqual([null])
  })

  it('follows a saved route in test mode, and keeps to it when another is added', async () => {
    saved.push('Hills')
    let screen = await start()
    await fireEvent.click(await screen.findByText('Ride the Route'))
    await screen.findByText('no trainer here')
    screen.unmount()

    saved.unshift('Newer')
    screen = await start()
    await fireEvent.click(await screen.findByText('Ride the Route'))
    await screen.findByText('no trainer here')
    expect(ridden).toEqual(['<gpx>Hills</gpx>', '<gpx>Hills</gpx>'])
  })

  it('starts from home on the KICKR, or when no route is chosen', async () => {
    saved.push('Hills')
    let screen = await start()
    await choose(await screen.findByTestId('test-route'), '')
    expect(screen.getByText('Ride from Home')).toBeTruthy()
    screen.unmount()

    // Remembered, until another is chosen.
    screen = await start()
    expect(await screen.findByTestId('test-route')).toHaveProperty('value', '')
    await choose(screen.getByTestId('test-route'), 'Hills')
    expect(screen.getByText('Ride the Route')).toBeTruthy()

    await choose(screen.getByTestId('trainer'), 'kickr')
    expect(screen.queryByTestId('test-route')).toBeNull()
    await fireEvent.click(screen.getByText('Ride from Home'))
    await screen.findByText('no trainer here')
    expect(ridden).toEqual([null])
  })
})

describe('GPX routes', () => {
  it('are previewed when added, kept for later, and deleted only when confirmed', async () => {
    const screen = await start()
    await fireEvent.click(screen.getByText('GPX Routes'))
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
})
