<script lang="ts">
  // Pick places on the map that a made-up route must pass through, round home
  // or anywhere else a map can be fetched for.
  import { onDestroy, onMount } from 'svelte'
  import { areaBlocks, planAway, planGround, planLandmarks, planMap, searchPlace } from './bridge'
  import Downloading from './Downloading.svelte'
  import { areaDownload } from './format'
  import { KINDS, type Landmark, type LandmarkKind } from './landmarks'
  import MapView from './MapView.svelte'
  import { MOST_PINS, mapRadiusKm, onRoad, type Pin, type Roads } from './pins'
  import { britain, kmApart, type Point, type Town } from './places'
  import type { Place, PlanMap, Progress, RouteWish } from './types'

  interface Props {
    pins: Pin[]
    /** Where routes start, when not at home. */
    away: string | null
    home: { lat: number; lon: number; bearing_deg: number } | null
    wish: RouteWish
    onDone: () => void
  }
  let { pins = $bindable(), away = $bindable(), home, wish, onDone }: Props = $props()

  let map = $state.raw<PlanMap | null>(null)
  let landmarks = $state.raw<Landmark[]>([])
  let ground = $state.raw<unknown>(null)
  let towns = $state.raw<Town[]>([])
  let hidden = $state.raw<LandmarkKind[]>(['station', 'bikes'])
  /** What the map is still short of. */
  let wanting = $state<string | null>(null)
  let query = $state('')
  let found = $state.raw<Place[]>([])
  /** Off the map: a new start, if the rider wants the download. */
  let far = $state.raw<{ place: Place; size: string } | null>(null)
  let progress = $state<Progress | null>(null)
  let busy = $state(false)
  let err = $state<string | null>(null)
  const roads = $derived(map?.roads as Roads | undefined)
  const full = $derived(pins.length >= MOST_PINS)
  const radius = $derived(mapRadiusKm(wish))
  const short = (p: Place) => p.name.split(',')[0]
  /** Until the map's own names are here, those of the bigger places. */
  const named = $derived.by(() => {
    const own = landmarks.filter((l) => !hidden.includes(l.kind))
    if (landmarks.length) return own
    return towns.map(([name, lon, lat]): Landmark => ({ name, kind: 'village', at: [lon, lat] }))
  })

  /** Goes up with each map, so that a slow answer about the last is dropped. */
  let turn = 0
  onDestroy(() => (turn += 1))

  /** Roads first, then what there is to see, then the ground under it. */
  async function show(next: PlanMap) {
    const mine = ++turn
    const from = away !== null
    map = next
    landmarks = []
    ground = null
    wanting = 'Finding landmarks…'
    try {
      const { landmarks: all, problem } = await planLandmarks(from)
      if (mine !== turn) return
      landmarks = all
      wanting = 'Drawing woods, water and buildings…'
      let kept = await planGround(from, false)
      if (mine !== turn) return
      ground = kept.geojson
      if (kept.missing) {
        wanting = 'Downloading woods, water and buildings. You can carry on meanwhile.'
        kept = await planGround(from, true)
        if (mine !== turn) return
        ground = kept.geojson
      }
      const short = problem ?? kept.problem
      wanting = short && `Some of the map is missing: ${short}`
    } catch (e) {
      if (mine === turn) wanting = String(e)
    }
  }

  async function open() {
    busy = true
    try {
      show(await planMap(away !== null))
    } catch (e) {
      err = String(e)
    } finally {
      busy = false
    }
  }

  onMount(() => {
    britain().then((b) => (towns = b.towns), () => {})
    open()
  })

  function add(at: Point, name?: string) {
    if (!roads) return
    err = null
    if (full) {
      err = `A route can have up to ${MOST_PINS} places.`
      return
    }
    const pin = onRoad(roads, at)
    if (pin) pins = [...pins, { ...pin, name: name ?? pin.name }]
    else err = name ? `${name} is too far from a road you can ride.` : 'No road there. Click nearer to one.'
  }

  function move(i: number, at: Point) {
    if (!roads) return
    const pin = onRoad(roads, at)
    err = pin ? null : 'No road there. The place was left where it was.'
    // A new list either way, so that a marker let go of off the roads goes back.
    pins = pins.map((p, j) => (j === i && pin ? pin : { ...p }))
  }

  function earlier(i: number) {
    pins = [...pins.slice(0, i - 1), pins[i], pins[i - 1], ...pins.slice(i + 1)]
  }

  async function search(ev: SubmitEvent) {
    ev.preventDefault()
    busy = true
    err = null
    try {
      found = await searchPlace(query)
      if (!found.length) err = 'Nothing found. Try a postcode or a place name.'
    } catch (e) {
      err = String(e)
    } finally {
      busy = false
    }
  }

  function choose(place: Place) {
    found = []
    far = null
    const at: Point = [place.lon, place.lat]
    if (roads && onRoad(roads, at)) {
      add(at, short(place))
      return
    }
    far = { place, size: areaDownload(radius, null, false) }
    areaBlocks(place.lat, place.lon, radius).then(
      (blocks) => {
        if (far?.place === place) far = { place, size: areaDownload(radius, blocks, false) }
      },
      () => {},
    )
  }

  async function startAt(place: Place) {
    busy = true
    err = null
    try {
      const next = await planAway(place, radius, (p) => (progress = p))
      away = short(place)
      pins = []
      far = null
      show(next)
    } catch (e) {
      err = String(e)
    } finally {
      busy = false
      progress = null
    }
  }

  function goHome() {
    away = null
    pins = []
    err = null
    open()
  }

  function toggle(kind: LandmarkKind) {
    hidden = hidden.includes(kind) ? hidden.filter((k) => k !== kind) : [...hidden, kind]
  }
