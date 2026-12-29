<script lang="ts">
  // The road's height over the next kilometre (build plan §9 Stage A).
  import { gradeColour, stripPieces } from './elevation'

  let { ahead }: { ahead: [number, number][] } = $props()

  const W = 1000
  const H = 90
  let pieces = $derived(stripPieces(ahead, 1000, W, H))
</script>

<div class="strip" data-testid="elevation-strip">
  <svg viewBox="0 0 {W} {H}" preserveAspectRatio="none" role="img" aria-label="Elevation ahead">
    {#each pieces as piece, i (i)}
      <polygon points={piece.points} fill={gradeColour(piece.grade_pct)} />
    {/each}
  </svg>
  <span class="label">next 1 km</span>
</div>

<style>
  .strip {
    position: relative;
    height: 5.5rem;
    background: #101418;
    border-top: 1px solid #2a323b;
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
    font-size: 0.75rem;
    color: #9aa4ad;
  }
</style>
