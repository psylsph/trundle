// Where a climb or a sprint starts and ends: a line across the road and a flag
// on either side of it.
import * as THREE from 'three'
import type { StretchMark } from '../types'
import { STRETCH } from '../stretches'
import { canvas, picture } from './draw'
import { halfOf, type Road } from './square'

/** Above the road's own surface, and under the route painted on it, metres. */
const LIFT = 0.14
const DEEP = 0.7
/** How far off the edge of the road the flags stand. */
const OFF = 0.65
const [TALL, WIDE, FOOT] = [2.2, 0.62, 0.55]
/** Further off than this they are too small to see. */
const SEEN_M = 700

function chequers(across: number, down: number): THREE.Texture {
  const [c, g] = canvas(across * 16, down * 16)
  for (let i = 0; i < across; i++)
    for (let j = 0; j < down; j++) {
      g.fillStyle = (i + j) % 2 ? '#15191c' : '#f2f2ee'
      g.fillRect(i * 16, j * 16, 16, 16)
    }
  return picture(c)
}

/** A tall flag, its word reading upwards. */
function flag(word: string, colour: string): THREE.Texture {
  const [c, g] = canvas(128, 454)
  g.fillStyle = colour
  g.fillRect(0, 0, 128, 454)
  g.translate(64, 227)
  g.rotate(-Math.PI / 2)
  g.fillStyle = '#fff'
  g.font = '700 92px "Barlow Condensed", "Barlow", sans-serif'
  g.textAlign = 'center'
  g.textBaseline = 'middle'
  g.fillText(word, 0, 6, 420)
  return picture(c)
}

export function createMarks(scene: THREE.Scene) {
  const group = new THREE.Group()
  scene.add(group)
  const stuff: { dispose(): void }[] = []
  const own = <T extends { dispose(): void }>(thing: T): T => {
    stuff.push(thing)
    return thing
  }
  const sheet = (map: THREE.Texture) => own(new THREE.MeshLambertMaterial({ map: own(map) }))
  const pole = own(new THREE.CylinderGeometry(0.022, 0.028, TALL + FOOT + 0.9, 6))
  const steel = own(new THREE.MeshLambertMaterial({ color: 0x9aa2a6 }))
  const cloth = own(new THREE.PlaneGeometry(WIDE, TALL))
  const finish = sheet(chequers(4, 14))
  const starts = {
    climb: sheet(flag('Climb', STRETCH.climb)),
    sprint: sheet(flag('Sprint', STRETCH.sprint)),
  }
  /** Flat on the road, over anything else drawn at that height. */
  const paint = (material: THREE.MeshLambertMaterial) =>
    Object.assign(material, { polygonOffset: true, polygonOffsetFactor: -5, polygonOffsetUnits: -5 })
  const start = paint(own(new THREE.MeshLambertMaterial({ color: 0xf2f2ee })))
  const end = paint(sheet(chequers(16, 2)))
  let made: { at: THREE.Group; e: number; n: number }[] = []

  function gate(mark: StretchMark, k: number) {
    const { at, heading, cls } = mark.ends[k]
    const half = halfOf({ cls } as Road)
    const g = new THREE.Group()
    const line = new THREE.Mesh(own(new THREE.PlaneGeometry(half * 2 - 0.1, k ? DEEP : DEEP / 2)), k ? end : start)
    line.rotation.set(-Math.PI / 2, 0, -Math.PI / 2, 'YXZ')
    line.position.y = LIFT
    line.receiveShadow = true
    g.add(line)
    for (const side of [1, -1]) {
      const z = side * (half + OFF)
      const post = new THREE.Mesh(pole, steel)
      post.position.set(0, (TALL + FOOT - 0.9) / 2, z)
      post.castShadow = true
      g.add(post)
      // Read from either way along the road.
      for (const face of [1, -1]) {
        const m = new THREE.Mesh(cloth, k ? finish : starts[mark.kind])
        m.position.set(-face * 0.012, FOOT + TALL / 2, z + (side * WIDE) / 2)
        m.rotation.y = (-face * Math.PI) / 2
        m.castShadow = face > 0
        g.add(m)
      }
    }
    g.rotation.y = heading
    group.add(g)
    made.push({ at: g, e: at[0], n: at[1] })
    g.position.y = at[2]
  }

  return {
    set(marks: StretchMark[]) {
      group.clear()
      made = []
      for (const mark of marks) mark.ends.forEach((_, k) => gate(mark, k))
    },
    draw(eye: { e: number; n: number }, spot: (e: number, n: number) => [number, number]) {
      for (const { at, e, n } of made) {
        at.visible = Math.hypot(e - eye.e, n - eye.n) < SEEN_M
        const [x, z] = spot(e, n)
        at.position.x = x
        at.position.z = z
      }
    },
    dispose() {
      scene.remove(group)
      for (const thing of stuff) thing.dispose()
    },
  }
}
