// The walls and roofs of houses: every kind painted here, as two stacks of
// pictures, with the bumps, shine and window panes of each.
import * as THREE from 'three'
import { canvas, type Pen } from './draw'
import { LAYER_U, ROOFS, WALLS, type Roof, type Wall } from './styles'
import { rng } from './util'

const SIZE = 512
type Rng = () => number

/** Where a layer is painted: its colours, and how far each part stands out. */
interface Easel {
  g: Pen
  h: Pen
  r: Rng
}
const grey = (v: number, a = 1) => `rgba(${v},${v},${v},${a})`
const fill = ({ g, h }: Easel, colour: string, deep: string, x = 0, y = 0, w = SIZE, t = SIZE) => {
  g.fillStyle = colour
  h.fillStyle = deep
  g.fillRect(x, y, w, t)
  h.fillRect(x, y, w, t)
}

// One bay of wall is 3.3 m wide and one floor 2.6 m high, so a brick is 36 by 13.
const COURSE = SIZE / 39
interface Brick {
  tones: [number, number, number][]
  /** How much each brick differs. */
  vary: number
  mortar: string
  /** Every other brick end on, as walls were built before 1900. */
  flemish?: boolean
}
function bricks(e: Easel, { tones, vary, mortar, flemish }: Brick, x0 = 0, y0 = 0, w = SIZE, t = SIZE) {
  const { g, h, r } = e
  g.save()
  h.save()
  for (const c of [g, h]) {
    c.beginPath()
    c.rect(x0, y0, w, t)
    c.clip()
  }
  fill(e, mortar, grey(112))
  // As many as fit across, so that the next bay carries on.
  const step = flemish ? SIZE / 9 : SIZE / 14
  for (let row = 0; row < 39; row++)
    for (let n = -1; n < SIZE / step + 1; n++) {
      const x = (n + (row % 2) / 2) * step
      const parts = flemish ? [[0, step * 0.66], [step * 0.66, step * 0.34]] : [[0, step]]
      parts.forEach(([dx, wide], k) => {
        let [hue, sat, light] = tones[Math.floor(r() * tones.length)]
        // Ends burnt dark in the kiln.
        if (k && r() < 0.35) [hue, sat, light] = [hue - 6, sat * 0.45, light * 0.62]
        const y = row * COURSE
        g.fillStyle = `hsl(${hue + r() * 8 - 4} ${sat}% ${light + (r() - 0.5) * vary}%)`
        g.fillRect(x + dx + 1, y + 1, wide - 2, COURSE - 2)
        h.fillStyle = grey(165 + r() * 40)
        h.fillRect(x + dx + 1, y + 1, wide - 2, COURSE - 2)
      })
    }
  g.restore()
  h.restore()
}
const OLD: Brick = { tones: [[13, 33, 39], [17, 34, 43], [9, 30, 34], [22, 32, 46]], vary: 13, mortar: '#a99c88', flemish: true }

/** Again a whole picture's width over, so that both edges match. */
const wrapped = (x: number, reach: number, draw: (x: number) => void) => {
  draw(x)
  if (x < reach) draw(x + SIZE)
  if (x > SIZE - reach) draw(x - SIZE)
}

/** Overlapping rows of tiles, thatch-like in how each shades the next. */
function rows(e: Easel, high: number, wide: number, tone: (r: Rng) => string, { round = false, gap = 'rgba(0,0,0,.5)' } = {}) {
  const { g, h, r } = e
  const [n, across] = [Math.round(SIZE / high), Math.round(SIZE / wide)]
  const [t, w] = [SIZE / n, SIZE / across]
  fill(e, '#241a15', grey(20))
  for (let row = 0; row < n; row++)
    for (let k = -1; k <= across; k++) {
      const x = (k + (row % 2) / 2) * w
      const y = row * t
      const s = h.createLinearGradient(0, y, 0, y + t)
      s.addColorStop(0, grey(60))
      s.addColorStop(0.9, grey(225))
      s.addColorStop(1, grey(30))
      const wobble = (r() - 0.5) * 1.6
      for (const [c, style] of [[g, tone(r)], [h, s]] as const) {
        c.fillStyle = style
        c.beginPath()
        if (round) c.roundRect(x + 0.8, y - t * 0.4, w - 1.6, t * 1.36 + wobble, [0, 0, w * 0.45, w * 0.45])
        else c.rect(x + 0.8, y, w - 1.6, t - 2 + wobble)
        c.fill()
      }
      g.fillStyle = gap
      g.fillRect(x, y, 1, t)
    }
  // Dark under each row's lower edge.
  for (let row = 0; row < n; row++) {
    const y = row * t
    const s = g.createLinearGradient(0, y, 0, y + t * 0.3)
    s.addColorStop(0, 'rgba(0,0,0,.34)')
    s.addColorStop(1, 'rgba(0,0,0,0)')
    g.fillStyle = s
    g.fillRect(0, y, SIZE, t * 0.3)
  }
}

