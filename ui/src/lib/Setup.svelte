<script lang="ts">
  // First run (implementation-plan §5.1): weight and area size, find home,
  // download the roads round it, click your own road and pick a direction.
  import { areaBlocks, prepareArea, saveMass, saveSetup, searchPlace, snapRoad } from './bridge'
  import { areaDownload, closestBearing, compassName, parseLatLon } from './format'
  import MapView from './MapView.svelte'
  import type { OpenArea, Place, Progress, Setup, SetupDraft, Snap } from './types'

  interface Props {
    previous: Setup | null
    /** An earlier go at this that was not finished. */
    draft: SetupDraft | null
    /** A map already kept, to pick home on straight away. */
    opened?: OpenArea | null
    onDone: () => void
    onCancel: () => void
  }

  let { previous, draft, opened = null, onDone, onCancel }: Props = $props()

  /** The map grows by itself, and a much bigger one is slow to draw. Earlier
   * versions offered up to 25. */
  const MOST_KM = 10

  // The form starts from the saved values and is the rider's from then on. An
  // unfinished try at another area must not look like what is saved.
  // svelte-ignore state_referenced_locally
  let mass = $state(previous?.mass_kg ?? draft?.mass_kg ?? 85)
  // svelte-ignore state_referenced_locally
  let radius = $state(Math.min(MOST_KM, previous?.radius_km ?? draft?.radius_km ?? MOST_KM))
  // The place to offer again: the one under way, else the saved home.
  // svelte-ignore state_referenced_locally
  let known = $state<Place | null>(
    draft ?? (previous && { name: 'Your Saved Home', lat: previous.home.lat, lon: previous.home.lon }),
  )
  let query = $state('')
  let places = $state<Place[]>([])
  let refresh = $state(false)
  let progress = $state<Progress | null>(null)
  let busy = $state(false)
  let err = $state<string | null>(null)

  // svelte-ignore state_referenced_locally
  let geojson = $state.raw<unknown>(opened?.roads ?? null)
  // svelte-ignore state_referenced_locally
  let centre = $state<[number, number] | null>(opened?.centre ?? null)
  let snap = $state<Snap | null>(null)
  let bearing = $state(0)

  let blocks = $state.raw<{ total: number; missing: number } | null>(null)
  $effect(() => {
    if (!known || busy) return
    let current = true
    areaBlocks(known.lat, known.lon, radius)
      .then((b) => current && (blocks = b))
      .catch(() => current && (blocks = null))
    return () => {
      current = false
    }
  })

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
        await fetchArea({ name: 'Your Saved Home', lat, lon })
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
    <h1>Set Up Your Rides</h1>
    <section class="card">
      <h2>You and Your Area</h2>
      <label>
        Rider Plus Bike, kg
        <input type="number" min="30" max="250" bind:value={mass} disabled={busy} />
      </label>
      <label>
        Area Radius: {radius} km
        <input type="range" min="5" max={MOST_KM} bind:value={radius} disabled={busy} />
      </label>
      <p class="muted small">
        {areaDownload(radius, blocks, refresh)} The map also grows by itself as you ride, so a small
        area is enough to start with. England only.
      </p>
      <label class="check">
        <input type="checkbox" bind:checked={refresh} disabled={busy} />
        Download Map Data Again, Ignoring the Saved Copy
      </label>
    </section>
    <section class="card">
      <h2>Home</h2>
      {#if known}
        <button
          class={{ ghost: previous !== null }}
          disabled={busy}
          onclick={() => known && download(known)}
          data-testid="known-place"
        >
          {known.lat === previous?.home.lat && known.lon === previous.home.lon
            ? 'Move Home on the Map'
            : `Carry On with ${known.name}`}
        </button>
        <p class="muted small">Map data already downloaded is kept. Or search for somewhere else:</p>
      {/if}
      {#if !previous}
        <p class="muted small">
          Next you'll click the road outside your door on the map, then press Save Home.
        </p>
      {/if}
      <form onsubmit={search}>
        <label for="home-query">Home Postcode, Place, or "lat, lon"</label>
        <div class="search">
          <input
            id="home-query"
            type="text"
            bind:value={query}
            disabled={busy}
            data-testid="home-query"
          />
          <button disabled={busy || query.trim() === ''}>Search</button>
        </div>
      </form>
      {#each places as place (place.name + place.lat)}
        <button class="ghost place" disabled={busy} onclick={() => download(place)}>
          {place.name}
        </button>
      {/each}
      <p class="muted small">
        A search goes to OpenStreetMap's Nominatim. Home itself is stored only on this computer.
      </p>
    </section>
    {#if progress}
      <p data-testid="progress">
        Downloading {progress.stage}: {progress.done + 1} of {progress.total}
      </p>
      <progress max={progress.total} value={progress.done}></progress>
    {:else if busy}
      <p>Working…</p>
    {/if}
    {#if err}<p class="err">{err}</p>{/if}
    <div class="actions">
      <button class="ghost" disabled={busy} onclick={onCancel} data-testid="cancel">Cancel</button>
      {#if previous}
        <button
          disabled={busy || !mass}
          onclick={() => previous && saveChanges(previous)}
          data-testid="save-changes"
        >
          {radius === previous.radius_km && !refresh ? 'Save' : 'Save and Download the Map'}
        </button>
      {/if}
    </div>
  </section>
{:else}
  <header>
    <span>
      {#if snap}
        Start on <strong>{snap.name ?? 'Unnamed Road'}</strong>, heading
      {:else}
        Click the road outside your door, then press Save Home.
      {/if}
    </span>
    {#if snap}
      {#each snap.bearings as b (b)}
        <button class={['ghost', { chosen: bearing === b }]} onclick={() => (bearing = b)}>
          {compassName(b)}
        </button>
      {/each}
    {/if}
    <button disabled={busy || !snap} onclick={save} data-testid="save-home">Save Home</button>
    {#if err}<span class="err">{err}</span>{/if}
    <span class="spacer"></span>
    <button class="ghost" onclick={() => (opened ? onCancel() : (geojson = null))}>Back</button>
  </header>
  <div class="map">
    <MapView {geojson} {centre} position={snap?.position ?? null} {bearing} onPick={pick} />
  </div>
{/if}

<style>
  .form {
    margin: auto;
    width: min(34rem, 92%);
    display: flex;
    flex-direction: column;
    gap: 0.9rem;
    padding: 1rem 0;
  }
  h1 {
    margin: 0;
  }
  .card {
    border-radius: 10px;
    background: var(--panel);
    padding: 0.9rem 1.2rem 1.1rem;
    display: flex;
    flex-direction: column;
    gap: 0.7rem;
  }
  h2 {
    margin: 0;
    font-size: 1.2rem;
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
  .search {
    display: flex;
    gap: 0.5rem;
  }
  .search input {
    flex: 1;
    min-width: 0;
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 0.6rem;
  }
  .actions button {
    min-width: 8rem;
  }
  .place {
    text-align: left;
  }
  .map {
    flex: 1;
    min-height: 0;
  }
</style>
