<script lang="ts">
  // local-ride main window: start screen, first-run setup, ride.
  import { appInfo, connect, disconnect, graphGeojson, saveUnfinished } from './lib/bridge'
  import { describeRide, rideDate } from './lib/format'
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
    <Ride {frame} {info} {geojson} onFinish={finish} />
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
      <h1>local-ride</h1>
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
    </section>
  {/if}
</main>

<style>
  :global(body) {
    margin: 0;
  }
  main {
    font-family: system-ui, sans-serif;
    color: #e6e9ec;
    background: #14181d;
    height: 100vh;
    display: flex;
    flex-direction: column;
  }
  .start {
    margin: auto;
    width: min(24rem, 92%);
    display: flex;
    flex-direction: column;
    gap: 0.75rem;
  }
  h1 {
    margin: 0;
  }
  .go {
    font-size: 1.8rem;
    padding: 0.9rem;
  }
  /* Controls shared by every screen. */
  main :global(input),
  main :global(select) {
    background: #1d232a;
    color: #e6e9ec;
    border: 1px solid #333c45;
    border-radius: 4px;
    padding: 0.35rem 0.5rem;
  }
  main :global(input[type='number']) {
    width: 6rem;
  }
  main :global(button) {
    background: #e85d24;
    color: #fff;
    border: none;
    border-radius: 4px;
    padding: 0.4rem 0.8rem;
    cursor: pointer;
  }
  main :global(button:disabled) {
    opacity: 0.55;
    cursor: default;
  }
  .note {
    background: #1d2630;
    border-radius: 4px;
    padding: 0.6rem 0.8rem;
    margin: 0;
  }
  .note p {
    margin: 0 0 0.5rem;
  }
  main :global(button.ghost) {
    background: #2a323b;
  }
  main :global(button.chosen) {
    outline: 2px solid #e85d24;
  }
  main :global(header) {
    display: flex;
    align-items: center;
    gap: 1.2rem;
    padding: 0.5rem 0.8rem;
    background: #1b2128;
    flex-wrap: wrap;
  }
  main :global(.spacer) {
    flex: 1;
  }
  main :global(.muted) {
    color: #9aa4ad;
  }
  main :global(.small) {
    font-size: 0.8rem;
  }
  main :global(.err) {
    color: #ff8a70;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 0.5rem;
  }
</style>
