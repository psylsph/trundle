<script lang="ts">
  // Saved routes, listed and on a map: ride one again, add one from a GPX file
  // or from komoot, rename it or delete it.
  import {
    addRoute,
    deleteRoute,
    listRoutes,
    nextDownload,
    openKomoot,
    openRoute,
    renameRoute,
    stopDownloads,
  } from './bridge'
  import { setFavourite } from './favourites'
  import { dayOf, formatDistance } from './format'
  import { britain, NO_MAP, whereabouts, type Point } from './places'
  import RouteMap from './RouteMap.svelte'
  import { outline } from './shape'
  import type { OpenRoute, RouteCard } from './types'

  interface Props {
    home: { lat: number; lon: number } | null
    /** Looking out for downloads: goes on while one is looked at. */
    looking: boolean
    /** Names of the starred routes. */
    favourites: string[]
    /** Loading or saving: not a time to leave. */
    busy?: unknown
    onOpen: (route: OpenRoute) => void
  }
  let {
    home,
    looking = $bindable(),
    favourites = $bindable(),
    busy = $bindable(false),
    onOpen,
  }: Props = $props()

  const LOOK_EVERY_MS = 1500

  let routes = $state.raw<RouteCard[] | null>(null)
  let land = $state.raw(NO_MAP)
  let err = $state<string | null>(null)
  /** The route asked to be deleted, until that is confirmed. */
  let doomed = $state<string | null>(null)
  /** The route being given a name, and that name. */
  let naming = $state<{ name: string; title: string } | null>(null)
  let picked = $state<string | null>(null)
  let shown = $state<string | null>(null)
  let chooser = $state<HTMLInputElement>()

  const at = $derived<Point | null>(home ? [home.lon, home.lat] : null)
  const places = $derived(
    new Map(
      routes?.map((r) => [r.name, r.line.length ? whereabouts(r.line[0], at, land.towns) : '']),
    ),
  )

  async function attempt(work: () => Promise<void>) {
    busy = true
    err = null
    try {
      await work()
    } catch (e) {
      err = String(e)
    } finally {
      busy = false
    }
  }

  const refresh = async () => {
    routes = await listRoutes()
  }
  attempt(refresh)
  britain()
    .then((b) => (land = b))
    .catch(() => {})

  $effect(() => {
    if (!looking) return
    let asking = false
    const timer = setInterval(async () => {
      if (asking || busy) return
      asking = true
      try {
        const found = await nextDownload()
        if (found) await attempt(async () => onOpen(await addRoute(found.file, found.gpx)))
      } catch (e) {
        err = String(e)
      } finally {
        asking = false
      }
    }, LOOK_EVERY_MS)
    return () => clearInterval(timer)
  })

  const komoot = () =>
    attempt(async () => {
      await openKomoot()
      looking = true
    })

  function stopLooking() {
    looking = false
    stopDownloads().catch(() => {})
  }

  function choose(input: HTMLInputElement) {
    const file = input.files?.[0]
    if (!file) return
    attempt(async () => {
      const text = await file.text()
      // So that choosing the same file again is noticed.
      input.value = ''
      onOpen(await addRoute(file.name, text))
    })
  }

  function remove(name: string) {
    doomed = null
    attempt(async () => {
      await deleteRoute(name)
      // Or a later route of the same name would come with a star.
      favourites = setFavourite(favourites, name, false)
      if (picked === name) picked = null
      shown = null
      await refresh()
    })
  }

  function rename(ev: SubmitEvent) {
    ev.preventDefault()
    const { name, title } = naming!
    naming = null
    attempt(async () => {
      await renameRoute(name, title)
      await refresh()
    })
  }

  /** Close in on a route, or back out from it. */
  function pick(name: string) {
    picked = picked === name ? null : name
    if (picked) {
      document.getElementById(`route-${routes?.findIndex((r) => r.name === name)}`)
        ?.scrollIntoView?.({ block: 'nearest', behavior: 'smooth' })
    }
  }
</script>

