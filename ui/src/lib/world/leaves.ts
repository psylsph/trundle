// A few leaves blowing about where there are trees.
import * as THREE from 'three'
import { wind } from './draw'
import type { Look } from './season'
import { LIT } from './sky'

export const MOST = 180
/** And in summer. */
const USUAL = 60
/** They drift about in a box this big round the rider, metres. */
const BOX = [26, 9, 26]

export function createLeaves({ falling, leaves: { oak } }: Look) {
  const shade = (green: number[], gold: number[]) =>
    `vec3(${green.map((v, i) => (v + (gold[i] - v) * oak.turned).toFixed(3)).join(', ')})`
  const g = new THREE.InstancedBufferGeometry()
  const corners = [0, -1, 0, 0.62, 0, 0, 0, 1, 0, -0.62, 0, 0]
  g.setAttribute('position', new THREE.Float32BufferAttribute(corners, 3))
  g.setIndex([0, 1, 2, 0, 2, 3])
  const luck = Float32Array.from({ length: MOST * 4 }, () => Math.random())
  g.setAttribute('luck', new THREE.InstancedBufferAttribute(luck, 4))
  const material = new THREE.ShaderMaterial({
    side: THREE.DoubleSide,
    uniforms: { ...LIT, uTime: wind },
    vertexShader: `
      attribute vec4 luck; uniform float uTime; varying vec3 vCol; varying float vUp;
      void main(){
        vec3 box = vec3(${BOX.map((v) => v.toFixed(1)).join(', ')});
        float t = uTime * (.7 + luck.w * .6);
        vec3 p = luck.xyz * box + vec3(1.1, -.55, .7) * t;
        p.xz += vec2(sin(t * 1.7 + luck.w * 40.), cos(t * 1.3 + luck.x * 40.)) * .5;
        p = mod(p - cameraPosition, box) - box * .5 + cameraPosition + vec3(0., 2.4, 0.);
        float a = t * 2.6 + luck.x * 6.28, b = t * 1.9 + luck.y * 6.28;
        vec3 q = position * (.028 + .02 * luck.z);
        q.yz = mat2(cos(a), sin(a), -sin(a), cos(a)) * q.yz;
        q.xz = mat2(cos(b), sin(b), -sin(b), cos(b)) * q.xz;
        vUp = .5 + .5 * abs(cos(a));
        vCol = mix(${shade([0.14, 0.17, 0.04], [0.36, 0.13, 0.03])}, ${shade([0.32, 0.2, 0.05], [0.5, 0.32, 0.05])}, luck.w);
        gl_Position = projectionMatrix * viewMatrix * vec4(p + q, 1.);
      }`,
    fragmentShader: `
      uniform vec3 sunCol, skyCol; varying vec3 vCol; varying float vUp;
      void main(){
        gl_FragColor = vec4(vCol * (sunCol * vUp * .7 + skyCol) / 3.14159, 1.);
        #include <tonemapping_fragment>
        #include <colorspace_fragment>
      }`,
  })
  const mesh = new THREE.Mesh(g, material)
  mesh.frustumCulled = false
  return {
    mesh,
    /** How many trees are close by. */
    near(trees: number) {
      g.instanceCount = Math.min(MOST, Math.round(Math.min(USUAL, trees * 0.7) * falling))
      mesh.visible = g.instanceCount > 0
    },
    dispose() {
      g.dispose()
      material.dispose()
    },
  }
}
