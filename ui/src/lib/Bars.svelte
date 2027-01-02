<script lang="ts">
  // A bar for each month or year, in parts one on the other.
  import type { Scale } from './graph'

  interface Props {
    bars: { label: string; said: string; parts: { colour: string; value: number }[] }[]
    scale: Scale
    picked: number | null
    onPick: (i: number | null) => void
  }
  let { bars, scale, picked, onPick }: Props = $props()
  const share = (v: number) => (v / scale.high) * 100
</script>

<div class="bars">
  <div class="plot">
    {#each scale.ticks as tick (tick)}
      <span class="tick" style:bottom="{share(tick)}%">{tick.toLocaleString('en-GB')}</span>
      <hr style:bottom="{share(tick)}%" />
    {/each}
    <div class="all">
      {#each bars as bar, i (bar.label)}
        <!-- The whole height answers, as a small bar is hard to point at. -->
        <button
          class={{ bar: true, picked: picked === i }}
          aria-label={bar.said}
          onpointerenter={() => onPick(i)}
          onpointerleave={() => onPick(null)}
          onfocus={() => onPick(i)}
          onblur={() => onPick(null)}
        >
          {#each bar.parts.filter((p) => p.value > 0) as part (part.colour)}
            <span style:height="{share(part.value)}%" style:background={part.colour}></span>
          {/each}
        </button>
      {/each}
    </div>
  </div>
  <div class="labels" aria-hidden="true">
    {#each bars as bar (bar.label)}<span>{bar.label}</span>{/each}
  </div>
</div>

<style>
  .bars {
    padding: 0.5rem 1rem 0 3.6rem;
  }
  .plot {
    position: relative;
    height: 11rem;
  }
  hr {
    position: absolute;
    left: 0;
    right: 0;
    margin: 0;
    border: 0;
    border-top: 1px solid var(--edge);
  }
  .tick {
    position: absolute;
    right: calc(100% + 0.5rem);
    transform: translateY(50%);
    color: var(--muted);
    font-size: 0.8rem;
    font-variant-numeric: tabular-nums;
  }
  .all {
    position: absolute;
    inset: 0;
    display: flex;
  }
  /* Over the look every button has. */
  .plot .bar {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column-reverse;
    align-items: center;
    gap: 2px;
    padding: 0;
    border: 0;
    border-radius: 0;
    background: none;
    cursor: default;
  }
  .plot .picked {
    background: #ffffff12;
  }
  .bar span {
    width: min(24px, 70%);
    min-height: 1px;
  }
  .bar span:last-child {
    border-radius: 4px 4px 0 0;
  }
  .labels {
    display: flex;
    height: 1.4rem;
    margin-top: 0.3rem;
    color: var(--muted);
    font-size: 0.8rem;
  }
  .labels span {
    flex: 1;
    min-width: 0;
    text-align: center;
  }
</style>
