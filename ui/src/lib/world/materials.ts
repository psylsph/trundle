// What the ground, roads and houses are made of: every picture is painted here.
import * as THREE from 'three'
import { canvas, picture, type Pen } from './draw'
import { paving } from './paving'
import { clamp, hash, lerp, noise, rng } from './util'

type Painted = [HTMLCanvasElement, Pen]

/**
 * Where the detailed squares are, for the hills beyond to make way for: the
 * rider's x and z, and how far out every square is there.
 */
export const NEAR = { value: new THREE.Vector3(0, 0, 0) }

function detailPicture(): THREE.Texture {
  const [dc, d] = canvas(512)
  {
    const img = d.createImageData(512, 512)
    const wrap = (x: number, y: number, f: number, s: number) => {
      // Tiles: blend the far edge into the near one.
      const [u, v] = [x / 512, y / 512]
      const n = (a: number, b: number) => noise(a * f, b * f, s)
      return lerp(lerp(n(u, v), n(u - 1, v), u), lerp(n(u, v - 1), n(u - 1, v - 1), u), v)
    }
    for (let y = 0; y < 512; y++)
      for (let x = 0; x < 512; x++) {
        const v = 255 * clamp(0.5 + (wrap(x, y, 14, 1) - 0.5) * 0.55 + (wrap(x, y, 60, 2) - 0.5) * 0.7 + (hash(x, y, 3) - 0.5) * 0.4, 0, 1)
        img.data.set([v, v, v, 255], (y * 512 + x) * 4)
      }
    d.putImageData(img, 0, 0)
  }
  return picture(dc, { repeat: true, srgb: false })
}

function roadPicture(
  seed: number,
  { lines = false, edge = false, track = false },
): THREE.Texture {
    const r = rng(seed)
  const [c, a] = canvas(256, 1024)
  a.fillStyle = track ? '#93866d' : '#6f6e6b'
  a.fillRect(0, 0, 256, 1024)
  for (let i = 0; i < 26000; i++) {
    const v = 70 + r() * 75
    a.fillStyle = track ? `rgba(${v + 45},${v + 32},${v},.35)` : `rgba(${v},${v},${v + 2},.35)`
    a.fillRect(r() * 256, r() * 1024, 1 + r() * 1.6, 1 + r() * 1.6)
  }
  // Paler where the wheels run.
  for (const x of [62, 194]) {
    const s = a.createLinearGradient(x - 34, 0, x + 34, 0)
    s.addColorStop(0, 'rgba(170,168,162,0)')
    s.addColorStop(0.5, 'rgba(170,168,162,.2)')
    s.addColorStop(1, 'rgba(170,168,162,0)')
    a.fillStyle = s
    a.fillRect(x - 34, 0, 68, 1024)
  }
  if (track) {
    a.fillStyle = 'rgba(92,108,52,.75)'
    for (let i = 0; i < 900; i++) a.fillRect(128 + (r() - 0.5) * 60 * Math.sqrt(r()), r() * 1024, 2 + r() * 5, 4 + r() * 9)
  }
  if (lines) {
    a.fillStyle = 'rgba(236,234,224,.93)'
    for (let y = 0; y < 1024; y += 512) a.fillRect(125.5, y + 40, 6, 200)
  }
  if (edge) {
    a.fillStyle = 'rgba(232,230,220,.85)'
    a.fillRect(14, 0, 5, 1024)
    a.fillRect(237, 0, 5, 1024)
  }
  // Broken edges, with a little grass creeping in.
  for (const side of [0, 1])
    for (let y = 0; y < 1024; y += 2) {
      const w = 2 + 7 * noise((y / 1024) * 24 * (y < 1022 ? 1 : 0), side * 9, seed) + r() * 2.5
      a.clearRect(side ? 256 - w : 0, y, w, 2)
      if (r() < 0.35) {
        a.fillStyle = 'rgba(92,104,54,.8)'
        a.fillRect(side ? 256 - w - r() * 7 : w, y, r() * 7, 3)
      }
    }
  const t = picture(c)
  t.wrapT = THREE.RepeatWrapping
  return t
}

