<script lang="ts">
  // First run (implementation-plan §5.1): weight, find home,
  // make a map round it, click your own road and pick a direction.
  import { areaBlocks, homeNow, prepareArea, savedAreas, saveFeel, saveMass, saveSetup, searchPlace, snapRoad } from './bridge'
  import { keep } from './choices'
  import { display, keepDisplay } from './display.svelte'
  import { areaDownload, closestBearing, compassName, parseLatLon, readFtp, readMaxHeart } from './format'
  import Downloading from './Downloading.svelte'
  import MapView from './MapView.svelte'
  import RideSettings from './RideSettings.svelte'
  import type { Blocks, HomeNow, OpenArea, Place, Progress, Setup, SetupDraft, Snap } from './types'

  interface Props {
    previous: Setup | null
    /** Home's map is there: it can have been deleted. */
    hasMap: boolean
    /** An earlier go at this that was not finished. */
    draft: SetupDraft | null
    /** A map already kept, to pick home on straight away. */
    opened?: OpenArea | null
    /** With what to tell the rider. */
    onDone: (said: string) => void
    onCancel: () => void
    /** Working on something: not a time to leave. */
    busy?: unknown
    /** To the backup screen; not there if this copy cannot back up. */
    onRestore?: () => void
  }

  let {
    previous,
    hasMap,
    draft,
    opened = null,
    busy = $bindable(false),
    onDone,
    onCancel,
    onRestore,
  }: Props = $props()

  /** How far round a new home the map reaches. It grows by itself from there,
   * and a much bigger one is slow to draw. */
  const REACH_KM = 10
  // svelte-ignore state_referenced_locally
  const home = previous?.home ?? null
  const isHome = (place: { lat: number; lon: number }) =>
    home !== null && place.lat === home.lat && place.lon === home.lon

  // The form starts from the saved values and is the rider's from then on. An
  // unfinished try at another area must not look like what is saved.
  // svelte-ignore state_referenced_locally
  let mass = $state(previous?.mass_kg ?? draft?.mass_kg ?? 85)
  let maxHeart = $state(readMaxHeart(localStorage.getItem('maxHeart')))
  let threshold = $state(readMaxHeart(localStorage.getItem('thresholdHeart')))
  let ftp = $state(readFtp(localStorage.getItem('ftp')))
  let feel = $state(display.feel)
  let homeBy = $state(display.homeBy)

  /** What is kept apart from home and weight. */
  async function saveRider() {
    await saveFeel(feel)
    Object.assign(display, { feel, homeBy })
    keepDisplay()
    keep('maxHeart', String(maxHeart ?? ''))
    keep('thresholdHeart', String(threshold ?? ''))
    keep('ftp', String(ftp ?? ''))
  }

  /** Of the map being made, for when home on it is saved. */
  let radius = REACH_KM
  /** Another home begun but never saved. */
  // svelte-ignore state_referenced_locally
  let begun = $state<Place | null>(draft && !isHome(draft) ? draft : null)
  let now = $state.raw<HomeNow | null>(null)
  if (home) {
    homeNow().then(
      (found) => (now = found),
      () => {},
    )
  }
  let query = $state('')
  let places = $state<Place[]>([])
  let refresh = $state(false)
  let progress = $state<Progress | null>(null)
  let err = $state<string | null>(null)

  // svelte-ignore state_referenced_locally
  let geojson = $state.raw<unknown>(opened?.roads ?? null)
  // svelte-ignore state_referenced_locally
  let centre = $state<[number, number] | null>(opened?.centre ?? null)
  let snap = $state<Snap | null>(null)
  let bearing = $state(0)

  /** What home's own map would take to download again. */
  let blocks = $state.raw<Blocks | null>(null)
  /** The first map of all: the map of England comes with it. */
  let noEngland = $state(false)
  savedAreas().then(
    (kept) => (noEngland = !kept.england?.whole),
    () => {},
  )
  // svelte-ignore state_referenced_locally
  const homeReach = Math.min(REACH_KM, previous?.radius_km ?? REACH_KM)
  if (home) {
    areaBlocks(home.lat, home.lon, homeReach).then(
      (b) => (blocks = b),
      () => {},
    )
  }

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
    radius = isHome({ lat, lon }) ? homeReach : REACH_KM
    const chosen = { name, lat, lon, mass_kg: mass, radius_km: radius }
    return prepareArea(chosen, refresh, (p) => {
      progress = p
    })
  }

  function download(place: Place) {
    if (!isHome(place)) begun = place
    attempt(async () => {
      const area = await fetchArea(place)
      snap = null
      if (home && isHome(place)) {
        // Already confirmed once: ready to save, or click to move it.
        snap = await snapRoad(home.lon, home.lat)
        bearing = closestBearing(snap.bearings, home.bearing_deg)
      }
      centre = [place.lon, place.lat]
      geojson = area
    })
  }

  /** Keep the saved home and change the weight; its map again if asked, or gone. */
  function saveChanges(saved: Setup) {
    attempt(async () => {
      await saveRider()
      if (hasMap && !refresh) {
        await saveMass(mass)
      } else {
        const { lat, lon } = saved.home
        await fetchArea({ name: 'Your Saved Home', lat, lon })
        await saveSetup({ mass_kg: mass, radius_km: radius, home: saved.home })
      }
      onDone(hasMap && !refresh ? 'Saved.' : 'Saved, and the map round home is ready.')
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
      await saveRider()
      await saveSetup({
        mass_kg: mass,
        radius_km: radius,
        home: { lon: s.position[0], lat: s.position[1], bearing_deg: bearing },
      })
      onDone('Home is saved. Ready to ride.')
    })
  }