function plaster(e: Easel, light: number, rough: number) {
  const { g, h, r } = e
  fill(e, `hsl(44 9% ${light}%)`, grey(128))
  for (let i = 0; i < 7000; i++) {
    const [x, y] = [r() * SIZE, r() * SIZE]
    g.fillStyle = `hsl(44 9% ${light + r() * 12 - 6}% / .3)`
    g.fillRect(x, y, 3, 3)
    h.fillStyle = grey(128 + (r() - 0.5) * rough, 0.5)
    h.fillRect(x, y, 3, 3)
  }
}

function weatherStain({ g, r }: Easel, colour: string, count: number) {
  for (let i = 0; i < count; i++) {
    const [y, size] = [r() * SIZE, 12 + r() * 46]
    wrapped(r() * SIZE, size, (x) => {
      const s = g.createRadialGradient(x, y, 0, x, y, size)
      s.addColorStop(0, colour)
      s.addColorStop(1, 'rgba(0,0,0,0)')
      g.fillStyle = s
      g.fillRect(x - size, y - size, size * 2, size * 2)
    })
  }
}

const BEAM = 26
function beams({ g, h, r }: Easel) {
  const beam = (x0: number, y0: number, x1: number, y1: number, wide = BEAM) => {
    const long = Math.hypot(x1 - x0, y1 - y0)
    for (const c of [g, h]) {
      c.save()
      c.translate(x0, y0)
      c.rotate(Math.atan2(y1 - y0, x1 - x0))
      c.fillStyle = c === g ? `hsl(26 24% ${13 + r() * 5}%)` : grey(205)
      c.fillRect(0, -wide / 2, long, wide)
      for (let i = 0; i < 26; i++) {
        c.fillStyle = c === g ? `hsl(28 22% ${10 + r() * 18}% / .5)` : grey(150 + r() * 90, 0.5)
        c.fillRect(r() * long * 0.7, (r() - 0.5) * wide * 0.9, long * 0.3, 1.5)
      }
      c.restore()
    }
  }
  // Curved braces first, then the posts and rails over them.
  beam(0, 330, 120, 500, 18)
  beam(SIZE, 330, SIZE - 120, 500, 18)
  for (const x of [0, SIZE]) beam(x, 0, x, SIZE)
  for (const x of [128, 384]) beam(x, 0, x, SIZE, 18)
  beam(0, 8, SIZE, 8)
  beam(0, SIZE - 6, SIZE, SIZE - 6)
  beam(0, 372, SIZE, 372, 16)
}

