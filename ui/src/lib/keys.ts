// The keyboard map (build plan §5) as a pure function: event in, command out.
//
// Simulator keys only fire in test mode; ride keys work with any trainer.
// Held keys (Space, B) send on keydown and release on keyup; the shell also
// releases everything on window blur, but that lives in App.svelte.

import type { JunctionView, RideCmd } from './types'

/** The bits of a keyboard event the map reads (test-friendly). */
export interface KeyEventLike {
  code: string
  shiftKey: boolean
  repeat: boolean
  type: 'keydown' | 'keyup'
  target?: unknown
}

export interface KeyContext {
  /** True while the trainer is the simulator (§5 test mode). */
  simulated: boolean
  /** The coming junction, if the engine is showing one. */
  junction: JunctionView | null
}

/** True while the event came from a text field: shortcuts must not fire. */
export function isTypingTarget(target: unknown): boolean {
  if (typeof HTMLElement !== 'undefined' && target instanceof HTMLElement) {
    const tag = target.tagName
    if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return true
    return target.isContentEditable
  }
  return false
}

/** `←`/`→` step through the ranked exits, wrapping, never locked-out. */
export function exitStep(junction: JunctionView | null, dir: 1 | -1): RideCmd | null {
  if (!junction || junction.locked || junction.exits.length === 0) return null
  const n = junction.exits.length
  const cur = junction.chosen ?? 0
  const next = (((cur + dir) % n) + n) % n
  return { kind: 'selectExit', index: next }
}

/**
 * Map one key event to a shell command, or `"debug"` for F1, or `null` for
 * unmapped / gated keys.
 */
export function keyCmd(
  ev: KeyEventLike,
  ctx: KeyContext,
): RideCmd | 'debug' | null {
  if (isTypingTarget(ev.target)) return null

  if (ev.type === 'keyup') {
    if (ev.code === 'Space' && ctx.simulated) return { kind: 'coast', held: false }
    if (ev.code === 'KeyB') return { kind: 'brake', held: false }
    return null
  }

  if (ev.code === 'F1') return 'debug'

  // Simulator keys — test mode only (§5).
  if (ctx.simulated) {
    switch (ev.code) {
      case 'ArrowUp':
        return { kind: 'powerDelta', watts: ev.shiftKey ? 50 : 10 }
      case 'ArrowDown':
        return { kind: 'powerDelta', watts: ev.shiftKey ? -50 : -10 }
      case 'Digit1':
      case 'Digit2':
      case 'Digit3':
      case 'Digit4':
      case 'Digit5':
        return { kind: 'preset', index: Number(ev.code.slice(5)) - 1 }
      case 'Digit0':
        return { kind: 'stop' }
      case 'Space':
        return { kind: 'coast', held: true }
      case 'KeyS':
        return { kind: 'sprint' }
      case 'BracketLeft':
        return { kind: 'gear', delta: -1 }
      case 'BracketRight':
        return { kind: 'gear', delta: 1 }
      case 'Minus':
        return { kind: 'cadenceDelta', rpm: -5 }
      case 'Equal':
        return { kind: 'cadenceDelta', rpm: 5 }
      case 'KeyM':
        return { kind: 'modeToggle' }
      case 'Comma':
        return { kind: 'timeScaleStep', step: -1 }
      case 'Period':
        return { kind: 'timeScaleStep', step: 1 }
      default:
        break
    }
  }

  // Ride keys — any trainer (§5).
  switch (ev.code) {
    case 'ArrowLeft':
      return exitStep(ctx.junction, -1)
    case 'ArrowRight':
      return exitStep(ctx.junction, 1)
    case 'KeyB':
      return { kind: 'brake', held: true }
    case 'KeyU':
      return { kind: 'uturn' }
    case 'KeyH':
      return { kind: 'goHome' }
    case 'KeyP':
      return { kind: 'pauseToggle' }
    case 'KeyC':
      return { kind: 'camera' }
    default:
      return null
  }
}