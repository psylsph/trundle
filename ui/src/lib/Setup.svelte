<script lang="ts">
  // First run (implementation-plan §5.1): weight and area size, find home,
  // download the roads round it, click your own road and pick a direction.
  import { prepareArea, saveMass, saveSetup, searchPlace, snapRoad } from './bridge'
  import { areaDownloadGb, closestBearing, compassName, parseLatLon } from './format'
  import MapView from './MapView.svelte'
  import type { Place, Progress, Setup, SetupDraft, Snap } from './types'

  interface Props {
    previous: Setup | null
    /** An earlier go at this that was not finished. */
    draft: SetupDraft | null
    onDone: () => void
    onCancel: () => void
  }

  let { previous, draft, onDone, onCancel }: Props = $props()

  // The form starts from the saved values and is the rider's from then on.
  // svelte-ignore state_referenced_locally
  let mass = $state(draft?.mass_kg ?? previous?.mass_kg ?? 85)
  // svelte-ignore state_referenced_locally
  let radius = $state(draft?.radius_km ?? previous?.radius_km ?? 10)
  // The place to offer again: the one under way, else the saved home.
  // svelte-ignore state_referenced_locally
  let known = $state<Place | null>(
    draft ?? (previous && { name: 'your saved home', lat: previous.home.lat, lon: previous.home.lon }),
  )
  let query = $state('')
  let places = $state<Place[]>([])
  let refresh = $state(false)
  let progress = $state<Progress | null>(null)
  let busy = $state(false)
  let err = $state<string | null>(null)

  let geojson = $state.raw<unknown>(null)
  let centre = $state<[number, number] | null>(null)
  let snap = $state<Snap | null>(null)
  let bearing = $state(0)

  async function attempt(work: () => Promise<void>) {
    busy = true
    err = null
    try {
      await work()
    } catch (e) {
      err = String(e)
    } finally {
      busy = false
      progress = null
    }
  }

  function search(ev: SubmitEvent) {
    ev.preventDefault()
    const typed = parseLatLon(query)
    if (typed) {
      download({ name: query, ...typed })
      return
    }
    attempt(async () => {
      places = await searchPlace(query)
      if (places.length === 0) err = 'Nothing found. Try a postcode, or "lat, lon".'
    })
  }

  function fetchArea({ name, lat, lon }: Place) {
    const chosen = { name, lat, lon, mass_kg: mass, radius_km: radius }
    return prepareArea(chosen, refresh, (p) => {
      progress = p
    })
  }

  function download(place: Place) {
    known = place
    attempt(async () => {
      const area = await fetchArea(place)
      snap = null
      const home = previous?.home
      if (home && home.lat === place.lat && home.lon === place.lon) {
        // Already confirmed once: ready to save, or click to move it.
        snap = await snapRoad(home.lon, home.lat)
        bearing = closestBearing(snap.bearings, home.bearing_deg)
      }
      centre = [place.lon, place.lat]
      geojson = area
    })
  }

  /** Keep the saved home and change the weight, and the area if it differs. */
  function saveChanges(saved: Setup) {
    attempt(async () => {
      if (radius === saved.radius_km && !refresh) {
        await saveMass(mass)
      } else {
        const { lat, lon } = saved.home
        await fetchArea({ name: 'your saved home', lat, lon })
        await saveSetup({ mass_kg: mass, radius_km: radius, home: saved.home })
      }
      onDone()
    })
  }

  function pick(lon: number, lat: number) {
    attempt(async () => {
      snap = await snapRoad(lon, lat)
      bearing = snap.bearings[0] ?? 0
    })
  }

  function save() {
    const s = snap
    if (!s) return
    attempt(async () => {
      await saveSetup({
        mass_kg: mass,
        radius_km: radius,
        home: { lon: s.position[0], lat: s.position[1], bearing_deg: bearing },
      })
      onDone()
    })
  }
</script>

