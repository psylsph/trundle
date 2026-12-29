<script lang="ts">
  // local-ride main window: start screen, first-run setup, ride.
  import { appInfo, connect, disconnect, graphGeojson } from './lib/bridge'
  import Ride from './lib/Ride.svelte'
  import Setup from './lib/Setup.svelte'
  import type { AppInfo, Frame, TrainerInfo } from './lib/types'

  let app = $state<AppInfo | null>(null)
  let settingUp = $state(false)
  let frame = $state.raw<Frame | null>(null)
  let info = $state<TrainerInfo | null>(null)
  let geojson = $state.raw<unknown>(null)
  let seed = $state(7)
  let busy = $state(false)
  let real = $state(localStorage.getItem('trainer') === 'kickr')
  let feel = $state(50)
  let err = $state<string | null>(null)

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

  async function ride(demo: boolean) {
    busy = true
    err = null
    try {
      localStorage.setItem('trainer', real ? 'kickr' : 'sim')
      const trainer = await connect(Number(seed) || 7, demo, real, feel, (f) => {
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

  async function finish() {
    try {
      await disconnect()
    } catch (e) {
      err = String(e)
    }
    frame = null
    info = null
    geojson = null
  }
</script>

<main>
  {#if info}
    <Ride {frame} {info} {geojson} onFinish={finish} />
  {:else if settingUp}
    <Setup
      previous={app?.setup ?? null}
      onDone={load}
      onCancel={() => (settingUp = false)}
    />
  {:else}
    <section class="start">
      <h1>local-ride</h1>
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