function vergePicture(): THREE.Texture {
  const [c, v] = canvas(256)
  const r = rng(9)
  v.scale(2, 2)
  const s = v.createLinearGradient(0, 0, 128, 0)
  s.addColorStop(0, 'hsl(74 31% 31%)')
  s.addColorStop(0.72, 'hsl(72 29% 30%)')
  s.addColorStop(0.92, 'hsl(48 20% 34%)')
  s.addColorStop(1, 'hsl(42 16% 36%)')
  v.fillStyle = s
  v.fillRect(0, 0, 128, 128)
  for (let i = 0; i < 9000; i++) {
    v.fillStyle = `hsl(${62 + r() * 26} 31% ${17 + r() * 30}% / .42)`
    v.fillRect(r() * 118, r() * 128, 0.5 + r() * 1.2, 0.8 + r() * 2.6)
  }
  const t = picture(c)
  t.wrapT = THREE.RepeatWrapping
  return t
}

function housePictures() {
  const brickwork = (seed: number, base: number[], mortar: string): Painted => {
    const q = rng(seed)
    const [c, g] = canvas(512)
    g.fillStyle = mortar
    g.fillRect(0, 0, 512, 512)
    for (let y = 0, row = 0; y < 512; y += 13, row++)
      for (let x = row % 2 ? -18 : 0; x < 512; x += 36) {
        const v = q() * 12 - 6
        g.fillStyle = `hsl(${base[0] + q() * 8 - 4} ${base[1]}% ${base[2] + v}%)`
        g.fillRect(x + 1, y + 1, 34, 11)
      }
    return [c, g]
  }
  const windows = ([c, g]: Painted, frame: string) => {
    // One bay, one floor: a window in the middle.
    const [x, y, w, h] = [168, 120, 176, 220]
    g.fillStyle = 'rgba(0,0,0,.3)'
    g.fillRect(x - 6, y - 4, w + 12, h + 16)
    g.fillStyle = frame
    g.fillRect(x, y, w, h)
    for (const [i, j] of [[0, 0], [1, 0], [0, 1], [1, 1]]) {
      const s = g.createLinearGradient(0, y, 0, y + h)
      s.addColorStop(0, '#8fa9bd')
      s.addColorStop(0.5, '#34424e')
      s.addColorStop(1, '#1d262d')
      g.fillStyle = s
      g.fillRect(x + 11 + i * 83, y + 11 + j * 104, 71, 92)
    }
    g.fillStyle = '#cfc8ba'
    g.fillRect(x - 12, y + h, w + 24, 13)
    return picture(c, { repeat: true })
  }
  const plain = ([c]: Painted) => picture(c, { repeat: true })
  const render = (h: number, s: number, l: number): Painted => {
    const [c, g] = canvas(512)
    const q = rng(h)
    g.fillStyle = `hsl(${h} ${s}% ${l}%)`
    g.fillRect(0, 0, 512, 512)
    for (let i = 0; i < 5000; i++) {
      g.fillStyle = `hsl(${h} ${s}% ${l + q() * 14 - 7}% / .35)`
      g.fillRect(q() * 512, q() * 512, 3, 3)
    }
    return [c, g]
  }
  const tiles = (h: number, s: number, l: number, seed: number) => {
    const [c, g] = canvas(512)
    const q = rng(seed)
    g.fillStyle = `hsl(${h} ${s}% ${l * 0.55}%)`
    g.fillRect(0, 0, 512, 512)
    for (let y = 0, row = 0; y < 512; y += 32, row++)
      for (let x = row % 2 ? -16 : 0; x < 512; x += 32) {
        g.fillStyle = `hsl(${h + q() * 10 - 5} ${s}% ${l + q() * 13 - 6}%)`
        g.fillRect(x + 1, y, 30, 27)
      }
    return picture(c, { repeat: true })
  }
  const sheet = (() => {
    const [c, g] = canvas(256)
    for (let x = 0; x < 256; x += 16) {
      const s = g.createLinearGradient(x, 0, x + 16, 0)
      s.addColorStop(0, '#5f6b62')
      s.addColorStop(0.5, '#87948a')
      s.addColorStop(1, '#5f6b62')
      g.fillStyle = s
      g.fillRect(x, 0, 16, 256)
    }
    return picture(c, { repeat: true })
  })()
  const looks = [
    { wall: windows(brickwork(1, [12, 42, 40], '#9c8d7e'), '#eeeae0'), end: plain(brickwork(1, [12, 42, 40], '#9c8d7e')), roof: tiles(12, 36, 33, 1) },
    { wall: windows(render(42, 30, 82), '#f7f5ef'), end: plain(render(42, 30, 82)), roof: tiles(16, 30, 30, 2) },
    { wall: windows(brickwork(3, [20, 30, 46], '#a89b88'), '#eeeae0'), end: plain(brickwork(3, [20, 30, 46], '#a89b88')), roof: tiles(210, 8, 32, 3) },
    { wall: windows(render(36, 14, 66), '#ece9e2'), end: plain(render(36, 14, 66)), roof: tiles(14, 32, 36, 4) },
  ]
  return { looks, sheet }
}

