<script lang="ts">
  // Past rides, newest first, each exportable as a FIT file for Strava.
  import { exportRide, listRides, openStrava, showExport } from './bridge'
  import { describeRide, fileLabel, rideDate } from './format'
  import type { RideSummary } from './types'

  let { onClose, onOpen }: { onClose: () => void; onOpen: (file: string) => void } = $props()

  let rides = $state<RideSummary[] | null>(null)
  let trim = $state(true)
  let indoor = $state(false)
  let busy = $state(false)
  let exported = $state<{ ride: RideSummary; path: string } | null>(null)
  let err = $state<string | null>(null)

  const report = (e: unknown) => {
    err = String(e)
  }

  listRides()
    .then((r) => {
      rides = r
    })
    .catch(report)

  async function save(ride: RideSummary) {
    busy = true
    err = null
    exported = null
    try {
      const path = await exportRide(ride.file, fileLabel(ride.started_unix_ms), trim, indoor)
      exported = { ride, path }
    } catch (e) {
      report(e)
    } finally {
      busy = false
    }
  }
</script>

<section class="rides">
  <h1>Past Rides</h1>
  <label>
    <input type="checkbox" bind:checked={trim} />
    Leave Out the First and Last 200 m, to Keep Your Front Door Private
  </label>
  <label>
    <input type="checkbox" bind:checked={indoor} />
    Export as an Indoor Ride, Without a Map
  </label>
  {#if err}<p class="err" data-testid="rides-error">{err}</p>{/if}
  {#if exported}
    <div class="done" data-testid="exported">
      <p>Saved to {exported.path}</p>
      <button class="ghost" onclick={() => showExport().catch(report)}>Show the File</button>
      {#if !exported.ride.simulated && !exported.ride.demo}
        <button class="ghost" onclick={() => openStrava().catch(report)}>
          Open Strava's Upload Page
        </button>
      {/if}
    </div>
  {/if}
  {#if rides?.length === 0}<p>No rides yet.</p>{/if}
  <ul>
    {#each rides ?? [] as ride (ride.file)}
      <li>
        <span>
          <b>{rideDate(ride.started_unix_ms)}</b>
          {#if ride.simulated}<small>Simulated</small>{:else if ride.demo}<small>Demo Village</small
            >{/if}
          <br />{describeRide(ride)}
        </span>
        <span class="buttons">
          <button class="ghost" onclick={() => onOpen(ride.file)}>View</button>
          <button class="ghost" onclick={() => save(ride)} disabled={busy}>Export FIT</button>
        </span>
      </li>
    {/each}
  </ul>
  <button class="ghost" onclick={onClose}>Back</button>
</section>

<style>
  .rides {
    width: min(44rem, 92vw);
    margin: 2rem auto;
    display: flex;
    flex-direction: column;
    gap: 0.8rem;
    min-height: 0;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
    overflow-y: auto;
  }
  li {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 1rem;
    padding: 0.6rem 0;
    border-bottom: 1px solid var(--edge);
  }
  .buttons {
    display: flex;
    gap: 0.5rem;
    white-space: nowrap;
  }
  small {
    color: var(--muted);
  }
  .done {
    background: var(--panel);
    border-radius: 4px;
    padding: 0.6rem 0.8rem;
  }
  .done p {
    margin: 0 0 0.5rem;
    overflow-wrap: anywhere;
  }
  .err {
    color: #ff8f6b;
  }
</style>
