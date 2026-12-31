// What a ride sounds like: wind, tyres and the freewheel, all made here and
// following the speed. Off unless asked for, and the ride never waits for it.
import type { Frame } from './types'
import { clamp, rng } from './world/util'
import { AIR, type Air } from './world/weather'

export type Loudness = 'off' | 'quiet' | 'normal' | 'loud'
const MASTER: Record<Loudness, number> = { off: 0, quiet: 0.3, normal: 0.65, loud: 1.3 }

/** What there is to hear. */
export interface Heard {
  /** Metres a second; 0 while paused. */
  speed: number
  coasting: boolean
  surface: Frame['snap']['surface']
  /** How hard it rains, and how much snow lies, 0 to 1. */
  rain: number
  snow: number
}

/** How loud each sound is, 0 to 2 or so, and how high, hertz. */
export interface Mix {
  wind: number
  windHz: number
  tyre: number
  tyreHz: number
  /** Loose stones, or earth, under the wheels. */
  loose: number
  looseHz: number
  /** Clicks a second; 0 for none. */
  clicks: number
  rain: number
}

/** Too little for a rider's legs: they have stopped pedalling. */
const COASTING_W = 5
/** Clicks for each metre rolled: 24 for a turn of the wheel. */
const CLICKS_A_METRE = 24 / 2.1
/** Slower than this the freewheel cannot be heard. */
const ROLLING = 0.8

export function heard({ snap, tel, debug }: Pick<Frame, 'snap' | 'tel' | 'debug'>, { rain, snow }: Air = AIR.clear): Heard {
  return {
    speed: debug.paused ? 0 : snap.speed,
    coasting: tel.power_w < COASTING_W,
    surface: snap.surface,
    rain: debug.paused ? 0 : rain,
    snow,
  }
}

const LOOSE = {
  paved: [0, 1000],
  fineGravel: [0.6, 2600],
  gravel: [1.3, 2100],
  ground: [0.8, 800],
} as const

export function mixOf({ speed, coasting, surface, rain, snow }: Heard): Mix {
  const v = clamp(speed, 0, 25)
  // Snow creaks and crunches under the tyres, and dulls all the rest.
  const [loose, looseHz] = snow && surface === 'paved' ? [0.45 * snow, 950] : LOOSE[surface]
  const rolling = clamp(v / 8, 0, 1.3)
  return {
    // Hardly there at walking pace, and most of what is heard downhill.
    wind: 0.75 * (1 - 0.3 * snow) * clamp(v / 16, 0, 1.2) ** 1.5,
    windHz: 180 + 65 * v,
    // Hissing, on a wet road.
    tyre: (surface === 'paved' ? 0.5 * (1 + 0.5 * rain) * (1 - 0.6 * snow) : 0.25) * rolling,
    tyreHz: (220 + 38 * v) * (surface === 'paved' ? 1 + 2.2 * rain : 1),
    loose: loose * rolling,
    looseHz,
    clicks: coasting && v > ROLLING ? v * CLICKS_A_METRE : 0,
    rain: 0.4 * rain,
  }
}

/** Freewheel recordings are made for these many clicks a second, each half as
 * many again as the last, and played a little faster or slower between them. */
const BANDS = [12, 18, 27, 40, 60, 90, 135, 200]
export function bandOf(clicks: number): number {
  const off = (band: number) => Math.abs(Math.log(band / clicks))
  return BANDS.reduce((best, b, i) => (off(b) < off(BANDS[best]) ? i : best), 0)
}

type Samples = Float32Array<ArrayBuffer>

/** Noise that runs on from its end to its start with no seam. */
function noise(rate: number, seconds: number, seed: number): Samples {
  const r = rng(seed)
  const [n, seam] = [Math.floor(rate * seconds), Math.floor(rate * 0.2)]
  const all = new Float32Array(n + seam)
  // Pink: softer the higher, like most of what is heard outdoors.
  let [a, b, c] = [0, 0, 0]
  for (let i = 0; i < all.length; i++) {
    const w = r() * 2 - 1
    a = 0.99765 * a + w * 0.099046
    b = 0.963 * b + w * 0.2965164
    c = 0.57 * c + w * 1.0526913
    all[i] = (a + b + c + w * 0.1848) * 0.16
  }
  const out = all.slice(0, n)
  for (let i = 0; i < seam; i++) {
    const t = (i / seam) * (Math.PI / 2)
    out[i] = all[i] * Math.sin(t) + all[n + i] * Math.cos(t)
  }
  return out
}

/** Stones thrown and crushed: many short knocks, some louder. */
function stones(rate: number, seconds: number, seed: number): Samples {
  const r = rng(seed)
  const out = new Float32Array(Math.floor(rate * seconds))
  for (let k = 0; k < seconds * 170; k++) {
    const [at, loud] = [Math.floor(r() * out.length), 0.06 + 0.5 * r() ** 5]
    const length = rate * (0.003 + 0.012 * r())
    for (let i = 0; i < length * 4; i++)
      out[(at + i) % out.length] += (r() * 2 - 1) * loud * Math.exp(-i / length)
  }
  return out
}

/** Rain all round, with the nearer drops told apart. */
function shower(rate: number, seconds: number, seed: number): Samples {
  const all = noise(rate, seconds, seed)
  const r = rng(seed + 50)
  for (let k = 0; k < seconds * 260; k++) {
    const [at, loud, length] = [Math.floor(r() * all.length), 0.04 + 0.3 * r() ** 6, rate * (0.0008 + 0.002 * r())]
    for (let i = 0; i < length * 4; i++) all[(at + i) % all.length] += (r() * 2 - 1) * loud * Math.exp(-i / length)
  }
  return all
}

