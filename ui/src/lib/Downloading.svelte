<script lang="ts">
  // How far a download of map has got.
  import type { Progress } from './types'

  let { progress }: { progress: Progress } = $props()
</script>

<p data-testid="progress">
  Downloading {progress.stage}{progress.total > 1 ? `: ${progress.done + 1} of ${progress.total}` : '…'}
</p>
<progress max={progress.total} value={progress.done}></progress>

<style>
  p {
    margin: 0;
  }
  progress {
    width: 100%;
  }
</style>
