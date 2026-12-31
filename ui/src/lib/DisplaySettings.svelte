<script lang="ts">
  // The display settings, one row each: on the start screen and during a ride.
  import { keep } from './choices'
  import { DETAILS, display, fillScreen, HOME_BY, keepDisplay, SKIES, SOUNDS, TIMES, YEAR } from './display.svelte'
  import { POWER_WINDOWS } from './power'

  /** `detailed`: the detailed scenery is on show, whatever Rider’s View is. */
  let { disabled = false, detailed = false }: { disabled?: boolean; detailed?: boolean } = $props()

  function chooseDetail() {
    // Automatic starts afresh, not from where slow frames once left it.
    keep('sceneryLevel', null)
    keepDisplay()
  }
</script>

<label class="row">
  Window
  <select
    value={display.full ? 'full' : 'window'}
    onchange={(e) => fillScreen(e.currentTarget.value === 'full')}
    {disabled}
    title="Full Screen (F11)"
    data-testid="window"
  >
    <option value="window">Normal Size</option>
    <option value="full">Full Screen (F11)</option>
  </select>
</label>
<label class="row">
  Power Shown
  <select bind:value={display.powerWindow} onchange={keepDisplay} {disabled} data-testid="power-window">
    {#each POWER_WINDOWS as s (s)}
      <option value={s}>{s ? `${s} s Average` : 'Every Reading'}</option>
    {/each}
  </select>
</label>
<label class="row">
  Rider’s View
  <select bind:value={display.scenery} onchange={keepDisplay} {disabled} data-testid="scenery">
    <option value="simple">Simple Scenery</option>
    <option value="detailed">Detailed Scenery</option>
  </select>
</label>
{#if detailed || display.scenery === 'detailed'}
  <label class="row">
    Scenery Detail
    <select bind:value={display.detail} onchange={chooseDetail} {disabled} data-testid="detail">
      {#each DETAILS as [value, label] (value)}
        <option {value}>{label}</option>
      {/each}
    </select>
  </label>
  <label class="row">
    Time of Day
    <select bind:value={display.time} onchange={keepDisplay} {disabled} data-testid="time-of-day">
      {#each TIMES as [value, label] (value)}
        <option {value}>{label}</option>
      {/each}
    </select>
  </label>
  <label class="row">
    Time of Year
    <select bind:value={display.season} onchange={keepDisplay} {disabled} data-testid="time-of-year">
      {#each YEAR as [value, label] (value)}
        <option {value}>{label}</option>
      {/each}
    </select>
  </label>
  <label class="row">
    Weather
    <select
      bind:value={display.weather}
      onchange={keepDisplay}
      {disabled}
      title="Looks and Sounds Only: the Ride Feels the Same"
      data-testid="weather"
    >
      {#each SKIES as [value, label] (value)}
        <option {value}>{label}</option>
      {/each}
    </select>
  </label>
{/if}
<label class="row">
  Ride Sounds
  <select
    bind:value={display.sounds}
    onchange={keepDisplay}
    {disabled}
    title="Wind, Tyres and Freewheel"
    data-testid="sounds"
  >
    {#each SOUNDS as [value, label] (value)}
      <option {value}>{label}</option>
    {/each}
  </select>
</label>
<label class="row">
  Take Me Home
  <select bind:value={display.homeBy} onchange={keepDisplay} {disabled} data-testid="home-by">
    {#each HOME_BY as [value, label] (value)}
      <option {value}>{label}</option>
    {/each}
  </select>
</label>
