// What the start and setup screens say, and where their actions sit.
import { fireEvent, render } from '@testing-library/svelte'
import { describe, expect, it, vi } from 'vitest'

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
