// Falling rain and snow, in a box that goes with the rider, though each drop or
// flake falls where it is, so that riding faster drives it into the face.
import * as THREE from 'three'
import { wind } from './draw'
import { ROOFS, SHELTER } from './shelter'
import { LIT } from './sky'

/** Metres; its middle is a little ahead of the eye. */
const BOX = [26, 13, 26]

const KINDS = {
  rain: {
    fall: [1.3, -8.6, 0.9],
    /** Seconds it smears over, as it does to the eye. */
    smear: 0.024,
    /** Half its width, metres, and never less than this share of its distance:
     * thinner cannot be drawn. */
    wide: 0.0016,
    least: 0.00055,
    /** How far it is blown about on the way down, metres. */
    sway: 0,
    strong: 0.5,
  },
  snow: { fall: [0.9, -1.25, 0.6], smear: 0.004, wide: 0.0095, least: 0.0011, sway: 0.35, strong: 0.95 },
}

export function createFalling(kind: keyof typeof KINDS) {
  const { fall, smear, wide, least, sway, strong } = KINDS[kind]
  const g = new THREE.InstancedBufferGeometry()
  // Along the streak, and across it.
  g.setAttribute('position', new THREE.Float32BufferAttribute([0, -1, 0, 0, 1, 0, 1, 1, 0, 1, -1, 0], 3))
  g.setIndex([0, 1, 2, 0, 2, 3])
  g.instanceCount = 0
  const material = new THREE.ShaderMaterial({
    transparent: true,
    depthWrite: false,
    side: THREE.DoubleSide,
    uniforms: {
      uTime: wind,
      fogCol: LIT.fogCol,
      sunCol: LIT.sunCol,
      ...ROOFS,
      going: { value: new THREE.Vector3() },
      ahead: { value: new THREE.Vector3() },
    },
    vertexShader: `
      attribute vec4 luck; uniform float uTime; uniform vec3 going, ahead; varying float vFaint, vAcross, vAlong;
      ${SHELTER}
      void main(){
        vec3 box = vec3(${BOX.map((v) => v.toFixed(1)).join(', ')});
        vec3 fall = vec3(${fall.map((v) => v.toFixed(2)).join(', ')}) * (.85 + .3 * luck.w);
        vec3 middle = cameraPosition + ahead * 9. + vec3(0., 2.5, 0.);
        // Worked out apart, or a long ride would lose the fine detail.
        vec3 p = mod(luck.xyz * box + mod(fall * uTime, box) - middle, box) - box * .5 + middle;
        p.xz += vec2(sin(uTime * 1.3 + luck.w * 40.), cos(uTime * 1.1 + luck.x * 40.)) * ${sway.toFixed(2)};
        vec3 smear = (fall - going) * ${smear.toFixed(4)};
        vec3 sight = p - cameraPosition;
        float far = length(sight);
        // As thin as a drop, but never thinner than can be drawn.
        float wide = max(${wide.toFixed(4)}, far * ${least.toFixed(5)}) * (.7 + .6 * luck.w);
        vec3 side = normalize(cross(smear, sight) + 1e-5) * wide;
        vFaint = smoothstep(.5, 1.6, far) * (1. - smoothstep(12., 21., far)) * (.55 + .45 * luck.w) * (${wide.toFixed(4)} / wide * .5 + .5);
        vFaint *= 1. - sheltered(p, fall.xz / fall.y * -1.);
        vAlong = position.x * 2. - 1.;
        // A flake is as long as it is wide, even when still.
        smear += normalize(smear) * ${kind === 'snow' ? 'wide * 2.' : '0.'};
        vAcross = position.y;
        gl_Position = projectionMatrix * viewMatrix * vec4(p + smear * position.x + side * position.y, 1.);
      }`,
    fragmentShader: `
      uniform vec3 fogCol, sunCol; varying float vFaint, vAcross, vAlong;
      void main(){
        // Never less than nothing: at the very edge this runs past 1.
        gl_FragColor = vec4(fogCol * 1.25 + sunCol * .05, max(0., vFaint * (1. - vAcross * vAcross${kind === 'snow' ? ' - vAlong * vAlong' : ''})) * ${strong.toFixed(2)});
        #include <tonemapping_fragment>
        #include <colorspace_fragment>
      }`,
  })
  const mesh = new THREE.Mesh(g, material)
  mesh.frustumCulled = false
  mesh.visible = false
  // After the sky, which is itself drawn last.
  mesh.renderOrder = 11
  let most = 0
  const last = new THREE.Vector3()
  const { going, ahead } = material.uniforms as Record<string, { value: THREE.Vector3 }>
  return {
    mesh,
    /** `share` of `drops` of them; made all at once, or they would jump about as it
     * comes on to rain. */
    set(share: number, drops: number) {
      const count = Math.round(share * drops)
      mesh.visible = count > 0
      if (count > 0 && drops > most) {
        most = drops
        const luck = Float32Array.from({ length: drops * 4 }, () => Math.random())
        g.setAttribute('luck', new THREE.InstancedBufferAttribute(luck, 4))
      }
      g.instanceCount = count
    },
    /** `eye`: where it is seen from now, `dt` seconds after the last time. */
    follow(eye: THREE.Vector3, way: THREE.Vector3, dt: number) {
      ahead.value.copy(way)
      if (dt > 0) {
        const v = last.clone().sub(eye).multiplyScalar(-1 / dt)
        // Not when the view has jumped.
        if (v.length() < 40) going.value.lerp(v, Math.min(1, dt * 6))
      }
      last.copy(eye)
    },
    dispose() {
      g.dispose()
      material.dispose()
    },
  }
}
