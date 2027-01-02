<script lang="ts" module>
  export interface Line {
    name: string
    colour: string
    /** `[x, value]`, in order; null leaves a gap. */
    points: (readonly [number, number | null])[]
    /** Written at its end. */
    label?: string
    /** One of many that are only there to compare with. */
    faint?: boolean
    /** Thin, where years of ups and downs would run together. */
    thin?: boolean
    /** A mark at each point, for a few that stand apart. */
    dots?: boolean
  }

  export interface Shade {
    name: string
    from: number
    to: number
    colour: string
  }
</script>

<script lang="ts">
  // Lines over days, or over a few months or years. Pointing at them, or the arrow
  // keys, pick a place, which whoever draws this tells about.
  import type { Scale } from './graph'

  interface Props {
    /** What the graph is of, for those who cannot see it. */
    name: string
    lines: Line[]
    scale: Scale
    from: number
    to: number
    marks: { at: number; label: string }[]
    shades?: Shade[]
    tall?: string
    picked: number | null
    /** What there is at the picked place, in words. */
    said: string
    onPick: (x: number | null) => void
  }
  let { name, lines, scale, from, to, marks, shades = [], tall = '11rem', picked, said, onPick }: Props = $props()

  const wide = $derived(to - from || 1)
  const across = (x: number) => ((x - from) / wide) * 100
  const up = (v: number) => 100 - ((v - scale.low) / (scale.high - scale.low)) * 100
  const inside = (v: number) => Math.min(scale.high, Math.max(scale.low, v))

  function path(points: Line['points']): string {
    let d = ''
    let drawing = false
    for (const [x, v] of points) {
      if (v !== null) {
        const at = `${across(x).toFixed(2)} ${up(v).toFixed(2)}`
        d += drawing ? `L${at}` : `M${at}h0`
      }
      drawing = v !== null
    }
    return d
  }

  const named = $derived(lines.some((l) => l.label))
  /** The names at the ends, moved apart where the ends are close together. */
  const ends = $derived.by(() => {
    const all = lines
      .filter((l) => l.label)
      .map((l) => {
        const [x, v] = l.points.findLast(([, v]) => v !== null) ?? [from, scale.low]
        // A leap year ends a day later: not a thing to see in the names.
        return { l, x: across(x) > 99 ? 100 : across(x), top: up(v ?? scale.low) }
      })
      .sort((a, b) => a.top - b.top)
    // As a share of the height, a line of small print.
    const line = 100 / (parseFloat(tall) / 0.95)
    for (let i = 1; i < all.length; i++) all[i].top = Math.max(all[i].top, all[i - 1].top + line)
    let most = 100
    for (let i = all.length - 1; i >= 0; i--) {
      all[i].top = Math.min(all[i].top, most)
      most = all[i].top - line
    }
    return all
  })

  function point(e: PointerEvent & { currentTarget: HTMLElement }) {
    const { left, width } = e.currentTarget.getBoundingClientRect()
    const x = Math.round(from + ((e.clientX - left) / width) * wide)
    onPick(Math.min(to, Math.max(from, x)))
  }

  function onKey(e: KeyboardEvent) {
    const step = Math.max(1, Math.round(wide / 100))
    const at = picked ?? to
    const next = {
      ArrowLeft: at - step,
      ArrowDown: at - step,
      ArrowRight: at + step,
      ArrowUp: at + step,
      Home: from,
      End: to,
    }[e.key]
    if (next === undefined) return
    e.preventDefault()
    onPick(Math.min(to, Math.max(from, next)))
  }
</script>

<div class={{ lines: true, named }}>
  <div class="plot" style:height={tall}>
    {#each shades as s (s.name)}
      <div
        class="shade"
        style:top="{up(inside(s.to))}%"
        style:height="{Math.max(0, up(inside(s.from)) - up(inside(s.to)))}%"
        style:--colour={s.colour}
      ></div>
    {/each}
    {#each scale.ticks as tick (tick)}
      <span class="tick" style:top="{up(tick)}%">{tick.toLocaleString('en-GB')}</span>
    {/each}
    <svg viewBox="0 0 100 100" preserveAspectRatio="none" aria-hidden="true">
      {#each scale.ticks as tick (tick)}
        <line class={{ nought: tick === 0 }} x1="0" x2="100" y1={up(tick)} y2={up(tick)} />
      {/each}
      {#each lines as l (l.name)}
        <path class={{ faint: l.faint, thin: l.thin }} d={path(l.points)} style:stroke={l.colour} />
      {/each}
    </svg>
    {#each lines.filter((l) => l.dots) as l (l.name)}
      {#each l.points as [x, v] (x)}
        {#if v !== null}<i style:left="{across(x)}%" style:top="{up(v)}%" style:background={l.colour}></i>{/if}
      {/each}
    {/each}
    {#each ends as { l, x, top } (l.name)}
      <span class={{ end: true, strong: !l.faint }} style:left="{x}%" style:top="{top}%">{l.label}</span>
    {/each}
    <div
      class="reach"
      role="slider"
      tabindex="0"
      aria-label={name}
      aria-valuemin={from}
      aria-valuemax={to}
      aria-valuenow={picked ?? to}
      aria-valuetext={said}
      onpointermove={point}
      onpointerdown={point}
      onpointerleave={() => onPick(null)}
      onkeydown={onKey}
      onblur={() => onPick(null)}
    >
      {#if picked !== null}<span class="hair" style:left="{across(picked)}%"></span>{/if}
    </div>
  </div>
  <div class="marks" aria-hidden="true">
    {#each marks as m (m.at)}<span style:left="{across(m.at)}%">{m.label}</span>{/each}
  </div>
</div>

<style>
  .lines {
    padding: 0.5rem 1rem 0 3.6rem;
  }
  .named {
    padding-right: 3.2rem;
  }
  .plot {
    position: relative;
  }
  svg {
    position: absolute;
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
  .nought {
    stroke: var(--muted);
  }
  path {
    fill: none;
    stroke-width: 2;
    stroke-linejoin: round;
    stroke-linecap: round;
    vector-effect: non-scaling-stroke;
  }
  .faint {
    stroke-width: 1.5;
  }
  .thin {
    stroke-width: 1;
  }
  .shade {
    position: absolute;
    left: 0;
    right: 0;
    background: var(--colour);
    opacity: 0.16;
  }
  .tick {
    position: absolute;
    right: calc(100% + 0.5rem);
    transform: translateY(-50%);
    color: var(--muted);
    font-size: 0.8rem;
    font-variant-numeric: tabular-nums;
  }
  .end {
    position: absolute;
    margin-left: 0.4rem;
    transform: translateY(-50%);
    color: var(--muted);
    font-size: 0.8rem;
    line-height: 1;
  }
  .strong {
    color: var(--text);
    font-weight: 600;
  }
  i {
    position: absolute;
    width: 8px;
    height: 8px;
    border: 2px solid var(--panel);
    border-radius: 50%;
    transform: translate(-50%, -50%);
  }
  .marks {
    position: relative;
    height: 1.4rem;
    margin-top: 0.3rem;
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
    inset: 0;
    cursor: crosshair;
    touch-action: pan-y;
  }
  .hair {
    position: absolute;
    top: 0;
    bottom: 0;
    border-left: 1px solid var(--text);
    opacity: 0.6;
  }
</style>
