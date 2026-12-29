<script lang="ts">
  // A route on the roads, to check before riding it.
  import { formatDistance } from './format'
  import RouteShape from './RouteShape.svelte'
  import type { RoutePreview } from './types'

  interface Props {
    name: string
    route: RoutePreview
    busy: boolean
    onRide: () => void
    onCancel: () => void
    /** For routes just made up: keep it without riding, or see the next. */
    onSave?: () => void
    onAnother?: () => void
    /** Which of how many, for the next. */
    place?: string
  }

  let { name, route, busy, onRide, onCancel, onSave, onAnother, place }: Props = $props()
</script>

<section class="preview">
  <h1>Route Preview</h1>
  <p class="muted">{name}{place ? ` (${place})` : ''}</p>
  <p class="figures">
    {formatDistance(route.distance_m)}, {Math.round(route.climbing_m)} m of climbing
  </p>
  {#if route.matched_pct < 98}
    <p class="warning" data-testid="unmatched">
      Only {Math.floor(route.matched_pct)}% of the file is on roads of your map. Check the outline
      before you ride.
    </p>
  {/if}
  <RouteShape line={route.line} profile={route.profile} />
  <p class="muted small">
    You start where the route starts. Your turns are picked for you; choose another to leave it.
  </p>
  <div class="actions">
    <button class="ghost" onclick={onCancel} disabled={busy}>Cancel</button>
    {#if onAnother}
      <button class="ghost" onclick={onAnother} disabled={busy}>Show Another</button>
    {/if}
    {#if onSave}
      <button class="ghost" onclick={onSave} disabled={busy}>Save for Later</button>
    {/if}
    <button onclick={onRide} disabled={busy}>{busy ? 'Loading…' : 'Ride This Route'}</button>
  </div>
</section>

<style>
  .preview {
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
  }
  .figures {
    font: 700 1.8rem/1.2 var(--figures);
  }
  .warning {
    border-left: 4px solid var(--sign-yellow);
    padding-left: 0.6rem;
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    flex-wrap: wrap;
    gap: 0.6rem;
  }
</style>
