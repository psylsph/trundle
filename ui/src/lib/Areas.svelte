<script lang="ts">
  // The map data kept on this computer: where it is, how big, and rid of it.
  import { deleteArea, deleteEngland, openArea, savedAreas } from './bridge'
  import { areaName, dataSize, dayOf } from './format'
  import type { OpenArea, SavedArea, SavedAreas } from './types'

  interface Props {
    onClose: () => void
    /** An area's map, to pick a new home on. */
    onMove: (area: OpenArea) => void
  }

  let { onClose, onMove }: Props = $props()

  let kept = $state.raw<SavedAreas | null>(null)
  let busy = $state<string | null>(null)
  let err = $state<string | null>(null)
  /** The area (or `england`) asked to be deleted, until that is confirmed. */
  let doomed = $state<string | null>(null)
  /** The one pointed at, picked out on the drawing. */
  let shown = $state<string | null>(null)

  const total = $derived(kept?.areas.reduce((sum, a) => sum + a.bytes, kept.england?.bytes ?? 0) ?? 0)
  /** The drawing's edges in tiles, with a little room round them. */
  const frame = $derived.by(() => {
    const all = kept?.areas.flatMap((a) => a.tiles) ?? []
    const [xs, ys] = [all.map((t) => t[0]), all.map((t) => t[1])]
    const [left, bottom] = [Math.min(...xs) - 0.5, Math.min(...ys) - 0.5]
    return { left, bottom, width: Math.max(...xs) + 1.5 - left, height: Math.max(...ys) + 1.5 - bottom }
  })

  async function attempt(words: string, work: () => Promise<void>) {
    busy = words
    err = null
    try {
      await work()
    } catch (e) {
      err = String(e)
    } finally {
      busy = null
    }
  }

  const refresh = async () => {
    kept = await savedAreas()
  }
  attempt('Looking…', refresh)

  function remove(work: () => Promise<void>) {
    doomed = null
    attempt('Deleting…', async () => {
      try {
        await work()
      } finally {
        await refresh()
      }
    })
  }

  function standing(area: SavedArea): string {
    if (area.kind === 'roads_only') return 'Spare: left from a map that was not finished.'
    if (area.on_map) return 'On your map. Rides here need no internet.'
    if (area.routes.length) return `The map of ${area.routes.join(', ')}. Riding it needs no internet.`
    return 'Not on your map. Move home here to ride it, with no internet needed.'
  }
</script>