<section class={['routes', { alone: !routes?.length }]}>
  <header>
    <h1>Saved Routes</h1>
    <div class="actions">
      <button class="ghost" onclick={komoot} disabled={!!busy}>My Komoot Routes</button>
      <button onclick={() => chooser?.click()} disabled={!!busy}>
        {busy ? 'Loading…' : 'Import a GPX File'}
      </button>
    </div>
    {#if looking}
      <div class="looking" data-testid="looking">
        <p>
          <b>komoot is open in your browser.</b> Go to your profile there, then Saved Routes. Open a
          route and download its GPX file. Trundle picks it up from your Downloads folder and shows
          it here.
        </p>
        <button class="ghost" onclick={stopLooking}>Stop Looking</button>
      </div>
    {/if}
    {#if err}<p class="err" data-testid="routes-error">{err}</p>{/if}
  </header>
  {#if routes?.length === 0}
    <p class="muted">
      No saved routes yet. GPX files you import, and generated routes you ride or save, are kept
      here.
    </p>
  {/if}
  <ul>
    {#each routes ?? [] as r, i (r.name)}
      <li
        id="route-{i}"
        class={{ picked: picked === r.name }}
        onpointerenter={() => (shown = r.name)}
        onpointerleave={() => (shown = null)}
      >
        <button
          class="look"
          onclick={() => pick(r.name)}
          aria-pressed={picked === r.name}
          aria-label="Show {r.title} on the Map"
          disabled={!r.line.length}
        >
          <svg viewBox="-6 -6 112 112" aria-hidden="true"><path d={outline(r.line)} /></svg>
        </button>
        <div class="about">
          {#if naming?.name === r.name}
            <form onsubmit={rename}>
              <!-- svelte-ignore a11y_autofocus -->
              <input
                bind:value={naming.title}
                maxlength="80"
                aria-label="Route Name"
                data-testid="route-name"
                autofocus
              />
              <button type="submit">Save</button>
              <button type="button" class="ghost" onclick={() => (naming = null)}>Cancel</button>
            </form>
          {:else}
            <b>{r.title}</b>
          {/if}
          {#if r.line.length}
            <span>{formatDistance(r.distance_m)}{places.get(r.name) ? `, ${places.get(r.name)}` : ''}</span>
          {:else}
            <span class="muted">This file cannot be read.</span>
          {/if}
          <span class="muted small">
            Added {dayOf(r.saved_unix_ms)}{r.line.length && !r.ready ? '. Needs a map made.' : ''}
          </span>
        </div>
        {#if naming?.name !== r.name}
          {const starred = $derived(favourites.includes(r.name))}
          <span class="buttons">
            <button
              class="ghost star"
              onclick={() => (favourites = setFavourite(favourites, r.name, !starred))}
              aria-pressed={starred}
              aria-label="Favourite {r.title}"
              title={starred ? 'Remove from Favourites' : 'Add to Favourites'}
            >
              <svg viewBox="0 0 24 24" aria-hidden="true">
                <path d="M12 2.5l2.9 6.2 6.8.8-5 4.6 1.3 6.7-6-3.3-6 3.3 1.3-6.7-5-4.6 6.8-.8z" />
              </svg>
            </button>
            {#if doomed === r.name}
              <button class="ghost" onclick={() => (doomed = null)}>Keep</button>
              <button class="danger" onclick={() => remove(r.name)} disabled={!!busy}>
                Delete for Good
              </button>
            {:else}
              <button class="ghost" onclick={() => (doomed = r.name)} disabled={!!busy}>Delete</button>
              <button
                class="ghost"
                onclick={() => (naming = { name: r.name, title: r.title })}
                disabled={!!busy}
              >
                Rename
              </button>
              <button
                onclick={() => attempt(async () => onOpen(await openRoute(r.name)))}
                disabled={!!busy}
              >
                Open
              </button>
            {/if}
          </span>
        {/if}
      </li>
    {/each}
  </ul>
  {#if routes?.length}
    <div class="where">
      <RouteMap {routes} home={at} {land} {picked} {shown} onPick={pick} />
      {#if picked}
        <button class="ghost all" onclick={() => (picked = null)}>Show All Routes</button>
      {/if}
    </div>
  {/if}
  <input
    bind:this={chooser}
    type="file"
    accept=".gpx"
    hidden
    onchange={(e) => choose(e.currentTarget)}
    data-testid="gpx-file"
  />
</section>

<style>
  .routes {
    box-sizing: border-box;
    width: min(100rem, 96vw);
    flex: 1;
    min-height: 0;
    margin: 0 auto;
    padding: 1.2rem 0;
    display: grid;
    grid-template: auto minmax(0, 1fr) / minmax(0, 1fr) minmax(0, 1fr);
    gap: 0.8rem 1.2rem;
  }
  .routes.alone {
    width: min(40rem, 92vw);
    flex: none;
    display: block;
  }
  header {
    grid-column: 1 / -1;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 0.6rem 1rem;
  }
  .alone header {
    margin-bottom: 0.8rem;
  }
  h1,
  p {
    margin: 0;
  }
  .looking,
  .err {
    flex-basis: 100%;
  }
  .looking {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 1rem;
    border-left: 4px solid var(--sign-yellow);
    padding-left: 0.6rem;
    box-sizing: border-box;
  }
  .looking button {
    white-space: nowrap;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
    overflow-y: auto;
  }
  li {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.5rem 0.9rem;
    padding: 0.6rem;
    border-bottom: 1px solid var(--edge);
    border-left: 4px solid transparent;
  }
  li:hover {
    background: var(--panel);
  }
  li.picked {
    background: var(--panel);
    border-left-color: var(--sign-yellow);
  }
  .look {
    flex: none;
    width: 4.5rem;
    height: 4.5rem;
    padding: 0;
    background: var(--panel);
    border: 1px solid var(--edge);
  }
  .look svg {
    display: block;
    width: 100%;
    height: 100%;
  }
  .look path {
    fill: none;
    stroke: var(--sign-yellow);
    stroke-width: 2;
    stroke-linejoin: round;
    vector-effect: non-scaling-stroke;
  }
  .star {
    padding: 0.35rem 0.5rem;
  }
  .star svg {
    display: block;
    width: 1.4rem;
    height: 1.4rem;
  }
  .star path {
    fill: none;
    stroke: var(--muted);
    stroke-width: 1.8;
    stroke-linejoin: round;
  }
  .star[aria-pressed='true'] path {
    fill: var(--sign-yellow);
    stroke: var(--sign-yellow);
  }
  .about {
    flex: 1 1 14rem;
    display: flex;
    flex-direction: column;
    gap: 0.15rem;
    min-width: 0;
  }
  b {
    overflow-wrap: anywhere;
  }
  form {
    display: flex;
    gap: 0.5rem;
  }
  form input {
    flex: 1;
    min-width: 0;
  }
  .buttons,
  .actions {
    display: flex;
    gap: 0.5rem;
    margin-left: auto;
    white-space: nowrap;
  }
  .where {
    position: relative;
    display: grid;
    min-height: 0;
  }
  .all {
    position: absolute;
    left: 10px;
    bottom: 10px;
  }
  button.danger.danger {
    background: #b3261e;
  }
  /* One above the other in a small window. */
  @media (max-width: 1000px) {
    .routes {
      flex: none;
      grid-template: auto 15rem auto / minmax(0, 1fr);
    }
    .where {
      grid-row: 2;
    }
  }
</style>
