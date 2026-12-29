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
  /* A British local direction sign: white, black lettering and border; the
     way you will take is a green primary-route panel. */
  .junction {
    position: absolute;
    bottom: 0.8rem;
    left: 50%;
    transform: translateX(-50%);
    background: #fff;
    color: #101010;
    border: 4px solid #101010;
    box-shadow: 0 0 0 3px #fff;
    padding: 0.4rem 0.6rem 0.6rem;
    border-radius: 14px;
    width: max-content;
    max-width: calc(100% - 17rem);
    text-align: center;
  }
  p {
    margin: 0 0 0.4rem;
    font: 700 1.5rem/1.2 var(--figures);
  }
  .exits {
    display: flex;
    gap: 0.4rem;
    justify-content: center;
    flex-wrap: wrap;
  }
  .junction .exits button {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 0.2rem;
    background: transparent;
    color: #101010;
    border: 3px solid transparent;
    border-radius: 8px;
    padding: 0.4rem 0.8rem;
    font: 600 1.25rem/1.15 var(--figures);
    cursor: pointer;
  }
  .junction .exits button.chosen {
    background: var(--sign-green);
    border-color: var(--sign-green);
    color: #fff;
  }
  .junction .exits button:disabled {
    opacity: 1;
  }
  .junction .exits button:disabled:not(.chosen) {
    opacity: 0.4;
  }
  svg {
    width: 3rem;
    height: 3rem;
    fill: currentColor;
  }
  /* In a small window the sign must not hide the road ahead. */
  @media (max-height: 820px) {
    p {
      font-size: 1.2rem;
      margin-bottom: 0.2rem;
    }
    .junction .exits button {
      font-size: 1.05rem;
      padding: 0.2rem 0.6rem;
      gap: 0;
    }
    svg {
      width: 2rem;
      height: 2rem;
    }
  }
</style>