</script>

<section class="pins">
  <div class="side">
    <h1>Places to Pass</h1>
    <p class="muted small">
      Click a landmark or a road to add it; drag a place to move it. The route passes them in this
      order. A one way route ends at the last.
    </p>
    <form onsubmit={search}>
      <input
        type="text"
        aria-label="Find a Place"
        placeholder="Postcode or Place"
        bind:value={query}
        disabled={busy}
        data-testid="pin-query"
      />
      <button class="ghost" disabled={busy || !roads || !query.trim()}>Search</button>
    </form>
    {#each found as place (place.name + place.lat)}
      <button class="ghost found" onclick={() => choose(place)}>{place.name}</button>
    {/each}
    {#if far}
      <div class="far" data-testid="far">
        <p>
          <b>{short(far.place)}</b> is off this map{home
            ? `, ${Math.round(kmApart([home.lon, home.lat], [far.place.lon, far.place.lat]))} km from home`
            : ''}. Start your route there instead?
        </p>
        <p class="muted small">
          {far.size} Covers {radius} km round it. Home stays as it is. England only.
        </p>
        <div class="actions">
          <button class="ghost" disabled={busy} onclick={() => (far = null)}>Cancel</button>
          <button disabled={busy} onclick={() => far && startAt(far.place)} data-testid="start-there">
            Start There
          </button>
        </div>
      </div>
    {/if}
    {#if progress}<Downloading {progress} />{/if}
    <p class="muted small">
      Anywhere in England. A search goes to OpenStreetMap's Nominatim.
    </p>
    {#if err}<p class="err" data-testid="pin-error">{err}</p>{/if}
    <p class="from">
      <span>Starts {away ? `in ${away}` : 'at Home'}</span>
      {#if away}<button class="ghost" disabled={busy} onclick={goHome}>Back to Home</button>{/if}
    </p>
    <ol>
      {#each pins as pin, i (i)}
        <li>
          <span class="number">{i + 1}</span>
          <span class="name">{pin.name}</span>
          {#if i}
            <button class="ghost" aria-label="Move {pin.name} Earlier" title="Earlier" onclick={() => earlier(i)}>
              ▲
            </button>
          {/if}
          <button
            class="ghost"
            aria-label="Remove {pin.name}"
            title="Remove"
            onclick={() => (pins = pins.filter((_, j) => j !== i))}
          >
            ✕
          </button>
        </li>
      {/each}
    </ol>
    <fieldset>
      <legend>Show on the Map</legend>
      {#each KINDS as { kind, label, color } (kind)}
        <label>
          <input type="checkbox" checked={!hidden.includes(kind)} onchange={() => toggle(kind)} />
          <span class="dot" style:background={color}></span>
          {label}
        </label>
      {/each}
    </fieldset>
    {#if wanting}<p class="muted small" data-testid="wanting">{wanting}</p>{/if}
    <div class="actions last">
      <button class="ghost" disabled={!pins.length} onclick={() => (pins = [])}>Clear All</button>
      <button disabled={busy} onclick={onDone} data-testid="pins-done">Done</button>
    </div>
  </div>
  <div class="map">
    {#if roads}
      <!-- A new map each time, to look at the whole of it. -->
      {#key map}
        <MapView
          geojson={roads}
          position={map?.start}
          bearing={away ? 0 : home?.bearing_deg}
          overlays={ground}
          landmarks={named}
          pins={pins.map((p) => p.at)}
          onPick={(lon, lat) => add([lon, lat])}
          onLandmark={(l) => add(l.at, l.name)}
          onMovePin={(i, lon, lat) => move(i, [lon, lat])}
        />
      {/key}
    {:else if !err}
      <p class="wait">Loading Your Map…</p>
    {/if}
  </div>
</section>

<style>
  .pins {
    flex: 1;
    min-height: 0;
    display: grid;
    grid-template-columns: minmax(16rem, 22rem) minmax(0, 1fr);
  }
  .side {
    display: flex;
    flex-direction: column;
    gap: 0.7rem;
    padding: 1.2rem;
    overflow: auto;
  }
  h1,
  p {
    margin: 0;
  }
  form {
    display: flex;
    gap: 0.5rem;
  }
  form input {
    flex: 1;
    min-width: 0;
  }
  .found {
    text-align: left;
  }
  ol {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 0.4rem;
  }
  li {
    display: flex;
    align-items: center;
    gap: 0.5rem;
  }
  .number {
    flex: none;
    width: 1.6rem;
    border-radius: 1rem;
    background: var(--sign-yellow);
    color: var(--ink);
    font-weight: 700;
    line-height: 1.6rem;
    text-align: center;
  }
  .name {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .far {
    display: flex;
    flex-direction: column;
    gap: 0.5rem;
    padding: 0.8rem;
    border-left: 4px solid var(--sign-yellow);
    border-radius: 4px;
    background: var(--panel);
  }
  .from {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.5rem;
    font-weight: 600;
  }
  fieldset {
    margin: 0;
    padding: 0;
    border: none;
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 0.3rem 0.8rem;
    font-size: 0.95rem;
  }
  legend {
    padding: 0 0 0.4rem;
    font-weight: 600;
  }
  label {
    display: flex;
    align-items: center;
    gap: 0.4rem;
  }
  .dot {
    flex: none;
    width: 0.7rem;
    height: 0.7rem;
    border: 1.5px solid #fff;
    border-radius: 50%;
  }
  .actions {
    display: flex;
    gap: 0.6rem;
  }
  .last {
    margin-top: auto;
  }
  .actions button {
    flex: 1;
  }
  .map {
    min-width: 0;
    min-height: 0;
  }
  .wait {
    padding: 1.2rem;
  }
</style>
