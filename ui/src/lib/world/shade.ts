// Shadows near and far. Those round the rider are sharp and drawn every frame;
// those further off stay put, so they are drawn once and kept until the rider
// has moved on. Without them, distant houses look as if they float.
import * as THREE from 'three'

/** Set on the camera that draws the far shadows. */
export const isWide = (camera: THREE.Camera) => camera.userData.wide === true

/** Keep something that moves out of the far shadows, or its shadow would be left
 * behind when it goes. */
export function fleeting(mesh: THREE.Mesh) {
  let count = 0
  mesh.onBeforeShadow = (_, __, ___, sun) => {
    if (!isWide(sun)) return
    if (mesh instanceof THREE.InstancedMesh) [count, mesh.count] = [mesh.count, 0]
    else mesh.geometry.setDrawRange(0, 0)
  }
  mesh.onAfterShadow = (_, __, ___, sun) => {
    if (!isWide(sun)) return
    if (mesh instanceof THREE.InstancedMesh) mesh.count = count
    else mesh.geometry.setDrawRange(0, Infinity)
  }
}

/** The sky already lights everything (`all` in `sky.ts`), so what shiny things
 * reflect must not light them too: twice over, their colours are blown out. */
const LIGHTS_TOO = 'irradiance += getIBLIrradiance( geometryNormal );'
export const MIRROR_ONLY = THREE.ShaderChunk.lights_fragment_maps.replace(LIGHTS_TOO, '')
if (MIRROR_ONLY === THREE.ShaderChunk.lights_fragment_maps) throw new Error('Three.js has changed how it lights things')

const chunk = THREE.ShaderChunk as unknown as Record<string, string>
const START = '#if ( NUM_DIR_LIGHTS > 0 ) && defined( RE_Direct )'
const MIDDLE = '#if defined( RE_IndirectDiffuse )'
const shadow = (i: number) =>
  `getShadow( directionalShadowMap[ ${i} ], directionalLightShadows[ ${i} ].shadowMapSize, directionalLightShadows[ ${i} ].shadowIntensity, directionalLightShadows[ ${i} ].shadowBias, directionalLightShadows[ ${i} ].shadowRadius, vDirectionalShadowCoord[ ${i} ] )`

/** The shadows of clouds on the land. `drift`: how far they have blown, metres,
 * and how dark they are, 0 to 1. */
export const CLOUDS = `
  float underCloud(vec2 at, vec3 drift){
    vec2 p = (at + drift.xy) / 75.;
    p += 1.3 * sin(p.yx * .43 + vec2(1.7, 4.1));
    float bank = sin(p.x) * sin(p.y * .83) + .35 * sin(p.x * 2.3 + p.y * 1.9);
    return 1. - drift.z * smoothstep(.12, .6, bank); }`

/** Teach every material that the second sun is only the first one's far
 * shadows, and that the sky is brighter on the sun's side, so that walls in
 * the shade differ from each other. */
export function teachShadows() {
  const name = 'lights_fragment_begin'
  if (chunk[name].includes('farShade')) return
  if (!chunk[name].includes(START) || !chunk[name].includes(MIDDLE))
    throw new Error('Three.js has changed how it lights things')
  chunk.lights_pars_begin += `\n#if NUM_DIR_LIGHTS == 2\n${CLOUDS}\n#endif\n`
  chunk[name] = chunk[name]
    .replace(
      START,
      `#if defined( RE_Direct ) && defined( USE_SHADOWMAP ) && NUM_DIR_LIGHT_SHADOWS == 2
        getDirectionalLightInfo( directionalLights[ 0 ], directLight );
        if ( receiveShadow ) {
          vec2 off = abs( vDirectionalShadowCoord[ 0 ].xy - .5 );
          float farShade = smoothstep( .4, .49, max( off.x, off.y ) );
          float lit = farShade < 1. ? ${shadow(0)} : 1.;
          if ( farShade > 0. ) lit = mix( lit, ${shadow(1)}, farShade );
          directLight.color *= lit;
        }
        // The second sun has no light, so its colour carries the clouds.
        directLight.color *= underCloud( ( ( vec4( geometryPosition, 1. ) - viewMatrix[ 3 ] ) * viewMatrix ).xz, directionalLights[ 1 ].color );
        RE_Direct( directLight, geometryPosition, geometryNormal, geometryViewDir, geometryClearcoatNormal, material, reflectedLight );
      #elif ( NUM_DIR_LIGHTS > 0 ) && defined( RE_Direct )`,
    )
    .replace(
      '#if NUM_LIGHT_PROBE_GRIDS > 0',
      `#if NUM_DIR_LIGHTS > 0
        irradiance *= 1. + ${SUNWARD} * dot( geometryNormal, directionalLights[ 0 ].direction );
      #endif
      #if NUM_LIGHT_PROBE_GRIDS > 0`,
    )
}
/** How much brighter the sky is towards the sun, and darker away from it. */
export const SUNWARD = '.35'
