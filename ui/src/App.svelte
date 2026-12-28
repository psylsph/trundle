<script lang="ts">
  // local-ride main window (build plan §4.4): connection screen, 20 Hz ride
  // view, keyboard map, debug panel, TEST MODE badge.
  import {
    connect,
    disconnect,
    fetchMessages,
    graphGeojson,
    rideCommand,
    teleportAt,
  } from './lib/bridge'
  import { keyCmd } from './lib/keys'
  import { formatDistance, formatSpeed } from './lib/format'
  import MapView from './lib/MapView.svelte'
  import { FAULTS, type Frame, type MsgLog, type RideCmd, type TrainerInfo } from './lib/types'

  let frame = $state<Frame | null>(null)
  let info = $state<TrainerInfo | null>(null)
  let geojson = $state<unknown>(null)
  let msgs = $state<MsgLog[]>([])
  let debugOpen = $state(false)
  let seed = $state('7')
  let busy = $state(false)
  let err = $state<string | null>(null)
  let overrideInput = $state('')

  async function doConnect() {
    busy = true
    err = null
    try {
      info = await connect(Number(seed) || 7, (f) => {
        frame = f
      })
      geojson = await graphGeojson()
    } catch (e) {
      err = String(e)
    } finally {
      busy = false
    }
  }

  async function doDisconnect() {
    try {
      await disconnect()
    } catch (e) {
      err = String(e)
    }
    frame = null
    info = null
  }

  function send(cmd: RideCmd) {
    rideCommand(cmd).catch((e) => {
      err = String(e)
    })
  }

  function onKey(ev: KeyboardEvent) {
    if (!info) return
    const cmd = keyCmd(
      {
        code: ev.code,
        shiftKey: ev.shiftKey,
        repeat: ev.repeat,
        type: ev.type,
        target: ev.target,
      },
      { simulated: info.simulated, junction: frame?.snap.junction ?? null },
    )
    if (cmd === 'debug') {
      debugOpen = !debugOpen
      ev.preventDefault()
      return
    }
    if (cmd) {
      ev.preventDefault()
      send(cmd)
    }
  }

  // Window blur releases every held key (§5): no stuck brake or sprint.
  function onBlur() {
    if (!info) return
    send({ kind: 'coast', held: false })
    send({ kind: 'brake', held: false })
  }

  // Debug panel message ring: poll at 2 Hz while connected.
  let msgTimer = 0
  $effect(() => {
    if (info) {
      msgTimer = window.setInterval(() => {
        fetchMessages()
          .then((m) => {
            msgs = m
          })
          .catch(() => {})
      }, 500)
    }
    return () => window.clearInterval(msgTimer)
  })

  function applyOverride() {
    const pct = overrideInput.trim() === '' ? null : Number(overrideInput)
    if (pct !== null && Number.isNaN(pct)) {
      err = 'override must be a number'
      return
    }
    send({ kind: 'override', pct })
  }
</script>

<svelte:window onkeydown={onKey} onblur={onBlur} />

