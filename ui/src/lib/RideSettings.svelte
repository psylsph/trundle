<script lang="ts">
  // How a ride goes rather than looks: with the rider's own details, and during a ride.
  import { HOME_BY, type HomeBy } from './display.svelte'

  interface Props {
    feel: number
    homeBy: HomeBy
    disabled?: boolean
    onChange?: () => void
  }
  let { feel = $bindable(), homeBy = $bindable(), disabled = false, onChange }: Props = $props()
</script>

<label class="row">
  Take Me Home
  <select bind:value={homeBy} onchange={onChange} {disabled} data-testid="home-by">
    {#each HOME_BY as [value, label] (value)}
      <option {value}>{label}</option>
    {/each}
  </select>
</label>
<label class="row" title="100% is the real hill. It changes only what the trainer pushes back.">
  Gradient Feel
  <span class="slider">
    <input
      type="range"
      min="0"
      max="100"
      step="5"
      bind:value={feel}
      onchange={onChange}
      {disabled}
      data-testid="feel"
    />
    <span class="value">{feel}%</span>
  </span>
</label>

<style>
  .slider {
    display: flex;
    align-items: center;
    gap: 0.7rem;
  }
  .slider input {
    flex: 1;
    min-width: 0;
    margin: 0;
  }
  .value {
    min-width: 3rem;
    text-align: right;
    font-variant-numeric: tabular-nums;
  }
</style>