const WALL_BASE: Record<Wall, (e: Easel) => void> = {
  red: (e) => bricks(e, { tones: [[10, 39, 35], [12, 37, 38], [8, 36, 32]], vary: 9, mortar: '#94877b' }),
  old: (e) => {
    bricks(e, OLD)
    weatherStain(e, 'rgba(70,60,40,.16)', 9)
  },
  buff: (e) => bricks(e, { tones: [[38, 27, 55], [34, 29, 51], [42, 22, 59]], vary: 10, mortar: '#b7ad9a' }),
  brown: (e) => bricks(e, { tones: [[16, 34, 34], [20, 30, 40], [10, 34, 30], [24, 26, 28]], vary: 12, mortar: '#8d8378' }),
  flint: (e) => {
    const { g, h, r } = e
    fill(e, '#a59c89', grey(70))
    // Knapped nodules: dark and glassy, white-skinned, or brown.
    for (let i = 0; i < 1500; i++) {
      const [y, a, b, turn] = [r() * SIZE, 5 + r() * 8, 4 + r() * 5, r() * 3.1]
      const kind = r()
      const tone = kind < 0.45 ? `hsl(215 7% ${30 + r() * 18}%)` : kind < 0.78 ? `hsl(44 11% ${54 + r() * 18}%)` : `hsl(34 17% ${40 + r() * 16}%)`
      wrapped(r() * SIZE, 14, (x) => {
        for (const [c, style] of [[g, tone], [h, grey(150 + (i % 90))]] as const) {
          c.fillStyle = style
          c.beginPath()
          c.ellipse(x, y, a, b, turn, 0, 7)
          c.fill()
        }
      })
    }
    // Courses of brick to tie it together.
    bricks(e, OLD, 0, 0, SIZE, COURSE * 2)
  },
  render: (e) => {
    plaster(e, 85, 60)
    weatherStain(e, 'rgba(120,112,84,.13)', 12)
  },
  timber: (e) => {
    plaster(e, 82, 40)
    weatherStain(e, 'rgba(120,100,60,.16)', 10)
    beams(e)
  },
  hung: (e) =>
    rows(e, 20, 32, (r) => `hsl(${12 + r() * 9} ${29 + r() * 13}% ${28 + r() * 13}%)`, { round: true }),
  boards: (e) => {
    const { g, h, r } = e
    fill(e, '#e2dfd8', grey(128))
    const t = SIZE / 15
    for (let y = 0; y < SIZE; y += t) {
      const light = 86 + r() * 7
      g.fillStyle = `hsl(42 9% ${light}%)`
      g.fillRect(0, y, SIZE, t)
      for (let i = 0; i < 14; i++) {
        g.fillStyle = `hsl(40 10% ${light - 12 + r() * 14}% / .35)`
        g.fillRect(0, y + r() * t, SIZE, 1)
      }
      g.fillStyle = 'rgba(0,0,0,.42)'
      g.fillRect(0, y, SIZE, 3)
      const s = h.createLinearGradient(0, y, 0, y + t)
      s.addColorStop(0, grey(30))
      s.addColorStop(0.1, grey(70))
      s.addColorStop(1, grey(220))
      h.fillStyle = s
      h.fillRect(0, y, SIZE, t)
    }
  },
}

type Frame = { x: number; y: number; w: number; t: number; across: number[]; down: number[]; bar: number; colour: string; over: 'brick' | 'arch' | 'beam' | 'none'; sill: string }
const SASH: Frame = { x: 178, y: 112, w: 156, t: 236, across: [1, 1], down: [1, 1], bar: 9, colour: '#f1eee6', over: 'brick', sill: '#cfc8ba' }
const COTTAGE: Frame = { x: 164, y: 146, w: 184, t: 190, across: [1, 1, 1, 1], down: [1, 1, 1], bar: 6, colour: '#ece7da', over: 'arch', sill: '#8d7a68' }
const MODERN: Frame = { x: 132, y: 130, w: 248, t: 206, across: [1, 1.5, 1], down: [1, 2.6], bar: 9, colour: '#f7f7f4', over: 'none', sill: '#e7e5df' }
const LEADED: Frame = { x: 146, y: 140, w: 220, t: 214, across: [1, 1, 1, 1, 1, 1], down: [1, 1, 1, 1], bar: 4, colour: '#2a211b', over: 'beam', sill: '#2a211b' }
const FRAMES: Record<Wall, Frame> = {
  red: SASH,
  old: COTTAGE,
  buff: MODERN,
  brown: MODERN,
  flint: COTTAGE,
  render: { ...COTTAGE, over: 'none', sill: '#d8d2c4' },
  timber: LEADED,
  hung: { ...MODERN, x: 150, w: 212 },
  boards: { ...MODERN, x: 142, w: 228 },
}

