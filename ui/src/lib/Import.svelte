<script lang="ts">
  // Bringing in rides recorded elsewhere: pick the files, see what is in them, say yes.
  import { importLook, importRides, importStop } from './bridge'
  import { describeFound, leftOut } from './history'
  import type { Found } from './types'

  let { onDone, onClose }: { onDone: () => void; onClose: () => void } = $props()

  let found = $state<Found | null>(null)
  let doing = $state<'looking' | 'adding' | null>(null)
  /** Null while the rider is still picking. */
  let percent = $state<number | null>(null)
  let added = $state<number | null>(null)
  let err = $state<string | null>(null)

  async function run<T>(what: 'looking' | 'adding', work: (on: (p: number) => void) => Promise<T>) {
    doing = what
    percent = null
    err = null
    added = null
    try {
      return await work((p) => (percent = p))
    } catch (e) {
      err = String(e)
      return null
    } finally {
      doing = null
    }
  }

  async function look() {
    found = null
    found = await run('looking', importLook)
  }

  async function add() {
    added = await run('adding', importRides)
    found = null
    // Some may be in even if it went wrong.
    onDone()
  }

  const rides = (n: number) => (n === 1 ? '1 ride' : `${n.toLocaleString('en-GB')} rides`)
</script>

<div class="import" data-testid="import">
  <h2>Import Rides</h2>
  {#if doing && percent !== null}
    <p>{doing === 'looking' ? 'Looking through the files' : 'Bringing in your rides'}: {percent}%</p>
    <progress max="100" value={percent}></progress>
    <div class="buttons"><button class="ghost" onclick={() => importStop()}>Cancel</button></div>
  {:else if doing}
    <p>{doing === 'looking' ? 'Choose the files in the window that opens.' : 'Starting…'}</p>
  {:else if found}
    <p data-testid="found">{describeFound(found)}</p>
    {#each leftOut(found) as line (line)}<p class="muted">{line}</p>{/each}
    {#if found.failed.length}
      <details>
        <summary>{found.failed.length === 1 ? '1 file' : `${found.failed.length} files`} could not be read</summary>
        <ul>
          {#each found.failed as why, i (i)}<li>{why}</li>{/each}
        </ul>
      </details>
    {/if}
    <div class="buttons">
      {#if found.new}<button onclick={add}>Import {found.new === 1 ? '1 Ride' : `${found.new.toLocaleString('en-GB')} Rides`}</button>{/if}
      <button class="ghost" onclick={look}>Choose Other Files</button>
      <button class="ghost" onclick={onClose}>{found.new ? 'Not Now' : 'Done'}</button>
    </div>
  {:else}
    {#if added !== null}
      <p data-testid="added">{rides(added)} brought in. {added === 1 ? 'It is' : 'They are'} in the list below.</p>
    {:else}
      <p>
        Bring in rides recorded by other devices and apps: the zip file Garmin sends when you ask for
        a copy of your data, or FIT, TCX and GPX files. They are read on this computer, and go nowhere
        else unless Backup is on, which copies them to your own Google Drive.
      </p>
    {/if}
    <div class="buttons">
      {#if added === null}<button onclick={look}>Choose Files</button>{/if}
      <button class="ghost" onclick={onClose}>{added === null ? 'Not Now' : 'Done'}</button>
    </div>
  {/if}
  {#if err}<p class="err" data-testid="import-error">{err}</p>{/if}
</div>

<style>
  .import {
    display: flex;
    flex-direction: column;
    gap: 0.6rem;
    padding: 1rem;
    border-radius: 10px;
    background: var(--panel);
  }
  h2,
  p {
    margin: 0;
  }
  h2 {
    font-size: 1rem;
  }
  progress {
    width: 100%;
  }
  .buttons {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
  }
  ul {
    max-height: 10rem;
    overflow-y: auto;
    overflow-wrap: anywhere;
  }
  .err {
    color: #ff8f6b;
  }
</style>
