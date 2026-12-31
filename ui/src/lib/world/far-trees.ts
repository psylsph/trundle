// Trees too far off to build: pictures that turn to face the rider.
import * as THREE from 'three'
import { COVER, SAMPLES, THROUGH } from './draw'
import { NEAR } from './materials'
import type { createPlants } from './plants'
import { CLOUDS, isWide, SUNWARD } from './shade'
import { type Look, shadeOf } from './season'
import { LIT } from './sky'
import { SNOW, WHITE } from './snow'
import { TREE } from './square'
import { hash } from './util'

/** `beyond`: past the last square, rather than behind the whole trees. */
export function treeMaterial(plants: ReturnType<typeof createPlants>, look: Look, beyond: boolean) {
  // What `shadeOf` does, either side of the middle.
  const own = shadeOf(1.16, look.differ).map((v) => (v / 1.16 - 1).toFixed(4))
  return new THREE.ShaderMaterial({
    side: THREE.DoubleSide,
    alphaToCoverage: true,
    uniforms: { ...LIT, snow: SNOW, samples: SAMPLES, shots: { value: plants.shots }, fade: plants.FADE, near: NEAR, bare: { value: plants.bare.map(Number) } },
    vertexShader: `
      attribute vec4 at; attribute vec3 look; uniform vec3 near; uniform vec2 fade; varying vec2 vUv, vAt; varying vec3 vRight, vToward; varying float vDepth, vTint; varying vec2 vRoot; flat varying vec2 vCell;
      void main(){
        vec3 root = (modelMatrix * vec4(at.xyz, 1.)).xyz; vRoot = root.xz;
        vec3 to = cameraPosition - root; to.y = 0.; vToward = normalize(to);
        vRight = vec3(vToward.z, 0., -vToward.x);
        // It starts inside the crown of the whole tree, and is all there before
        // that loses its leaves.
        float t = ${beyond ? '1.' : '(length(to) - fade.x) / (fade.y - fade.x)'};
        float size = at.w * mix(.75, 1., clamp(t * 2., 0., 1.));
        vec3 p = root + vRight * position.x * size + vec3(0., position.y * size - .4, 0.);
        if (t <= 0.) p.y -= 1e5;
        vAt = vec2(position.x, position.y - 1.);
        vUv = vec2((look.x + position.x * .5 + .5) / ${plants.kinds.length}., (look.y + position.y * .5) / 2.);
        vCell = look.xy; vTint = look.z;
        ${beyond ? 'if (distance(root.xz, near.xy) < near.z - 90.) p.y -= 1e5;' : ''}
        vec4 mv = viewMatrix * vec4(p, 1.); vDepth = -mv.z; gl_Position = projectionMatrix * mv;
      }`,
    fragmentShader: `
      uniform sampler2D shots; uniform vec3 sunDir, sunCol, skyCol, soilCol, fogCol; uniform float haze, snow; uniform vec3 drift; varying vec2 vRoot; uniform float bare[${plants.kinds.length}];
      ${CLOUDS}
      ${COVER}
      flat varying vec2 vCell; varying vec2 vUv, vAt; varying vec3 vRight, vToward; varying float vDepth, vTint;
      void main(){
        // Within its own picture: smaller copies run into the ones beside it.
        vec2 size = vec2(textureSize(shots, 0)), cells = vec2(${plants.kinds.length}., 2.);
        vec2 rim = min(vec2(.5), .5 * exp2(ceil(lodOf(vUv, size))) * cells / size);
        vec2 own = (vCell + clamp(vUv * cells - vCell, rim, 1. - rim)) / cells;
        vec4 t = textureGrad(shots, own, dFdx(vUv), dFdy(vUv));
        float a = bare[int(vCell.x + .5)] > .5 ? smoothstep(.04, .62, t.a) : cover(t.a, vUv, size, .42);
        if (a < mix(.5, .1, samples)) discard;
        vec3 albedo = t.rgb / max(t.a, .001) * vTint * (1. + (vTint - 1.) / .16 * vec3(${own.join(', ')}));
        vec3 n = normalize(vRight * vAt.x + vec3(0., vAt.y * .9 + .3, 0.) + vToward * sqrt(max(.05, 1. - dot(vAt, vAt))));
        // Lumps of it, the brighter leaves being those on top.
        albedo = mix(albedo, ${WHITE}, snow * .85 * smoothstep(-.1, .75, n.y + (t.g / max(t.a, .001) - .12) * 3.));
        vec3 light = sunCol * underCloud(vRoot, drift) * (max(dot(n, sunDir), 0.) + ${THROUGH}) + mix(soilCol, skyCol, n.y * .5 + .5) * (1. + ${SUNWARD} * dot(n, sunDir));
        vec3 c = albedo * light / 3.14159265;
        float f = haze * vDepth; c = mix(c, fogCol, 1. - exp(-f * f));
        gl_FragColor = vec4(c, a);
        #include <tonemapping_fragment>
        #include <colorspace_fragment>
      }`,
  })
}