/** A window in the middle of the bay; gives back its frame and its panes. */
function opening(e: Easel, f: Frame, wall: Wall): { frame: number[]; panes: number[][] } {
  const { g, h } = e
  const { x, y, w, t, bar } = f
  if (wall === 'flint') bricks(e, OLD, x - 34, y - 34, w + 68, t + 60)
  if (f.over === 'brick' || f.over === 'arch') {
    // Bricks on end over the top, a little fanned where it is an arch.
    const n = Math.round((w + 24) / 13)
    for (let k = 0; k < n; k++) {
      const [bx, lean] = [x - 12 + ((w + 24) * k) / n, f.over === 'arch' ? (k / (n - 1) - 0.5) * 0.5 : 0]
      const lift = f.over === 'arch' ? 9 * (1 - (k / (n - 1) - 0.5) ** 2 * 4) : 0
      for (const [c, style] of [[g, `hsl(12 46% ${36 + e.r() * 9}%)`], [h, grey(205)]] as const) {
        c.save()
        c.translate(bx + 6, y - 4)
        c.rotate(lean)
        c.fillStyle = style
        c.fillRect(-5.5, -32 - lift, 11, 32 + lift)
        c.restore()
      }
    }
  }
  if (f.over === 'beam') fill(e, '#2a211b', grey(215), x - 22, y - 24, w + 44, 22)
  fill(e, 'rgba(0,0,0,.42)', grey(40), x - 5, y - 5, w + 10, t + 10)
  fill(e, f.colour, grey(110), x, y, w, t)
  const spread = (from: number, long: number, shares: number[]) => {
    const room = long - bar * (shares.length + 1)
    const all = shares.reduce((a, b) => a + b, 0)
    let at = from + bar
    return shares.map((s) => {
      const span = [at, (room * s) / all]
      at += span[1] + bar
      return span
    })
  }
  const panes = spread(y, t, f.down).flatMap(([py, ph]) => spread(x, w, f.across).map(([px, pw]) => [px, py, pw, ph]))
  const s = g.createLinearGradient(0, y, 0, y + t)
  s.addColorStop(0, '#8fa9bd')
  s.addColorStop(0.5, '#34424e')
  s.addColorStop(1, '#1d262d')
  for (const [px, py, pw, ph] of panes) {
    g.fillStyle = s
    g.fillRect(px, py, pw, ph)
    h.fillStyle = grey(60)
    h.fillRect(px, py, pw, ph)
  }
  // Curtains, just seen at each side.
  g.fillStyle = 'rgba(226,214,190,.28)'
  for (const [px, py, pw, ph] of panes) {
    const [from, to] = [Math.max(px, x), Math.min(px + pw, x + w * 0.2)]
    if (to > from) g.fillRect(from, py, to - from, ph)
    const back = Math.max(px, x + w * 0.8)
    if (px + pw > back) g.fillRect(back, py, px + pw - back, ph)
  }
  fill(e, f.sill, grey(255), x - 11, y + t, w + 22, 12)
  // The wall is darker under a sill.
  g.fillStyle = 'rgba(0,0,0,.16)'
  g.fillRect(x - 8, y + t + 12, w + 16, 7)
  return { frame: [x - 11, y - 5, w + 22, t + 17], panes }
}

function straw({ g, h, r }: Easel, top: number, bottom: number) {
  for (let i = 0; i < 9000; i++) {
    const y = top + r() * (bottom - top)
    const long = 14 + r() * 46
    const light = 30 + r() * 26
    const lean = (r() - 0.5) * 5
    wrapped(r() * SIZE, 6, (x) => {
      for (const [c, style] of [[g, `hsl(${36 + r() * 9} ${20 + r() * 14}% ${light}% / .55)`], [h, grey(light * 4.2, 0.5)]] as const) {
        c.strokeStyle = style
        c.lineWidth = 1.3
        c.beginPath()
        c.moveTo(x, y)
        c.lineTo(x + lean, y + long)
        c.stroke()
      }
    })
  }
}