/** Pawls on a ratchet: `clicks` a second, no two quite alike. */
export function ratchet(rate: number, clicks: number, seed: number): Samples {
  const r = rng(seed)
  const count = Math.round(clicks * 2)
  const out = new Float32Array(Math.round((count * rate) / clicks))
  for (let k = 0; k < count; k++) {
    const at = Math.floor(((k + (r() - 0.5) * 0.06) * out.length) / count) + out.length
    const [loud, pitch] = [0.75 + 0.25 * r(), 2900 + 350 * r()]
    for (let i = 0; i < rate * 0.007; i++) {
      const t = i / rate
      const ring = Math.sin(2 * Math.PI * pitch * t) + 0.5 * Math.sin(2 * Math.PI * pitch * 1.83 * t)
      out[(at + i) % out.length] += loud * 0.5 * ring * Math.exp(-t / 0.0011)
    }
  }
  return out
}

export interface Sounds {
  play: (heard: Heard, loudness: Loudness) => void
  stop: () => void
}

/** Seconds for a sound to follow a change most of the way. */
const EASE = 0.12

/** Everything that makes the sounds, in any kind of audio context. */
export function buildSounds(ctx: BaseAudioContext) {
  const master = ctx.createGain()
  master.gain.value = 0
  // Loud and fast together must not crackle.
  const limit = ctx.createDynamicsCompressor()
  limit.threshold.value = -9
  limit.ratio.value = 12
  limit.attack.value = 0.004
  master.connect(limit).connect(ctx.destination)

  const buffer = (...channels: Samples[]) => {
    const b = ctx.createBuffer(channels.length, channels[0].length, ctx.sampleRate)
    channels.forEach((c, i) => b.copyToChannel(c, i))
    return b
  }
  const loop = (b: AudioBuffer, to: AudioNode) => {
    const s = ctx.createBufferSource()
    s.buffer = b
    s.loop = true
    s.connect(to)
    s.start()
    return s
  }
  const voice = (b: AudioBuffer, type: BiquadFilterType, q: number) => {
    const [filter, gain] = [ctx.createBiquadFilter(), ctx.createGain()]
    filter.type = type
    filter.Q.value = q
    gain.gain.value = 0
    filter.connect(gain).connect(master)
    loop(b, filter)
    return { filter, gain }
  }
  const rate = ctx.sampleRate
  // A different wind in each ear.
  const wind = voice(buffer(noise(rate, 7, 1), noise(rate, 7, 2)), 'lowpass', 0.3)
  const tyre = voice(buffer(noise(rate, 5, 3)), 'bandpass', 0.8)
  const loose = voice(buffer(stones(rate, 4, 4)), 'bandpass', 0.5)
  const rain = voice(buffer(shower(rate, 6, 5), shower(rate, 6, 6)), 'highpass', 0.3)
  rain.filter.frequency.value = 700
  const wheel = ctx.createGain()
  wheel.gain.value = 0
  wheel.connect(master)
  const ratchets: AudioBuffer[] = []
  let clicking: { band: number; source: AudioBufferSourceNode } | null = null

  const ease = (p: AudioParam, to: number, over = EASE) => p.setTargetAtTime(to, ctx.currentTime, over)
  return {
    play(what: Heard, loudness: Loudness) {
      const m = mixOf(what)
      const t = ctx.currentTime
      const gust = 1 + 0.22 * Math.sin(t * 0.53) + 0.14 * Math.sin(t * 1.37 + 1)
      ease(master.gain, MASTER[loudness])
      ease(wind.gain.gain, m.wind * gust, 0.3)
      ease(wind.filter.frequency, m.windHz * gust, 0.3)
      ease(tyre.gain.gain, m.tyre)
      ease(tyre.filter.frequency, m.tyreHz)
      ease(loose.gain.gain, m.loose)
      ease(loose.filter.frequency, m.looseHz)
      ease(rain.gain.gain, m.rain, 0.6)
      ease(wheel.gain, m.clicks ? 0.3 : 0, m.clicks ? 0.03 : 0.015)
      if (!m.clicks) return
      const band = bandOf(m.clicks)
      if (clicking?.band !== band) {
        clicking?.source.stop()
        ratchets[band] ??= buffer(ratchet(rate, BANDS[band], 10 + band))
        clicking = { band, source: loop(ratchets[band], wheel) }
      }
      clicking.source.playbackRate.value = m.clicks / BANDS[band]
    },
    hush: () => ease(master.gain, 0, 0.05),
  }
}

/** Start the sounds, silent until something is played; null if there can be
 * none on this computer. */
export function startSounds(): Sounds | null {
  let ctx: AudioContext
  let made: ReturnType<typeof buildSounds>
  try {
    ctx = new AudioContext({ latencyHint: 'playback' })
    made = buildSounds(ctx)
  } catch {
    return null
  }
  // A page may have to be clicked before it is let make a sound.
  const wake = () => {
    if (ctx.state === 'suspended') ctx.resume().catch(() => {})
  }
  wake()
  addEventListener('pointerdown', wake)
  addEventListener('keydown', wake)
  return {
    play(what, loudness) {
      if (ctx.state === 'running') made.play(what, loudness)
    },
    stop() {
      removeEventListener('pointerdown', wake)
      removeEventListener('keydown', wake)
      if (ctx.state === 'running') made.hush()
      setTimeout(() => ctx.close().catch(() => {}), 300)
    },
  }
}
