<script lang="ts">
  // Debug panel (implementation-plan §4.4), opened with F1.
  import { formatDuration } from './format'
  import { FAULTS, type Frame, type MsgLog, type RideCmd } from './types'

  interface Props {
    frame: Frame | null
    msgs: MsgLog[]
    strapEvents: [number, string][]
    send: (cmd: RideCmd) => void
    onError: (message: string) => void
  }

  let { frame, msgs, strapEvents, send, onError }: Props = $props()

  let overrideInput = $state('')

  function applyOverride() {
    const text = String(overrideInput ?? '').trim()
    const pct = text === '' ? null : Number(text)
    if (pct !== null && Number.isNaN(pct)) {
      onError('override must be a number')
      return
    }
    send({ kind: 'override', pct })
  }
</script>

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
  {#if frame?.heart}
    <h3>Heart rate strap</h3>
    <ul class="msgs" data-testid="strap-events">
      {#each [...strapEvents].reverse() as [at, text], i (strapEvents.length - i)}
        <li><span class="t">{formatDuration(at)}</span><span>{text}</span></li>
      {:else}
        <li>nothing yet</li>
      {/each}
    </ul>
  {/if}
  <h3>Messages</h3>
  <ul class="msgs" data-testid="messages">
    {#each [...msgs].reverse() as m (m)}
      <li>
        <span class={m.to ? 'to' : 'from'}>{m.to ? '→' : '←'}</span>
        <span class="t">{m.at_s.toFixed(1)}s</span>
        <span class="decoded">{m.decoded}</span>
        <span class="hex">{m.hex}</span>
      </li>
    {/each}
  </ul>
</aside>

<style>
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
  .row {
    display: flex;
    align-items: center;
    gap: 0.5rem;
  }
  .warn {
    color: #f2b134;
  }
</style>
