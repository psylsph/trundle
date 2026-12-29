<script lang="ts">
  // The coming junction: exits left to right with arrows (build plan §8).
  import { exitsLeftToRight } from './keys'
  import type { JunctionView } from './types'

  interface Props {
    junction: JunctionView
    onChoose: (index: number) => void
  }

  let { junction, onChoose }: Props = $props()

  let order = $derived(exitsLeftToRight(junction))
  let selected = $derived(junction.chosen ?? junction.default_exit)
</script>

<div class="junction" data-testid="junction-banner">
  <p>
    {#if junction.dead_end}
      Dead end in {Math.round(junction.distance_m)} m. You will turn round.
    {:else}
      {junction.roundabout ? 'Roundabout' : 'Junction'} in {Math.round(junction.distance_m)} m
      {#if junction.locked}<strong>locked</strong>{/if}
    {/if}
  </p>
  {#if !junction.dead_end}
    <div class="exits">
      {#each order as i (i)}
        <button
          class={{ chosen: i === selected }}
          disabled={junction.locked}
          aria-pressed={i === selected}
          onclick={() => onChoose(i)}
        >
          <svg viewBox="-12 -12 24 24" aria-hidden="true">
            <path
              d="M0 -10 L7 0 H2.5 V10 H-2.5 V0 H-7 Z"
              transform="rotate({-junction.exits[i].dev_deg})"
            />
          </svg>
          <span>
            {#if junction.roundabout}{i + 1}.{/if}
            {junction.exits[i].name ?? 'unnamed road'}
          </span>
        </button>
      {/each}
    </div>
  {/if}
</div>

<style>
  .junction {
    position: absolute;
    bottom: 0.8rem;
    left: 50%;
    transform: translateX(-50%);
    background: #1b2128f2;
    padding: 0.5rem 0.8rem;
    border-radius: 8px;
    width: max-content;
    max-width: 94%;
    text-align: center;
  }
  p {
    margin: 0 0 0.4rem;
    font-size: 1.2rem;
  }
  .exits {
    display: flex;
    gap: 0.5rem;
    justify-content: center;
    flex-wrap: wrap;
  }
  .exits button {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 0.2rem;
    background: #2a323b !important;
    color: #e6e9ec;
    border: 3px solid transparent;
    border-radius: 6px;
    padding: 0.4rem 0.7rem;
    font-size: 1.1rem;
    cursor: pointer;
  }
  .exits button.chosen {
    border-color: #e85d24;
  }
  .exits button:disabled {
    opacity: 1;
  }
  .exits button:disabled:not(.chosen) {
    opacity: 0.45;
  }
  svg {
    width: 2.6rem;
    height: 2.6rem;
    fill: currentColor;
  }
</style>
