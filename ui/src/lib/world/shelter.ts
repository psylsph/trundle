// What keeps rain and snow off: the decks of railway bridges. Those nearest the
// rider are told to every shader that has to do with weather.
import * as THREE from 'three'

/** Floats for each: the middle, x and y; along it, x and y; half its length and
 * width; its underside and top. */
export const ROOF = 8
const MOST = 3
/** Further off than this, nobody sees what lies under it, metres. */
const FAR_M = 180

const ACROSS = Array.from({ length: MOST }, () => new THREE.Vector4())
/** Half its length (0 for none), half its width, underside and top. */
const SIZES = Array.from({ length: MOST }, () => new THREE.Vector4())
export const ROOFS = { roofAt: { value: ACROSS }, roofSize: { value: SIZES } }

/** GLSL: 1 for places under a roof, 0 for those outside, and between at its
 * edges. `slant`: how far along x and z it falls for each metre down. */
export const SHELTER = `
  uniform vec4 roofAt[${MOST}], roofSize[${MOST}];
  float sheltered(vec3 at, vec2 slant){
    float most = 0.;
    for (int i = 0; i < ${MOST}; i++) {
      vec4 on = roofAt[i], size = roofSize[i];
      if (size.x <= 0. || at.y > size.z + .1) continue;
      // Where it came past the top, on its way here.
      vec2 off = at.xz - slant * (size.w - at.y) - on.xy;
      vec2 in_ = size.xy - abs(vec2(dot(off, on.zw), dot(off, vec2(-on.w, on.z))));
      most = max(most, smoothstep(-.3, .5, min(in_.x, in_.y)));
    }
    return most;
  }`

/** Set the nearest of `roofs`, given where the scene puts a place. */
export function setRoofs(roofs: Iterable<Float32Array>, [e, n]: [number, number], spot: (e: number, n: number) => [number, number]) {
  const near = [...roofs]
    .map((r) => ({ r, d: Math.hypot(r[0] - e, r[1] - n) }))
    .filter(({ d }) => d < FAR_M)
    .sort((a, b) => a.d - b.d)
  for (let i = 0; i < MOST; i++) {
    const r = near[i]?.r
    if (r) {
      const [x, z] = spot(r[0], r[1])
      // North is -z.
      ACROSS[i].set(x, z, r[2], -r[3])
      SIZES[i].set(r[4], r[5], r[6], r[7])
    } else SIZES[i].set(0, 0, 0, 0)
  }
}
