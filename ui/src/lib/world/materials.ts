// What the ground, roads and houses are made of: every picture is painted here.
import * as THREE from 'three'
import { canvas, middle, picture } from './draw'
import { facades } from './facades'
import { paving, slabs } from './paving'
import { SNOWED, tarmac } from './road'
import { sward, type Look } from './season'
import { FLAT, snowy } from './snow'
import { soak, WET } from './weather'
import { clamp, hash, lerp, noise, rng } from './util'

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

/** The face of a clipped hedge. */
function leafPicture(): THREE.Texture {
  const [c, g] = canvas(256)
  const r = rng(25)
  g.fillStyle = 'hsl(84 34% 7%)'
  g.fillRect(0, 0, 256, 256)
  for (let i = 0; i < 2600; i++) {
    const [x, y, a, l] = [r() * 256, r() * 256, r() * 3.14, 5 + r() * 5]
    // The later ones are nearer, and catch more light.
    g.fillStyle = `hsl(${72 + r() * 16} ${28 + r() * 10}% ${9 + 19 * (i / 2600) * r() + r() * 6}%)`
    for (const dx of [-256, 0, 256])
      for (const dy of [-256, 0, 256]) {
        if (x + dx < -12 || x + dx > 268 || y + dy < -12 || y + dy > 268) continue
        g.beginPath()
        g.ellipse(x + dx, y + dy, l, l * 0.55, a, 0, 7)
        g.fill()
      }
  }
  return picture(c, { repeat: true })
}

/** Blades of grass from above, paler or darker than the ground they are on. */
function bladesPicture(): THREE.Texture {
  const [c, g] = canvas(512)
  const r = rng(24)
  g.fillStyle = '#6a6a6a'
  g.fillRect(0, 0, 512, 512)
  g.lineCap = 'round'
  for (let i = 0; i < 15000; i++) {
    // Lying mostly one way, in tufts, with the later ones on top and paler.
    const [x, y, a] = [r() * 512, r() * 512, r() * 6.28]
    const v = 50 + 120 * (i / 15000) * r() + 40 * r()
    const l = 7 + r() * 17
    g.strokeStyle = `rgba(${v},${v},${v},.8)`
    g.lineWidth = 1 + r() * 1.4
    for (const dx of [-512, 0, 512])
      for (const dy of [-512, 0, 512]) {
        if (x + dx < -30 || x + dx > 542 || y + dy < -30 || y + dy > 542) continue
        g.beginPath()
        g.moveTo(x + dx, y + dy)
        g.lineTo(x + dx + Math.cos(a) * l, y + dy + Math.sin(a) * l)
        g.stroke()
      }
  }
  return picture(c, { repeat: true, srgb: false })
}

