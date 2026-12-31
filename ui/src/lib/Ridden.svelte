<script lang="ts">
  // Every road the rider has been along, on the map round home.
  import { onMount } from 'svelte'
  import { planGround, roadsRidden } from './bridge'
  import type { Landmark } from './landmarks'
  import MapView from './MapView.svelte'
  import { britain, type Town } from './places'
  import { howMuch } from './ridden'
  import type { RoadsRidden } from './types'

  let all = $state.raw<RoadsRidden | null>(null)
  /** Woods, water and buildings, as far as they are kept already. */
  let ground = $state.raw<unknown>(null)
  let towns = $state.raw<Town[]>([])
  let err = $state<string | null>(null)
  const names = $derived(
    towns.map(([name, lon, lat]): Landmark => ({ name, kind: 'village', at: [lon, lat] })),
  )

  onMount(async () => {
    britain().then((b) => (towns = b.towns), () => {})
    try {
      all = await roadsRidden()
    } catch (e) {
      err = String(e)
      return
    }
    // Only there to look at: the map does without.
    planGround(false, false).then((g) => (ground = g.geojson), () => {})
  })
</script>

{#if err}
  <p class="err" data-testid="ridden-error">{err}</p>
{:else if !all}
  <p>Looking Through Your Rides…</p>
{:else if !all.rides}
  <p>No rides yet. The roads you ride are coloured in here.</p>
{:else}
  <p data-testid="ridden">
    {howMuch(all)}
    {#if all.pretend}These are from simulated rides, until you finish one on your trainer.{/if}
  </p>
  <div class="map">
    <MapView geojson={all.roads} ridden={all} position={all.start} overlays={ground} landmarks={names} />
  </div>
{/if}

<style>
  p {
    margin: 0;
  }
  .map {
    flex: 1;
    min-height: 14rem;
    border-radius: 10px;
    overflow: hidden;
  }
  .err {
    color: #ff8f6b;
  }
</style>
