<script lang="ts">
  // Frames a second, small in the corner of the ride.
  import { onMount } from 'svelte'

  /** Below the map's own buttons, where there are some. */
  let { lower }: { lower: boolean } = $props()

  let fps = $state<number | null>(null)
  onMount(() => {
    let [drawn, since] = [0, performance.now()]
    let running = requestAnimationFrame(function tick() {
      running = requestAnimationFrame(tick)
      const now = performance.now()
      drawn++
      if (now - since < 1000) return
      // Nothing is drawn while the window is hidden: that is not slowness.
      if (now - since < 3000) fps = Math.round((1000 * drawn) / (now - since))
      drawn = 0
      since = now
    })
    return () => cancelAnimationFrame(running)
  })
</script>

{#if fps !== null}
  <output class={{ lower }} title="Frames a Second" data-testid="fps">{fps} fps</output>
{/if}

<style>
  output {
    position: absolute;
    top: 0.6rem;
    right: 0.6rem;
    padding: 0.1rem 0.35rem;
    border-radius: 4px;
    color: #fff;
    background: rgb(20 35 43 / 0.7);
    font-size: 0.75rem;
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
    pointer-events: none;
  }
  .lower {
    top: 3.2rem;
  }
</style>
