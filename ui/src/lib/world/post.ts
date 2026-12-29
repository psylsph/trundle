// What is done to the whole picture after it is drawn: shade in corners and
// under things, and a glow round what is bright.
import * as THREE from 'three'
import { EffectComposer } from 'three/examples/jsm/postprocessing/EffectComposer.js'
import { OutputPass } from 'three/examples/jsm/postprocessing/OutputPass.js'
import { FullScreenQuad, Pass } from 'three/examples/jsm/postprocessing/Pass.js'
import { UnrealBloomPass } from 'three/examples/jsm/postprocessing/UnrealBloomPass.js'

const flat = 'varying vec2 vUv; void main(){ vUv = uv; gl_Position = vec4(position.xy, 0., 1.); }'

/** Draws the scene, keeping its depth to work the shade out from. */
class Scene extends Pass {
  private shade = new THREE.WebGLRenderTarget(1, 1, { depthBuffer: false })
  private find: FullScreenQuad
  private mix: FullScreenQuad
  corners = false
  constructor(
    private scene: THREE.Scene,
    private camera: THREE.PerspectiveCamera,
    /** Where the scene goes when its depth is needed. */
    private drawn: THREE.WebGLRenderTarget,
  ) {
    super()
    // It draws where the next step reads from.
    this.needsSwap = false
    this.find = new FullScreenQuad(
      new THREE.ShaderMaterial({
        uniforms: {
          depth: { value: drawn.depthTexture },
          back: { value: camera.projectionMatrixInverse },
          fore: { value: camera.projectionMatrix },
          size: { value: new THREE.Vector2() },
        },
        vertexShader: flat,
        fragmentShader: `
          varying vec2 vUv; uniform sampler2D depth; uniform mat4 back, fore; uniform vec2 size;
          vec3 at(vec2 uv){ vec4 p = back * vec4(vec3(uv, texture2D(depth, uv).r) * 2. - 1., 1.); return p.xyz / p.w; }
          void main(){
            vec3 p = at(vUv);
            // Further off it is too small to see.
            if (p.z < -70.) { gl_FragColor = vec4(1.); return; }
            vec2 d = 1. / size;
            vec3 r = at(vUv + vec2(d.x, 0.)) - p, l = p - at(vUv - vec2(d.x, 0.));
            vec3 u = at(vUv + vec2(0., d.y)) - p, b = p - at(vUv - vec2(0., d.y));
            vec3 n = normalize(cross(abs(r.z) < abs(l.z) ? r : l, abs(u.z) < abs(b.z) ? u : b));
            float turn = 6.2832 * fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(.06711056, .00583715))));
            float dark = 0.;
            const float REACH = .9;
            for (int i = 0; i < 10; i++) {
              float k = (float(i) + .5) / 10., a = turn + float(i) * 2.39996;
              vec2 uv = vUv + vec2(cos(a), sin(a)) * k * REACH * .5 * vec2(fore[0][0], fore[1][1]) / -p.z;
              vec3 v = at(uv) - p;
              float len = length(v);
              dark += max(0., dot(v / max(len, 1e-4), n) - .12) * (1. - smoothstep(REACH * .5, REACH * 1.6, len));
            }
            float light = clamp(1. - dark / 10. * 1.9, 0., 1.);
            gl_FragColor = vec4(vec3(mix(light, 1., smoothstep(40., 70., -p.z))), 1.);
          }`,
        depthTest: false,
        depthWrite: false,
      }),
    )
    this.mix = new FullScreenQuad(
      new THREE.ShaderMaterial({
        uniforms: {
          picture: { value: drawn.texture },
          shade: { value: this.shade.texture },
          size: { value: new THREE.Vector2() },
        },
        vertexShader: flat,
        // A small blur takes out the grain of the few samples.
        fragmentShader: `
          varying vec2 vUv; uniform sampler2D picture, shade; uniform vec2 size;
          void main(){
            float s = 0.;
            for (int x = 0; x < 3; x++) for (int y = 0; y < 3; y++)
              s += texture2D(shade, vUv + (vec2(x, y) - 1.) * 1.34 / size).r;
            gl_FragColor = vec4(texture2D(picture, vUv).rgb * (s / 9.), 1.);
          }`,
        depthTest: false,
        depthWrite: false,
      }),
    )
  }
  override setSize(w: number, h: number) {
    this.drawn.setSize(w, h)
    const [hw, hh] = [Math.ceil(w / 2), Math.ceil(h / 2)]
    this.shade.setSize(hw, hh)
    for (const q of [this.find, this.mix])
      ((q.material as THREE.ShaderMaterial).uniforms.size.value as THREE.Vector2).set(hw, hh)
  }
  override render(renderer: THREE.WebGLRenderer, _: unknown, out: THREE.WebGLRenderTarget) {
    renderer.setRenderTarget(this.corners ? this.drawn : out)
    renderer.clear()
    renderer.render(this.scene, this.camera)
    if (!this.corners) return
    renderer.setRenderTarget(this.shade)
    this.find.render(renderer)
    renderer.setRenderTarget(out)
    this.mix.render(renderer)
  }
  override dispose() {
    this.shade.dispose()
    this.drawn.dispose()
    for (const q of [this.find, this.mix]) {
      ;(q.material as THREE.Material).dispose()
      q.dispose()
    }
  }
}

export function createPost(
  renderer: THREE.WebGLRenderer,
  scene: THREE.Scene,
  camera: THREE.PerspectiveCamera,
  smooth: boolean,
) {
  const type = THREE.HalfFloatType
  const samples = smooth ? 4 : 0
  const composer = new EffectComposer(renderer, new THREE.WebGLRenderTarget(1, 1, { type, samples }))
  const drawn = new THREE.WebGLRenderTarget(1, 1, {
    type,
    samples,
    depthTexture: new THREE.DepthTexture(1, 1, THREE.UnsignedIntType),
  })
  const view = new Scene(scene, camera, drawn)
  const bloom = new UnrealBloomPass(new THREE.Vector2(1, 1), 0.3, 0.55, 1.1)
  const output = new OutputPass()
  for (const pass of [view, bloom, output]) composer.addPass(pass)
  return {
    set({ corners, glow }: { corners: boolean; glow: number }) {
      view.corners = corners
      bloom.enabled = glow > 0
      bloom.strength = glow
    },
    resize(w: number, h: number, ratio: number) {
      composer.setPixelRatio(ratio)
      composer.setSize(w, h)
    },
    render: () => composer.render(),
    dispose() {
      for (const pass of [view, bloom, output]) pass.dispose()
      composer.dispose()
    },
  }
}
