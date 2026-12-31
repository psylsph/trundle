import { describe, expect, it } from 'vitest'
import { exitStep, isTypingTarget, keyCmd } from './keys'
import type { JunctionView } from './types'

const down = (code: string, extra: Partial<{ shiftKey: boolean }> = {}) => ({
  code,
  shiftKey: extra.shiftKey ?? false,
  repeat: false,
  type: 'keydown' as const,
  target: null,
})
const up = (code: string) => ({ code, shiftKey: false, repeat: false, type: 'keyup' as const, target: null })

const simCtx = { simulated: true, junction: null as JunctionView | null }
const realCtx = { simulated: false, junction: null as JunctionView | null }

describe('key map', () => {
  it('maps power keys with shift = 50 W', () => {
    expect(keyCmd(down('ArrowUp'), simCtx)).toEqual({ kind: 'powerDelta', watts: 10 })
    expect(keyCmd(down('ArrowUp', { shiftKey: true }), simCtx)).toEqual({
      kind: 'powerDelta',
      watts: 50,
    })
    expect(keyCmd(down('ArrowDown', { shiftKey: true }), simCtx)).toEqual({
      kind: 'powerDelta',
      watts: -50,
    })
  })

  it('maps presets 1-5 to 0-4 indices and 0 to stop', () => {
    expect(keyCmd(down('Digit3'), simCtx)).toEqual({ kind: 'preset', index: 2 })
    expect(keyCmd(down('Digit0'), simCtx)).toEqual({ kind: 'stop' })
  })

  it('gates simulator keys outside test mode', () => {
    expect(keyCmd(down('ArrowUp'), realCtx)).toBeNull()
    expect(keyCmd(down('KeyS'), realCtx)).toBeNull()
    expect(keyCmd(down('Comma'), realCtx)).toBeNull()
    expect(keyCmd(up('Space'), realCtx)).toBeNull()
  })

  it('ride keys work with any trainer', () => {
    expect(keyCmd(down('KeyB'), realCtx)).toEqual({ kind: 'brake', held: true })
    expect(keyCmd(up('KeyB'), realCtx)).toEqual({ kind: 'brake', held: false })
    expect(keyCmd(down('KeyU'), realCtx)).toEqual({ kind: 'uturn' })
    expect(keyCmd(down('KeyH'), realCtx)).toEqual({ kind: 'goHome' })
    expect(keyCmd(down('KeyP'), realCtx)).toEqual({ kind: 'pauseToggle' })
    expect(keyCmd(down('KeyC'), realCtx)).toEqual({ kind: 'camera' })
  })

  it('holds a power with E, and Page Up and Down change it, held down or not', () => {
    expect(keyCmd(down('KeyE'), realCtx)).toBe('hold')
    expect(keyCmd({ ...down('KeyE'), repeat: true }, realCtx)).toBeNull()
    expect(keyCmd({ ...down('PageUp'), repeat: true }, realCtx)).toBe('harder')
    expect(keyCmd(down('PageDown'), realCtx)).toBe('easier')
  })

  it('acts once on a ride key held down, but keeps changing the power', () => {
    const held = (code: string) => ({ ...down(code), repeat: true })
    for (const code of ['KeyU', 'KeyH', 'KeyP', 'KeyC', 'KeyB', 'ArrowLeft'])
      expect(keyCmd(held(code), simCtx)).toBeNull()
    expect(keyCmd(held('ArrowUp'), simCtx)).toEqual({ kind: 'powerDelta', watts: 10 })
  })

  it('releases held keys on keyup', () => {
    expect(keyCmd(up('Space'), simCtx)).toEqual({ kind: 'coast', held: false })
  })

  it('ignores shortcuts while typing', () => {
    const input = document.createElement('input')
    expect(isTypingTarget(input)).toBe(true)
    expect(keyCmd({ ...down('KeyB'), target: input }, simCtx)).toBeNull()
    expect(keyCmd({ ...down('ArrowUp'), target: document.body }, simCtx)).toEqual({
      kind: 'powerDelta',
      watts: 10,
    })
  })

  it('F1 toggles the debug panel', () => {
    expect(keyCmd(down('F1'), simCtx)).toBe('debug')
    expect(keyCmd(down('F1'), realCtx)).toBe('debug')
    expect(keyCmd(down('KeyN'), realCtx)).toBe('skip')
    expect(keyCmd(down('KeyD'), realCtx)).toBe('display')
  })

  it('maps time scale and cadence and gear keys', () => {
    expect(keyCmd(down('Period'), simCtx)).toEqual({ kind: 'timeScaleStep', step: 1 })
    expect(keyCmd(down('Comma'), simCtx)).toEqual({ kind: 'timeScaleStep', step: -1 })
    expect(keyCmd(down('Equal'), simCtx)).toEqual({ kind: 'cadenceDelta', rpm: 5 })
    expect(keyCmd(down('Minus'), simCtx)).toEqual({ kind: 'cadenceDelta', rpm: -5 })
    expect(keyCmd(down('BracketLeft'), simCtx)).toEqual({ kind: 'gear', delta: -1 })
    expect(keyCmd(down('BracketRight'), simCtx)).toEqual({ kind: 'gear', delta: 1 })
    expect(keyCmd(down('KeyM'), simCtx)).toEqual({ kind: 'modeToggle' })
  })

  it('steps exits with wrap and respects the lock', () => {
    const j: JunctionView = {
      node: 2,
      exits: [
        { segment: 1, dir: 'Forward', name: 'Hall Lane', dev_deg: 0, uturn: false },
        { segment: 2, dir: 'Forward', name: 'Cross Rd', dev_deg: 90, uturn: false },
        { segment: 3, dir: 'Forward', name: 'Close', dev_deg: -90, uturn: false },
      ],
      chosen: 0,
      locked: false,
      distance_m: 40,
      roundabout: false,
      default_exit: 0,
      dead_end: false,
    }
    // Left is the exit that lies to the left (positive deviation).
    expect(exitStep(j, -1)).toEqual({ kind: 'selectExit', index: 1 })
    expect(exitStep(j, 1)).toEqual({ kind: 'selectExit', index: 2 })
    expect(exitStep({ ...j, chosen: 1 }, -1)).toEqual({ kind: 'selectExit', index: 2 })
    const locked: JunctionView = { ...j, locked: true }
    expect(exitStep(locked, 1)).toBeNull()
    expect(exitStep(null, 1)).toBeNull()
  })

  it('arrow keys at a junction choose exits in test mode too', () => {
    const j: JunctionView = {
      node: 2,
      exits: [
        { segment: 1, dir: 'Forward', name: 'Hall Lane', dev_deg: 0, uturn: false },
        { segment: 2, dir: 'Forward', name: 'Cross Rd', dev_deg: 90, uturn: false },
      ],
      chosen: null,
      locked: false,
      distance_m: 40,
      roundabout: false,
      default_exit: 0,
      dead_end: false,
    }
    expect(keyCmd(down('ArrowRight'), { ...simCtx, junction: j })).toEqual({
      kind: 'selectExit',
      index: 1,
    })
    expect(keyCmd(down('ArrowLeft'), { ...simCtx, junction: j })).toEqual({
      kind: 'selectExit',
      index: 1,
    })
  })
})