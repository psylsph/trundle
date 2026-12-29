<script lang="ts">
  // Routes: make one up from home, ride a saved one again, add one from a GPX
  // file, or delete it.
  import { addRoute, deleteRoute, listRoutes, makeRoutes, openRoute } from './bridge'
  import type { MadeRoute, OpenRoute } from './types'

  interface Props {
    onClose: () => void
    onOpen: (route: OpenRoute) => void
    onMade: (routes: MadeRoute[]) => void
  }

  let { onClose, onOpen, onMade }: Props = $props()

  let km = $state(Number(localStorage.getItem('routeKm')) || 20)

  let names = $state<string[] | null>(null)
  let busy = $state(false)
  let err = $state<string | null>(null)
  /** The route asked to be deleted, until that is confirmed. */
  let doomed = $state<string | null>(null)
  let chooser = $state<HTMLInputElement>()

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
    names = await listRoutes()
  }
  attempt(refresh)

  function make(e: SubmitEvent) {
    e.preventDefault()
    attempt(async () => {
      const made = await makeRoutes(km)
      localStorage.setItem('routeKm', String(km))
      onMade(made)
    })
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
      await refresh()
    })
  }
</script>

<section class="routes">
  <h1>Routes</h1>
  {#if err}<p class="err" data-testid="routes-error">{err}</p>{/if}
  <form onsubmit={make}>
    <label>
      Make a Round Trip from Home of About
      <input type="number" bind:value={km} min="1" max="300" step="any" required data-testid="route-km" />
      km
    </label>
    <button disabled={busy}>{busy ? 'Working…' : 'Make Routes'}</button>
  </form>
  <h2>Saved Routes</h2>
  {#if names?.length === 0}
    <p class="muted">No saved routes yet. Routes you make or add from a GPX file are kept here.</p>
  {/if}
  <ul>
    {#each names ?? [] as name (name)}
      <li>
        <b>{name}</b>
        <span class="buttons">
          {#if doomed === name}
            <button class="ghost" onclick={() => (doomed = null)}>Keep</button>
            <button class="danger" onclick={() => remove(name)} disabled={busy}>
              Delete for Good
            </button>
          {:else}
            <button class="ghost" onclick={() => (doomed = name)} disabled={busy}>Delete</button>
            <button onclick={() => attempt(async () => onOpen(await openRoute(name)))} disabled={busy}>
              Open
            </button>
          {/if}
        </span>
      </li>
    {/each}
  </ul>
  <input
    bind:this={chooser}
    type="file"
    accept=".gpx"
    hidden
    onchange={(e) => choose(e.currentTarget)}
    data-testid="gpx-file"
  />
  <div class="actions">
    <button class="ghost" onclick={onClose} disabled={busy}>Back</button>
    <button onclick={() => chooser?.click()} disabled={busy}>
      {busy ? 'Loading…' : 'Add a GPX File'}
    </button>
  </div>
</section>

<style>
  .routes {
    width: min(40rem, 92vw);
    margin: auto;
    padding: 1.2rem 0;
    display: flex;
    flex-direction: column;
    gap: 0.8rem;
  }
  h1,
  h2,
  p {
    margin: 0;
  }
  h2 {
    font-size: 1.25rem;
  }
  form {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 0.6rem;
    padding: 0.9rem 1rem;
    background: var(--panel);
    border-radius: 10px;
  }
  input {
    margin: 0 0.2rem;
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
  b {
    overflow-wrap: anywhere;
  }
  .buttons,
  .actions {
    display: flex;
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