const ROOF: Record<Roof, (e: Easel) => void> = {
  clay: (e) => {
    rows(e, 22, 32, (r) => `hsl(${11 + r() * 10} ${38 + r() * 14}% ${29 + r() * 13}%)`)
    weatherStain(e, 'rgba(40,30,24,.18)', 7)
  },
  mossy: (e) => {
    rows(e, 22, 32, (r) => `hsl(${14 + r() * 14} ${24 + r() * 16}% ${24 + r() * 15}%)`)
    weatherStain(e, 'rgba(92,96,48,.34)', 16)
    weatherStain(e, 'rgba(190,184,150,.16)', 12)
  },
  slate: (e) => rows(e, 34, 43, (r) => `hsl(${212 + r() * 24} ${6 + r() * 8}% ${26 + r() * 12}%)`),
  pantile: (e) => {
    const { g, h } = e
    rows(e, 57, 51, (r) => `hsl(${14 + r() * 8} ${22 + r() * 10}% ${27 + r() * 8}%)`)
    // Rolled across, so that each tile is a wave.
    const w = SIZE / 10
    for (let x = 0; x < SIZE; x += w) {
      for (const [c, dark, light] of [[g, 'rgba(0,0,0,.34)', 'rgba(255,235,215,.16)'], [h, 'rgba(0,0,0,.65)', 'rgba(255,255,255,.55)']] as const) {
        const s = c.createLinearGradient(x, 0, x + w, 0)
        s.addColorStop(0, dark)
        s.addColorStop(0.55, light)
        s.addColorStop(1, dark)
        c.fillStyle = s
        c.fillRect(x, 0, w, SIZE)
      }
    }
  },
  thatch: (e) => {
    fill(e, 'hsl(38 22% 36%)', grey(110))
    straw(e, -50, SIZE)
    weatherStain(e, 'rgba(66,60,40,.26)', 14)
    weatherStain(e, 'rgba(206,190,150,.16)', 8)
  },
  // The cap along the top: cut to points at its lower edge, and pegged.
  ridge: (e) => {
    const { g, h, r } = e
    fill(e, 'hsl(40 24% 42%)', grey(150))
    straw(e, -40, SIZE)
    const n = 8
    const w = SIZE / n
    for (const [c, style] of [[g, 'hsl(36 20% 27%)'], [h, grey(40)]] as const) {
      c.fillStyle = style
      for (let k = 0; k < n; k++) {
        c.beginPath()
        c.moveTo(k * w, 380)
        c.lineTo((k + 0.5) * w, SIZE)
        c.lineTo(k * w, SIZE)
        c.moveTo((k + 1) * w, 380)
        c.lineTo((k + 0.5) * w, SIZE)
        c.lineTo((k + 1) * w, SIZE)
        c.fill()
      }
    }
    for (const [c, style] of [[g, 'hsl(34 26% 22%)'], [h, grey(235)]] as const) {
      c.strokeStyle = style
      c.lineWidth = 5
      for (const y of [120, 300]) {
        c.beginPath()
        c.moveTo(0, y)
        c.lineTo(SIZE, y)
        c.stroke()
      }
      for (let k = 0; k < n; k++)
        for (const flip of [0, 1]) {
          c.beginPath()
          c.moveTo((k + flip) * w, 120)
          c.lineTo((k + 1 - flip) * w, 300)
          c.stroke()
        }
    }
    g.fillStyle = `rgba(0,0,0,${0.02 * r()})`
  },
}

/** Pictures of colour, and beside them which way each point faces (red and
 * green), how rough it is (blue) and whether it is a window pane (alpha). */
class Stack {
  private colour: Uint8Array
  private about: Uint8Array
  private easel: Easel
  constructor(private layers: number) {
    this.colour = new Uint8Array(layers * SIZE * SIZE * 4)
    this.about = new Uint8Array(layers * SIZE * SIZE * 4)
    this.easel = { g: canvas(SIZE)[1], h: canvas(SIZE)[1], r: rng(1) }
  }
  /** Start on a layer's picture. */
  paint(seed: number, draw: (e: Easel) => void) {
    this.easel.r = rng(seed)
    draw(this.easel)
  }
  /** Keep what is painted as a layer, its first row at the bottom. */
  keep(layer: number, deep: number, { frame, panes }: { frame: number[]; panes: number[][] } = { frame: [0, 0, 0, 0], panes: [] }) {
    const { g, h } = this.easel
    const from = g.getImageData(0, 0, SIZE, SIZE).data
    const up = h.getImageData(0, 0, SIZE, SIZE).data
    const start = layer * SIZE * SIZE * 4
    const row = SIZE * 4
    const within = ([x, y, w, t]: number[], i: number, j: number) => i >= x && i < x + w && j >= y && j < y + t
    const k = deep / 255
    for (let y = 0; y < SIZE; y++) {
      this.colour.set(from.subarray(y * row, (y + 1) * row), start + (SIZE - 1 - y) * row)
      const [above, below] = [((y + SIZE - 1) % SIZE) * row, ((y + 1) % SIZE) * row]
      for (let x = 0; x < SIZE; x++) {
        const [left, right] = [((x + SIZE - 1) % SIZE) * 4, ((x + 1) % SIZE) * 4]
        const dx = (up[y * row + left] - up[y * row + right]) * k
        const dy = (up[below + x * 4] - up[above + x * 4]) * k
        const l = Math.sqrt(dx * dx + dy * dy + 1)
        const o = start + (SIZE - 1 - y) * row + x * 4
        this.about[o] = (dx / l) * 127 + 128
        this.about[o + 1] = (dy / l) * 127 + 128
        const framed = panes.length > 0 && within(frame, x, y)
        this.about[o + 2] = framed ? 125 : 235
        if (framed && panes.some((p) => within(p, x, y))) {
          this.about[o + 2] = 25
          this.about[o + 3] = 255
        }
      }
    }
  }
  textures() {
    return [this.colour, this.about].map((data, n) => {
      const t = new THREE.DataArrayTexture(data, SIZE, SIZE, this.layers)
      if (!n) t.colorSpace = THREE.SRGBColorSpace
      t.wrapS = t.wrapT = THREE.RepeatWrapping
      t.minFilter = THREE.LinearMipmapLinearFilter
      t.magFilter = THREE.LinearFilter
      t.generateMipmaps = true
      t.anisotropy = 8
      t.needsUpdate = true
      return t
    })
  }
}

