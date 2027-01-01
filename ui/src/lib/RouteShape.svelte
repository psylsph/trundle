<script lang="ts">
  // The outline of a route and its hill profile, drawn without a map.
  import { outline, profilePath } from './shape'

  type Line = [number, number][]
  interface Props {
    line: Line
    /** Its hills, if they are to be drawn too. */
    profile?: Line
    /** Parts of the line off the roads, which stand out. */
    own?: Line[]
  }
  let { line, profile = [], own = [] }: Props = $props()
  const start = $derived(outline(line).slice(1).split('L')[0].split(' '))
</script>

<svg class="shape" viewBox="-4 -4 108 108" role="img" aria-label="Route Outline">
  <path d={outline(line)} />
  {#each own as part, i (i)}
    <path class="own" d={outline(line, part)} />
  {/each}
  {#if line.length}
    <circle cx={start[0]} cy={start[1]} r="2.5" />
  {/if}
</svg>
{#if profile.length}
  <svg class="profile" viewBox="0 0 100 30" preserveAspectRatio="none" role="img" aria-label="Elevation">
    <path d={profilePath(profile)} />
  </svg>
{/if}

<style>
  svg {
    display: block;
    width: 100%;
    background: var(--panel);
    border-radius: 10px;
  }
  .shape {
    height: 16rem;
  }
  .profile {
    height: 4rem;
  }
  path {
    fill: none;
    stroke: var(--sign-yellow);
    stroke-width: 2;
    stroke-linejoin: round;
    vector-effect: non-scaling-stroke;
  }
  .own {
    stroke: #fff;
    stroke-width: 4;
  }
  circle {
    fill: #fff;
  }
</style>