<section class="areas">
  <h1>Saved Maps</h1>
  {#if err}<p class="err" data-testid="areas-error">{err}</p>{/if}
  {#if kept && total}<p class="muted">{dataSize(total)} kept on this computer.</p>{/if}
  {#if kept?.areas.length === 0}
    <p class="muted">No maps yet. Set up home to make one of the roads and hills round it.</p>
  {:else if kept}
    <svg
      viewBox="0 0 {frame.width} {frame.height}"
      role="img"
      aria-label="Where the saved maps are, north at the top"
    >
      {#each kept.areas as area (area.id)}
        <g class={[area.kind, { on: area.on_map, shown: shown === area.id }]}>
          {#each area.tiles as [x, y] (`${x} ${y}`)}
            <rect
              x={x - frame.left}
              y={frame.height - (y - frame.bottom) - 1}
              width="1"
              height="1"
            />
          {/each}
        </g>
      {/each}
      {#if kept.home}
        <circle
          cx={kept.home[0] - frame.left}
          cy={frame.height - (kept.home[1] - frame.bottom)}
          r="0.18"
        />
      {/if}
    </svg>
    <p class="muted small">Each square is 5 km across. The dot is home.</p>
  {/if}
  <ul>
    {#each kept?.areas ?? [] as area (area.id)}
      <li onpointerenter={() => (shown = area.id)} onpointerleave={() => (shown = null)}>
        <span>
          <b>{areaName(area)}</b>
          <br />{dataSize(area.bytes)}{area.km2 ? `, ${Math.round(area.km2)} km²` : ''}{area.fetched_at
            ? `, ${dayOf(area.fetched_at * 1000)}`
            : ''}
          <br /><span class="muted small">
            {#if doomed === area.id && area.kind === 'home'}
              This deletes your map too. You would set up home again before riding.
            {:else if doomed === area.id && area.on_map}
              This takes it off your map. Its height data is downloaded again if you ride there.
            {:else if doomed === area.id && area.routes.length}
              This deletes the map of {area.routes.join(', ')}. The route itself stays, and have
              its map made again.
            {:else}
              {standing(area)}
            {/if}
          </span>
        </span>
        <span class="buttons">
          {#if doomed === area.id}
            <button class="ghost" onclick={() => (doomed = null)}>Keep</button>
            <button class="danger" onclick={() => remove(() => deleteArea(area.id))} disabled={busy !== null}>
              Delete for Good
            </button>
          {:else}
            <button class="ghost" onclick={() => (doomed = area.id)} disabled={busy !== null}>
              Delete
            </button>
            {#if area.kind === 'away' && !area.on_map}
              <button
                class="ghost"
                onclick={() => attempt('Opening…', async () => onMove(await openArea(area.id)))}
                disabled={busy !== null}
              >
                Move Home Here
              </button>
            {/if}
          {/if}
        </span>
      </li>
    {/each}
    {#if kept?.england}
      <li data-testid="england">
        <span>
          <b>Map of England</b>
          <br />{dataSize(kept.england.bytes)}{kept.england.fetched_at
            ? `, ${dayOf(kept.england.fetched_at * 1000)}`
            : ''}
          <br /><span class="muted small">
            {#if doomed === 'england'}
              Your maps above stay. The next new map, or riding off the edge of one, downloads it again.
            {:else if kept.england.whole}
              Roads and buildings for new maps come from this. Only height data, and a few buildings, are
              downloaded for each.
            {:else}
              Not all here yet. The next new map downloads the rest.
            {/if}
          </span>
        </span>
        <span class="buttons">
          {#if doomed === 'england'}
            <button class="ghost" onclick={() => (doomed = null)}>Keep</button>
            <button class="danger" onclick={() => remove(deleteEngland)} disabled={busy !== null}>
              Delete for Good
            </button>
          {:else}
            <button class="ghost" onclick={() => (doomed = 'england')} disabled={busy !== null}>
              Delete
            </button>
          {/if}
        </span>
      </li>
    {/if}
  </ul>
  <div class="actions">
    {#if busy}<span class="muted">{busy}</span>{/if}
    <button class="ghost" onclick={onClose} disabled={busy !== null}>Back</button>
  </div>
</section>

<style>
  .areas {
    width: min(44rem, 92vw);
    margin: auto;
    padding: 1.2rem 0;
    display: flex;
    flex-direction: column;
    gap: 0.8rem;
  }
  h1,
  p {
    margin: 0;
  }
  svg {
    width: 100%;
    height: clamp(9rem, 32vh, 18rem);
    background: var(--panel);
    border-radius: 10px;
  }
  rect {
    fill: var(--muted);
    stroke: var(--panel);
    stroke-width: 0.06;
  }
  .roads_only {
    opacity: 0.35;
  }
  .on rect {
    fill: var(--sign-green);
  }
  .shown {
    opacity: 1;
  }
  .shown rect {
    fill: var(--sign-yellow);
  }
  circle {
    fill: #fff;
    stroke: var(--ink);
    stroke-width: 0.08;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  li {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 1rem;
    padding: 0.6rem 0;
    border-bottom: 1px solid var(--edge);
  }
  .buttons,
  .actions {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    white-space: nowrap;
  }
  .actions {
    justify-content: flex-end;
  }
  button.danger.danger {
    background: #b3261e;
  }
</style>