</script>

{#if !geojson}
  <section class="form">
    <h1>{previous ? 'Rider and Home' : 'Set Up Your Rides'}</h1>
    <section class="card">
      <h2>You</h2>
      <label>
        Rider Plus Bike, kg
        <input type="number" min="30" max="250" bind:value={mass} disabled={!!busy} />
      </label>
      <label>
        Maximum Heart Rate, for Zones
        <input
          type="number"
          min="100"
          max="230"
          bind:value={maxHeart}
          onchange={() => {
            // Anything that cannot be one is cleared, not quietly ignored.
            maxHeart = readMaxHeart(maxHeart)
          }}
          disabled={!!busy}
          data-testid="max-heart"
        />
      </label>
      <label>
        FTP in Watts, for Training Load
        <input
          type="number"
          min="50"
          max="600"
          bind:value={ftp}
          onchange={() => {
            ftp = readFtp(ftp)
          }}
          disabled={!!busy}
          data-testid="ftp"
        />
      </label>
      <label>
        Threshold Heart Rate, for Training Load
        <input
          type="number"
          min="100"
          max="230"
          placeholder="Worked Out"
          bind:value={threshold}
          onchange={() => {
            threshold = readMaxHeart(threshold)
          }}
          disabled={!!busy}
          data-testid="threshold-heart"
        />
      </label>
      <p class="muted small">
        Zones need a heart rate strap. FTP is the most power you can hold for an hour, and threshold
        heart rate is what your heart does then. Left empty, it is worked out from your hardest rides.
      </p>
      <RideSettings bind:feel bind:homeBy disabled={!!busy} />
      <p class="muted small">100% is the real hill. It changes only what the trainer pushes back.</p>
    </section>
    <section class="card">
      <h2>Home</h2>
      {#if home}
        <p data-testid="home-now">
          {#if now}
            <strong>{now.road ?? 'Unnamed Road'}</strong>{now.near ? `, near ${now.near}` : ''}, setting
            off {compassName(home.bearing_deg)}
          {:else}
            Set at {home.lat.toFixed(4)}, {home.lon.toFixed(4)}
          {/if}
        </p>
        {#if !hasMap}
          <p data-testid="no-map">
            Its map has been deleted. Save makes it again. {areaDownload(homeReach, blocks, false)}
          </p>
        {/if}
        {#if now}
          <div class="where">
            <MapView
              geojson={now.roads}
              centre={now.position}
              position={now.position}
              bearing={home.bearing_deg}
            />
          </div>
        {/if}
        <button
          class="ghost"
          disabled={!!busy}
          onclick={() => download({ name: 'Your Saved Home', lat: home.lat, lon: home.lon })}
        >
          Move Home on the Map
        </button>
        {#if hasMap}
          <label class="check">
            <input type="checkbox" bind:checked={refresh} disabled={!!busy} />
            Download Its Height Data Again
          </label>
          {#if refresh}
            <p class="muted small">{areaDownload(homeReach, blocks, true)}</p>
          {/if}
        {/if}
      {/if}
      {#if begun}
        <p class="muted small">
          {home ? 'You began to move home here, and did not finish:' : 'You began with this place:'}
        </p>
        <button
          class={{ ghost: home !== null }}
          disabled={!!busy}
          onclick={() => begun && download(begun)}
          data-testid="known-place"
        >
          Carry On with {begun.name}
        </button>
      {/if}
      {#if !home && onRestore}
        <p class="muted small">Used Trundle before, and backed it up?</p>
        <button class="ghost" disabled={!!busy} onclick={onRestore} data-testid="restore">
          Restore from Google Drive
        </button>
      {/if}
      {#if !home}
        <p class="muted small">
          Next you'll click the road outside your door on the map, then press Save Home.
        </p>
      {/if}
      <form onsubmit={search}>
        <label for="home-query">
          {home ? 'Somewhere Else' : 'Home'}: Postcode, Place, or "lat, lon"
        </label>
        <div class="search">
          <input
            id="home-query"
            type="text"
            bind:value={query}
            disabled={!!busy}
            data-testid="home-query"
          />
          <button disabled={!!busy || query.trim() === ''}>Search</button>
        </div>
      </form>
      {#each places as place (place.name + place.lat)}
        <button class="ghost place" disabled={!!busy} onclick={() => download(place)}>
          {place.name}
        </button>
      {/each}
      {#if !home || places.length}
        <p class="muted small" data-testid="new-home">
          A new home needs the height of the ground round it. {areaDownload(REACH_KM, null, false, noEngland)}
          England only.
        </p>
      {/if}
      <p class="muted small">
        A search goes to OpenStreetMap's Nominatim. Home itself is stored on this
        computer, and in your own Google Drive if you turn on Backup.
      </p>
    </section>
    {#if progress}
      <Downloading {progress} />
    {:else if busy}
      <p>Working…</p>
    {/if}
    {#if err}<p class="err">{err}</p>{/if}
    <div class="actions">
      <button class="ghost" disabled={!!busy} onclick={onCancel} data-testid="cancel">Cancel</button>
      {#if previous}
        <button
          disabled={!!busy || !mass}
          onclick={() => previous && saveChanges(previous)}
          data-testid="save-changes"
        >
          {hasMap && !refresh ? 'Save' : 'Save and Make the Map'}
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
    <button disabled={!!busy || !snap} onclick={save} data-testid="save-home">Save Home</button>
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
  /* Side by side where there is room, so that nothing has to be scrolled to. */
  @media (min-width: 1000px) {
    .form {
      display: grid;
      grid-template-columns: repeat(2, minmax(0, 1fr));
      align-items: start;
      width: min(66rem, 94%);
    }
    .form > :global(:not(.card)) {
      grid-column: 1 / -1;
    }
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
  .card :global(.row) {
    display: grid;
    grid-template-columns: 8rem minmax(0, 1fr);
    align-items: center;
    gap: 0.8rem;
  }
  .card :global(.row select) {
    box-sizing: border-box;
    width: 100%;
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
  .where {
    display: flex;
    height: 12rem;
    border-radius: 8px;
    overflow: hidden;
  }
  .map {
    flex: 1;
    min-height: 0;
  }
</style>
