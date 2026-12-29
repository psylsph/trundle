<script lang="ts">
  // One finished ride: where it went, the figures, and the FIT export.
  import { exportRide, openStrava, rideDetail, showExport } from './bridge'
  import { fileLabel, formatDistance, formatDuration, formatSpeed, rideDate } from './format'
  import RouteShape from './RouteShape.svelte'
  import type { RideDetail } from './types'

  interface Props {
    file: string
    /** A ride is being started. */
    starting?: boolean
    /** Ride it again, against this one. */
    onRace: (file: string) => void
    onClose: () => void
  }
  let { file, starting = false, onRace, onClose }: Props = $props()

  let ride = $state<RideDetail | null>(null)
  let trim = $state(true)
  let indoor = $state(false)
  let busy = $state(false)
  let path = $state<string | null>(null)
  let err = $state<string | null>(null)

  const report = (e: unknown) => {
    err = String(e)
  }

  $effect(() => {
    rideDetail(file)
      .then((r) => {
        ride = r
      })
      .catch(report)
  })

  const figures = $derived(
    ride
      ? [
          ['Distance', formatDistance(ride.distance_m)],
          ['Time', formatDuration(ride.duration_s)],
          ['Climbing', `${Math.round(ride.climbing_m)} m`],
          ['Average Speed', formatSpeed(ride.average_speed_mps)],
          ['Top Speed', formatSpeed(ride.max_speed_mps)],
          ['Average Power', `${Math.round(ride.average_power_w)} W`],
          ['Top Power', `${Math.round(ride.max_power_w)} W`],
          ['Average Cadence', `${Math.round(ride.average_cadence_rpm)} rpm`],
          ...(ride.average_heart_rate_bpm
            ? [
                ['Average Heart Rate', `${Math.round(ride.average_heart_rate_bpm)} bpm`],
                ['Top Heart Rate', `${ride.max_heart_rate_bpm} bpm`],
              ]
            : []),
        ]
      : [],
  )

  async function save() {
    if (!ride) return
    busy = true
    err = null
    try {
      path = await exportRide(ride.file, fileLabel(ride.started_unix_ms), trim, indoor)
    } catch (e) {
      report(e)
    } finally {
      busy = false
    }
  }
</script>

<section class="summary">
  <h1>Ride Summary</h1>
  {#if err}<p class="err" data-testid="summary-error">{err}</p>{/if}
  {#if ride}
    <p class="muted">{rideDate(ride.started_unix_ms)}</p>
    <dl>
      {#each figures as [name, value] (name)}
        <div>
          <dt>{name}</dt>
          <dd>{value}</dd>
        </div>
      {/each}
    </dl>
    <RouteShape line={ride.line} profile={ride.profile} />
    <label>
      <input type="checkbox" bind:checked={trim} />
      Leave Out the First and Last 200 m, to Keep Your Front Door Private
    </label>
    <label>
      <input type="checkbox" bind:checked={indoor} />
      Export as an Indoor Ride, Without a Map
    </label>
    {#if path}<p class="path">Saved to {path}</p>{/if}
  {/if}
  <div class="actions">
    {#if path}
      <button class="ghost" onclick={() => showExport().catch(report)}>Show the File</button>
      {#if ride && !ride.simulated && !ride.demo}
        <button class="ghost" onclick={() => openStrava().catch(report)}>
          Open Strava's Upload Page
        </button>
      {/if}
    {/if}
    <button
      class="ghost"
      onclick={() => onRace(file)}
      disabled={starting || !ride}
      title="Ride the same roads against the ghost of this ride"
    >
      {starting ? 'Loading…' : 'Race This Ride'}
    </button>
    <button class="ghost" onclick={save} disabled={busy || !ride}>Export FIT</button>
    <button onclick={onClose} disabled={starting}>Done</button>
  </div>
</section>

<style>
  .summary {
    width: min(48rem, 92vw);
    margin: auto;
    padding: 1.2rem 0;
    display: flex;
    flex-direction: column;
    gap: 0.8rem;
  }
  h1,
  p {
    margin: 0;
  }
  dl {
    margin: 0;
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(10rem, 1fr));
    gap: 0.7rem;
  }
  dt {
    color: var(--muted);
    font-size: 0.9rem;
  }
  dd {
    margin: 0;
    font: 700 1.8rem/1.2 var(--figures);
  }
  .path {
    overflow-wrap: anywhere;
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    flex-wrap: wrap;
    gap: 0.6rem;
  }
</style>
