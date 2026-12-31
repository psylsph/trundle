// Pictures painted at the start, and the way plants are drawn.
import * as THREE from 'three'
import { FLAT, SNOW, snowy } from './snow'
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

/** Shared by every plant: wind, soft normals, and a hand-over by distance. */
export const wind = { value: 0 }
/** 1 where the picture is drawn with four samples to a pixel, or else 0. */
export const SAMPLES = { value: 0 }
/** Cuts leaves out by how much of a pixel they cover, so that they do not
 * twinkle as they move. Smaller pictures of leaves are fainter: `lod` makes up
 * for that, or trees would thin out with distance. */
export const COVER = `
  uniform float samples;
  float lodOf(vec2 uv, vec2 size){
    vec2 dx = dFdx(uv) * size, dy = dFdy(uv) * size;
    return max(0., .5 * log2(max(max(dot(dx, dx), dot(dy, dy)), 1e-6)));
  }
  float cover(float a, vec2 uv, vec2 size, float cut){
    a *= 1. + lodOf(uv, size) * .25;
    return clamp((a - cut) / max(fwidth(a), .0001) + .5, 0., 1.);
  }`
/** The share of the sun that comes through leaves, however deep in shade. */
export const THROUGH = '.16'
/** How a plant goes with distance, `gone` running from 0 to 1. Never dot by dot:
 * what is behind would show through as specks. */
const GOING = {
  /** Branches, before the leaves that hide them. */
  thin: 'transformed.xz *= max(0., 1. - gone * 2.);',
  /** Down into the ground. */
  sink: 'transformed *= 1. - gone;',
  /** Leaf by leaf, four corners to each. */
  leaves: 'if (fract(float(gl_VertexID / 4) * .618034 + .01) < gone) transformed = vec3(0., -2., 0.);',
  /** Into the solid middle of a hedge. */
  tuck: `if (fract(float(gl_VertexID / 4) * .618034 + .01) < gone * 2. - 1.) transformed = vec3(0., .3, 0.);
        transformed.yz *= mix(vec2(1.), vec2(.7, .4), gone);`,
}
/** Leaves nearer the camera than this shrink away, metres; 0 for never. Behind the
 * bike it is among low branches, which would hide the rider. */
export const CLEARING = { value: 0 }
export function plant(
  material: THREE.MeshLambertMaterial,
  { sway, fade, going, pictured = false }: { sway: number; going: keyof typeof GOING; fade: { value: THREE.Vector2 }; /** A picture is there by half way, for it to fade out over. */ pictured?: boolean },
): THREE.MeshLambertMaterial {
  material.onBeforeCompile = (s) => {
    s.uniforms.uTime = wind
    s.uniforms.fade = fade
    s.uniforms.snow = SNOW
    s.uniforms.samples = SAMPLES
    s.uniforms.clearing = CLEARING
    s.vertexShader = s.vertexShader
      .replace('#include <common>', '#include <common>\nuniform float uTime, snow; uniform vec2 fade;')
      .replace(
        '#include <begin_vertex>',
        `#include <begin_vertex>
        vec3 root = vec3(0.);
        #ifdef USE_INSTANCING
          root = (modelMatrix * instanceMatrix * vec4(0., 0., 0., 1.)).xyz;
        #endif
        float far = distance(root.xz, cameraPosition.xz);
        float gone = clamp((far - fade.x) / (fade.y - fade.x)${pictured ? ' * 2. - 1.' : ''}, 0., 1.);
        ${GOING[going]}
        ${going === 'sink' ? '// Weighed down.\n        transformed.y *= 1. - .6 * snow;' : ''}
        float gust = sin(uTime * 1.3 + root.x * .13 + root.z * .09) * .6 + sin(uTime * 2.7 + root.x * .5 + position.x * 2.) * .4;
        transformed.xz += vec2(.8, .5) * gust * ${sway.toFixed(3)} * position.y;`,
      )
    s.fragmentShader = s.fragmentShader
      .replace('#include <common>', `#include <common>\nuniform float clearing;\n${COVER}`)
      .replace(
        '#include <alphatest_fragment>',
        `#ifdef USE_ALPHATEST
          ${going === 'sink' ? '' : 'if (clearing > 0.) diffuseColor.a *= smoothstep(clearing * .5, clearing, length(vViewPosition));'}
          diffuseColor.a = cover(diffuseColor.a, vMapUv, vec2(textureSize(map, 0)), alphaTest);
          if (diffuseColor.a < mix(.5, .1, samples)) discard;
        #endif`,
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
  material.alphaToCoverage = material.alphaTest > 0
  material.customProgramCacheKey = () => `plant${sway}${going}${pictured}`
  // Blades all count as facing up, but only the tips have any on them. Leaves
  // have it on the top of the plant, and here and there below.
  return snowy(material, going === 'sink' ? '.62 + .36 * smoothstep(.1, .6, vMapUv.y + (clump - .5) * .5)' : going === 'thin' ? `${FLAT} * .8` : 'smoothstep(-.1, .75, skyward + (clump - .5) * .9) * .92')
}

/** The solid middle of a hedge. Close by it is the dark behind the leaves; from
 * afar it is all there is, and has to look like them. `bare`: only seen from
 * afar, as there is nothing solid behind twigs. */
export function middle(material: THREE.MeshLambertMaterial, bare = false): THREE.MeshLambertMaterial {
  material.onBeforeCompile = (s) => {
    s.fragmentShader = s.fragmentShader.replace(
      '#include <lights_fragment_end>',
      `#include <lights_fragment_end>
      float leafy = smoothstep(12., 32., length(vViewPosition));
      #if NUM_DIR_LIGHTS > 0
        reflectedLight.directDiffuse += directionalLights[0].color * ${THROUGH} * mix(.5, 1.6, leafy) * vec3(.9, 1.05, .6) * BRDF_Lambert(diffuseColor.rgb);
      #endif
      reflectedLight.indirectDiffuse *= mix(1., 1.35, leafy);`,
    )
    if (bare)
      s.fragmentShader = s.fragmentShader.replace(
        '#include <map_fragment>',
        `#include <map_fragment>
        // Dot by dot, evenly spread, so that it comes without a line.
        float dots = fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(.06711056, .00583715))));
        if (smoothstep(16., 44., length(vViewPosition)) <= dots) discard;`,
      )
  }
  material.customProgramCacheKey = () => `middle${bare}`
  return material
}
