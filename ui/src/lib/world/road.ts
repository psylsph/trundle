// Tarmac: the painted road with a real one's grain and cracks laid over it.
// Pictures from Poly Haven's "Asphalt 02" (CC0).
import * as THREE from 'three'
import colourUrl from './asphalt.jpg'
import reliefUrl from './asphalt-normal.jpg'
import { wind } from './draw'
import { MIRROR, REFLECTED } from './mirror'
import { MIRROR_ONLY } from './shade'
import { snowy } from './snow'
import { PUDDLES, RAIN, WET } from './weather'

/** How bright the picture is on average, so that it changes grain and not tone. */
const MEAN = 0.128

/** Water lying on it, and the rings of drops falling in, near enough to see. */
const WATER = `
  uniform float wet, raining, puddles, uTime; varying vec3 vLies;
  ${REFLECTED}
  float speck(vec2 p){ p = fract(p * vec2(.1031, .1130)); p += dot(p, p.yx + 33.33); return fract((p.x + p.y) * p.x); }
  float lump(vec2 p){ vec2 i = floor(p), f = fract(p); f = f * f * (3. - 2. * f); return mix(mix(speck(i), speck(i + vec2(1., 0.)), f.x), mix(speck(i + vec2(0., 1.)), speck(i + 1.), f.x), f.y); }
  vec2 rings(vec2 p){
    vec2 cell = floor(p);
    float t = uTime * 1.7 + speck(cell) * 9., turn = floor(t), age = fract(t);
    vec2 off = p - cell - .5 - (vec2(speck(cell + turn * 7.), speck(cell.yx + turn * 3.)) - .5) * .5;
    float d = length(off), ring = (d - age * .26) * 42.;
    return off / max(d, .001) * sin(ring) * exp(-ring * ring * .12) * (1. - age);
  }`

/** 0 in the middle of the road and 1 at its edges; and 1 where wheels run, half
 * way out on each side. */
const ACROSS = '(abs(vMapUv.x - .5) * 2.)'
const RUT = `(1. - smoothstep(.1, .3, abs(${ACROSS} - .5) + (clump - .5) * .16))`
/** How snow lies on a road that wheels keep open. */
export const SNOWED = {
  /** Salted: only slush at the sides, and a little down the middle. */
  busy: `max(smoothstep(.74, .97, ${ACROSS} + (clump - .5) * .3), .3 * (1. - ${RUT}) * smoothstep(.35, .7, clump))`,
  quiet: `(1. - ${RUT} * .92) * (.72 + .28 * smoothstep(.2, .6, clump))`,
  /** Where they cross, every way at once. */
  corner: '.3 + .5 * smoothstep(.3, .7, clump)',
}

export function tarmac(map: THREE.Texture, lying: string): THREE.MeshStandardMaterial {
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
    Object.assign(s.uniforms, MIRROR)
    s.uniforms.wet = WET
    s.uniforms.raining = RAIN
    s.uniforms.puddles = PUDDLES
    s.uniforms.uTime = wind
    s.vertexShader = s.vertexShader
      .replace('#include <common>', '#include <common>\nvarying vec3 vLies;')
      .replace('#include <begin_vertex>', '#include <begin_vertex>\nvLies = (modelMatrix * vec4(position, 1.)).xyz;')
    s.fragmentShader = s.fragmentShader
      .replace('#include <common>', `#include <common>\nuniform sampler2D grain;\n${WATER}`)
      .replace(
        '#include <map_fragment>',
        `#include <map_fragment>
        diffuseColor.rgb *= mix(1., texture2D(grain, vMapUv * vec2(1., 2.)).r / ${MEAN}, .75);
        float pool = 0., damp = wet;
        vec2 lying = vLies.xz;
        if (wet > 0.) {
          // Under a bridge it is wet only from wheels.
          float dry = sheltered(vLies, vec2(0.));
          damp *= 1. - .75 * dry;
          float lies = lump(lying * .23) * .62 + lump(lying * .9 + 7.) * .28 + lump(lying * 3.1) * .1;
          // They dry up from the edges in.
          float edge = mix(.8, .61, puddles);
          pool = smoothstep(0., .2, puddles) * smoothstep(edge, edge + .11, lies) * (1. - dry);
          diffuseColor.rgb *= mix(1., mix(.5, .34, pool), damp);
        }`,
      )
      .replace('#include <roughnessmap_fragment>', 'float roughnessFactor = mix(roughness, mix(.42, .07, pool), damp);')
      .replace(
        '#include <normal_fragment_maps>',
        `#include <normal_fragment_maps>
        if (wet > 0.) {
          normal = normalize(mix(normal, nonPerturbedNormal, mix(.45, .97, pool) * damp));
          float close = raining * pool * (1. - smoothstep(3., 11., length(vViewPosition)));
          if (close > 0.) {
            vec2 r = (rings(lying * 3.2) + rings(lying * 4.7 + 3.3)) * .16 * close;
            normal = normalize(normal + (viewMatrix * vec4(r.x, 0., r.y, 0.)).xyz);
          }
        }`,
      )
      .replace(
        '#include <lights_fragment_maps>',
        `${MIRROR_ONLY}
        if (mirrorOn * pool > .01) {
          vec3 toward = normalize((vec4(reflect(-geometryViewDir, normalize(mix(normal, nonPerturbedNormal, .6))), 0.) * viewMatrix).xyz);
          vec4 seen = reflected(vec3(toward.x, max(toward.y, .01), toward.z));
          radiance = mix(radiance, seen.rgb, seen.a * pool);
        }`,
      )
  }
  m.customProgramCacheKey = () => 'tarmac'
  return snowy(m, lying)
}