<main>
  {#if !info}
    <section class="connect">
      <h1>local-ride</h1>
      <p class="muted">
        Trainer resistance follows real road gradient. Test mode drives the
        simulated bike over the FTMS codec (§5).
      </p>
      <label class="row">
        Seed
        <input type="number" bind:value={seed} data-testid="seed" />
      </label>
      <button onclick={doConnect} disabled={busy} data-testid="connect-sim">
        {busy ? 'Connecting…' : 'Connect simulated bike'}
      </button>
      <p class="muted small">
        Real trainer (Bluetooth FTMS): lands in Stage 3 — Spike A is pending a
        BLE adapter.
      </p>
      {#if err}<p class="err" data-testid="connect-error">{err}</p>{/if}
    </section>
  {:else}
    <header>
      {#if frame?.simulated}<span class="badge" data-testid="test-badge">TEST MODE</span>{/if}
      <span class="stat">{frame ? formatSpeed(frame.snap.speed) : '—'}</span>
      <span class="stat">{frame ? formatDistance(frame.snap.distance) : '—'}</span>
      <span class="stat">⚡ {frame ? Math.round(frame.tel.power_w) : 0} W</span>
      <span class="stat">↻ {frame ? Math.round(frame.tel.cadence_rpm) : 0} rpm</span>
      <span class="stat">
        grad {frame ? frame.debug.sent_grade_pct.toFixed(1) : '0.0'}%
        <span class="muted">/ true {frame ? frame.debug.true_grade_pct.toFixed(1) : '0.0'}%</span>
      </span>
      <span class="stat">×{frame?.time_scale ?? 1}</span>
      {#if frame?.debug.paused}<span class="stat warn">PAUSED</span>{/if}
      {#if frame?.debug.braking}<span class="stat warn">BRAKE</span>{/if}
      <span class="spacer"></span>
      <button class="ghost" onclick={() => (debugOpen = !debugOpen)}>F1 debug</button>
      <button class="ghost" onclick={doDisconnect} data-testid="disconnect">Disconnect</button>
    </header>

    {#if frame && !frame.tel.connected}
      <div class="banner" data-testid="disconnect-banner">
        Trainer connection lost — gradient will be restored on reconnect.
        <button onclick={doConnect}>Reconnect</button>
      </div>
    {/if}
    {#if err}<div class="banner err-banner" data-testid="error-banner">{err}</div>{/if}

    <div class="ride">
      <MapView
        geojson={geojson}
        rider={frame?.position_wgs84 ?? null}
        onTeleport={(lon, lat) => {
          if (debugOpen) {
            teleportAt(lon, lat).catch((e) => {
              err = String(e)
            })
          }
        }}
      />
      {#if frame?.snap.junction}
        <div class="junction" data-testid="junction-banner">
          <span class="muted">
            junction in {Math.round(frame.snap.junction.distance_m)} m
            {frame.snap.junction.locked ? '— locked' : ''}
          </span>
          {#each frame.snap.junction.exits as exit, i (i)}
            <button
              class={frame?.snap.junction?.chosen === i ? 'chosen' : ''}
              onclick={() => send({ kind: 'selectExit', index: i })}
            >
              {i}: {exit.name ?? 'unnamed'}{exit.uturn ? ' (U-turn)' : ''}
            </button>
          {/each}
        </div>
      {/if}
    </div>

    {#if debugOpen}
      <aside class="debug" data-testid="debug-panel">
        <h2>Debug</h2>
        <div class="grid">
          <div>
            <h3>Elevation</h3>
            <p>raw {frame?.debug.elev_m.toFixed(1) ?? '—'} m</p>
            <p>smoothed {frame?.debug.elev_smooth_m.toFixed(1) ?? '—'} m</p>
          </div>
          <div>
            <h3>Gradient</h3>
            <p>true {frame?.debug.true_grade_pct.toFixed(2) ?? '—'} %</p>
            <p>scaled {frame?.debug.scaled_grade_pct.toFixed(2) ?? '—'} %</p>
            <p>sent {frame?.debug.sent_grade_pct.toFixed(2) ?? '—'} %</p>
            {#if frame?.debug.override_grade_pct !== null && frame?.debug.override_grade_pct !== undefined}
              <p class="warn">override {frame.debug.override_grade_pct.toFixed(1)} %</p>
            {/if}
          </div>
          <div>
            <h3>Forces (N)</h3>
            <p>gravity {frame?.debug.forces.gravity.toFixed(0)}</p>
            <p>rolling {frame?.debug.forces.rolling.toFixed(0)}</p>
            <p>air {frame?.debug.forces.air.toFixed(0)}</p>
            <p>brake {frame?.debug.forces.brake.toFixed(0)}</p>
          </div>
          <div>
            <h3>Position</h3>
            <p>segment {frame?.debug.segment ?? '—'}</p>
            <p>at {frame?.debug.at_m.toFixed(0) ?? '—'} m</p>
            <p>
              next junction
              {frame?.snap.junction ? `node ${frame.snap.junction.node}` : 'none'}
            </p>
            <p>
              chosen exit
              {frame?.snap.junction?.chosen !== null && frame?.snap.junction?.chosen !== undefined
                ? frame.snap.junction.exits[frame.snap.junction.chosen]?.name ?? '—'
                : 'default'}
            </p>
          </div>
        </div>
        <div class="row">
          <label>
            Gradient override %
            <input type="number" step="0.5" bind:value={overrideInput} data-testid="override-input" />
          </label>
          <button onclick={applyOverride}>Apply</button>
          <button onclick={() => send({ kind: 'override', pct: null })}>Clear</button>
        </div>
        <h3>Faults (test mode)</h3>
        <div class="faults">
          {#each FAULTS as fault (fault.name)}
            <button onclick={() => send({ kind: 'fault', name: fault.name })} title={fault.expected}>
              {fault.label}
            </button>
          {/each}
        </div>
        <h3>Messages</h3>
        <ul class="msgs" data-testid="messages">
          {#each [...msgs].reverse() as m (m.at_s + (m.to ? 1 : 0) + m.hex) }
            <li>
              <span class={m.to ? 'to' : 'from'}>{m.to ? '→' : '←'}</span>
              <span class="t">{m.at_s.toFixed(1)}s</span>
              <span class="decoded">{m.decoded}</span>
              <span class="hex">{m.hex}</span>
            </li>
          {/each}
        </ul>
      </aside>
    {/if}
  {/if}
</main>

<style>
  main {
    font-family: system-ui, sans-serif;
    color: #e6e9ec;
    background: #14181d;
    height: 100vh;
    margin: 0;
    display: flex;
    flex-direction: column;
  }
  .connect {
    margin: auto;
    max-width: 26rem;
    display: flex;
    flex-direction: column;
    gap: 0.75rem;
  }
  h1 {
    margin: 0;
  }
  .muted {
    color: #9aa4ad;
  }
  .small {
    font-size: 0.8rem;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 0.5rem;
  }
  input {
    background: #1d232a;
    color: #e6e9ec;
    border: 1px solid #333c45;
    border-radius: 4px;
    padding: 0.3rem 0.5rem;
    width: 6rem;
  }
  button {
    background: #e85d24;
    color: #fff;
    border: none;
    border-radius: 4px;
    padding: 0.4rem 0.8rem;
    cursor: pointer;
  }
  button:disabled {
    opacity: 0.6;
    cursor: default;
  }
  button.ghost {
    background: #2a323b;
  }
  button.chosen {
    outline: 2px solid #e85d24;
  }
  header {
    display: flex;
    align-items: center;
    gap: 0.9rem;
    padding: 0.5rem 0.8rem;
    background: #1b2128;
    flex-wrap: wrap;
  }
  .badge {
    background: #e85d24;
    color: #fff;
    font-weight: 700;
    font-size: 0.75rem;
    padding: 0.15rem 0.5rem;
    border-radius: 3px;
    letter-spacing: 0.06em;
  }
  .stat {
    font-variant-numeric: tabular-nums;
    font-size: 0.95rem;
  }
  .warn {
    color: #f2b134;
  }
  .spacer {
    flex: 1;
  }
  .banner {
    background: #7a2b1d;
    padding: 0.4rem 0.8rem;
    display: flex;
    gap: 0.8rem;
    align-items: center;
  }
  .err-banner {
    background: #5c1f14;
  }
  .err {
    color: #ff8a70;
  }
  .ride {
    position: relative;
    flex: 1;
    min-height: 0;
  }
  .junction {
    position: absolute;
    bottom: 0.6rem;
    left: 50%;
    transform: translateX(-50%);
    display: flex;
    gap: 0.4rem;
    align-items: center;
    background: #1b2128ee;
    padding: 0.4rem 0.6rem;
    border-radius: 6px;
    max-width: 90%;
    flex-wrap: wrap;
  }
  .debug {
    background: #101418;
    border-top: 1px solid #2a323b;
    padding: 0.6rem 0.9rem;
    max-height: 45vh;
    overflow: auto;
  }
  .debug h2 {
    margin: 0 0 0.4rem;
    font-size: 1rem;
  }
  .debug h3 {
    margin: 0.6rem 0 0.2rem;
    font-size: 0.8rem;
    color: #9aa4ad;
    text-transform: uppercase;
    letter-spacing: 0.05em;
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(10rem, 1fr));
    gap: 0.6rem;
  }
  .grid p {
    margin: 0.1rem 0;
    font-size: 0.85rem;
    font-variant-numeric: tabular-nums;
  }
  .faults {
    display: flex;
    gap: 0.4rem;
    flex-wrap: wrap;
  }
  .msgs {
    list-style: none;
    margin: 0;
    padding: 0;
    font-size: 0.78rem;
    font-family: ui-monospace, monospace;
  }
  .msgs li {
    display: flex;
    gap: 0.5rem;
    padding: 0.05rem 0;
  }
  .msgs .to {
    color: #e85d24;
  }
  .msgs .from {
    color: #6fb3e8;
  }
  .msgs .t {
    color: #9aa4ad;
    min-width: 4rem;
  }
  .msgs .hex {
    color: #6b7680;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>