function roadPicture(
  seed: number,
  { lines = false, edge = false, track = false, corner = false },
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
  for (const x of corner ? [] : [62, 194]) {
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
  for (const side of corner ? [] : [0, 1])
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
  if (corner) t.wrapS = THREE.RepeatWrapping
  return t
}

function vergePicture(look: Look): THREE.Texture {
  const css = (h: number, s: number, l: number) => {
    const [a, b, c] = sward(look, [h, s, l])
    return `hsl(${a} ${b}% ${c}%)`
  }
  const [c, v] = canvas(256)
  const r = rng(9)
  v.scale(2, 2)
  const s = v.createLinearGradient(0, 0, 128, 0)
  s.addColorStop(0, css(74, 31, 31))
  s.addColorStop(0.72, css(72, 29, 30))
  s.addColorStop(0.92, 'hsl(48 20% 34%)')
  s.addColorStop(1, 'hsl(42 16% 36%)')
  v.fillStyle = s
  v.fillRect(0, 0, 128, 128)
  for (let i = 0; i < 9000; i++) {
    v.globalAlpha = 0.42
    v.fillStyle = css(62 + r() * 26, 31, 17 + r() * 30)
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

/** Metal sheets, for barns. */
function sheetPicture(): THREE.Texture {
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
}

/**
 * Ground: its own colours from above, with grain up close. `far` is the hills
 * beyond, which sink out of sight below the squares.
 */
export function ground(map: THREE.Texture, [detail, blades]: THREE.Texture[], far: boolean) {
  const m = new THREE.MeshLambertMaterial({ map })
  m.onBeforeCompile = (s) => {
    s.uniforms.detail = { value: detail }
    s.uniforms.blades = { value: blades }
    s.uniforms.near = NEAR
    s.uniforms.wet = WET
    s.vertexShader = s.vertexShader
      .replace('#include <common>', '#include <common>\nvarying vec2 vLand; uniform vec3 near;')
      .replace(
        '#include <begin_vertex>',
        `#include <begin_vertex>
        vLand = (modelMatrix * vec4(position, 1.)).xz;
        ${far ? 'transformed.y -= .6 + 16. * (1. - smoothstep(near.z - 130., near.z - 50., distance(vLand, near.xy)));' : ''}`,
      )
    s.fragmentShader = s.fragmentShader
      .replace('#include <common>', '#include <common>\nuniform sampler2D detail, blades; uniform float wet; varying vec2 vLand;')
      .replace(
        '#include <map_fragment>',
        `#include <map_fragment>
        float fine = texture2D(detail, vLand / 5.3).r, mid = texture2D(detail, vLand / 37. + .3).r, wide = texture2D(detail, vLand / 310.).r;
        float close = 1. - smoothstep(20., 160., vFogDepth);
        diffuseColor.rgb *= 1. + (fine - .5) * mix(.25, 1.0, close) + (mid - .5) * .7 + (wide - .5) * .6;
        // Only where it is green, and only as near as blades can be told apart.
        float grassy = smoothstep(1.02, 1.25, diffuseColor.g / max(diffuseColor.r, .001)) * (1. - smoothstep(8., 32., vFogDepth));
        if (grassy > 0.) {
          diffuseColor.rgb *= 1. + (texture2D(blades, vLand / 1.9).r - .42) * 1.7 * grassy;
        }
        diffuseColor.rgb = mix(diffuseColor.rgb, diffuseColor.rgb * vec3(1.18, 1.02, .72), smoothstep(.45, .8, mid) * .55);
        ${soak(0.74)}`,
      )
  }
  m.customProgramCacheKey = () => `ground${far}`
  // Not on water, the only thing down there that is blue.
  return snowy(m, '(.86 + .14 * smoothstep(.2, .5, clump)) * (1. - smoothstep(1.05, 1.25, diffuseColor.b / max(diffuseColor.r, .001)))')
}

/** One for each name `square.ts` gives a mesh. */
export function createMaterials(look: Look) {
  const both = { side: THREE.DoubleSide }
  const cloth = (map: THREE.Texture, more = {}) =>
    new THREE.MeshLambertMaterial({ map, ...both, ...more })
  const road = (map: THREE.Texture) =>
    cloth(map, { alphaTest: 0.5, polygonOffset: true, polygonOffsetFactor: -2, polygonOffsetUnits: -2 })
  const sheet = sheetPicture()
  const glow = { color: 0xffa24f, transparent: true, depthWrite: false, fog: false }
  const parts: Record<string, THREE.Material> = {
    main: tarmac(roadPicture(1, { lines: true, edge: true }), SNOWED.busy),
    lined: tarmac(roadPicture(2, { lines: true }), SNOWED.busy),
    plain: tarmac(roadPicture(3, {}), SNOWED.quiet),
    corner: tarmac(roadPicture(3, { corner: true }), SNOWED.corner),
    track: road(roadPicture(4, { track: true })),
    pavement: paving(),
    path: new THREE.MeshLambertMaterial({
      map: slabs(),
      vertexColors: true,
      ...both,
      polygonOffset: true,
      polygonOffsetFactor: -1,
      polygonOffsetUnits: -1,
    }),
    verge: cloth(vergePicture(look), { vertexColors: true }),
    hedge: middle(new THREE.MeshLambertMaterial({ vertexColors: true, ...both }), look.leaves.thorn.amount < 0.4),
    clipped: middle(new THREE.MeshLambertMaterial({ map: leafPicture(), vertexColors: true, ...both })),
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
    barn: cloth(sheet, { vertexColors: true }),
    ...facades(),
    barnRoof: cloth(sheet, { color: 0xb8bcb8, vertexColors: true }),
  }
  // Hedges have it blown in among the leaves as well.
  const lying: Record<string, string> = {
    pavement: `${FLAT} * (.5 + .5 * smoothstep(.25, .6, clump))`,
    hedge: `max(${FLAT}, .3 + .4 * smoothstep(.35, .7, clump))`,
    // An even dusting: picked out leaf by leaf it looks like camouflage.
    clipped: `max(${FLAT}, .3 + .15 * clump)`,
  }
  const own = ['main', 'lined', 'plain', 'corner', 'lamp', 'pool']
  for (const [name, m] of Object.entries(parts))
    if (!own.includes(name)) snowy(m as THREE.Material, lying[name])
  return { parts, detail: [detailPicture(), bladesPicture()] }
}
