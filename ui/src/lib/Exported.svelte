<script lang="ts">
  // A ride just written as a FIT file: where it is, what it is called, and on
  // to Strava. Strava does not read the name out of a FIT file, so it is copied
  // ready to paste.
  import { openStrava, showExport } from './bridge'
  import { copy } from './clipboard'
  import type { Exported } from './types'

  interface Props {
    done: Exported
    /** Pretend rides are not for Strava. */
    strava: boolean
    onError: (e: unknown) => void
  }
  let { done, strava, onError }: Props = $props()

  let copied = $state(false)

  async function upload() {
    copied = await copy(done.name)
    await openStrava().catch(onError)
  }
</script>

<div class="done" data-testid="exported">
  <p><b>{done.name}</b><br />Saved to {done.path}</p>
  <button class="ghost" onclick={() => showExport().catch(onError)}>Show the File</button>
  {#if strava}
    <button class="ghost" onclick={upload}>Copy Name and Open Strava's Upload Page</button>
  {/if}
  {#if copied}
    <p class="copied">The name is copied. Strava picks a name of its own, like Evening Ride: paste yours over it.</p>
  {/if}
</div>

<style>
  .done {
    background: var(--panel);
    border-radius: 4px;
    padding: 0.6rem 0.8rem;
  }
  p {
    margin: 0 0 0.5rem;
    overflow-wrap: anywhere;
  }
  .copied {
    margin: 0.5rem 0 0;
    color: var(--muted);
  }
</style>
