<script lang="ts">
  // Pick places on the map that a made-up route must pass through.
  import { onMount } from 'svelte'
  import { homeMap, searchPlace } from './bridge'
  import MapView from './MapView.svelte'
  import { MOST_PINS, onRoad, type Pin, type Roads } from './pins'
  import { britain, kmApart, type Point, type Town } from './places'
  import type { Place } from './types'

  interface Props {
    pins: Pin[]
    home: { lat: number; lon: number; bearing_deg: number } | null
    onDone: () => void
  }
  let { pins = $bindable(), home, onDone }: Props = $props()

  let roads = $state.raw<Roads | null>(null)
  let towns = $state.raw<Town[]>([])
  let query = $state('')
  let found = $state.raw<Place[]>([])
  let busy = $state(false)
  let err = $state<string | null>(null)
  const full = $derived(pins.length >= MOST_PINS)

  onMount(async () => {
    // Names only help to find the way about.
    britain().then((b) => (towns = b.towns), () => {})
    try {
      roads = (await homeMap()) as Roads
    } catch (e) {
      err = String(e)
    }
  })

  function add(at: Point, missing = 'No road there. Click nearer to one.') {
    if (!roads) return
    err = null
    if (full) {
      err = `A route can have up to ${MOST_PINS} places.`
      return
    }
    const pin = onRoad(roads, at)
    if (pin) pins = [...pins, pin]
    else err = missing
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
    const at: Point = [place.lon, place.lat]
    const km = home && Math.round(kmApart([home.lon, home.lat], at))
    const away = km ? ` It is ${km} km from home.` : ''
    // The full address is a line and a half long.
    add(
      at,
      `${place.name.split(',')[0]} is not on your map.${away} Pick somewhere among the roads shown.`,
    )
  }
</script>

<section class="pins">
  <div class="side">
    <h1>Places to Pass</h1>
    <p class="muted small">
      Click the map to add a place; drag one to move it. The route passes them in this order. A one
      way route ends at the last.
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
    <p class="muted small">A search goes to OpenStreetMap's Nominatim.</p>
    {#if err}<p class="err" data-testid="pin-error">{err}</p>{/if}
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
    <div class="actions">
      <button class="ghost" disabled={!pins.length} onclick={() => (pins = [])}>Clear All</button>
      <button onclick={onDone} data-testid="pins-done">Done</button>
    </div>
  </div>
  <div class="map">
    {#if roads}
      <MapView
        geojson={roads}
        position={home && [home.lon, home.lat]}
        bearing={home?.bearing_deg}
        pins={pins.map((p) => p.at)}
        {towns}
        onPick={(lon, lat) => add([lon, lat])}
        onMovePin={(i, lon, lat) => move(i, [lon, lat])}
      />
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
  .actions {
    display: flex;
    gap: 0.6rem;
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
