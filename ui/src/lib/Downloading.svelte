<script lang="ts">
  // How far making a map has got.
  import type { Progress } from './types'

  let { progress }: { progress: Progress } = $props()
  const uncounted = $derived(progress.stage === 'waiting' || progress.stage === 'cutting')
</script>

<p data-testid="progress">
  {#if progress.stage === 'waiting'}
    Finishing other work on your maps first. This can take a minute.
  {:else if progress.stage === 'england'}
    Downloading the map of England: {progress.done} of {progress.total} MB. It is kept for every map
    you make.
  {:else if progress.stage === 'cutting'}
    Finding the roads and buildings on the map of England. This can take a minute.
  {:else}
    {progress.stage === 'roads' ? 'Reading roads' : 'Downloading height data'}: {progress.done + 1} of {progress.total}
  {/if}
</p>
<!-- With no value it moves by itself. -->
<progress max={progress.total} value={uncounted ? undefined : progress.done}
></progress>

<style>
  p {
    margin: 0;
  }
  progress {
    width: 100%;
  }
</style>
