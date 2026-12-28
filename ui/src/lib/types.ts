// TypeScript mirrors of the Rust types that cross the IPC boundary
// (src-tauri/src/lib.rs `Frame`, `MsgLog`, `RideCmd`). Kept hand-written and
// minimal: the UI only reads what it displays.

export interface Exit {
  segment: number
  /** "Forward" | "Reverse" — Rust `Dir` serialises as the variant name. */
  dir: string
  name: string | null
  dev_deg: number
  uturn: boolean
}

export interface JunctionView {
  node: number
  exits: Exit[]
  chosen: number | null
  locked: boolean
  distance_m: number
}

export interface Snapshot {
  /** [easting, northing] BNG metres. */
  position: [number, number]
  heading: number
  speed: number
  power: number
  cadence: number
  gradient_ahead: number
  distance: number
  junction: JunctionView | null
  trainer: { connected: boolean; simulated: boolean }
}

export interface ForceBreakdown {
  gravity: number
  rolling: number
  air: number
  drive: number
  brake: number
}

export interface DebugInfo {
  elev_m: number
  elev_smooth_m: number
  true_grade_pct: number
  scaled_grade_pct: number
  sent_grade_pct: number
  override_grade_pct: number | null
  forces: ForceBreakdown
  segment: number
  at_m: number
  paused: boolean
  braking: boolean
}

export interface Telemetry {
  power_w: number
  cadence_rpm: number
  speed_mps: number
  connected: boolean
}

export interface Frame {
  snap: Snapshot
  debug: DebugInfo
  tel: Telemetry
  simulated: boolean
  time_scale: number
}

export interface MsgLog {
  at_s: number
  to: boolean
  hex: string
  decoded: string
}

export interface TrainerInfo {
  name: string
  simulated: boolean
}

/** The key map (§5) in wire form; see `keys.ts`. */
export type RideCmd =
  | { kind: 'powerDelta'; watts: number }
  | { kind: 'preset'; index: number }
  | { kind: 'stop' }
  | { kind: 'coast'; held: boolean }
  | { kind: 'sprint' }
  | { kind: 'gear'; delta: number }
  | { kind: 'cadenceDelta'; rpm: number }
  | { kind: 'modeToggle' }
  | { kind: 'timeScaleStep'; step: number }
  | { kind: 'brake'; held: boolean }
  | { kind: 'selectExit'; index: number }
  | { kind: 'uturn' }
  | { kind: 'pauseToggle' }
  | { kind: 'camera' }
  | { kind: 'goHome' }
  | { kind: 'fault'; name: string }
  | { kind: 'override'; pct: number | null }

/** The six fault buttons (§5), in display order. */
export const FAULTS: { name: string; label: string; expected: string }[] = [
  { name: 'drop_data', label: 'Drop data 3 s', expected: 'power fades and recovers' },
  { name: 'disconnect', label: 'Disconnect', expected: 'banner, reconnect, gradient restored' },
  { name: 'refuse_control', label: 'Refuse control', expected: 'message, no crash' },
  { name: 'delay_replies', label: 'Delay replies 2 s', expected: 'old gradients dropped' },
  { name: 'power_spike', label: '2,500 W spike', expected: 'rejected by sanity filter' },
  { name: 'malformed', label: 'Malformed frame', expected: 'logged and ignored' },
]