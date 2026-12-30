// Faces: small shapes laid on the front of an egg of a head. Few triangles, as
// everyone on the pavement has one.
import * as THREE from 'three'

type Spot = [number, number, number]
/** A small rounded lump: its middle, half its size each way, and how far it is
 * turned round the way it faces. */
export interface Lump {
  at: Spot
  size: Spot
  tilt: number
}
export interface Face {
  /** Nose, ears and lids. */
  flesh: Lump[]
  brows: Lump[]
  whites: Lump[]
  pupils: Lump[]
  mouth: Lump[]
  /** Dark glasses, to wear instead of eyes. */
  glasses: Lump[]
}

/** The face of a head whose middle and half sizes these are, looking along x. */
export function faceOf([cx, cy, cz]: Spot, [rx, ry, rz]: Spot): Face {
  /** On the skin, `up` and `out` as shares of the head, sunk by `deep` metres. */
  const on = (up: number, out: number, deep = 0): Spot => [
    cx + rx * Math.sqrt(Math.max(0, 1 - up * up - out * out)) - deep,
    cy + ry * up,
    cz + rz * out,
  ]
  const both = (make: (s: number) => Lump) => [1, -1].map(make)
  return {
    flesh: [
      { at: on(-0.16, 0, 0), size: [0.013, 0.013, 0.0115], tilt: 0 },
      { at: on(0.06, 0, 0.002), size: [0.01, 0.028, 0.0075], tilt: 0 },
      ...both((s) => ({ at: [cx - rx * 0.12, cy - ry * 0.04, cz + s * rz * 1.0], size: [0.017, 0.027, 0.011], tilt: 0 })),
    ],
    brows: both((s) => ({ at: on(0.3, s * 0.42, 0.001), size: [0.006, 0.0045, 0.0165], tilt: 0 })),
    whites: both((s) => ({ at: on(0.08, s * 0.42, 0.004), size: [0.009, 0.0085, 0.0135], tilt: 0 })),
    pupils: both((s) => ({ at: on(0.08, s * 0.41, -0.0015), size: [0.005, 0.0068, 0.0066], tilt: 0 })),
    mouth: [{ at: on(-0.5, 0, 0.002), size: [0.006, 0.0055, 0.0215], tilt: 0 }],
    glasses: [
      ...both((s) => ({ at: on(0.0, s * 0.42, 0.002), size: [0.013, 0.019, 0.026], tilt: s * -0.08 })),
      { at: on(0.02, 0, -0.002), size: [0.008, 0.006, 0.02], tilt: 0 },
      // The arms, back to the ears.
      ...both((s) => ({ at: [cx + rx * 0.28, cy + ry * 0.02, cz + s * rz * 0.93], size: [0.055, 0.0045, 0.006], tilt: 0 })),
    ],
  }
}

export const lumps = (all: Lump[]): THREE.BufferGeometry[] =>
  all.map(({ at, size, tilt }) =>
    new THREE.SphereGeometry(1, 8, 5).scale(...size).rotateX(tilt).translate(...at),
  )
