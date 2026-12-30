import { afterEach, expect, it, vi } from 'vitest'

vi.mock('maplibre-gl', () => ({ addProtocol: vi.fn() }))
import { groundPicture, groundTiles } from './ground'

afterEach(() => vi.unstubAllGlobals())

const { signal } = new AbortController()
const tile = groundTiles('asset://localhost/dem').replace('{z}/{x}/{y}', '14/1/2')

it('each tile is read from its own file, as an image element', async () => {
  const asked: string[] = []
  vi.stubGlobal('fetch', async (url: string) => {
    asked.push(url)
    return { ok: true, blob: async () => new Blob([]) }
  })
  vi.stubGlobal('URL', { createObjectURL: () => 'blob:1', revokeObjectURL: () => {} })
  vi.stubGlobal('Image', class { src = ''; decode = async () => {} })
  expect((await groundPicture(tile, signal)).src).toBe('blob:1')
  expect(asked).toEqual(['asset://localhost/dem/14/1/2.png'])
})

it('a tile that is not there is an error, so that a wider one is used', async () => {
  vi.stubGlobal('fetch', async () => ({ ok: false, status: 404 }))
  await expect(groundPicture(tile, signal)).rejects.toThrow('404')
})
