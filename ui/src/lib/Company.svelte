<script lang="ts">
  // Who is riding with you, how far off they are, and what they have to say.
  import { describeGap, describeShelter, jersey } from './company'
  import type { Companion } from './types'

  let { company, shelter = 0 }: { company: Companion[]; shelter?: number } = $props()
  const drafting = $derived(describeShelter(shelter))
</script>

<ul data-testid="company">
  {#each company as rider (rider.name)}
    <li>
      <i style:background={jersey(rider)}></i>
      <b>{rider.name}</b>
      <span>{describeGap(rider)}</span>
      {#if rider.says}<q>{rider.says}</q>{/if}
    </li>
  {/each}
  {#if drafting}<li class="drafting">{drafting}</li>{/if}
</ul>

<style>
  ul {
    position: absolute;
    top: 0.6rem;
    /* Clear of the minimap on the left and the compass in the corner. */
    right: 4rem;
    margin: 0;
    padding: 0;
    list-style: none;
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    gap: 0.35rem;
    max-width: min(26rem, 50%);
    pointer-events: none;
  }
  li {
    display: grid;
    grid-template-columns: auto auto 1fr;
    align-items: center;
    column-gap: 0.5rem;
    padding: 0.35rem 0.7rem;
    border-radius: 8px;
    color: #fff;
    background: rgb(20 35 43 / 0.9);
    font-size: 1.1rem;
    font-variant-numeric: tabular-nums;
  }
  .drafting {
    display: block;
    font-weight: 600;
  }
  i {
    width: 0.8rem;
    height: 0.8rem;
    border-radius: 50%;
    border: 2px solid #fff;
  }
  q {
    grid-column: 1 / -1;
    font-size: 1.25rem;
    font-weight: 600;
    padding-top: 0.15rem;
  }
  /* A short window: room for the buttons underneath. */
  @media (max-height: 700px) {
    ul {
      gap: 0.2rem;
      font-size: 0.8rem;
    }
    li {
      padding-block: 0.1rem;
    }
  }
</style>
