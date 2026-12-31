// Snow lying on whatever faces the sky, the same way on everything.
import type * as THREE from 'three'
import { ROOFS, SHELTER } from './shelter'

/** How much of it there is, 0 to 1. */
export const SNOW = { value: 0 }

/** Its colour, linear. */
export const WHITE = 'vec3(.74, .78, .84)'

const LYING = `
  ${SHELTER}
  uniform float snow;
  float grit(vec2 p){ p = fract(p * vec2(.1031, .1130)); p += dot(p, p.yx + 33.33); return fract((p.x + p.y) * p.x); }
  float drifted(vec2 p){ vec2 i = floor(p), f = fract(p); f = f * f * (3. - 2. * f); return mix(mix(grit(i), grit(i + vec2(1., 0.)), f.x), mix(grit(i + vec2(0., 1.)), grit(i + 1.), f.x), f.y); }`

/** What flat things have on them; `skyward` is 1 for those that face straight up,
 * and `clump` runs from 0 to 1 over a metre or so. */
export const FLAT = 'smoothstep(.25, .6, skyward + (clump - .5) * .3)'

/** Let snow lie on something. `much`: GLSL for how much of it there is at a
 * point, 0 to 1, which may use the names in `FLAT`. */
export function snowy<M extends THREE.Material>(material: M, much = FLAT): M {
  const [before, key] = [material.onBeforeCompile, material.customProgramCacheKey]
  material.onBeforeCompile = (s, renderer) => {
    before.call(material, s, renderer)
    Object.assign(s.uniforms, ROOFS, { snow: SNOW })
    const light = /#include <lights_(physical|lambert)_fragment>/
    if (!light.test(s.fragmentShader)) throw new Error('nowhere for the snow to lie')
    s.fragmentShader = s.fragmentShader.replace('#include <common>', `#include <common>\n${LYING}`).replace(
      light,
      (then) => `
      float lie = 0.;
      if (snow > 0.) {
        // With height in it too, or it would hang down walls in stripes.
        vec3 place = ((vec4(-vViewPosition, 1.) - viewMatrix[3]) * viewMatrix).xyz;
        vec2 spot = place.xz + place.y * vec2(.8, 1.3);
        float skyward = (vec4(normal, 0.) * viewMatrix).y;
        float clump = drifted(spot * 1.3) * .6 + drifted(spot * 5.7) * .4;
        lie = clamp(snow * (${much}), 0., 1.) * (1. - sheltered(place, vec2(0.)));
        diffuseColor.rgb = mix(diffuseColor.rgb, ${WHITE} * (.94 + .12 * clump), lie);
      }
      ${then}`,
    )
  }
  // Told apart from the same thing with none.
  material.customProgramCacheKey = () => `${key.call(material)} snow ${much}`
  return material
}
