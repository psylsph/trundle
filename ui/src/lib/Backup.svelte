<script lang="ts">
  // Copies of rides, routes and settings in the rider's own Google Drive.
  import { backupCancel, backupChoose, backupNow, backupOff, backupRestore, backupSignIn, backupStatus } from './bridge'
  import { count, rideDate } from './format'
  import type { BackupStatus, Restored } from './types'

  interface Props {
    /** Something was asked for here and has not finished. */
    busy?: unknown
    /** There is no menu to leave by. */
    alone: boolean
    /** Told whether the rider's settings came back, which the other screens must read afresh. */
    onClose: (rider: boolean) => void
  }
  let { busy: asked = $bindable(false), alone, onClose }: Props = $props()

  let status = $state.raw<BackupStatus | null>(null)
  let said = $state<string | null>(null)
  let failed = $state.raw<string[]>([])
  let err = $state<string | null>(null)
  let rider = $state(false)
  const busy = $derived(!!asked || !!status?.working)

  const look = () =>
    backupStatus().then(
      (s) => (status = s),
      (e) => (err = String(e)),
    )
  look()
  $effect(() => {
    const timer = setInterval(look, 500)
    return () => clearInterval(timer)
  })

  async function attempt(work: () => Promise<void>) {
    asked = true
    said = err = null
    failed = []
    try {
      await work()
    } catch (e) {
      err = String(e)
    } finally {
      await look()
      asked = false
    }
  }

  const both = (r: { rides: number; routes: number }) =>
    `${count(r.rides, 'ride')} and ${count(r.routes, 'route')}`

  async function send() {
    const sent = await backupNow()
    if (sent) {
      said =
        sent.rides + sent.routes
          ? `${both(sent)} sent to Google Drive.`
          : 'Everything is in Google Drive already.'
      if (sent.arrived.rides + sent.arrived.routes)
        said += ` ${both(sent.arrived)} came from your other computers.`
    }
  }

  function tell(r: Restored) {
    failed = r.failed
    rider ||= r.rider
    said =
      r.rides + r.routes
        ? `${both(r)} brought back.`
        : failed.length || r.rider
          ? null
          : 'Nothing was missing from this computer.'
  }

  const choose = (to: Partial<BackupStatus>) =>
    attempt(async () => {
      if (!status) return
      const { simulated, share } = { ...status, ...to }
      await backupChoose(simulated, share)
    })

  async function bringBack() {
    const restored = await backupRestore()
    if (restored) tell(restored)
  }

  /** Sign in, then do what the rider came for. */
  const signIn = (then: () => Promise<void>) =>
    attempt(async () => {
      if (await backupSignIn()) await then()
    })
</script>

