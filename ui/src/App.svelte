<script lang="ts">
  // local-ride main window: start screen, first-run setup, ride.
  import { appInfo, connect, disconnect, graphGeojson, saveUnfinished } from './lib/bridge'
  import { describeRide, rideDate } from './lib/format'
  import { POWER_WINDOWS, savedPowerWindow } from './lib/power'
  import Ride from './lib/Ride.svelte'
  import Rides from './lib/Rides.svelte'
  import Setup from './lib/Setup.svelte'
  import type { AppInfo, Frame, HeartChoice, RideSummary, TrainerInfo } from './lib/types'

  let app = $state<AppInfo | null>(null)
  let settingUp = $state(false)
  let showRides = $state(false)
  let frame = $state.raw<Frame | null>(null)
  let info = $state<TrainerInfo | null>(null)
  let geojson = $state.raw<unknown>(null)
  let seed = $state(7)
  let busy = $state(false)
  let real = $state(localStorage.getItem('trainer') === 'kickr')
  let heart = $state<HeartChoice>((localStorage.getItem('heart') as HeartChoice | null) ?? 'off')
  let feel = $state(50)
  let powerWindow = $state(savedPowerWindow(localStorage.getItem('powerWindow')))
  let err = $state<string | null>(null)
  let saved = $state<RideSummary | null>(null)
  const unfinished = $derived(app?.unfinished[0] ?? null)

  async function load() {
    try {
      app = await appInfo()
      feel = app.feel_pct
      // First run goes straight to setup.
      settingUp = !app.setup || !app.has_area
    } catch (e) {
      err = String(e)
    }
  }
  load()

  async function ride(demo: boolean, resume: string | null = null) {
    busy = true
    err = null
    saved = null
    try {
      if (!resume) localStorage.setItem('trainer', real ? 'kickr' : 'sim')
      localStorage.setItem('heart', heart)
      const trainer = await connect({ seed: Number(seed) || 7, demo, real, feelPct: feel, heart, resume }, (f) => {
        frame = f
      })
      geojson = await graphGeojson()
      info = trainer
    } catch (e) {
      err = String(e)
    } finally {
      busy = false
    }
  }

  /** Back to the start screen, keeping a place chosen but not yet confirmed. */
  async function cancelSetup() {
    settingUp = false
    try {
      app = await appInfo()
    } catch (e) {
      err = String(e)
    }
  }

  async function finish() {
    try {
      saved = await disconnect()
      app = await appInfo()
    } catch (e) {
      err = String(e)
    }
    frame = null
    info = null
    geojson = null
  }

  async function keep(file: string) {
    busy = true
    err = null
    try {
      saved = await saveUnfinished(file)
      app = await appInfo()
    } catch (e) {
      err = String(e)
    } finally {
      busy = false
    }
  }
</script>