/** How lit up windows are: `World.setHour` sets it. */
export const WINDOWS = { lit: { value: 0 } }

/** Rooms are drawn behind the panes as far as the first of these, metres, and
 * are gone by the second, where a pane is only a few dots. */
const ROOMS_M = [40, 90]

/**
 * What is behind a window. Nothing is built there: each point of a pane
 * follows its line of sight to the walls of a box, one for each bay, and to a
 * few flat things standing in it. `luck` makes every room its own.
 */
const ROOM = `
  float luckOf(vec3 at, float n) {
    vec3 p = fract((at + n * 7.31) * vec3(.1031, .1130, .0973));
    p += dot(p, p.yzx + 33.33);
    return fract((p.x + p.y) * p.z);
  }
  float within(vec2 p, vec2 low, vec2 high) {
    vec2 on = step(low, p) * step(p, high);
    return on.x * on.y;
  }
  vec3 hueOf(float luck) {
    vec3 hue = .5 + .5 * cos(6.2832 * (luck + vec3(0., .36, .68)));
    return mix(vec3(dot(hue, vec3(.33))), hue, .38) * (.22 + .4 * fract(luck * 13.));
  }
  // Most homes are cream, white or grey; a few are not.
  vec3 paintOf(float luck) {
    float tone = fract(luck * 17.);
    vec3 plain = mix(vec3(.8, .72, .56), vec3(.66, .68, .68), tone) * (.75 + .25 * fract(luck * 29.));
    return luck < .68 ? plain : mix(plain, hueOf(tone), .75);
  }
  // The room is 3.3 by 2.6 m; 'from' is where on the wall, 'way' the line of sight.
  vec3 roomAt(vec2 from, vec3 way, vec3 at) {
    float deep = 2.6 + 2.4 * luckOf(at, 1.);
    vec3 size = vec3(3.3, 2.6, deep);
    vec3 p = vec3(from * size.xy, 0.);
    way.z = max(way.z, .02);
    vec3 far = (step(0., way) * size - p) / (way + vec3(equal(way, vec3(0.))) * 1e-4);
    float t = min(far.x, min(far.y, far.z));
    vec3 q = p + way * t;
    vec3 paint = paintOf(luckOf(at, 2.));
    float dye = luckOf(at, 3.);
    vec3 cloth = dye < .55 ? mix(vec3(.85, .8, .68), vec3(.5, .47, .42), dye * 2.) : hueOf(fract(dye * 9.));
    vec3 wood = mix(vec3(.2, .1, .045), vec3(.42, .27, .14), luckOf(at, 4.));
    float side = step(.5, luckOf(at, 5.));
    vec3 c;
    if (t == far.z) {
      c = paint;
      float x = mix(q.x, 3.3 - q.x, side);
      float kind = luckOf(at, 6.);
      if (kind < .3) {
        // Shelves of books.
        vec2 b = vec2(x - 1.1, q.y);
        vec2 slot = vec2(floor(b.x / .055), floor(b.y / .34));
        float up = fract(b.y / .34);
        vec3 book = hueOf(luckOf(vec3(slot, at.z), 7.));
        vec3 shelf = up < .1 || up > .72 + .2 * luckOf(vec3(slot, at.x), 8.) ? wood * .6 : book;
        c = mix(c, shelf, within(b, vec2(0.), vec2(1.2, 2.05)));
      } else {
        // A picture or two, and perhaps a door.
        vec2 wide = vec2(.22 + .3 * luckOf(at, 9.), .2 + .16 * luckOf(at, 10.));
        vec2 mid = vec2(1.3 + .5 * kind, 1.55);
        c = mix(c, wood * .5, within(vec2(x, q.y), mid - wide - .04, mid + wide + .04));
        c = mix(c, mix(hueOf(luckOf(at, 11.)), vec3(.8), .2 + .5 * step(mid.y, q.y)), within(vec2(x, q.y), mid - wide, mid + wide));
        if (kind > .6) c = mix(c, mix(vec3(.6), wood, luckOf(at, 12.)), within(vec2(x, q.y), vec2(2.4, 0.), vec2(3.1, 2.)));
      }
    } else if (t == far.y) c = way.y > 0. ? vec3(.8) : mix(wood, cloth * .5, step(.5, luckOf(at, 13.)));
    else {
      c = paint * .8;
      // A wardrobe or a picture against the side wall.
      float kind = luckOf(vec3(at.xy, at.z + step(0., way.x)), 19.);
      if (kind < .4) c = mix(c, mix(wood, vec3(.6), step(.25, kind)) * (.7 + .3 * step(.02, abs(q.z - 1.6))), within(q.zy, vec2(1., 0.), vec2(2.2, 1.95)));
      else if (kind < .8) {
        c = mix(c, wood * .5, within(q.zy, vec2(1.05, 1.2), vec2(1.75, 1.8)));
        c = mix(c, hueOf(kind * 2.), within(q.zy, vec2(1.1, 1.25), vec2(1.7, 1.75)));
      }
    }
    // Darker away from the window, and in the corners.
    vec3 gap = min(q, size - q);
    vec2 near = t == far.z ? gap.xy : t == far.y ? gap.xz : gap.yz;
    c *= mix(1., .32, q.z / 5.) * (.62 + .38 * smoothstep(0., .5, min(near.x, near.y)));
    // A sofa, a table or a bed end, part of the way in.
    vec3 f = p + way * (deep * .62 - p.z) / way.z;
    float x = mix(f.x, 3.3 - f.x, side);
    float high = .55 + .5 * luckOf(at, 14.);
    if (within(vec2(x, f.y), vec2(.5, 0.), vec2(2.1, high)) > 0.) c = cloth * (.55 + .2 * step(high - .12, f.y));
    // A lamp beside it.
    if (luckOf(at, 15.) < .6) {
      vec2 l = vec2(x - 2.45, f.y - 1.45);
      if (abs(l.x) < .02 && l.y < 0.) c = vec3(.05);
      if (abs(l.y) < .15 && abs(l.x) < .21 - .5 * l.y * .5) c = vec3(.95, .8, .5);
    }
    // Curtains, a blind or neither, just inside the glass.
    vec2 g = from + way.xy / way.z * .1 / size.xy;
    float drawn = luckOf(at, 16.);
    float open = drawn < .08 ? 0. : mix(.1, .3, luckOf(at, 17.));
    if (drawn < .7) {
      if (abs(g.x - .5) > open) c = cloth * (1. + .25 * sin(g.x * 130. + 3. * sin(g.x * 37.)));
    } else if (drawn < .85 && g.y > mix(.42, .8, luckOf(at, 18.)))
      c = mix(vec3(.6, .57, .5), cloth, .3) * (.85 + .15 * step(.4, fract(g.y * 40.)));
    // Net curtains.
    if (luckOf(at, 20.) < .15) c = mix(c, vec3(.8), g.y < mix(.55, 1., step(.07, luckOf(at, 20.))) ? .6 + .08 * sin(g.x * 190.) : 0.);
    return c;
  }`

