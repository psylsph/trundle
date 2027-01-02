<script lang="ts">
  // Power, heart rate and the rest over a ride, one above the other. Pointing at
  // one reads them all there.
  import { keep } from './choices'
  import { formatDistance, formatDuration } from './format'
  import { along, hasDistance, linePath, markLabel, marksAlong, nearest, recorded, scaleOf, type Along } from './graph'
  import type { GraphPoint } from './types'

  interface Props {
    points: GraphPoint[]
    /** The point being read, by its place in the list. */
    onPoint: (i: number | null) => void
  }
  let { points, onPoint }: Props = $props()

  let wanted = $state<Along>(localStorage.getItem('graphBy') === 'distance' ? 'distance' : 'time')
  const far = $derived(hasDistance(points))
  const by = $derived(far ? wanted : 'time')
  let picked = $state<number | null>(null)

  const end = $derived(along(points[points.length - 1], by) || 1)
  const marks = $derived(marksAlong(end, by))
  const graphs = $derived(
    recorded(points).map((m) => {
      const scale = scaleOf(points, m)
      const up = (v: number) => 100 - ((v - scale.low) / (scale.high - scale.low)) * 100
      return { m, up, ticks: scale.ticks, path: linePath(points, by, m, scale) }
    }),
  )
  const here = $derived(picked === null ? null : (points[picked] ?? null))
  const where = $derived(here && `${formatDuration(here.time_s)}${here.distance_m === null ? '' : `, ${formatDistance(here.distance_m)}`}`)

  function pick(i: number | null) {
    picked = i
    onPoint(i)
  }

  function choose(way: Along) {
    wanted = way
    keep('graphBy', way)
  }

  function point(e: PointerEvent & { currentTarget: HTMLElement }) {
    const { left, width } = e.currentTarget.getBoundingClientRect()
    pick(nearest(points, by, ((e.clientX - left) / width) * end))
  }

  function onKey(e: KeyboardEvent) {
    const last = points.length - 1
    const step = Math.max(1, Math.round(points.length / 100))
    const at = picked ?? 0
    const to = {
      ArrowLeft: at - step,
      ArrowDown: at - step,
      ArrowRight: at + step,
      ArrowUp: at + step,
      Home: 0,
      End: last,
    }[e.key]
    if (to === undefined) return
    e.preventDefault()
    pick(Math.min(last, Math.max(0, to)))
  }

  const said = (v: number | null, digits: number, unit: string) =>
    v === null ? 'Not Known' : `${v.toFixed(digits)} ${unit}`
</script>

<div class="graphs" data-testid="graphs">
  <div class="top">
    <h2>Graphs</h2>
    <span class="muted" data-testid="graph-at">{where ?? 'Point at a graph to read it there.'}</span>
    {#if far}
      {#each [['time', 'By Time'], ['distance', 'By Distance']] as const as [way, label] (way)}
        <button class={by === way ? 'chosen' : 'ghost'} aria-pressed={by === way} onclick={() => choose(way)}>
          {label}
        </button>
      {/each}
    {/if}
  </div>
  <div class="plots">
    {#each graphs as { m, up, ticks, path } (m.name)}
      <h3>
        {m.name}
        {#if here}<b>{said(m.of(here), m.digits, m.unit)}</b>{:else}<small>{m.unit}</small>{/if}
      </h3>
      <div class="plot">
        {#each ticks as tick (tick)}
          <span class="tick" style:top="{up(tick)}%">{tick}</span>
        {/each}
        <svg viewBox="0 0 100 100" preserveAspectRatio="none" role="img" aria-label="{m.name} Graph">
          {#each ticks as tick (tick)}<line x1="0" x2="100" y1={up(tick)} y2={up(tick)} />{/each}
          <path d={path} style:stroke={m.colour} />
        </svg>
        {#if here && m.of(here) !== null}
          <i
            style:left="{(along(here, by) / end) * 100}%"
            style:top="{up(m.of(here)!)}%"
            style:background={m.colour}
          ></i>
        {/if}
      </div>
    {/each}
    <div class="marks" aria-hidden="true">
      {#each marks as at (at)}
        <span style:left="{(at / end) * 100}%">{markLabel(at, by)}</span>
      {/each}
    </div>
    <!-- Over all of them, so that one reading is for every graph. -->
    <div
      class="reach"
      role="slider"
      tabindex="0"
      aria-label="Place in the Ride"
      aria-valuemin="0"
      aria-valuemax={points.length - 1}
      aria-valuenow={picked ?? 0}
      aria-valuetext={here
        ? [where, ...graphs.map(({ m }) => `${m.name} ${said(m.of(here), m.digits, m.unit)}`)].join(', ')
        : 'None'}
      onpointermove={point}
      onpointerdown={point}
      onpointerleave={() => pick(null)}
      onkeydown={onKey}
      onblur={() => pick(null)}
    >
      {#if here}<span class="hair" style:left="{(along(here, by) / end) * 100}%"></span>{/if}
    </div>
  </div>
</div>

<style>
  .top {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.5rem;
  }
  h2,
  h3 {
    margin: 0;
    font-size: 1rem;
  }
  .top .muted {
    flex: 1;
    margin-left: 0.5rem;
    font-variant-numeric: tabular-nums;
  }
  .plots {
    --side: 2.8rem;
    position: relative;
    margin-top: 0.6rem;
    padding: 0.8rem 1.4rem 0.6rem 0.8rem;
    border-radius: 10px;
    background: var(--panel);
  }
  h3 {
    display: flex;
    align-items: baseline;
    gap: 0.6rem;
    margin-left: var(--side);
    height: 1.6rem;
    font-weight: 500;
  }
  h3 small {
    color: var(--muted);
    font-size: 0.85rem;
  }
  h3 b {
    font-variant-numeric: tabular-nums;
  }
  .plot {
    position: relative;
    height: 5.5rem;
    margin: 0 0 1rem var(--side);
  }
  svg {
    display: block;
    width: 100%;
    height: 100%;
    overflow: visible;
  }
  line {
    stroke: var(--edge);
    stroke-width: 1;
    vector-effect: non-scaling-stroke;
  }
  path {
    fill: none;
    stroke-width: 2;
    stroke-linejoin: round;
    stroke-linecap: round;
    vector-effect: non-scaling-stroke;
  }
  .tick {
    position: absolute;
    right: calc(100% + 0.5rem);
    transform: translateY(-50%);
    color: var(--muted);
    font-size: 0.8rem;
    font-variant-numeric: tabular-nums;
  }
  .plot i {
    position: absolute;
    width: 8px;
    height: 8px;
    border: 2px solid var(--panel);
    border-radius: 50%;
    transform: translate(-50%, -50%);
  }
  .marks {
    position: relative;
    height: 1.2rem;
    margin-left: var(--side);
    color: var(--muted);
    font-size: 0.8rem;
  }
  .marks span {
    position: absolute;
    transform: translateX(-50%);
    white-space: nowrap;
  }
  .reach {
    position: absolute;
    top: 0;
    bottom: 0;
    left: calc(0.8rem + var(--side));
    right: 1.4rem;
    cursor: crosshair;
    touch-action: pan-y;
  }
  .hair {
    position: absolute;
    top: 0.8rem;
    bottom: 1.8rem;
    border-left: 1px solid var(--text);
    opacity: 0.6;
  }
</style>
