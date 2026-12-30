// Pictures painted at the start, and the way plants are drawn.
import * as THREE from 'three'
import type { Mesh } from './util'

export type Pen = CanvasRenderingContext2D

export function canvas(w: number, h = w): [HTMLCanvasElement, Pen] {
  const c = document.createElement('canvas')
  c.width = w
  c.height = h
  const g = c.getContext('2d', { willReadFrequently: true })
  if (!g) throw new Error('no canvas to draw on')
  return [c, g]
}

export function geometry(m: Mesh): THREE.BufferGeometry {
  const g = new THREE.BufferGeometry()
  g.setAttribute('position', new THREE.BufferAttribute(m.position, 3))
  g.setAttribute('normal', new THREE.BufferAttribute(m.normal, 3))
  g.setAttribute('uv', new THREE.BufferAttribute(m.uv, 2))
  g.setAttribute('color', new THREE.BufferAttribute(m.color, 3))
  g.setIndex(new THREE.BufferAttribute(m.index, 1))
  return g
}

/** A colour texture with alpha whose clear parts do not show as dark fringes. */
export function cutout(c: HTMLCanvasElement, g: Pen, colour: number[]): THREE.Texture {
  const img = g.getImageData(0, 0, c.width, c.height)
  const [r, gr, b] = colour
  for (let i = 0; i < img.data.length; i += 4)
    if (img.data[i + 3] < 8) [img.data[i], img.data[i + 1], img.data[i + 2]] = [r, gr, b]
  const t = new THREE.DataTexture(new Uint8Array(img.data.buffer), c.width, c.height)
  t.flipY = true
  t.colorSpace = THREE.SRGBColorSpace
  t.generateMipmaps = true
  t.minFilter = THREE.LinearMipmapLinearFilter
  t.magFilter = THREE.LinearFilter
  t.anisotropy = 8
  t.needsUpdate = true
  return t
}
export function picture(c: HTMLCanvasElement, { repeat = false, srgb = true } = {}): THREE.Texture {
  const t = new THREE.CanvasTexture(c)
  if (srgb) t.colorSpace = THREE.SRGBColorSpace
  if (repeat) t.wrapS = t.wrapT = THREE.RepeatWrapping
  t.anisotropy = 16
  return t
}

/** Shared by every plant: wind, soft normals, and a dithered hand-over by distance. */
export const wind = { value: 0 }
/** The share of the sun that comes through leaves, however deep in shade. */
export const THROUGH = '.16'
export function plant(
  material: THREE.MeshLambertMaterial,
  { sway, fade }: { sway: number; fade: { value: THREE.Vector2 } },
): THREE.MeshLambertMaterial {
  material.onBeforeCompile = (s) => {
    s.uniforms.uTime = wind
    s.uniforms.fade = fade
    s.vertexShader = s.vertexShader
      .replace('#include <common>', '#include <common>\nuniform float uTime; varying float vFar;')
      .replace(
        '#include <begin_vertex>',
        `#include <begin_vertex>
        vec3 root = vec3(0.);
        #ifdef USE_INSTANCING
          root = (modelMatrix * instanceMatrix * vec4(0., 0., 0., 1.)).xyz;
        #endif
        vFar = distance(root.xz, cameraPosition.xz);
        float gust = sin(uTime * 1.3 + root.x * .13 + root.z * .09) * .6 + sin(uTime * 2.7 + root.x * .5 + position.x * 2.) * .4;
        transformed.xz += vec2(.8, .5) * gust * ${sway.toFixed(3)} * position.y;`,
      )
    s.fragmentShader = s.fragmentShader
      .replace('#include <common>', '#include <common>\nvarying float vFar; uniform vec2 fade;')
      .replace(
        '#include <clipping_planes_fragment>',
        `#include <clipping_planes_fragment>
        { float d = fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(.06711056, .00583715))));
          if (d < (vFar - fade.x) / (fade.y - fade.x)) discard; }`,
      )
      // Lit by where the leaf sits on the plant, not by which way it faces.
      .replace('#include <normal_fragment_begin>', 'float faceDirection = 1.; vec3 normal = normalize(vNormal); vec3 nonPerturbedNormal = normal;')
    if (material.side === THREE.DoubleSide)
      s.fragmentShader = s.fragmentShader.replace(
        '#include <lights_fragment_end>',
        `#include <lights_fragment_end>
        #if NUM_DIR_LIGHTS > 0
          reflectedLight.directDiffuse += directionalLights[0].color * ${THROUGH} * vec3(.9, 1.05, .6) * BRDF_Lambert(diffuseColor.rgb);
        #endif`,
      )
  }
  material.customProgramCacheKey = () => `plant${sway}`
  return material
}
