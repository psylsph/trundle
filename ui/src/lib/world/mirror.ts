// What stands along the road, seen upside down, for puddles to show: the scene
// drawn once more from under the road, small, and only what is worth mirroring.
import * as THREE from 'three'

/** Things on this layer as well are mirrored. Lights must be too. */
export const MIRRORED = 1
/** Pixels up and down. */
const TALL = 400

export const MIRROR = {
  mirror: { value: null as THREE.Texture | null },
  /** From a place to where it is in the picture. */
  mirrorView: { value: new THREE.Matrix4() },
  /** Off while there are no puddles. */
  mirrorOn: { value: 0 },
}

/** GLSL: what is seen looking up along `way`: colour, and how much of anything
 * but sky. By direction alone, so that it holds where the road rises or falls. */
export const REFLECTED = `
  uniform sampler2D mirror; uniform mat4 mirrorView; uniform float mirrorOn;
  vec4 reflected(vec3 way){
    vec4 p = mirrorView * vec4(way, 0.);
    if (p.w <= 0.) return vec4(0.);
    vec2 uv = p.xy / p.w * .5 + .5;
    vec2 rim = smoothstep(vec2(0.), vec2(.03), uv) * smoothstep(vec2(0.), vec2(.03), 1. - uv);
    return texture2D(mirror, uv) * rim.x * rim.y;
  }`

export function createMirror(renderer: THREE.WebGLRenderer, scene: THREE.Scene) {
  const camera = new THREE.PerspectiveCamera()
  camera.layers.set(MIRRORED)
  let target: THREE.WebGLRenderTarget | null = null
  const [way, was] = [new THREE.Vector3(), new THREE.Color()]

  return {
    /** Draw what the road mirrors, `ground` metres up where the rider is. */
    draw(from: THREE.PerspectiveCamera, ground: number) {
      const wide = Math.round(TALL * from.aspect)
      target ??= new THREE.WebGLRenderTarget(wide, TALL, { type: THREE.HalfFloatType })
      if (target.width !== wide) target.setSize(wide, TALL)
      from.getWorldDirection(way)
      camera.position.set(from.position.x, 2 * ground - from.position.y, from.position.z)
      way.y = -way.y
      camera.lookAt(way.add(camera.position))
      // A little wider, for ripples that look past the edge.
      camera.fov = Math.min(100, from.fov * 1.12)
      camera.aspect = from.aspect
      camera.near = from.near
      camera.far = 400
      camera.updateProjectionMatrix()
      camera.updateMatrixWorld()

      const [shadows, on, alpha] = [renderer.shadowMap.autoUpdate, renderer.getRenderTarget(), renderer.getClearAlpha()]
      renderer.getClearColor(was)
      // Those of the last picture will do, and the road must not be drawing this.
      renderer.shadowMap.autoUpdate = false
      renderer.setClearColor(0, 0)
      renderer.setRenderTarget(target)
      renderer.clear()
      renderer.render(scene, camera)
      renderer.setRenderTarget(on)
      renderer.setClearColor(was, alpha)
      renderer.shadowMap.autoUpdate = shadows

      MIRROR.mirror.value = target.texture
      MIRROR.mirrorView.value.multiplyMatrices(camera.projectionMatrix, camera.matrixWorldInverse)
      MIRROR.mirrorOn.value = 1
    },
    off() {
      MIRROR.mirrorOn.value = 0
    },
    dispose() {
      MIRROR.mirrorOn.value = 0
      MIRROR.mirror.value = null
      target?.dispose()
      target = null
    },
  }
}