<main>
  {#if info}
    <Ride {frame} {info} {geojson} {powerWindow} onFinish={finish} />
  {:else if settingUp}
    <Setup
      previous={app?.setup ?? null}
      draft={app?.draft ?? null}
      onDone={load}
      onCancel={cancelSetup}
    />
  {:else if showRides}
    <Rides onClose={() => (showRides = false)} />
  {:else}
    <section class="start">
      <div class="column">
        <h1>local-ride</h1>
        <p class="lede">The roads round home, on the turbo.</p>
      {#if saved}
        <p class="note" data-testid="ride-saved">Ride saved: {describeRide(saved)}.</p>
      {/if}
      {#if unfinished}
        <div class="note" data-testid="unfinished">
          <p>
            Your ride on {rideDate(unfinished.started_unix_ms)} was cut short: {describeRide(unfinished)}.
          </p>
          <button class="ghost" onclick={() => ride(false, unfinished.file)} disabled={busy}>
            Carry on ({unfinished.simulated ? 'simulated bike' : 'KICKR'})
          </button>
          <button class="ghost" onclick={() => keep(unfinished.file)} disabled={busy}>
            Save it as it is
          </button>
        </div>
      {/if}
      <button
        class="go"
        onclick={() => ride(false)}
        disabled={busy || !app?.setup || !app.has_area}
        data-testid="ride-home"
      >
        {busy ? (real ? 'Finding trainer…' : 'Loading…') : 'Ride from home'}
      </button>
      <button class="ghost" onclick={() => (settingUp = true)} disabled={busy}>
        {app?.setup ? 'Change home, weight or area' : 'Set up home'}
      </button>
      <button class="ghost" onclick={() => ride(true)} disabled={busy} data-testid="connect-sim">
        Try the demo village
      </button>
      <button class="ghost" onclick={() => (showRides = true)} disabled={busy}>
        Past rides
      </button>
      </div>
      <div class="column kit">
      <h2>Before you ride</h2>
      <label class="row">
        Trainer
        <select
          value={real ? 'kickr' : 'sim'}
          onchange={(e) => (real = e.currentTarget.value === 'kickr')}
          disabled={busy}
          data-testid="trainer"
        >
          <option value="sim">Simulated bike (test mode)</option>
          <option value="kickr">KICKR CORE (Bluetooth)</option>
        </select>
      </label>
      <label class="row">
        Heart rate
        <select bind:value={heart} disabled={busy} data-testid="heart-choice">
          <option value="off">None</option>
          <option value="strap">Bluetooth strap or watch</option>
          {#if !real || heart === 'sim'}
            <option value="sim">Simulated (simulated bike only)</option>
          {/if}
        </select>
      </label>
      <label class="row">
        Power shown
        <select
          bind:value={powerWindow}
          onchange={() => localStorage.setItem('powerWindow', String(powerWindow))}
          disabled={busy}
          data-testid="power-window"
        >
          {#each POWER_WINDOWS as s (s)}
            <option value={s}>{s ? `${s} s average` : 'Every reading'}</option>
          {/each}
        </select>
      </label>
      <label class="row">
        Gradient feel {feel}%
        <input type="range" min="0" max="100" step="5" bind:value={feel} disabled={busy} />
      </label>
      <p class="muted small">100% is the real hill. It changes only what the trainer pushes back.</p>
      {#if !real}
        <label class="row small muted">
          Simulator seed
          <input type="number" bind:value={seed} data-testid="seed" />
        </label>
      {/if}
      {#if err}<p class="err" data-testid="connect-error">{err}</p>{/if}
      </div>
    </section>
  {/if}
</main>

<style>
  main {
    font-family: var(--font);
    font-size: 1.05rem;
    color: var(--text);
    background: var(--ink);
    height: 100vh;
    display: flex;
    flex-direction: column;
    overflow: auto;
  }
  .start {
    margin: auto;
    width: min(52rem, 100% - 3rem);
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(20rem, 1fr));
    gap: 2.5rem;
    align-items: start;
    padding: 1.5rem 0;
  }
  .column {
    display: flex;
    flex-direction: column;
    gap: 0.7rem;
  }
  .kit {
    background: var(--panel);
    border-radius: 10px;
    padding: 1.2rem 1.4rem;
  }
  h1 {
    margin: 0;
    font: 700 4rem/1 var(--figures);
  }
  h2 {
    margin: 0;
    font-size: 1.25rem;
  }
  .lede {
    margin: 0 0 0.8rem;
    color: var(--muted);
    font-size: 1.2rem;
  }
  /* The ride button is a green direction sign. */
  main :global(button.go) {
    font: 700 2.2rem/1 var(--figures);
    padding: 1.3rem;
    background: var(--sign-green);
    border: 3px solid #fff;
    border-radius: 12px;
    box-shadow: 0 0 0 3px var(--sign-green);
    margin: 3px;
  }
  /* Controls shared by every screen. */
  main :global(input),
  main :global(select) {
    font: inherit;
    background: var(--ink);
    color: var(--text);
    border: 1px solid var(--edge);
    border-radius: 6px;
    padding: 0.45rem 0.6rem;
    accent-color: var(--sign-yellow);
  }
  main :global(input[type='range']) {
    padding: 0;
    border: none;
  }
  main :global(input[type='number']) {
    width: 6rem;
  }
  main :global(button) {
    font: 600 1rem/1.2 var(--font);
    background: var(--sign-green);
    color: #fff;
    border: 2px solid transparent;
    border-radius: 6px;
    padding: 0.55rem 0.9rem;
    cursor: pointer;
  }
  main :global(button:hover:not(:disabled)) {
    filter: brightness(1.15);
  }
  main :global(:focus-visible) {
    outline: 3px solid var(--sign-yellow);
    outline-offset: 2px;
  }
  main :global(button:disabled) {
    opacity: 0.55;
    cursor: default;
  }
  .note {
    background: var(--panel);
    border-left: 4px solid var(--sign-yellow);
    border-radius: 4px;
    padding: 0.6rem 0.8rem;
    margin: 0;
  }
  .note p {
    margin: 0 0 0.5rem;
  }
  main :global(button.ghost) {
    background: var(--panel);
    border-color: var(--edge);
  }
  main :global(button.chosen) {
    background: var(--sign-yellow);
    border-color: var(--sign-yellow);
    color: var(--ink);
  }
  main :global(header) {
    display: flex;
    align-items: center;
    gap: 0.8rem;
    padding: 0.6rem 0.9rem;
    background: var(--ink);
    flex-wrap: wrap;
  }
  main :global(.spacer) {
    flex: 1;
  }
  main :global(.muted) {
    color: var(--muted);
  }
  main :global(.small) {
    font-size: 0.9rem;
    margin-block: 0;
  }
  main :global(.err) {
    color: #ff9d86;
  }
  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 0.5rem;
  }
</style>