{#if !geojson}
  <section class="form">
    <h1>Set up your rides</h1>
    <label>
      Rider plus bike, kg
      <input type="number" min="30" max="250" bind:value={mass} disabled={busy} />
    </label>
    <label>
      Area radius: {radius} km
      <input type="range" min="5" max="25" bind:value={radius} disabled={busy} />
    </label>
    <p class="muted">
      About {areaDownloadGb(radius).toFixed(1)} GB of 1 m elevation data, downloaded once. England
      only.
    </p>
    {#if previous}
      {@const saved = previous}
      <button
        disabled={busy || !mass}
        onclick={() => saveChanges(saved)}
        data-testid="save-changes"
      >
        {radius === saved.radius_km && !refresh ? 'Save' : 'Save and download the map'}
      </button>
      <p class="muted small">Keeps your home where it is. To move it:</p>
    {/if}
    {#if known}
      {@const place = known}
      <button
        class={{ ghost: previous !== null }}
        disabled={busy}
        onclick={() => download(place)}
        data-testid="known-place"
      >
        {place.lat === previous?.home.lat && place.lon === previous.home.lon
          ? 'Move home on the map'
          : `Carry on with ${place.name}`}
      </button>
      <p class="muted small">Map data already downloaded is kept. Or search for somewhere else:</p>
    {/if}
    {#if !previous}
      <p class="muted small">
        Next you'll click the road outside your door on the map, then press Save home.
      </p>
    {/if}
    <form onsubmit={search}>
      <label>
        Home postcode, place, or "lat, lon"
        <input type="text" bind:value={query} disabled={busy} data-testid="home-query" />
      </label>
      <button disabled={busy || query.trim() === ''}>Search</button>
    </form>
    <p class="muted small">
      A search goes to OpenStreetMap's Nominatim. Home itself is stored only on this computer.
    </p>
    {#each places as place (place.name + place.lat)}
      <button class="ghost place" disabled={busy} onclick={() => download(place)}>
        {place.name}
      </button>
    {/each}
    <label class="check">
      <input type="checkbox" bind:checked={refresh} disabled={busy} />
      Download map data again, ignoring the saved copy
    </label>
    {#if progress}
      <p data-testid="progress">
        Downloading {progress.stage}: {progress.done + 1} of {progress.total}
      </p>
      <progress max={progress.total} value={progress.done}></progress>
    {:else if busy}
      <p>Working…</p>
    {/if}
    {#if err}<p class="err">{err}</p>{/if}
    <button class="ghost" disabled={busy} onclick={onCancel}>Cancel</button>
  </section>
{:else}
  <header>
    <span>
      {#if snap}
        Start on <strong>{snap.name ?? 'unnamed road'}</strong>, heading
      {:else}
        Click the road outside your door, then press Save home.
      {/if}
    </span>
    {#if snap}
      {#each snap.bearings as b (b)}
        <button class={['ghost', { chosen: bearing === b }]} onclick={() => (bearing = b)}>
          {compassName(b)}
        </button>
      {/each}
    {/if}
    <button disabled={busy || !snap} onclick={save} data-testid="save-home">Save home</button>
    {#if err}<span class="err">{err}</span>{/if}
    <span class="spacer"></span>
    <button class="ghost" onclick={() => (geojson = null)}>Back</button>
  </header>
  <div class="map">
    <MapView {geojson} {centre} position={snap?.position ?? null} {bearing} onPick={pick} />
  </div>
{/if}

<style>
  .form {
    margin: auto;
    width: min(30rem, 92%);
    display: flex;
    flex-direction: column;
    gap: 0.7rem;
    padding: 1rem 0;
    overflow: auto;
  }
  h1 {
    margin: 0;
  }
  label,
  form {
    display: flex;
    flex-direction: column;
    gap: 0.3rem;
  }
  .check {
    flex-direction: row;
    align-items: center;
  }
  .place {
    text-align: left;
  }
  .map {
    flex: 1;
    min-height: 0;
  }
</style>
