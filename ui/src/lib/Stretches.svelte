<script lang="ts">
  // Every climb and sprint the rider has been along, and their best time.
  import { listStretches } from './bridge'
  import { formatDuration, rideDate } from './format'
  import { bestOf, describeStretch } from './stretches'
  import type { Stretch } from './types'

  let { onOpen }: { onOpen: (file: string) => void } = $props()

  async function read() {
    const real = await listStretches(false, false)
    if (real.length) return { all: real, pretend: false }
    return { all: await listStretches(true, false), pretend: true }
  }
  /** Most ridden first. */
  const sorted = (all: Stretch[]) =>
    all
      .toSorted((a, b) => b.efforts.length - a.efforts.length)
      .map((s) => ({ ...s, best: bestOf(s) }))
</script>

{#await read()}
  <p>Looking Through Your Rides…</p>
{:then { all, pretend }}
  {#if all.length === 0}
    <p>
      None yet. A climb is at least 300 m long and gains 15 m, and each ride's fastest straight, flat
      300 m is a sprint.
    </p>
  {:else}
    <p>
      Ride one again to race your best time.
      {#if pretend}These are from simulated rides, and only simulated rides race them.{/if}
    </p>
    <ul data-testid="stretches">
      {#each sorted(all) as s (s.name)}
        <li>
          <span>
            <b>{s.name}</b><br />{describeStretch(s)}, ridden {s.efforts.length === 1
              ? 'once'
              : `${s.efforts.length} times`}
          </span>
          <span class="best"><b>{formatDuration(s.best.time_s)}</b><br />{rideDate(s.best.started_unix_ms)}</span>
          <button class="ghost" onclick={() => onOpen(s.best.file)}>View Ride</button>
        </li>
      {/each}
    </ul>
  {/if}
{:catch e}
  <p class="err">{e}</p>
{/await}

<style>
  p {
    margin: 0;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
    overflow-y: auto;
  }
  li {
    display: grid;
    grid-template-columns: 1fr auto auto;
    align-items: center;
    gap: 1rem;
    padding: 0.6rem 0;
    border-bottom: 1px solid var(--edge);
  }
  .best {
    text-align: right;
    font-variant-numeric: tabular-nums;
  }
  .err {
    color: #ff8f6b;
  }
</style>
