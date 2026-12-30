<script lang="ts">
  // Where the saved routes are: all of them, or a close look at the one picked.
  import { fit, labels, path, type Britain, type Point } from './places'
  import type { RouteCard } from './types'

  interface Props {
    routes: RouteCard[]
    home: Point | null
    land: Britain
    /** Closed in on. */
    picked: string | null
    /** Pointed at in the list: stands out. */
    shown: string | null
    onPick: (name: string) => void
  }
  let { routes, home, land, picked, shown, onPick }: Props = $props()

  /** Never closer than this, so that there are places to know it by. */
  const LEAST_KM = 14
  /** The coast and main roads are too rough to be seen closer than this. */
  const ROUGH_KM = 60

  let width = $state(0)
  let height = $state(0)
  const drawn = $derived(routes.filter((r) => r.line.length))
  const close = $derived(drawn.find((r) => r.name === picked) ?? null)
  const view = $derived.by(() => {
    const points = close ? close.line : drawn.flatMap((r) => r.line)
    return fit(close || !home ? points : [...points, home], width || 600, height || 600, LEAST_KM)
  })
  const towns = $derived(labels(land.towns, view, width || 600, height || 600))
  const rough = $derived(view.km > ROUGH_KM)
  const start = (r: RouteCard) => view.at(r.line[0])
  const lit = $derived(shown ?? picked)
  /** The one that stands out goes on top. */
  const order = $derived([...drawn].sort((a, b) => +(a.name === lit) - +(b.name === lit)))
  const bar = $derived.by(() => {
    const km = [1, 2, 5, 10, 20, 50, 100].findLast((n) => n <= view.km / 4) ?? 1
    return { km, px: ((width || 600) * km) / view.km }
  })
</script>

<div class="map" bind:clientWidth={width} bind:clientHeight={height}>
  <svg viewBox="0 0 {width || 600} {height || 600}" role="img" aria-label="Where Your Routes Are">
    {#if rough}
      {#each land.coast as ring, i (i)}<path class="land" d={path(ring, view)} />{/each}
      {#each land.roads as road, i (i)}<path class="road" d={path(road, view)} />{/each}
    {:else}
      <rect class="land" width="100%" height="100%" />
    {/if}
    {#each towns as t (`${t.name} ${t.x}`)}
      <circle class="town" cx={t.x} cy={t.y} r="2.5" />
      <text x={t.left ? t.x - 7 : t.x + 7} y={t.y + 4} class={{ left: t.left }}>{t.name}</text>
    {/each}
    {#each order as r (r.name)}
      <!-- The list does the same for the keyboard. -->
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
      <g class={{ lit: r.name === lit }} onclick={() => onPick(r.name)} data-testid="on-map">
        <title>{r.title}</title>
        <path class="hit" d={path(r.line, view)} />
        <path class="edge" d={path(r.line, view)} />
        <path class="route" d={path(r.line, view)} />
        <circle cx={start(r)[0]} cy={start(r)[1]} r="4.5" />
      </g>
    {/each}
    {#if home}
      <g class="home" transform="translate({view.at(home).join(' ')})">
        <title>Home</title>
        <path d="M-9 0 0 -9 9 0H6V8H-6V0Z" />
      </g>
    {/if}
  </svg>
  <span class="bar" style:width="{bar.px}px">{bar.km} km</span>
</div>

<style>
  .map {
    position: relative;
    overflow: hidden;
    border-radius: 10px;
    background: #16303f;
  }
  svg {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
  }
  .land {
    fill: #2a4149;
    stroke: #56707c;
  }
  .road {
    fill: none;
    stroke: #48626e;
    stroke-width: 2;
  }
  .town {
    fill: var(--muted);
  }
  text {
    fill: #d5e0e5;
    font: 500 13px var(--font);
    paint-order: stroke;
    stroke: #1d313b;
    stroke-width: 3px;
    stroke-linejoin: round;
  }
  text.left {
    text-anchor: end;
  }
  g {
    cursor: pointer;
  }
  .hit,
  .edge,
  .route {
    fill: none;
    stroke-linejoin: round;
    stroke-linecap: round;
  }
  .hit {
    stroke: transparent;
    stroke-width: 18;
  }
  .edge {
    stroke: var(--ink);
    stroke-width: 6;
  }
  .route {
    stroke: #9db4bf;
    stroke-width: 3;
  }
  g circle {
    fill: #fff;
    stroke: var(--ink);
    stroke-width: 2;
  }
  .lit .route {
    stroke: var(--sign-yellow);
    stroke-width: 4;
  }
  .home {
    cursor: default;
    pointer-events: none;
  }
  .home path {
    fill: #fff;
    stroke: var(--ink);
    stroke-width: 2;
  }
  .bar {
    position: absolute;
    right: 12px;
    bottom: 10px;
    border-bottom: 3px solid var(--text);
    text-align: center;
    font: 600 0.8rem var(--font);
  }
</style>
