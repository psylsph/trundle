<script lang="ts">
  // One finished ride: where it went, the figures, the graphs, and the FIT export.
  import { exportRide, fitness, listStretches, rideDetail, rideGround } from './bridge'
  import Exported from './Exported.svelte'
  import {
    fileLabel,
    formatDistance,
    formatDuration,
    formatSpeed,
    readFtp,
    rideDate,
    trainingLoad,
    ZONE_COLOURS,
  } from './format'
  import { headingAt } from './graph'
  import { describeOrigin } from './history'
  import type { Landmark } from './landmarks'
  import MapView from './MapView.svelte'
  import { britain, type Town } from './places'
  import RideGraphs from './RideGraphs.svelte'
  import RouteShape from './RouteShape.svelte'
  import { describeStretch, resultsOf, type Result } from './stretches'
  import type { Exported as Done, FitnessRide, RideDetail, RideGround } from './types'

  interface Props {
    file: string
    /** A ride is being started. */
    starting?: boolean
    /** Ride it again, against this one. */
    onRace: (file: string) => void
    onClose: () => void
  }
  let { file, starting = false, onRace, onClose }: Props = $props()

  let ride = $state.raw<RideDetail | null>(null)
  /** Null without a map; undefined until that is known. */
  let ground = $state.raw<RideGround | null | undefined>(undefined)
  let towns = $state.raw<Town[]>([])
  /** The point of the graphs being read, which the map shows. */
  let reading = $state<number | null>(null)
  let results = $state<Result[]>([])
  let trim = $state(true)
  let busy = $state(false)
  let done = $state<Done | null>(null)
  let err = $state<string | null>(null)

  const report = (e: unknown) => {
    err = String(e)
  }

  $effect(() => {
    rideDetail(file)
      .then((r) => {
        ride = r
        return r.imported ? [] : listStretches(r.simulated, r.demo)
      })
      .then((all) => {
        results = resultsOf(all, file)
      })
      .catch(report)
    // Only there to look at: the bare line will do.
    rideGround(file).then((g) => (ground = g), () => (ground = null))
    britain().then((b) => (towns = b.towns), () => {})
  })

  const names = $derived(
    towns.map(([name, lon, lat]): Landmark => ({ name, kind: 'village', at: [lon, lat] })),
  )
  const spot = $derived(reading ?? 0)

  /** The FTP of the day, or for a ride without one, today's. */
  const ftp = $derived(ride?.ftp_w ?? (ride?.imported ? null : readFtp(localStorage.getItem('ftp'))))

  // Of a ride from elsewhere, which did not come with an FTP.
  let load = $state.raw<FitnessRide | null>(null)
  $effect(() => {
    if (ride?.imported) fitness().then((f) => (load = f.rides.find((r) => r.file === file) ?? null), () => {})
  })

  const whole = (n: number | null, unit: string) => (n === null ? null : `${Math.round(n)} ${unit}`)
  const speed = (n: number | null) => (n === null ? null : formatSpeed(n))

  const figures = $derived(
    ride
      ? [
          ['Distance', ride.distance_m === null ? null : formatDistance(ride.distance_m)],
          ['Time', formatDuration(ride.duration_s)],
          ['Climbing', whole(ride.climbing_m, 'm')],
          ['Average Speed', speed(ride.average_speed_mps)],
          ['Top Speed', speed(ride.max_speed_mps)],
          ['Average Power', whole(ride.average_power_w, 'W')],
          ['Top Power', whole(ride.max_power_w, 'W')],
          ['Weighted Power', whole(ride.weighted_power_w, 'W')],
          ...(ftp && ride.weighted_power_w !== null
            ? [['Training Load', `${Math.round(trainingLoad(ride.duration_s, ride.weighted_power_w, ftp))}`]]
            : load?.load
              ? [['Training Load', `${Math.round(load.load)}`]]
              : []),
          ['Average Cadence', whole(ride.average_cadence_rpm, 'rpm')],
          ...(ride.average_heart_rate_bpm
            ? [
                ['Average Heart Rate', `${Math.round(ride.average_heart_rate_bpm)} bpm`],
                ['Top Heart Rate', `${ride.max_heart_rate_bpm} bpm`],
              ]
            : []),
        ].filter(([, value]) => value !== null)
      : [],
  )

  const longest = $derived(Math.max(1, ...(ride?.zone_seconds ?? [])))

  async function save() {
    if (!ride) return
    busy = true
    err = null
    try {
      done = await exportRide(ride.file, fileLabel(ride.started_unix_ms), trim)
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
    {#if ride.imported?.name}<h2>{ride.imported.name}</h2>{/if}
    <p class="muted">
      {[rideDate(ride.started_unix_ms), ride.imported && describeOrigin(ride)].filter(Boolean).join(' · ')}
    </p>
    <dl>
      {#each figures as [name, value] (name)}
        <div>
          <dt>{name}</dt>
          <dd>{value}</dd>
        </div>
      {/each}
    </dl>
    {#if !ride.imported}
      <p class="muted" data-testid="ftp-note">
        {ftp
          ? `Training load is for an FTP of ${ftp} W: an hour at that power is 100.`
          : 'To see the training load of your rides, set your FTP under Rider and Home.'}
      </p>
    {:else if load?.load}
      <p class="muted" data-testid="load-note">
        Training load is from {load.load_from === 'power' ? 'power' : 'heart rate'}: an hour as hard as you can ride for an hour is 100.
      </p>
    {/if}
    {#if ride.zone_seconds}
      <div class="zones" data-testid="zones">
        <h2>Heart Rate Zones</h2>
        {#each ride.zone_seconds as seconds, i (i)}
          <span>Zone {i + 1}</span>
          <span class="bar">
            <i style:width={`${(seconds / longest) * 100}%`} style:background={ZONE_COLOURS[i]}></i>
          </span>
          <span class="time">{formatDuration(seconds)}</span>
        {/each}
      </div>
    {/if}
    {#if results.length}
      <div class="stretches" data-testid="results">
        <h2>Climbs and Sprints</h2>
        {#each results as r (r.stretch.name)}
          <span>{r.stretch.name}</span>
          <span class="muted">{describeStretch(r.stretch)}</span>
          <span class="time">{formatDuration(r.time_s)}</span>
          <b>{r.note}</b>
        {/each}
      </div>
    {/if}
    {#if ground === null}
      {#if ride.line.length > 1}<RouteShape line={ride.line} />{/if}
    {:else}
      <div class="map" data-testid="ride-map">
        {#if ground}
          <MapView
            geojson={ground.roads}
            overlays={ground.ground}
            ridden={{ on: ground.track, off: [] }}
            position={ride.graph[spot]?.at ?? null}
            bearing={headingAt(ride.graph, spot)}
            landmarks={names}
            inPage
          />
        {:else}
          <p class="muted">Opening the Map…</p>
        {/if}
      </div>
    {/if}
    {#if ride.graph.length > 1}
      <RideGraphs points={ride.graph} onPoint={(i) => (reading = i)} />
    {/if}
    {#if !ride.imported}
      <label>
        <input type="checkbox" bind:checked={trim} />
        Leave Out the First and Last 200 m, to Keep Your Front Door Private
      </label>
    {/if}
    {#if done}<Exported {done} strava={!ride.simulated && !ride.demo} onError={report} />{/if}
  {/if}
  <div class="actions">
    {#if !ride?.imported}
    <button
      class="ghost"
      onclick={() => onRace(file)}
      disabled={starting || !ride}
      title="Ride the same roads against the ghost of this ride"
    >
      {starting ? 'Loading…' : 'Race This Ride'}
    </button>
    <button class="ghost" onclick={save} disabled={busy || !ride}>
      {busy ? 'Exporting…' : 'Export FIT'}
    </button>
    {/if}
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
  .map {
    height: 24rem;
    flex: none;
    border-radius: 10px;
    overflow: hidden;
    background: var(--panel);
  }
  .map p {
    padding: 1rem;
  }
  .zones {
    display: grid;
    grid-template-columns: auto 1fr auto;
    align-items: center;
    gap: 0.3rem 0.8rem;
  }
  .stretches {
    display: grid;
    grid-template-columns: 1fr auto auto auto;
    gap: 0.3rem 1rem;
  }
  h2 {
    grid-column: 1 / -1;
    margin: 0;
    font-size: 1rem;
  }
  .bar i {
    display: block;
    height: 0.9rem;
    border-radius: 3px;
  }
  .time {
    text-align: right;
    font-variant-numeric: tabular-nums;
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    flex-wrap: wrap;
    gap: 0.6rem;
  }
</style>
