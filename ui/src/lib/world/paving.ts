// What a pavement looks like: a concrete kerb in stones, and worn tarmac
// behind it. Across the picture is from the kerb to the back; up is 2.4 m.
import * as THREE from 'three'
import { canvas, picture } from './draw'
import { rng } from './util'

export function paving(): THREE.Material {
  const [c, g] = canvas(256, 512)
  const r = rng(21)
  g.fillStyle = '#73706b'
  g.fillRect(0, 0, 256, 512)
  for (let i = 0; i < 16000; i++) {
    const v = 74 + r() * 64
    g.fillStyle = `rgba(${v + 3},${v + 1},${v - 3},.35)`
    g.fillRect(r() * 256, r() * 512, 1 + r() * 1.8, 1 + r() * 1.8)
  }
  // Old patches, and moss at the back.
  for (let i = 0; i < 5; i++) {
    g.fillStyle = `rgba(48,47,46,${0.05 + r() * 0.08})`
    g.fillRect(40 + r() * 90, r() * 420, 50 + r() * 70, 30 + r() * 60)
  }
  for (let i = 0; i < 900; i++) {
    g.fillStyle = 'rgba(66,76,40,.45)'
    g.fillRect(256 - 22 * r() * r(), r() * 512, 1 + r() * 4, 1 + r() * 4)
  }
  // The kerb: its face in the first 3 %, its top to 7 %, in stones 0.8 m long.
  g.fillStyle = '#949087'
  g.fillRect(0, 0, 19, 512)
  g.fillStyle = '#7b776f'
  g.fillRect(0, 0, 8, 512)
  g.fillStyle = 'rgba(38,36,33,.6)'
  g.fillRect(19, 0, 2, 512)
  for (let y = 0; y < 512; y += 512 / 3) g.fillRect(0, y, 19, 3)
  const map = picture(c)
  map.wrapT = THREE.RepeatWrapping
  return new THREE.MeshLambertMaterial({ map, side: THREE.DoubleSide })
}
