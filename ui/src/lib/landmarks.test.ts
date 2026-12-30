import { validateStyleMin } from '@maplibre/maplibre-gl-style-spec'
import { expect, it } from 'vitest'

import { landmarkData, landmarkLayers } from './landmarks'

it('are drawn by layers the map accepts', () => {
  const data = landmarkData([{ name: 'Tea | Pot', kind: 'cafe', at: [-1, 51] }])
  expect(data.features[0].properties).toMatchObject({ i: 0, image: 'name|cafe|Tea | Pot' })
  const source = { type: 'geojson', data }
  const style = {
    version: 8,
    sources: { graph: source, landmarks: source },
    layers: landmarkLayers(),
  }
  expect(validateStyleMin(style as never).map((e) => e.message)).toEqual([])
})
