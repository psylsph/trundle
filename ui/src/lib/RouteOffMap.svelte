<script lang="ts">
  // A route that leaves the map, or was never on it: offer it one of its own.
  import { fetchRouteMap, saveRoute } from './bridge'
  import Downloading from './Downloading.svelte'
  import { areaDownload, formatDistance } from './format'
  import type { OpenRoute, Progress } from './types'

  interface Props {
    route: OpenRoute
    /** With its map, ready to look at. */
    onFetched: (route: OpenRoute) => void
    /** Carry on with the part that is on the map. */
    onAsItIs: () => void
    onCancel: () => void
    /** Kept, for its map to be made another day. */
    onSaved: () => void
  }

  let { route, onFetched, onAsItIs, onCancel, onSaved }: Props = $props()

  let busy = $state(false)
  let progress = $state<Progress | null>(null)
  let err = $state<string | null>(null)

  async function download() {
    busy = true
    err = null
    try {
      onFetched(await fetchRouteMap(route, (p) => (progress = p)))
    } catch (e) {
      err = String(e)
    } finally {
      busy = false
      progress = null
    }
  }

  async function save() {
    busy = true
    err = null
    try {
      await saveRoute(route)
      onSaved()
    } catch (e) {
      err = String(e)
    } finally {
      busy = false
    }
  }
</script>

<section class="off">
  <h1>This Route Needs a Map</h1>
  <p class="muted">{route.title}</p>
  <p>
    {#if route.preview}
      Only {Math.floor(route.preview.matched_pct)}% of it is on your map, {formatDistance(
        route.preview.distance_m,
      )}. The rest needs a map of the ground along it.
    {:else}
      None of it is on your map. Trundle can make a map of the ground along it.
    {/if}
  </p>
  <p data-testid="route-download"><b>{areaDownload(0, route.map, false)}</b></p>
  <p class="muted small">
    You start where the route starts. Your home and the map round it stay as they are. England only.
  </p>
  <p class="muted small" data-testid="map-later">
    {route.gpx ? 'You can save the route now and' : 'The route is saved, so you can'} make its map when you want
    to ride it.
  </p>
  {#if progress}
    <Downloading {progress} />
  {:else if busy}
    <p>Working…</p>
  {/if}
  {#if err}
    <p class="err" data-testid="route-map-error">{err}</p>
    <p class="muted small">What was already downloaded is kept, so making the map again carries on from there.</p>
  {/if}
  <div class="actions">
    <button class="ghost" onclick={onCancel} disabled={busy}>Cancel</button>
    {#if route.gpx}
      <button class="ghost" onclick={save} disabled={busy}>Save for Later</button>
    {/if}
    {#if route.preview}
      <button class="ghost" onclick={onAsItIs} disabled={busy}>Use the Part on My Map</button>
    {/if}
    <button onclick={download} disabled={busy} data-testid="fetch-route-map">
      {busy ? 'Making Its Map…' : 'Make Its Map'}
    </button>
  </div>
</section>

<style>
  .off {
    width: min(40rem, 92vw);
    margin: auto;
    padding: 1.2rem 0;
    display: flex;
    flex-direction: column;
    gap: 0.8rem;
  }
  h1,
  p {
    margin: 0;
    overflow-wrap: anywhere;
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    flex-wrap: wrap;
    gap: 0.6rem;
  }
</style>
