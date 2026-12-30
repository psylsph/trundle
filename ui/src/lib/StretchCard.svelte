<script lang="ts">
  // The climb or sprint coming up, being raced, or just done.
  import { formatDuration } from './format'
  import { describeLead, describeStretch } from './stretches'
  import type { StretchView } from './types'

  let { view }: { view: StretchView } = $props()

  const lead = $derived(view.phase === 'ahead' ? 0 : Math.sign(Math.round(view.lead_s * 2)))
</script>

<div class="card" data-testid="stretch">
  <b>{view.name}</b>
  {#if view.phase === 'ahead'}
    <strong>In {Math.round(view.left_m / 10) * 10} m</strong>
    <span>{describeStretch(view)}</span>
    <span>Your Best {formatDuration(view.best_s)}</span>
  {:else}
    <strong>{formatDuration(view.time_s)}</strong>
    <span class={['lead', lead > 0 && 'up', lead < 0 && 'down']}>{describeLead(view)}</span>
    {#if view.phase === 'on'}
      <span>{Math.round(view.left_m / 10) * 10} m Left</span>
      <i style:width={`${100 - (view.left_m / view.length_m) * 100}%`}></i>
    {/if}
  {/if}
</div>

<style>
  /* Under the small map, clear of the junction signs and the other riders. */
  .card {
    position: absolute;
    top: calc(1.2rem + min(14rem, 36vh));
    left: 0.6rem;
    width: min(14rem, 36vh);
    min-width: 12.5rem;
    box-sizing: border-box;
    display: flex;
    flex-direction: column;
    gap: 0.1rem;
    overflow: hidden;
    padding: 0.4rem 0.8rem 0.6rem;
    border-radius: 8px;
    color: #fff;
    background: rgb(20 35 43 / 0.9);
    font-size: 1.05rem;
    font-variant-numeric: tabular-nums;
    pointer-events: none;
  }
  strong {
    font: 700 2.6rem/1 var(--figures);
  }
  .lead {
    font-weight: 700;
    font-size: 1.2rem;
  }
  .up {
    color: #4fcf74;
  }
  .down {
    color: #ff9d7a;
  }
  i {
    position: absolute;
    left: 0;
    bottom: 0;
    height: 0.3rem;
    background: var(--sign-yellow);
  }
</style>