/**
 * Ground: its own colours from above, with grain up close. `far` is the hills
 * beyond, which sink out of sight below the squares.
 */
export function ground(map: THREE.Texture, detail: THREE.Texture, far: boolean) {
  const m = new THREE.MeshLambertMaterial({ map })
  m.onBeforeCompile = (s) => {
    s.uniforms.detail = { value: detail }
    s.uniforms.near = NEAR
    s.vertexShader = s.vertexShader
      .replace('#include <common>', '#include <common>\nvarying vec2 vLand; uniform vec3 near;')
      .replace(
        '#include <begin_vertex>',
        `#include <begin_vertex>
        vLand = (modelMatrix * vec4(position, 1.)).xz;
        ${far ? 'transformed.y -= .6 + 16. * (1. - smoothstep(near.z - 130., near.z - 50., distance(vLand, near.xy)));' : ''}`,
      )
    s.fragmentShader = s.fragmentShader
      .replace('#include <common>', '#include <common>\nuniform sampler2D detail; varying vec2 vLand;')
      .replace(
        '#include <map_fragment>',
        `#include <map_fragment>
        float fine = texture2D(detail, vLand / 5.3).r, mid = texture2D(detail, vLand / 37. + .3).r, wide = texture2D(detail, vLand / 310.).r;
        float close = 1. - smoothstep(20., 160., vFogDepth);
        diffuseColor.rgb *= 1. + (fine - .5) * mix(.25, 1.0, close) + (mid - .5) * .7 + (wide - .5) * .6;
        diffuseColor.rgb = mix(diffuseColor.rgb, diffuseColor.rgb * vec3(1.18, 1.02, .72), smoothstep(.45, .8, mid) * .55);`,
      )
  }
  m.customProgramCacheKey = () => `ground${far}`
  return m
}

/** One for each name `square.ts` gives a mesh. */
export function createMaterials() {
  const both = { side: THREE.DoubleSide }
  const cloth = (map: THREE.Texture, more = {}) =>
    new THREE.MeshLambertMaterial({ map, ...both, ...more })
  const road = (map: THREE.Texture) =>
    cloth(map, { alphaTest: 0.5, polygonOffset: true, polygonOffsetFactor: -2, polygonOffsetUnits: -2 })
  const { looks, sheet } = housePictures()
  const parts: Record<string, THREE.Material> = {
    main: road(roadPicture(1, { lines: true, edge: true })),
    lined: road(roadPicture(2, { lines: true })),
    plain: road(roadPicture(3, {})),
    track: road(roadPicture(4, { track: true })),
    pavement: paving(),
    verge: cloth(vergePicture(), { vertexColors: true }),
    hedge: new THREE.MeshLambertMaterial({ vertexColors: true, ...both }),
    trim: new THREE.MeshLambertMaterial({ vertexColors: true, ...both }),
    barn: cloth(sheet),
    barnRoof: cloth(sheet, { color: 0xb8bcb8 }),
  }
  looks.forEach((look, i) => {
    parts[`wall${i}`] = cloth(look.wall)
    parts[`end${i}`] = cloth(look.end)
    parts[`roof${i}`] = cloth(look.roof)
  })
  return { parts, detail: detailPicture() }
}
