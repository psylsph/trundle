<script lang="ts">
  // Past rides, newest first, each exportable as a FIT file for Strava.
  // Simulated ones can be deleted; real ones are kept.
  import { keep } from './choices'
  import { deleteSimulatedRides, exportRide, listRides } from './bridge'
  import Exported from './Exported.svelte'
  import Ridden from './Ridden.svelte'
  import Stretches from './Stretches.svelte'
  import { describeRide, fileLabel, rideDate } from './format'
  import type { Exported as Done, RideSummary } from './types'

  interface Props {
    /** How many rides and routes have come from other computers: the list is read again when it changes. */
    arrived?: number
    onOpen: (file: string) => void
  }
  let { arrived = 0, onOpen }: Props = $props()

  let rides = $state<RideSummary[] | null>(null)
  let trim = $state(true)
  let hideSim = $state(localStorage.getItem('hideSimulated') === 'true')
  const shown = $derived((rides ?? []).filter((r) => !(hideSim && r.simulated)))
  let show = $state<'rides' | 'bests' | 'ridden'>('rides')
  /** The file of the ride being exported. */
  let busy = $state<string | null>(null)
  let exported = $state<{ ride: RideSummary; done: Done } | null>(null)
  let err = $state<string | null>(null)
  const simulated = $derived((rides ?? []).filter((r) => r.simulated))
  /** The simulated ride (or `all`) asked to be deleted, until that is confirmed. */
  let doomed = $state<string | null>(null)

  const report = (e: unknown) => {
    err = String(e)
  }

  $effect(() => {
    void arrived
    listRides()
      .then((r) => {
        rides = r
      })
      .catch(report)
  })

  async function remove(files: string[]) {
    busy = 'deleting'
    err = null
    exported = null
    try {
      await deleteSimulatedRides(files)
    } catch (e) {
      report(e)
    }
    try {
      rides = await listRides()
    } catch (e) {
      report(e)
    }
    doomed = null
    busy = null
  }

  async function save(ride: RideSummary) {
    busy = ride.file
    err = null
    exported = null
    try {
      const done = await exportRide(ride.file, fileLabel(ride.started_unix_ms), trim)
      exported = { ride, done }
    } catch (e) {
      report(e)
    } finally {
      busy = null
    }
  }
</script>

<section class={{ rides: true, wide: show === 'ridden' }}>
  <h1>Past Rides</h1>
  <div class="buttons">
    {#each [['rides', 'Rides'], ['bests', 'Climbs and Sprints'], ['ridden', 'Roads Ridden']] as const as [tab, label] (tab)}
      <button class={show === tab ? 'chosen' : 'ghost'} onclick={() => (show = tab)}>{label}</button>
    {/each}
  </div>
  {#if show === 'bests'}
  <Stretches {onOpen} />
  {:else if show === 'ridden'}
  <Ridden />
  {:else}
  <label>
    <input type="checkbox" bind:checked={trim} />
    Leave Out the First and Last 200 m, to Keep Your Front Door Private
  </label>
  <label>
    <input
      type="checkbox"
      bind:checked={hideSim}
      onchange={() => keep('hideSimulated', String(hideSim))}
      data-testid="hide-simulated"
    />
    Hide Simulated Rides
  </label>
  {#if simulated.length}
    <div class="buttons all">
      {#if doomed === 'all'}
        <span>
          {simulated.length === 1 ? 'Delete the 1 simulated ride?' : `Delete all ${simulated.length} simulated rides?`}
          Your real rides stay.
        </span>
        <button
          class="danger"
          onclick={() => remove(simulated.map((r) => r.file))}
          disabled={busy !== null}
        >
          Delete for Good
        </button>
        <button class="ghost" onclick={() => (doomed = null)} disabled={busy !== null}>Keep</button>
      {:else}
        <button class="ghost" onclick={() => (doomed = 'all')} disabled={busy !== null}>
          Delete All Simulated Rides
        </button>
      {/if}
    </div>
  {/if}
  {#if err}<p class="err" data-testid="rides-error">{err}</p>{/if}
  {#if exported}
    <Exported
      done={exported.done}
      strava={!exported.ride.simulated && !exported.ride.demo}
      onError={report}
    />
  {/if}
  {#if rides && !shown.length}<p>{rides.length ? 'Only simulated rides so far.' : 'No rides yet.'}</p>{/if}
  <ul>
    {#each shown as ride (ride.file)}
      <li>
        <span>
          <b>{rideDate(ride.started_unix_ms)}</b>
          {#if ride.simulated}<small>Simulated</small>{:else if ride.demo}<small>Demo Village</small
            >{/if}
          <br />{describeRide(ride)}
        </span>
        <span class="buttons">
          {#if doomed === ride.file}
          <button class="danger" onclick={() => remove([ride.file])} disabled={busy !== null}>
            Delete for Good
          </button>
          <button class="ghost" onclick={() => (doomed = null)} disabled={busy !== null}>Keep</button>
          {:else}
          <button class="ghost" onclick={() => onOpen(ride.file)}>View</button>
          <button class="ghost" onclick={() => save(ride)} disabled={busy !== null}>
            {busy === ride.file ? 'Exporting…' : 'Export FIT'}
          </button>
          {#if ride.simulated}
            <button class="ghost" onclick={() => (doomed = ride.file)} disabled={busy !== null}>
              Delete
            </button>
          {/if}
          {/if}
        </span>
      </li>
    {/each}
  </ul>
  {/if}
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
  /* Room for the map. */
  .wide {
    flex: 1;
    width: 94vw;
    margin: 1.2rem auto;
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
  .all {
    flex-wrap: wrap;
    align-items: center;
    white-space: normal;
  }
  button.danger.danger {
    background: #b3261e;
  }
  small {
    color: var(--muted);
  }
  .err {
    color: #ff8f6b;
  }
</style>
