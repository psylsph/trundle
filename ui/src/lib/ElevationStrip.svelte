<script lang="ts">
  // The road's height over the next kilometre (build plan §9 Stage A).
  import { gradeColour, MIN_SPAN_M, stripPieces, type Scale } from './elevation'

  let { ahead }: { ahead: [number, number][] } = $props()

  const W = 1000
  const H = 90
  // The vertical scale eases toward the window's min/span instead of jumping
  // to it each frame, so the silhouette stops flickering when a new high or
  // low enters the next kilometre.
  let view = $state<Scale | null>(null)
  let pieces = $derived(stripPieces(ahead, 1000, W, H, view ?? undefined))

  $effect(() => {
    if (ahead.length < 2) return
    const elevs = ahead.map((p) => p[1])
    const lo = Math.min(...elevs)
    const span = Math.max(MIN_SPAN_M, Math.max(...elevs) - lo)
    if (!view) {
      view = { lo, span }
      return
    }
    const ease = (from: number, to: number) => {
      const next = from + (to - from) * 0.15
      return Math.abs(to - next) < 0.25 ? to : next
    }
    // Only assign on change: this effect reads `view`, so assigning a fresh
    // object every run would re-run it forever and lock the GUI.
    const nlo = ease(view.lo, lo)
    const nspan = ease(view.span, span)
    if (nlo !== view.lo || nspan !== view.span) view = { lo: nlo, span: nspan }
  })
</script>

<div class="strip" data-testid="elevation-strip">
  <svg viewBox="0 0 {W} {H}" preserveAspectRatio="none" role="img" aria-label="Elevation ahead">
    {#each pieces as piece, i (i)}
      <!-- Stroked in its own colour to close the hairline between pieces. -->
      <polygon
        points={piece.points}
        fill={gradeColour(piece.grade_pct)}
        stroke={gradeColour(piece.grade_pct)}
        vector-effect="non-scaling-stroke"
      />
    {/each}
  </svg>
  <span class="label">next 1 km</span>
</div>

<style>
  .strip {
    position: relative;
    height: 5.5rem;
    background: var(--ink);
    border-top: 3px solid var(--ink);
    flex: none;
  }
  svg {
    display: block;
    width: 100%;
    height: 100%;
  }
  .label {
    position: absolute;
    top: 0.25rem;
    right: 0.5rem;
    font-size: 0.9rem;
    color: var(--muted);
  }
</style>
