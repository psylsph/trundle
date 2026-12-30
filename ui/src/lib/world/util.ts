// Shared by the page and the worker that builds the scenery: no Three.js here.

export type Point = number[]

/** The side of a square of scenery, metres (`scene.rs`). */
export const SQUARE = 240

export const rng = (seed: number) => () => {
  seed = (seed + 0x6d2b79f5) | 0
  let t = Math.imul(seed ^ (seed >>> 15), 1 | seed)
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296
}

/** 0..1 from a place, to the nearest metre: the same every ride. */
export function hash(x: number, y: number, salt = 0): number {
  let h =
    Math.imul(Math.round(x), 374761393) ^
    Math.imul(Math.round(y), 668265263) ^
    Math.imul(salt + 1, 982451653)
  h = Math.imul(h ^ (h >>> 13), 1274126177)
  return ((h ^ (h >>> 16)) >>> 0) / 4294967296
}

export const clamp = (v: number, a: number, b: number) => Math.min(b, Math.max(a, v))
export const lerp = (a: number, b: number, t: number) => a + (b - a) * t
export function smooth(a: number, b: number, v: number): number {
  const t = clamp((v - a) / (b - a), 0, 1)
  return t * t * (3 - 2 * t)
}

/** Smooth noise, 0..1. */
export function noise(x: number, y: number, salt = 0): number {
  const i = Math.floor(x)
  const j = Math.floor(y)
  const ease = (t: number) => t * t * (3 - 2 * t)
  const u = ease(x - i)
  const v = ease(y - j)
  return lerp(
    lerp(hash(i, j, salt), hash(i + 1, j, salt), u),
    lerp(hash(i, j + 1, salt), hash(i + 1, j + 1, salt), u),
    v,
  )
}

export const fbm = (x: number, y: number, salt = 0) =>
  noise(x, y, salt) * 0.55 +
  noise(x * 2.1, y * 2.1, salt + 1) * 0.3 +
  noise(x * 4.3, y * 4.3, salt + 2) * 0.15

/** Whether a place is in a shape, however many dents it has. */
export function inside(ring: Point[], x: number, y: number): boolean {
  let is = false
  ring.forEach((p, i) => {
    const q = ring[(i + 1) % ring.length]
    if (p[1] > y !== q[1] > y && x < ((q[0] - p[0]) * (y - p[1])) / (q[1] - p[1]) + p[0]) is = !is
  })
  return is
}

/** Triangles for one material, ready to cross from the worker. */
export interface Mesh {
  position: Float32Array
  normal: Float32Array
  uv: Float32Array
  color: Float32Array
  index: Uint32Array
}

/** Collects triangles into one mesh. */
export class Mesher {
  p: number[] = []
  n: number[] = []
  u: number[] = []
  c: number[] = []
  i: number[] = []
  vert(p: Point, n: Point, u: Point = [0, 0], c: Point = [1, 1, 1]): number {
    this.p.push(p[0], p[1], p[2])
    this.n.push(n[0], n[1], n[2])
    this.u.push(u[0], u[1])
    this.c.push(c[0], c[1], c[2])
    return this.p.length / 3 - 1
  }
  /** One part of the way from `a` to `b`, already in. */
  between(a: number, b: number, t: number): number {
    const mix = (v: number[], size: number) =>
      Array.from({ length: size }, (_, k) => lerp(v[a * size + k], v[b * size + k], t))
    return this.vert(mix(this.p, 3), mix(this.n, 3), mix(this.u, 2), mix(this.c, 3))
  }
  quad(a: number, b: number, c: number, d: number) {
    this.i.push(a, b, c, a, c, d)
  }
  build(): Mesh {
    return {
      position: new Float32Array(this.p),
      normal: new Float32Array(this.n),
      uv: new Float32Array(this.u),
      color: new Float32Array(this.c),
      index: new Uint32Array(this.i),
    }
  }
}