/**
 * A stack of walls or roofs. Vertex colours paint each house its own shade,
 * but not its window frames, and light different windows in each.
 */
function stacked([colour, about]: THREE.Texture[]): THREE.MeshStandardMaterial {
  // Stands in for the stacks, which Three.js itself has no place for, so that
  // it works out where on them each point is.
  const place = new THREE.DataTexture(new Uint8Array([128, 128, 255, 255]), 1, 1)
  place.needsUpdate = true
  const m = new THREE.MeshStandardMaterial({
    map: place,
    normalMap: place,
    normalScale: new THREE.Vector2(0.9, 0.9),
    side: THREE.DoubleSide,
    vertexColors: true,
    envMapIntensity: 0.5,
  })
  m.onBeforeCompile = (s) => {
    s.uniforms.lit = WINDOWS.lit
    s.uniforms.colours = { value: colour }
    s.uniforms.abouts = { value: about }
    s.fragmentShader = s.fragmentShader
      .replace(
        '#include <common>',
        `#include <common>
        uniform float lit;
        uniform mediump sampler2DArray colours, abouts;
        ${ROOM}`,
      )
      .replace(
        '#include <map_fragment>',
        `vec3 spot = vec3(vMapUv, floor(vMapUv.x / ${LAYER_U}.));
        vec4 about = texture(abouts, spot);
        diffuseColor.rgb *= texture(colours, spot).rgb;`,
      )
      .replace('#include <color_fragment>', 'diffuseColor.rgb *= mix(vec3(1.), vColor.rgb, smoothstep(.55, .85, about.b));')
      .replace('#include <roughnessmap_fragment>', 'float roughnessFactor = about.b;')
      .replace(
        '#include <normal_fragment_maps>',
        `vec3 facing = vec3(about.rg * 2. - 1., 0.);
        facing.z = sqrt(max(.01, 1. - dot(facing.xy, facing.xy)));
        facing.xy *= normalScale;
        // Whole numbers, or the tiniest unevenness across a wall changes the luck.
        vec3 whose = vec3(floor(vMapUv), floor(vColor.r * 997. + .5));
        float seen = about.a * (1. - smoothstep(${ROOMS_M[0]}., ${ROOMS_M[1]}., length(vViewPosition)));
        vec3 room = vec3(.5);
        if (seen > 0.) {
          vec3 up = (viewMatrix * vec4(0., 1., 0., 0.)).xyz;
          vec3 along = normalize(cross(up, normal));
          along *= dot(along, tbn[0]) < 0. ? -1. : 1.;
          vec3 sight = -normalize(vViewPosition);
          room = roomAt(fract(vMapUv), vec3(dot(sight, along), dot(sight, up), -dot(sight, normal)), whose);
          diffuseColor.rgb = mix(diffuseColor.rgb, room * .7, seen);
        }
        normal = normalize(tbn * facing);`,
      )
      .replace(
        '#include <emissivemap_fragment>',
        `if (lit > 0.) {
          float luck = luckOf(whose, 0.);
          float on = step(1. - .6 * lit, luck);
          totalEmissiveRadiance += about.a * on * mix(vec3(1., .52, .2), vec3(1., .74, .45), fract(luck * 31.)) * (.5 + lit * 1.6) * (.6 + .5 * fract(luck * 57.)) * mix(vec3(1.), room * 2.2, seen);
        }`,
      )
  }
  m.customProgramCacheKey = () => 'stacked'
  return m
}

const DEEP: Partial<Record<Wall | Roof, number>> = { render: 0.8, boards: 1.6, flint: 1.6, thatch: 1.6, ridge: 1.5, slate: 1.1, pantile: 1.3 }

/** What `houses.ts` calls `walls` and `roofs`. */
export function facades(): Record<'walls' | 'roofs', THREE.MeshStandardMaterial> {
  const walls = new Stack(WALLS.length * 2)
  WALLS.forEach((wall, i) => {
    walls.paint(i + 1, WALL_BASE[wall])
    walls.keep(i * 2 + 1, DEEP[wall] ?? 1.2)
    walls.paint(i + 31, (e) => walls.keep(i * 2, DEEP[wall] ?? 1.2, opening(e, FRAMES[wall], wall)))
  })
  const roofs = new Stack(ROOFS.length)
  ROOFS.forEach((roof, i) => {
    roofs.paint(i + 61, ROOF[roof])
    roofs.keep(i, DEEP[roof] ?? 1.5)
  })
  return { walls: stacked(walls.textures()), roofs: stacked(roofs.textures()) }
}
