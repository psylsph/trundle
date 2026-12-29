// What the ground, roads and houses are made of: every picture is painted here.
import * as THREE from 'three'
import { canvas, picture, type Pen } from './draw'
import { paving } from './paving'
import { tarmac } from './road'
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

/** Light on the ground: bright in the middle, and gone at the edge. */
function poolPicture(): THREE.Texture {
  const [c, g] = canvas(128)
  const s = g.createRadialGradient(64, 64, 0, 64, 64, 64)
  for (let i = 0; i <= 10; i++) {
    const v = Math.round(255 * (1 - i / 10) ** 1.6)
    s.addColorStop(i / 10, `rgb(${v},${v},${v})`)
  }
  g.fillStyle = s
  g.fillRect(0, 0, 128, 128)
  return picture(c, { srgb: false })
}

/** Heights painted in grey, turned into the way each point of a wall faces. */
function relief(c: HTMLCanvasElement, deep: number): THREE.Texture {
  const [w, h] = [c.width, c.height]
  const [out, g] = canvas(w, h)
  const from = c.getContext('2d')!.getImageData(0, 0, w, h).data
  const img = g.createImageData(w, h)
  const at = (x: number, y: number) => from[(((y + h) % h) * w + ((x + w) % w)) * 4] / 255
  for (let y = 0; y < h; y++)
    for (let x = 0; x < w; x++) {
      const [dx, dy] = [(at(x - 1, y) - at(x + 1, y)) * deep, (at(x, y + 1) - at(x, y - 1)) * deep]
      const l = Math.hypot(dx, dy, 1)
      img.data.set([dx / l, dy / l, 1 / l].map((v) => (v * 0.5 + 0.5) * 255).concat(255), (y * w + x) * 4)
    }
  g.putImageData(img, 0, 0)
  return picture(out, { repeat: true, srgb: false })
}

/** Where a wall is glass: green is how rough it is, and red how much it is lit. */
const WINDOW = { x: 168, y: 120, w: 176, h: 220 }
const PANES = [[0, 0], [1, 0], [0, 1], [1, 1]].map(([i, j]) => [
  WINDOW.x + 11 + i * 83,
  WINDOW.y + 11 + j * 104,
  71,
  92,
])
function glass(): THREE.Texture {
  const [c, g] = canvas(512)
  g.fillStyle = 'rgb(0,235,0)'
  g.fillRect(0, 0, 512, 512)
  g.fillStyle = 'rgb(255,25,0)'
  for (const [x, y, w, h] of PANES) g.fillRect(x, y, w, h)
  return picture(c, { repeat: true, srgb: false })
}

/** Bricks, or bumpy render, standing out of the wall; with a window set in it. */
function wallRelief(kind: 'brick' | 'render', opening: boolean): THREE.Texture {
  const [c, g] = canvas(512)
  const q = rng(8)
  g.fillStyle = kind === 'brick' ? '#707070' : '#808080'
  g.fillRect(0, 0, 512, 512)
  if (kind === 'brick')
    for (let y = 0, row = 0; y < 512; y += 13, row++)
      for (let x = row % 2 ? -18 : 0; x < 512; x += 36) {
        const v = 165 + q() * 40
        g.fillStyle = `rgb(${v},${v},${v})`
        g.fillRect(x + 1, y + 1, 34, 11)
      }
  else
    for (let i = 0; i < 9000; i++) {
      const v = 105 + q() * 46
      g.fillStyle = `rgba(${v},${v},${v},.5)`
      g.fillRect(q() * 512, q() * 512, 3, 3)
    }
  if (opening) {
    const { x, y, w, h } = WINDOW
    const box = (grey: number, by: number) => {
      g.fillStyle = `rgb(${grey},${grey},${grey})`
      g.fillRect(x - by, y - by, w + by * 2, h + by * 2)
    }
    box(40, 4)
    box(110, 0)
    g.fillStyle = 'rgb(60,60,60)'
    for (const p of PANES) g.fillRect(p[0], p[1], p[2], p[3])
    g.fillStyle = 'rgb(255,255,255)'
    g.fillRect(x - 12, y + h, w + 24, 13)
  }
  return relief(c, kind === 'brick' ? 1.1 : 0.8)
}

