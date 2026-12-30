<script lang="ts">
  // Saved routes: ride one again, add one from a GPX file, or delete it.
  import { addRoute, deleteRoute, listRoutes, openRoute } from './bridge'
  import type { OpenRoute } from './types'

  let { onClose, onOpen }: { onClose: () => void; onOpen: (route: OpenRoute) => void } = $props()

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
  <h1>Saved Routes</h1>
  {#if err}<p class="err" data-testid="routes-error">{err}</p>{/if}
  {#if names?.length === 0}
    <p class="muted">No saved routes yet. GPX files you import, and generated routes you ride or save, are kept here.</p>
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
      {busy ? 'Loading…' : 'Import a GPX File'}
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
  p {
    margin: 0;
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
