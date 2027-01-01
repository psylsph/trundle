<script lang="ts">
  // Pick a distance, terrain and shape, and get a route made up from home.
  import type { RouteWish } from './types'

  interface Props {
    wish: RouteWish
    busy: boolean
    /** How many places it has to pass. */
    places: number
    /** Where it starts, if not at home. */
    from: string | null
    onPlaces: () => void
    onGenerate: () => void
  }

  let { wish = $bindable(), busy, places, from, onPlaces, onGenerate }: Props = $props()

  let km = $state(wish.metres / 1000)

  /** The form is taken down meanwhile, so what was typed is kept first. */
  function choosePlaces() {
    if (km >= 1 && km <= 300) wish = { ...wish, metres: km * 1000 }
    onPlaces()
  }
</script>

<form
  onsubmit={(e) => {
    e.preventDefault()
    wish = { ...wish, metres: km * 1000 }
    onGenerate()
  }}
>
  <span class="distance">
    <input
      type="number"
      aria-label="Distance"
      bind:value={km}
      min="1"
      max="300"
      step="any"
      required
      disabled={busy}
      data-testid="route-km"
    />
    km
  </span>
  <select aria-label="Terrain" bind:value={wish.terrain} disabled={busy} data-testid="terrain">
    <option value="flat">Flat</option>
    <option value="rolling">Rolling</option>
    <option value="hilly">Hilly</option>
  </select>
  <select aria-label="Shape" bind:value={wish.shape} disabled={busy} data-testid="shape">
    <option value="loop">Loop</option>
    <option value="oneWay">One Way</option>
  </select>
  <label>
    <input type="checkbox" bind:checked={wish.offRoad} disabled={busy} data-testid="off-road" />
    Off-Road
  </label>
  <label title="Keeps off Main Roads">
    <input type="checkbox" bind:checked={wish.quiet} disabled={busy} data-testid="quiet" />
    Quiet Roads
  </label>
  <label title="Finds roads you have not ridden yet, starting away from home if need be">
    <input type="checkbox" bind:checked={wish.fill} disabled={busy} data-testid="fill" />
    Fill In the Map
  </label>
  <button type="button" class="ghost" disabled={busy} onclick={choosePlaces} data-testid="places">
    {places ? `Places to Pass: ${places}` : 'Places to Pass'}
  </button>
  <button class="ghost" disabled={busy}>Generate Route</button>
  {#if from}<p class="muted small" data-testid="route-from">Starts in {from}, not at home.</p>{/if}
</form>

<style>
  /* Three in a row, or fewer where they would not fit. */
  form {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
    align-items: center;
  }
  .distance,
  select {
    flex: 1 1 6.3rem;
    min-width: 0;
  }
  .distance {
    display: flex;
    align-items: center;
    gap: 0.4rem;
  }
  form .distance input {
    flex: 1;
    width: auto;
    min-width: 0;
  }
  p {
    flex: 1 1 100%;
    margin: 0;
  }
  label {
    display: flex;
    align-items: center;
    gap: 0.4rem;
  }
  button {
    flex: 1 1 10rem;
  }
</style>
