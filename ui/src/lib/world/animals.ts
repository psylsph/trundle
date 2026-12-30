// Sheep and cattle in the fields, standing where `square.ts` put them.
import * as THREE from 'three'
import { mergeGeometries } from 'three/addons/utils/BufferGeometryUtils.js'
import { ANIMALS, type Animal } from './season'
import { GRAZER } from './square'
import { hash, noise, type Point } from './util'

type Paint = (x: number, y: number, z: number) => Point

function coloured(g: THREE.BufferGeometry, paint: Paint) {
  const p = g.getAttribute('position')
  const c = new Float32Array(p.count * 3)
  for (let i = 0; i < p.count; i++) c.set(paint(p.getX(i), p.getY(i), p.getZ(i)), i * 3)
  g.setAttribute('color', new THREE.BufferAttribute(c, 3))
  return g
}
/** `at`, `size` and `tip`: forward, up and to the right. */
function blob(at: Point, size: Point, tip: number, paint: Paint, round = 9) {
  const g = new THREE.SphereGeometry(1, round, Math.ceil(round * 0.7))
  g.scale(size[0], size[1], size[2]).rotateZ(tip).translate(at[0], at[1], at[2])
  return coloured(g, paint)
}
function legs(long: number, x: number, z: number, thick: number, paint: Paint) {
  return [x, -x].flatMap((a) =>
    [z, -z].map((b) =>
      coloured(new THREE.CylinderGeometry(thick, thick * 0.75, long, 5).translate(a, long / 2, b), paint),
    ),
  )
}

const flat = (c: Point): Paint => () => c
const WOOL: Point = [0.62, 0.57, 0.46]
const FACE: Point = [0.1, 0.085, 0.07]

/** `down`: with its head in the grass. */
function sheep(wool: Point, face: Point, down: boolean) {
  // Lumpy, and dirty underneath.
  const fleece: Paint = (x, y, z) => {
    const v = 0.62 + 0.3 * Math.min(1, Math.max(0, y - 0.35) / 0.4) + 0.16 * noise(x * 14, z * 14 + y * 9)
    return wool.map((c) => c * v)
  }
  const [hx, hy] = down ? [0.66, 0.16] : [0.62, 0.84]
  return mergeGeometries([
    blob([0, 0.58, 0], [0.5, 0.29, 0.27], 0, fleece, 12),
    blob([0.42, down ? 0.45 : 0.72, 0], [0.24, 0.15, 0.13], down ? -0.95 : 0.9, fleece),
    blob([hx, hy, 0], [0.16, 0.085, 0.075], down ? -0.85 : -0.35, flat(face)),
    ...[0.1, -0.1].map((z) => blob([hx - 0.09, hy + 0.07, z], [0.03, 0.025, 0.07], 0, flat(face), 5)),
    ...legs(0.4, 0.29, 0.13, 0.04, flat(face)),
  ])
}

function cow(coat: Paint, muzzle: Point) {
  return mergeGeometries([
    blob([0, 1.02, 0], [0.88, 0.42, 0.36], 0, coat, 14),
    blob([-0.55, 1.1, 0], [0.36, 0.34, 0.33], 0, coat, 10),
    blob([0.82, 0.86, 0], [0.42, 0.2, 0.15], -0.75, coat, 10),
    blob([1.16, 0.36, 0], [0.27, 0.13, 0.12], -1.05, coat),
    blob([1.26, 0.17, 0], [0.09, 0.09, 0.09], 0, flat(muzzle), 7),
    ...[0.17, -0.17].map((z) => blob([1.02, 0.6, z], [0.04, 0.05, 0.11], 0, coat, 5)),
    blob([-0.42, 0.66, 0], [0.17, 0.13, 0.14], 0, flat([0.45, 0.28, 0.24]), 7),
    // The tail.
    coloured(new THREE.CylinderGeometry(0.02, 0.035, 0.75, 4).translate(-0.9, 0.82, 0), coat),
    ...legs(0.72, 0.6, 0.2, 0.075, coat),
  ])
}

export function createAnimals() {
  const patches: Paint = (x, y, z) =>
    noise(x * 2.6 + 7, z * 1.6 + y * 2.4, 71) > 0.47 ? [0.022, 0.02, 0.02] : [0.66, 0.63, 0.57]
  const shapes: Record<Animal, THREE.BufferGeometry> = {
    sheep: sheep(WOOL, FACE, true),
    lamb: sheep([0.8, 0.77, 0.7], [0.5, 0.45, 0.38], false),
    friesian: cow(patches, [0.2, 0.13, 0.12]),
    brown: cow(flat([0.2, 0.085, 0.035]), [0.42, 0.28, 0.2]),
  }
  const material = new THREE.MeshLambertMaterial({ vertexColors: true })
  return {
    /** Those of one square, a mesh for each kind there is. */
    stand(list: Float32Array): THREE.InstancedMesh[] {
      const all = Array.from({ length: list.length / GRAZER }, (_, i) => list.subarray(i * GRAZER, (i + 1) * GRAZER))
      const [M, Q, up] = [new THREE.Matrix4(), new THREE.Quaternion(), new THREE.Vector3(0, 1, 0)]
      const colour = new THREE.Color()
      return ANIMALS.flatMap((kind, k) => {
        const some = all.filter((a) => a[5] === k)
        if (!some.length) return []
        const mesh = new THREE.InstancedMesh(shapes[kind], material, some.length)
        some.forEach(([x, y, z, size, turn], i) => {
          M.compose(new THREE.Vector3(x, z, -y), Q.setFromAxisAngle(up, turn), new THREE.Vector3(size, size, size))
          mesh.setMatrixAt(i, M)
          mesh.setColorAt(i, colour.setScalar(0.82 + 0.36 * hash(x * 5, y * 5, 72)))
        })
        mesh.castShadow = mesh.receiveShadow = true
        mesh.computeBoundingSphere()
        return [mesh]
      })
    },
    dispose() {
      for (const g of Object.values(shapes)) g.dispose()
      material.dispose()
    },
  }
}
