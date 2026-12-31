<script lang="ts">
  // The power being held instead of the hills (ERG).
  import { formatDuration } from './format'
  import { HOLD_STEP_W, HOLD_WORDS } from './hold'
  import type { HoldView } from './types'

  interface Props {
    view: HoldView
    onStep: (steps: number) => void
    onStop: () => void
  }
  let { view, onStep, onStop }: Props = $props()
</script>

<div class={['hold', view.phase]} role="group" aria-label="Hold Power" data-testid="hold-card">
  <div class="target">
    <button onclick={() => onStep(-1)} title="Easier (Page Down)" data-testid="hold-easier"
      >−{HOLD_STEP_W}</button
    >
    <strong>{Math.round(view.target_w)}<small>W</small></strong>
    <button onclick={() => onStep(1)} title="Harder (Page Up)" data-testid="hold-harder"
      >+{HOLD_STEP_W}</button
    >
  </div>
  <div class="foot">
    <b>{HOLD_WORDS[view.phase]}</b>
    <span class="beta" title="New, and still being tuned on a real trainer">Beta</span>
  </div>
  <div class="foot">
    <span>{formatDuration(view.ridden_s)}</span>
    <button onclick={onStop} title="Back to the Hills (E)" data-testid="hold-stop">Stop Holding</button>
  </div>
</div>

<style>
  .hold {
    position: absolute;
    left: 0.6rem;
    bottom: 0.6rem;
    width: 14rem;
    box-sizing: border-box;
    display: flex;
    flex-direction: column;
    gap: 0.4rem;
    padding: 0.6rem 0.8rem;
    border-radius: 8px;
    border-left: 0.4rem solid var(--sign-yellow);
    color: #fff;
    background: rgb(20 35 43 / 0.9);
    font-variant-numeric: tabular-nums;
  }
  .holding {
    border-color: #4fcf74;
  }
  .target,
  .foot {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 0.4rem;
  }
  strong {
    font: 700 2.8rem/1 var(--figures);
  }
  small {
    margin-left: 0.2rem;
    font-size: 1.2rem;
  }
  .beta {
    padding: 0.05rem 0.35rem;
    border-radius: 4px;
    color: var(--ink);
    background: var(--sign-yellow);
    font-weight: 600;
    font-size: 0.8rem;
  }
  .hold button {
    padding: 0.35rem 0.6rem;
    font-size: 1rem;
    white-space: nowrap;
  }
  /* A short window: clear of the middle of the small map. */
  @media (max-height: 700px) {
    .hold {
      gap: 0.2rem;
      padding: 0.3rem 0.6rem;
      font-size: 0.85rem;
    }
    strong {
      font-size: 1.7rem;
    }
    .hold button {
      padding: 0.1rem 0.5rem;
      font-size: 0.85rem;
    }
  }
</style>
