<script lang="ts">
  // Where you are, seen from above, while the main view is at street level.
  // Turns with you, like the view; the compass shows north.
  import { keep } from './choices'
  import type { LonLat } from './camera'
  import { createMiniMap } from './minimap'
  import { STRETCH } from './stretches'
  import { TRAIL } from './trail'
  import type { StretchMark } from './types'

  interface Props {
    geojson: unknown
    position: LonLat
    bearing: number
    /** The planned route still ahead. */
    trail?: LonLat[]
    /** Climbs and sprints to race. */
    stretches?: StretchMark[]
  }

  let { geojson, position, bearing, trail = [], stretches = [] }: Props = $props()

  /** Metres from the rider to the edge; a click steps through them. */
  const REACHES = [1500, 3000, 700]
  const saved = Number(localStorage.getItem('minimap'))
  let reach = $state(REACHES.includes(saved) ? saved : REACHES[0])
  // Lines and arrow keep their size on screen at every range.
  let scale = $derived(reach / 700)

  function widen() {
    reach = REACHES[(REACHES.indexOf(reach) + 1) % REACHES.length]
    keep('minimap', String(reach))
  }

  let index = $derived(
    createMiniMap((geojson as { features: Parameters<typeof createMiniMap>[0] }).features),
  )
  let at = $derived(index.xy(position))
  const path = (line: LonLat[]) =>
    line.map((p, i) => `${i ? 'L' : 'M'}${index.xy(p).map(Math.round).join(' ')}`).join('')
  let trailPath = $derived(path(trail))
  // Re-pick roads only every 100 m.
  let cell = $derived(`${Math.round(at[0] / 100)},${Math.round(at[1] / 100)}`)
  let roads = $derived.by(() => {
    const [i, j] = cell.split(',').map(Number)
    const corner = index.xy([0, 0])
    const east = index.xy([1, 1])
    const lon = (i * 100 - corner[0]) / (east[0] - corner[0])
    const lat = (j * 100 - corner[1]) / (east[1] - corner[1])
    // Half as far again: the corners come into view as the map turns.
    return index.near([lon, lat], reach * 1.5)
  })
</script>

<button type="button" class="mini" onclick={widen} title="Change the Minimap's Range">
  <svg viewBox="{-reach} {-reach} {reach * 2} {reach * 2}" aria-label="Minimap">
    <circle r={reach} fill="#cfe0a6" />
    <g transform="rotate({-bearing}) translate({-at[0]} {-at[1]})" fill="none">
      {#each roads as road (road.color + road.width)}
        <path
          d={road.d}
          stroke="#55574f"
          stroke-width={(road.width + 8) * scale}
          stroke-linecap="round"
        />
      {/each}
      {#each roads as road (road.color + road.width)}
        <path d={road.d} stroke={road.color} stroke-width={road.width * scale} stroke-linecap="round" />
      {/each}
      {#each stretches as s (s.name)}
        <path
          d={path(s.line)}
          stroke={STRETCH[s.kind]}
          stroke-width={34 * scale}
          stroke-linecap="round"
          stroke-linejoin="round"
        />
      {/each}
      <path
        d={trailPath}
        stroke={TRAIL}
        stroke-width={16 * scale}
        stroke-linecap="round"
        stroke-linejoin="round"
      />
    </g>
    <path
      transform="scale({scale})"
      d="M0 -55 L40 45 L0 22 L-40 45 Z"
      fill="#c4127e"
      stroke="#fff"
      stroke-width="10"
    />
  </svg>
</button>

<style>
  /* Beats the shared button style. */
  button.mini.mini {
    padding: 0;
    background: none;
    position: absolute;
    top: 0.6rem;
    left: 0.6rem;
    width: min(14rem, 36vh);
    aspect-ratio: 1;
    border-radius: 50%;
    border: 3px solid var(--ink);
    overflow: hidden;
    cursor: pointer;
  }
  svg {
    display: block;
  }
</style>
