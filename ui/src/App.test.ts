import { render } from '@testing-library/svelte'
import { describe, expect, it } from 'vitest'

import App from './App.svelte'

describe('App', () => {
  it('renders the connection screen', () => {
    const { getByRole, getByTestId } = render(App)
    expect(getByRole('heading', { name: 'Trundle' })).toBeTruthy()
    expect(getByTestId('ride-home')).toBeTruthy()
  })

  it('shows an error instead of crashing outside Tauri', async () => {
    const { findByTestId } = render(App)
    // No __TAURI__ in jsdom: the invoke rejects and the screen says so.
    expect((await findByTestId('connect-error')).textContent).toBeTruthy()
  })
})