function tileRelief(): THREE.Texture {
  const [c, g] = canvas(512)
  // Each row laps over the one below.
  for (let y = 0, row = 0; y < 512; y += 32, row++)
    for (let x = row % 2 ? -16 : 0; x < 512; x += 32) {
      const s = g.createLinearGradient(0, y, 0, y + 32)
      s.addColorStop(0, '#404040')
      s.addColorStop(0.86, '#e0e0e0')
      s.addColorStop(0.9, '#101010')
      g.fillStyle = s
      g.fillRect(x, y, 32, 32)
      g.fillStyle = '#202020'
      g.fillRect(x, y, 1, 32)
    }
  return relief(c, 1.5)
}

/** How lit up windows are, and what they reflect: `sky.ts` sets both. */
export const WINDOWS = { lit: { value: 0 } }

/**
 * A wall or roof with relief. Vertex colours say which house it is: every one
 * is a slightly different shade, with different windows lit.
 */
function masonry(map: THREE.Texture, normalMap: THREE.Texture, panes: THREE.Texture | null) {
  const m = new THREE.MeshStandardMaterial({
    map,
    normalMap,
    normalScale: new THREE.Vector2(0.9, 0.9),
    roughness: panes ? 1 : 0.92,
    roughnessMap: panes,
    side: THREE.DoubleSide,
    vertexColors: true,
    envMapIntensity: 0.5,
  })
  if (!panes) return m
  m.onBeforeCompile = (s) => {
    s.uniforms.lit = WINDOWS.lit
    s.fragmentShader = s.fragmentShader
      .replace('#include <common>', '#include <common>\nuniform float lit;')
      .replace(
        '#include <emissivemap_fragment>',
        `if (lit > 0.) {
          float pane = texture2D(roughnessMap, vRoughnessMapUv).r;
          vec2 bay = floor(vRoughnessMapUv);
          float luck = fract(sin(dot(vec3(bay, vColor.r * 97.), vec3(12.9898, 78.233, 37.719))) * 43758.5453);
          float on = step(1. - .6 * lit, luck);
          totalEmissiveRadiance += pane * on * mix(vec3(1., .52, .2), vec3(1., .74, .45), fract(luck * 31.)) * (.5 + lit * 1.6) * (.6 + .5 * fract(luck * 57.));
        }`,
      )
  }
  m.customProgramCacheKey = () => 'wall'
  return m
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
    const { x, y, w, h } = WINDOW
    g.fillStyle = 'rgba(0,0,0,.3)'
    g.fillRect(x - 6, y - 4, w + 12, h + 16)
    g.fillStyle = frame
    g.fillRect(x, y, w, h)
    for (const p of PANES) {
      const s = g.createLinearGradient(0, y, 0, y + h)
      s.addColorStop(0, '#8fa9bd')
      s.addColorStop(0.5, '#34424e')
      s.addColorStop(1, '#1d262d')
      g.fillStyle = s
      g.fillRect(p[0], p[1], p[2], p[3])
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
  const glow = { color: 0xffa24f, transparent: true, depthWrite: false, fog: false }
  const parts: Record<string, THREE.Material> = {
    main: tarmac(roadPicture(1, { lines: true, edge: true })),
    lined: tarmac(roadPicture(2, { lines: true })),
    plain: tarmac(roadPicture(3, {})),
    track: road(roadPicture(4, { track: true })),
    pavement: paving(),
    verge: cloth(vergePicture(), { vertexColors: true }),
    hedge: new THREE.MeshLambertMaterial({ vertexColors: true, ...both }),
    trim: new THREE.MeshLambertMaterial({ vertexColors: true, ...both }),
    // Their light is set by the hour.
    lamp: new THREE.MeshBasicMaterial(both),
    pool: new THREE.MeshBasicMaterial({
      ...glow,
      map: poolPicture(),
      blending: THREE.AdditiveBlending,
      polygonOffset: true,
      polygonOffsetFactor: -6,
      polygonOffsetUnits: -6,
    }),
    barn: cloth(sheet),
    barnRoof: cloth(sheet, { color: 0xb8bcb8 }),
  }
  const panes = glass()
  const slates = tileRelief()
  const faces = (['brick', 'render'] as const).map((kind) => [wallRelief(kind, true), wallRelief(kind, false)])
  looks.forEach((look, i) => {
    const [open, blank] = faces[i % 2]
    parts[`wall${i}`] = masonry(look.wall, open, panes)
    parts[`end${i}`] = masonry(look.end, blank, null)
    parts[`roof${i}`] = masonry(look.roof, slates, null)
  })
  return { parts, detail: detailPicture() }
}
