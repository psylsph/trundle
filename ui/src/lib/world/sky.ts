// The sky, and the light it gives everything.
import * as THREE from 'three'
import { wind } from './draw'
import { lightOn, type Hour } from './hour'
import { teachShadows } from './shade'

export const SUN_DIR = new THREE.Vector3(0, 1, 0)

/** The light of the hour, for things that light themselves: the dome, the
 * trees drawn as pictures. `setHour` below changes it. */
export const LIT = {
  sunDir: { value: SUN_DIR },
  sunCol: { value: new THREE.Color() },
  skyCol: { value: new THREE.Color() },
  soilCol: { value: new THREE.Color() },
  fogCol: { value: new THREE.Color() },
  /** As `underCloud` wants it, in `shade.ts`. */
  drift: { value: new THREE.Vector3() },
  haze: { value: 0 },
}
const DOME = {
  sunDir: LIT.sunDir,
  zenith: { value: new THREE.Color() },
  rim: LIT.fogCol,
  sunCol: { value: new THREE.Color() },
  night: { value: 0 },
  uTime: wind,
}

function dome(): THREE.Mesh {
  const mesh = new THREE.Mesh(
    new THREE.SphereGeometry(9000, 48, 32),
    new THREE.ShaderMaterial({
      transparent: true,
      side: THREE.BackSide,
      depthWrite: false,
      uniforms: DOME,
      vertexShader: 'varying vec3 vDir; void main(){ vDir = position; gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.); }',
      fragmentShader: `
        varying vec3 vDir; uniform vec3 sunDir, zenith, rim, sunCol; uniform float uTime, night;
        float h(vec2 p){ return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.5453); }
        float n(vec2 p){ vec2 i = floor(p), f = fract(p); f = f*f*(3.-2.*f); return mix(mix(h(i), h(i+vec2(1,0)), f.x), mix(h(i+vec2(0,1)), h(i+vec2(1,1)), f.x), f.y); }
        float fbm(vec2 p){ float a = .5, s = 0.; for (int i = 0; i < 4; i++){ s += a * n(p); p = p * 2.03 + 17.; a *= .5; } return s; }
        void main(){
          vec3 d = normalize(vDir);
          float up = max(d.y, 0.);
          vec3 c = mix(rim, zenith, pow(smoothstep(0., .75, up), .55));
          float s = max(dot(d, sunDir), 0.);
          // At dusk only a glow is left where the sun went down.
          c += sunCol * (pow(s, 8.) * .16 + pow(s, 90.) * .5 * (1. - night) + smoothstep(.99965, .9998, s) * 14. * (1. - night));
          if (d.y > .015) {
            vec2 p = d.xz / (d.y + .09) * 1.15 + uTime * .0025;
            float body = fbm(p), cover = smoothstep(.47, .74, body);
            // Thicker towards the sun means darker: a cheap way to give clouds a lit side.
            float lit = clamp(.62 + (body - fbm(p + normalize(sunDir.xz + 1e-4) * .17)) * 3.2, 0., 1.);
            vec3 cloud = mix(mix(zenith, rim, .55) * .8, vec3(1.02) * mix(sunCol, vec3(1.), .55) * 1.15 * mix(1., .13, night), lit);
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

/** The far shadows are drawn again once the rider is this far from their
 * middle, or this many frames after there is something new to cast one. */
const REDRAW_M = 40
const REDRAW_FRAMES = 30

export function createSky(scene: THREE.Scene, renderer: THREE.WebGLRenderer) {
  teachShadows()
  const sun = new THREE.DirectionalLight()
  sun.castShadow = true
  sun.shadow.bias = -0.0004
  sun.shadow.normalBias = 0.06
  // Gives no light of its own: see `shade.ts`.
  const wide = new THREE.DirectionalLight(0, 1)
  wide.castShadow = true
  wide.shadow.autoUpdate = false
  wide.shadow.bias = -0.0006
  wide.shadow.normalBias = 0.3
  wide.shadow.camera.userData.wide = true
  const all = new THREE.HemisphereLight()
  const fog = new THREE.FogExp2(0)
  scene.add(sun, sun.target, wide, wide.target, all)
  scene.fog = fog
  const sky = dome()
  scene.add(sky)
  let reach = 0
  let wideReach = 0
  /** Frames since the far shadows were drawn, and whether they are out of date. */
  let age = 0
  let old = true
  let mirror: THREE.WebGLRenderTarget | null = null
  const [right, top] = [new THREE.Vector3(), new THREE.Vector3()]

  /** The sky as shiny things reflect it. */
  function reflect() {
    const alone = new THREE.Scene()
    const copy = new THREE.Mesh(sky.geometry, sky.material)
    copy.scale.setScalar(0.01)
    alone.add(copy)
    const maker = new THREE.PMREMGenerator(renderer)
    const next = maker.fromScene(alone, 0.01)
    maker.dispose()
    mirror?.dispose()
    mirror = next
    return next.texture
  }

  return {
    /** Light everything for an hour, and give back the sky to reflect. */
    setHour(hour: Hour, winter: number): THREE.Texture {
      const l = lightOn(hour, winter)
      const [a, e] = [l.azimuth, l.elevation].map(THREE.MathUtils.degToRad)
      SUN_DIR.set(Math.sin(a) * Math.cos(e), Math.sin(e), -Math.cos(a) * Math.cos(e))
      right.crossVectors(UP, SUN_DIR).normalize()
      top.crossVectors(SUN_DIR, right)
      sun.color.setRGB(...l.sun)
      sun.intensity = l.power
      all.color.setRGB(...l.sky)
      all.groundColor.setRGB(...l.soil)
      all.intensity = l.ambient
      fog.color.setRGB(...l.rim)
      fog.density = LIT.haze.value = l.haze
      LIT.sunCol.value.copy(sun.color).multiplyScalar(l.power)
      LIT.skyCol.value.copy(all.color).multiplyScalar(l.ambient)
      LIT.soilCol.value.copy(all.groundColor).multiplyScalar(l.ambient)
      LIT.fogCol.value.copy(fog.color)
      DOME.zenith.value.setRGB(...l.zenith)
      DOME.sunCol.value.copy(sun.color)
      DOME.night.value = hour === 'dusk' ? 1 : 0
      renderer.toneMappingExposure = l.exposure
      LIT.drift.value.z = l.clouds
      old = true
      age = REDRAW_FRAMES
      return reflect()
    },
    /** Shadows this sharp, this far round the rider; `far` metres for those
     * that are drawn once and kept. */
    shadows(pixels: number, metres: number, soft: number, far: number) {
      sun.shadow.radius = soft
      reach = metres
      sun.shadow.mapSize.set(pixels, pixels)
      sun.shadow.map?.dispose()
      sun.shadow.map = null
      const box = { left: -reach, right: reach, top: reach, bottom: -reach, near: 1, far: 700 }
      Object.assign(sun.shadow.camera, box)
      sun.shadow.camera.updateProjectionMatrix()
      wideReach = far
      const side = Math.min(pixels, 2048)
      wide.shadow.mapSize.set(side, side)
      wide.shadow.map?.dispose()
      wide.shadow.map = null
      Object.assign(wide.shadow.camera, { left: -far, right: far, top: far, bottom: -far, near: 1, far: 1000 })
      wide.shadow.camera.updateProjectionMatrix()
      old = true
      age = REDRAW_FRAMES
    },
    /** There is something new to cast a shadow. */
    changed() {
      old = true
    },
    /** `ahead`: where the rider looks, a unit vector. */
    follow(eye: THREE.Vector3, ahead: THREE.Vector3) {
      sky.position.copy(eye)
      const { value: drift } = LIT.drift
      drift.x = wind.value * -5
      drift.y = wind.value * -3
      wide.color.setRGB(drift.x, drift.y, drift.z)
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

      const middle = eye.clone().addScaledVector(ahead, wideReach * 0.6)
      age++
      if (!(old && age >= REDRAW_FRAMES) && middle.distanceTo(wide.target.position) < REDRAW_M) return
      wide.target.position.copy(middle)
      wide.position.copy(middle).addScaledVector(SUN_DIR, 500)
      wide.target.updateMatrixWorld()
      wide.shadow.needsUpdate = true
      old = false
      age = 0
    },
    dispose() {
      mirror?.dispose()
    },
  }
}
