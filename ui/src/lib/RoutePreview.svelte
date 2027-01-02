<script lang="ts">
  // A route on the roads, to check before riding it.
  import { describeLeftOff, formatDistance } from './format'
  import RouteShape from './RouteShape.svelte'
  import type { LeftOff, RoutePreview } from './types'

  interface Props {
    name: string
    route: RoutePreview
    /** Something to know about it. */
    note?: string | null
    busy: boolean
    /** From home, or from where the route starts. */
    onRide: (fromHome: boolean) => void
    onCancel: () => void
    /** Where the last ride of it stopped, to carry on from there. */
    stopped?: LeftOff | null
    onCarryOn?: () => void
    /** For routes just made up: keep it without riding, or see the next. */
    onSave?: () => void
    onAnother?: () => void
  }

  let { name, route, note = null, busy, onRide, onCancel, stopped = null, onCarryOn, onSave, onAnother }: Props = $props()
</script>

<section class="preview">
  <h1>Route Preview</h1>
  <p class="muted">{name}</p>
  <p class="figures">
    {formatDistance(route.distance_m)}, {Math.round(route.climbing_m)} m of climbing
  </p>
  {#if note}<p class="muted" data-testid="route-note">{note}</p>{/if}
  {#if stopped}<p data-testid="stopped">{describeLeftOff(stopped)}</p>{/if}
  {#if route.matched_pct < 98}
    <p class="warning" data-testid="unmatched">
      Only {Math.floor(route.matched_pct)}% of the file is on your map. Check the outline before you
      ride.
    </p>
  {/if}
  {#if route.own_m >= 50}
    <p class="muted" data-testid="own">
      {formatDistance(route.own_m)} has no road on your map, shown in white. You ride the file's own
      line there, as a track.
    </p>
  {/if}
  <RouteShape line={route.line} profile={route.profile} own={route.own} />
  <p class="muted small">
    {#if route.to_start_m}
      The route starts {formatDistance(route.to_start_m)} from your home by road. Ride there first,
      or start there.
    {:else}
      You start where the route starts.
    {/if}
    Your turns are picked for you; choose another to leave it.
  </p>
  <div class="actions">
    <button class="ghost" onclick={onCancel} disabled={busy}>Cancel</button>
    {#if onAnother}
      <button class="ghost" onclick={onAnother} disabled={busy}>Show Another</button>
    {/if}
    {#if onSave}
      <button class="ghost" onclick={onSave} disabled={busy}>Save for Later</button>
    {/if}
    {#if stopped && onCarryOn}
      <button onclick={onCarryOn} disabled={busy}>Carry On from {formatDistance(stopped.gone_m)}</button>
    {/if}
    {#if route.to_start_m && !onSave}
      <button class="ghost" onclick={() => onRide(true)} disabled={busy}>Ride to the Start</button>
      <button onclick={() => onRide(false)} disabled={busy}>
        {busy ? 'Loading…' : 'Start There'}
      </button>
    {:else}
      <button onclick={() => onRide(false)} disabled={busy}>
        {busy ? 'Loading…' : 'Ride This Route'}
      </button>
    {/if}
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
