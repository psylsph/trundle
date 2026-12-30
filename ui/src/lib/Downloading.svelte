<script lang="ts">
  // How far a download of map has got.
  import type { Progress } from './types'

  let { progress }: { progress: Progress } = $props()
</script>

<p data-testid="progress">
  {#if progress.stage === 'waiting'}
    Finishing other work on your maps first. This can take a minute.
  {:else}
    Downloading {progress.stage}: {progress.done + 1} of {progress.total}
  {/if}
</p>
<!-- With no value it moves by itself. -->
<progress max={progress.total} value={progress.stage === 'waiting' ? undefined : progress.done}
></progress>

<style>
  p {
    margin: 0;
  }
  progress {
    width: 100%;
  }
</style>