/** The same pictures turned to face the sun, to cast the far shadows. The near
 * ones are drawn every frame, and come from whole trees. */
export function treeShade(plants: ReturnType<typeof createPlants>) {
  return new THREE.ShaderMaterial({
    side: THREE.DoubleSide,
    uniforms: { sunDir: LIT.sunDir, shots: { value: plants.shots } },
    vertexShader: `
      attribute vec4 at; attribute vec3 look; uniform vec3 sunDir; varying vec2 vUv;
      void main(){
        vec3 root = (modelMatrix * vec4(at.xyz, 1.)).xyz;
        vec2 to = normalize(sunDir.xz);
        vec3 p = root + vec3(to.y, 0., -to.x) * position.x * at.w + vec3(0., position.y * at.w - .4, 0.);
        vUv = vec2((look.x + position.x * .5 + .5) / ${plants.kinds.length}., (look.y + position.y * .5) / 2.);
        gl_Position = projectionMatrix * viewMatrix * vec4(p, 1.);
      }`,
    fragmentShader: `
      uniform sampler2D shots; varying vec2 vUv;
      void main(){ if (texture2D(shots, vUv).a < .42) discard; gl_FragColor = vec4(1.); }`,
  })
}

/** `trees` as in `square.ts`, round a middle at `ox`, `oy` in the world. */
export function farTrees(
  trees: Float32Array,
  [ox, oy]: number[],
  plants: ReturnType<typeof createPlants>,
  material: THREE.Material,
  shade?: THREE.ShaderMaterial,
): THREE.Mesh | null {
  const count = trees.length / TREE
  if (!count) return null
  const g = new THREE.InstancedBufferGeometry()
  const corners = [-1, 0, 0, 1, 0, 0, 1, 2, 0, -1, 2, 0]
  g.setAttribute('position', new THREE.Float32BufferAttribute(corners, 3))
  g.setIndex([0, 1, 2, 0, 2, 3])
  const at = new Float32Array(count * 4)
  const look = new Float32Array(count * 3)
  const box = new THREE.Box3()
  for (let i = 0; i < count; i++) {
    const [x, y, z, scale, , kind] = trees.subarray(i * TREE, (i + 1) * TREE)
    at.set([x, z, -y, plants.kinds[kind].half * scale], i * 4)
    const [wx, wy] = [x + ox, y + oy]
    look.set([kind, hash(wx, wy, 31) < 0.5 ? 0 : 1, 0.84 + 0.32 * hash(wx, wy, 32)], i * 3)
    box.expandByPoint(new THREE.Vector3(x, z, -y))
  }
  g.setAttribute('at', new THREE.InstancedBufferAttribute(at, 4))
  g.setAttribute('look', new THREE.InstancedBufferAttribute(look, 3))
  g.instanceCount = count
  g.boundingSphere = box.expandByScalar(25).getBoundingSphere(new THREE.Sphere())
  const mesh = new THREE.Mesh(g, material)
  if (shade) {
    mesh.castShadow = true
    mesh.customDepthMaterial = shade
    mesh.onBeforeShadow = (_, __, ___, sun) => {
      if (!isWide(sun)) g.instanceCount = 0
    }
    mesh.onAfterShadow = () => (g.instanceCount = count)
  }
  return mesh
}
