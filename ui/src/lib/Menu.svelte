<script lang="ts" module>
  /** The screens the menu goes to. */
  export type Place = 'ride' | 'routes' | 'rides' | 'fitness' | 'areas' | 'setup' | 'backup'
</script>

<script lang="ts">
  // The bar along the top of the main screens: where you are, and the rest one click away.
  interface Props {
    at: Place
    places: { to: Place; label: string; disabled?: boolean }[]
    /** Something is under way that leaving would spoil. */
    disabled: boolean
    onGo: (to: Place) => void
    /** In full screen, where the window's own close button is out of sight. */
    onQuit?: () => void
  }
  let { at, places, disabled, onGo, onQuit }: Props = $props()
</script>

<nav aria-label="Main Menu">
  {#each places as p (p.to)}
    <button
      class="tab"
      aria-current={p.to === at ? 'page' : undefined}
      disabled={p.to !== at && (disabled || p.disabled)}
      onclick={() => onGo(p.to)}
    >
      {p.label}
    </button>
  {/each}
  {#if onQuit}
    <button class="tab quit" onclick={onQuit}>Quit Trundle</button>
  {/if}
</nav>

<style>
  nav {
    flex: none;
    display: flex;
    flex-wrap: wrap;
    gap: 0 0.4rem;
    padding: 0 1.9rem;
    background: var(--ink);
    border-bottom: 1px solid var(--edge);
  }
  /* `.tab` outweighs the look of every other button, set in App.svelte. */
  nav .tab.tab {
    font-size: 1.05rem;
    padding: 0.95rem 0.7rem 0.75rem;
    background: none;
    border: none;
    border-bottom: 4px solid transparent;
    border-radius: 0;
    color: var(--muted);
  }
  nav .tab.tab:hover:not(:disabled) {
    color: var(--text);
    border-bottom-color: var(--edge);
  }
  nav .tab.tab[aria-current] {
    color: var(--text);
    border-bottom-color: var(--sign-yellow);
    cursor: default;
  }
  /* Inside, as the bar has no room round it. */
  nav .tab.tab:focus-visible {
    outline-offset: -4px;
  }
  nav .tab.quit {
    margin-left: auto;
  }
  @media (max-width: 1000px) {
    nav {
      padding: 0 0.5rem;
    }
    nav .tab.tab {
      font-size: 1rem;
      padding-inline: 0.55rem;
    }
  }
</style>