<section class="backup">
  <h1>Backup</h1>
  {#if status?.working === 'sign_in'}
    <p data-testid="signing-in">
      Sign in to Google in your browser, then come back here. Trundle is waiting.
    </p>
  {:else if status && !status.on}
    <p>
      Your rides are kept only on this computer. Trundle can keep copies in your own Google Drive,
      added by themselves after each ride.
    </p>
    <ul>
      <li>It sends your rides (not simulated ones), rides you imported, routes and settings. They include your weight, heart rate, where home is and where you rode.</li>
      <li>Rides and routes appear in every copy of Trundle signed in to the same Drive, unless you turn that off.</li>
      <li>Trundle can see only the files it made, and nothing else in your Drive.</li>
      <li>Maps are not sent, as they can be downloaded again.</li>
    </ul>
    <div class="buttons">
      <button disabled={busy} onclick={() => signIn(send)} data-testid="turn-on">
        Sign In with Google
      </button>
      <button class="ghost" disabled={busy} onclick={() => signIn(bringBack)} data-testid="sign-in-restore">
        Sign In and Restore
      </button>
    </div>
  {:else if status}
    <p data-testid="backup-last">
      {status.last_unix_ms !== null
        ? `Last backed up on ${rideDate(status.last_unix_ms)}.`
        : 'On, and not backed up yet.'}
      New rides are added by themselves, to the Trundle Backup folder in your Google Drive.
    </p>
    {#if status.covers}
      <p data-testid="backup-covers">
        {count(status.covers.rides, 'ride')}, {count(status.covers.routes, 'route')} and your settings
        are in Google Drive.
      </p>
    {/if}
    {#if status.problem && !busy}
      <p class="err" data-testid="backup-problem">{status.problem.said}</p>
    {/if}
    <div class="buttons">
      {#if status.problem?.sign_in}
        <button disabled={busy} onclick={() => signIn(send)}>Sign In Again</button>
      {:else}
        <button disabled={busy} onclick={() => attempt(send)}>Back Up Now</button>
      {/if}
      <button class="ghost" disabled={busy} onclick={() => attempt(bringBack)}>Restore</button>
      <button class="ghost" disabled={busy} onclick={() => attempt(backupOff)}>Turn Off</button>
    </div>
    <label>
      <input
        type="checkbox"
        checked={status.simulated}
        disabled={busy}
        onchange={(e) => choose({ simulated: e.currentTarget.checked })}
        data-testid="backup-simulated"
      />
      Back Up Simulated Rides Too
    </label>
    <label>
      <input
        type="checkbox"
        checked={status.share}
        disabled={busy}
        onchange={(e) => choose({ share: e.currentTarget.checked })}
        data-testid="backup-share"
      />
      Keep Rides and Routes the Same on All My Computers
    </label>
    <p class="muted small">
      Rides and routes from one computer appear on the others signed in to the same Drive,
      simulated rides only if the box for them is ticked. One you delete goes from this computer only.
    </p>
    <p class="muted small">
      Restore brings back rides and routes that are not on this computer, and routes you deleted
      here, but not simulated rides you deleted. It changes nothing that is here. Turning off leaves what is in Google Drive.
    </p>
  {/if}
  {#if status?.working && status.working !== 'sign_in'}
    <p data-testid="backup-progress">
      {status.working === 'restoring' ? 'Bringing back' : 'Checking and copying'}{status.total
        ? `: ${status.done.toLocaleString('en-GB')} of ${count(status.total, 'file')}`
        : '…'}
    </p>
    <progress max={status.total || 1} value={status.total ? status.done : undefined}></progress>
  {/if}
  {#if said}<p class="note" data-testid="backup-said">{said}</p>{/if}
  {#if rider}
    <p class="note" data-testid="backup-rider">
      Your settings are back too. Next, carry on with Your Saved Home to make its map.
    </p>
  {/if}
  {#if failed.length}
    <p class="err">Not brought back:</p>
    <ul class="err" data-testid="backup-failed">
      {#each failed as f (f)}<li>{f}</li>{/each}
    </ul>
  {/if}
  {#if err}<p class="err" data-testid="backup-error">{err}</p>{/if}
  <div class="buttons">
    {#if status?.working}
      <button class="ghost" onclick={() => backupCancel()} data-testid="backup-cancel">Cancel</button>
    {/if}
    {#if alone}
      <button class="ghost" disabled={!!asked} onclick={() => onClose(rider)}>
        {rider ? 'Continue' : 'Back'}
      </button>
    {/if}
  </div>
</section>

<style>
  .backup {
    width: min(40rem, 92vw);
    margin: 2rem auto;
    display: flex;
    flex-direction: column;
    gap: 0.9rem;
  }
  h1,
  p,
  ul {
    margin: 0;
  }
  li {
    margin-bottom: 0.3rem;
    overflow-wrap: anywhere;
  }
  .buttons {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
  }
  .note {
    background: var(--panel);
    border-left: 4px solid var(--sign-yellow);
    border-radius: 4px;
    padding: 0.6rem 0.8rem;
  }
  progress {
    width: 100%;
  }
</style>
