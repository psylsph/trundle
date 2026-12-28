import { render } from '@testing-library/svelte'
import { describe, expect, it } from 'vitest'

import App from './App.svelte'

describe('App', () => {
  it('renders the Local Ride heading', () => {
    const { getByRole } = render(App)
    expect(getByRole('heading', { name: 'Local Ride' })).toBeTruthy()
  })
})