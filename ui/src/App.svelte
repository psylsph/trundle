<script lang="ts">
  import { formatSpeed } from './lib/format'

  // Placeholder until the Stage 1 ride UI (implementation-plan §11 task 5):
  // a minimal Tauri window, 20 Hz trainer channel, keyboard map, debug panel.
  const demoSpeedMps = 8.3333
</script>

<main>
  <h1>Local Ride</h1>
  <p class="stage">Stage 0 scaffold — the ride UI lands in Stage 1.</p>
  <p>Unit check: {formatSpeed(demoSpeedMps)}</p>
</main>

<style>
  main {
    font-family: system-ui, sans-serif;
    max-width: 40rem;
    margin: 4rem auto;
    padding: 0 1rem;
    line-height: 1.5;
  }
  h1 {
    margin-bottom: 0.25rem;
  }
  .stage {
    color: #666;
  }
</style>