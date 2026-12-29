// The sky, and the light it gives everything.
import * as THREE from 'three'
import { wind } from './draw'

/** A summer afternoon, the sun in the south-west. Colours are linear. */
const LIGHT = {
  azimuth: 235,
  elevation: 34,
  sun: new THREE.Color(1, 0.9, 0.74),
  power: 4.2,
  zenith: new THREE.Color(0.1, 0.27, 0.68),
  rim: new THREE.Color(0.66, 0.76, 0.86),
  sky: new THREE.Color(0.76, 0.82, 0.96),
  soil: new THREE.Color(0.36, 0.32, 0.2),
  ambient: 2.5,
  haze: 0.00016,
}

const [a, e] = [LIGHT.azimuth, LIGHT.elevation].map(THREE.MathUtils.degToRad)
export const SUN_DIR = new THREE.Vector3(
  Math.sin(a) * Math.cos(e),
  Math.sin(e),
  -Math.cos(a) * Math.cos(e),
)

/** For things that light themselves: the trees drawn as pictures. */
export const LIT = {
  sunDir: { value: SUN_DIR },
  sunCol: { value: LIGHT.sun.clone().multiplyScalar(LIGHT.power) },
  skyCol: { value: LIGHT.sky.clone().multiplyScalar(LIGHT.ambient) },
  soilCol: { value: LIGHT.soil.clone().multiplyScalar(LIGHT.ambient) },
  fogCol: { value: LIGHT.rim },
  haze: { value: LIGHT.haze },
}

function dome(): THREE.Mesh {
  const mesh = new THREE.Mesh(
    new THREE.SphereGeometry(9000, 48, 32),
    new THREE.ShaderMaterial({
      transparent: true,
      side: THREE.BackSide,
      depthWrite: false,
      uniforms: {
          sunDir: { value: SUN_DIR },
          zenith: { value: LIGHT.zenith },
          rim: { value: LIGHT.rim },
          sunCol: { value: LIGHT.sun },
          uTime: wind,
        },
      vertexShader: 'varying vec3 vDir; void main(){ vDir = position; gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.); }',
      fragmentShader: `
        varying vec3 vDir; uniform vec3 sunDir, zenith, rim, sunCol; uniform float uTime;
        float h(vec2 p){ return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.5453); }
        float n(vec2 p){ vec2 i = floor(p), f = fract(p); f = f*f*(3.-2.*f); return mix(mix(h(i), h(i+vec2(1,0)), f.x), mix(h(i+vec2(0,1)), h(i+vec2(1,1)), f.x), f.y); }
        float fbm(vec2 p){ float a = .5, s = 0.; for (int i = 0; i < 4; i++){ s += a * n(p); p = p * 2.03 + 17.; a *= .5; } return s; }
        void main(){
          vec3 d = normalize(vDir);
          float up = max(d.y, 0.);
          vec3 c = mix(rim, zenith, pow(smoothstep(0., .75, up), .55));
          float s = max(dot(d, sunDir), 0.);
          c += sunCol * (pow(s, 8.) * .16 + pow(s, 90.) * .5 + smoothstep(.99965, .9998, s) * 14.);
          if (d.y > .015) {
            vec2 p = d.xz / (d.y + .09) * 1.15 + uTime * .0025;
            float body = fbm(p), cover = smoothstep(.47, .74, body);
            // Thicker towards the sun means darker: a cheap way to give clouds a lit side.
            float lit = clamp(.62 + (body - fbm(p + normalize(sunDir.xz + 1e-4) * .17)) * 3.2, 0., 1.);
            vec3 cloud = mix(mix(zenith, rim, .55) * .8, vec3(1.02) * mix(sunCol, vec3(1.), .55) * 1.15, lit);
            c = mix(c, cloud, cover * smoothstep(.015, .16, d.y) * .92);
          }
          gl_FragColor = vec4(c, 1.);
          #include <tonemapping_fragment>
          #include <colorspace_fragment>
        }`,
    }),
  )
  // Last, so that only the sky that shows is worked out.
  mesh.renderOrder = 10
  mesh.frustumCulled = false
  return mesh
}

const UP = new THREE.Vector3(0, 1, 0)
const right = new THREE.Vector3().crossVectors(UP, SUN_DIR).normalize()
const top = new THREE.Vector3().crossVectors(SUN_DIR, right)

export function createSky(scene: THREE.Scene) {
  const sun = new THREE.DirectionalLight(LIGHT.sun, LIGHT.power)
  sun.castShadow = true
  sun.shadow.bias = -0.0004
  sun.shadow.normalBias = 0.06
  scene.add(sun, sun.target, new THREE.HemisphereLight(LIGHT.sky, LIGHT.soil, LIGHT.ambient))
  scene.fog = new THREE.FogExp2(LIGHT.rim, LIGHT.haze)
  const sky = dome()
  scene.add(sky)
  let reach = 0
  return {
    /** Shadows this sharp, this far round the rider. */
    shadows(pixels: number, metres: number) {
      reach = metres
      sun.shadow.mapSize.set(pixels, pixels)
      sun.shadow.map?.dispose()
      sun.shadow.map = null
      const box = { left: -reach, right: reach, top: reach, bottom: -reach, near: 1, far: 700 }
      Object.assign(sun.shadow.camera, box)
      sun.shadow.camera.updateProjectionMatrix()
    },
    /** `ahead`: where the rider looks, a unit vector. */
    follow(eye: THREE.Vector3, ahead: THREE.Vector3) {
      sky.position.copy(eye)
      const spot = eye.clone().addScaledVector(ahead, reach * 0.6)
      // Steps of whole shadow pixels, or the edges crawl.
      const cell = (reach * 2) / sun.shadow.mapSize.x
      const snap = (axis: THREE.Vector3) => Math.round(spot.dot(axis) / cell) * cell
      sun.target.position
        .copy(right)
        .multiplyScalar(snap(right))
        .addScaledVector(top, snap(top))
        .addScaledVector(SUN_DIR, Math.round(spot.dot(SUN_DIR)))
      sun.position.copy(sun.target.position).addScaledVector(SUN_DIR, 350)
      sun.target.updateMatrixWorld()
    },
  }
}
