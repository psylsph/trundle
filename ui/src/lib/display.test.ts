import { expect, it, vi } from 'vitest'

it('has ride sounds on until the rider turns them off', async () => {
  // Written by 0.1.6 whenever any setting changed.
  localStorage.setItem('sounds', 'off')
  const first = await import('./display.svelte')
  expect(first.display.sounds).toBe('normal')
  first.display.sounds = 'off'
  first.keepDisplay()
  vi.resetModules()
  expect((await import('./display.svelte')).display.sounds).toBe('off')
  localStorage.clear()
})
