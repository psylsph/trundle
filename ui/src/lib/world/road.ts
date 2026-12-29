// Tarmac: the painted road with a real one's grain and cracks laid over it.
// Pictures from Poly Haven's "Asphalt 02" (CC0).
import * as THREE from 'three'
import colourUrl from './asphalt.jpg'
import reliefUrl from './asphalt-normal.jpg'

/** How bright the picture is on average, so that it changes grain and not tone. */
const MEAN = 0.128

export function tarmac(map: THREE.Texture): THREE.MeshStandardMaterial {
  const load = (url: string) => {
    const t = new THREE.TextureLoader().load(url)
    t.wrapS = t.wrapT = THREE.RepeatWrapping
    t.anisotropy = 16
    // The road's own picture is 12 m long, and these about 6.
    t.repeat.set(1, 2)
    return t
  }
  const grain = load(colourUrl)
  grain.colorSpace = THREE.SRGBColorSpace
  const m = new THREE.MeshStandardMaterial({
    map,
    normalMap: load(reliefUrl),
    normalScale: new THREE.Vector2(1.1, 1.1),
    roughness: 0.82,
    side: THREE.DoubleSide,
    alphaTest: 0.5,
    polygonOffset: true,
    polygonOffsetFactor: -2,
    polygonOffsetUnits: -2,
  })
  m.onBeforeCompile = (s) => {
    s.uniforms.grain = { value: grain }
    s.fragmentShader = s.fragmentShader
      .replace('#include <common>', '#include <common>\nuniform sampler2D grain;')
      .replace(
        '#include <map_fragment>',
        `#include <map_fragment>
        diffuseColor.rgb *= mix(1., texture2D(grain, vMapUv * vec2(1., 2.)).r / ${MEAN}, .75);`,
      )
  }
  m.customProgramCacheKey = () => 'tarmac'
  return m
}
