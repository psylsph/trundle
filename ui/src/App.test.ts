import { fireEvent, render } from '@testing-library/svelte'
import { describe, expect, it } from 'vitest'

import App from './App.svelte'

describe('App', () => {
  it('renders the connection screen', () => {
    const { getByRole, getByTestId } = render(App)
    expect(getByRole('heading', { name: 'local-ride' })).toBeTruthy()
    expect(getByTestId('connect-sim')).toBeTruthy()
  })

  it('shows an error instead of crashing outside Tauri', async () => {
    const { getByTestId } = render(App)
    await fireEvent.click(getByTestId('connect-sim'))
    // No __TAURI__ in jsdom: the invoke rejects and the screen says so.
    expect(getByTestId('connect-error').textContent).toBeTruthy()
  })
})