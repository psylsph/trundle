<script lang="ts">
  // The ride screen (build plan §9): map, the three big figures, elevation
  // ahead, junction choices, keyboard map and debug panel.
  import { onMount } from 'svelte'
  import { convertFileSrc } from '@tauri-apps/api/core'
  import { demTiles, fetchMessages, fetchStrapEvents, overlays, rideCommand, teleportAt } from './bridge'
  import DebugPanel from './DebugPanel.svelte'
  import ElevationStrip from './ElevationStrip.svelte'
  import { describeHeart, formatDistance, formatDuration } from './format'
  import JunctionPanel from './JunctionPanel.svelte'
  import { keyCmd } from './keys'
  import MapView from './MapView.svelte'
  import type { Frame, MsgLog, RideCmd, TrainerInfo } from './types'

  interface Props {
    frame: Frame | null
    info: TrainerInfo
    geojson: unknown
    onFinish: () => void
  }

  let { frame, info, geojson, onFinish }: Props = $props()

  let msgs = $state<MsgLog[]>([])
  let strapEvents = $state<[number, string][]>([])
  let debugOpen = $state(false)
  let err = $state<string | null>(null)
  let dem = $state<{ url: string; maxZoom: number } | null>(null)
  let view = $state<'2d' | '3d' | 'fp'>('3d')
  let overlaysGeo = $state<unknown>(null)

  // Terrain and 3D overlays (§8 Stage B), fetched once; without them the
  // map simply stays flat.
  onMount(() => {
    demTiles()
      .then((d) => {
        dem = { url: convertFileSrc(d.tiles_dir), maxZoom: d.max_zoom }
      })
      .catch(() => {})
    overlays()
      .then((o) => {
        overlaysGeo = o
      })
      .catch(() => {})
  })

  const report = (e: unknown) => {
    err = String(e)
  }

  function send(cmd: RideCmd) {
    rideCommand(cmd).catch(report)
  }

  function onKey(ev: KeyboardEvent) {
    const cmd = keyCmd(
      {
        code: ev.code,
        shiftKey: ev.shiftKey,
        repeat: ev.repeat,
        type: ev.type === 'keyup' ? 'keyup' : 'keydown',
        target: ev.target,
      },
      { simulated: info.simulated, junction: frame?.snap.junction ?? null },
    )
    if (cmd === 'debug') {
      debugOpen = !debugOpen
      ev.preventDefault()
    } else if (cmd) {
      ev.preventDefault()
      send(cmd)
    }
  }

  // Window blur releases every held key (§5): no stuck brake or sprint.
  function onBlur() {
    send({ kind: 'coast', held: false })
    send({ kind: 'brake', held: false })
  }

  // Debug panel message ring: poll at 2 Hz while it is open.
  $effect(() => {
    if (!debugOpen) return
    const timer = window.setInterval(() => {
      fetchMessages()
        .then((m) => {
          msgs = m
        })
        .catch(() => {})
      fetchStrapEvents()
        .then((e) => {
          strapEvents = e
        })
        .catch(() => {})
    }, 500)
    return () => window.clearInterval(timer)
  })
</script>

<svelte:window onkeydown={onKey} onkeyup={onKey} onblur={onBlur} />

<header>
  {#if frame?.simulated}<span class="badge" data-testid="test-badge">TEST MODE</span>{/if}
  <div class="big">
    <b>{frame ? Math.round(frame.tel.power_w) : 0}</b><small>W</small>
  </div>
  <div class="big">
    <b>{frame ? (frame.snap.speed * 3.6).toFixed(1) : '0.0'}</b><small>km/h</small>
  </div>
  <div class="big">
    <b>{frame ? frame.snap.gradient_ahead.toFixed(1) : '0.0'}</b><small>% gradient</small>
  </div>
  <div class="small-stats">
    <span>{frame ? formatDistance(frame.snap.distance) : '—'}</span>
    <span>{formatDuration(frame?.elapsed_s ?? 0)}</span>
    <span>{frame ? Math.round(frame.tel.cadence_rpm) : 0} rpm</span>
    {#if frame?.heart}
      <span
        class:muted={frame.heart.bpm === null}
        title={frame.heart.name ?? ''}
        data-testid="heart">♥ {describeHeart(frame.heart)}</span
      >
    {/if}
  </div>
  {#if (frame?.time_scale ?? 1) !== 1}<span>×{frame?.time_scale}</span>{/if}
  {#if frame?.debug.paused}<span class="warn">PAUSED</span>{/if}
  {#if frame?.debug.braking}<span class="warn">BRAKE</span>{/if}
  {#if !info.simulated}<span class="muted">{info.name}</span>{/if}
  <span class="spacer"></span>
  <div class="seg" role="group" aria-label="Map view">
    <button
      class:ghost={view !== '2d'}
      class:chosen={view === '2d'}
      onclick={() => (view = '2d')}
      data-testid="view-2d"
      >2D</button
    >
    <button
      class:ghost={view !== '3d'}
      class:chosen={view === '3d'}
      onclick={() => (view = '3d')}
      data-testid="view-3d"
      >3D</button
    >
    <button
      class:ghost={view !== 'fp'}
      class:chosen={view === 'fp'}
      onclick={() => (view = 'fp')}
      data-testid="view-fp"
      title="First person"
      >1st</button
    >
  </div>
  <button class="ghost" onclick={() => (debugOpen = !debugOpen)}>F1 debug</button>
  <button class="ghost" onclick={onFinish} data-testid="disconnect">Finish</button>
</header>

{#if frame?.trainer_problem || (frame && !frame.tel.connected)}
  <div class="banner" data-testid="disconnect-banner">
    {frame.trainer_problem ?? 'Trainer connection lost.'} Reconnecting by itself.
  </div>
{/if}
{#if frame?.end_of_map}
  <div class="banner" data-testid="end-of-map">
    The road ahead leaves the downloaded map.
    <button onclick={() => send({ kind: 'uturn' })}>U-turn (U)</button>
  </div>
{/if}
{#if frame?.record_problem}
  <div class="banner" data-testid="record-banner">
    This ride is not being saved: {frame.record_problem}
  </div>
{/if}
{#if err}<div class="banner" data-testid="error-banner">{err}</div>{/if}

<div class="ride">
  <MapView
    {geojson}
    follow
    position={frame?.position_wgs84 ?? null}
    bearing={frame?.bearing_deg ?? 0}
    end={frame?.end_of_map ?? null}
    {dem}
    mode={view}
    overlays={overlaysGeo}
    onPick={(lon, lat) => {
      if (debugOpen) teleportAt(lon, lat).catch(report)
    }}
  />
  <button
    class="uturn"
    onclick={() => send({ kind: 'uturn' })}
    data-testid="uturn"
    title="Turn round (U)"
    >⟲ U-turn</button
  >
  {#if frame?.snap.junction}
    <JunctionPanel
      junction={frame.snap.junction}
      onChoose={(index) => send({ kind: 'selectExit', index })}
    />
  {/if}
</div>

<ElevationStrip ahead={frame?.ahead ?? []} />

{#if debugOpen}
  <DebugPanel {frame} {msgs} {strapEvents} {send} onError={report} />
{/if}

<style>
  .big {
    display: flex;
    align-items: baseline;
    gap: 0.3rem;
    font-variant-numeric: tabular-nums;
  }
  .big b {
    font-size: clamp(2.8rem, 6vw, 5.5rem);
    line-height: 1;
    min-width: 2.2em;
    text-align: right;
  }
  .big small {
    color: #9aa4ad;
    font-size: 1rem;
  }
  .small-stats {
    display: flex;
    flex-direction: column;
    font-size: 1.3rem;
    font-variant-numeric: tabular-nums;
  }
  .badge {
    background: #e85d24;
    color: #fff;
    font-weight: 700;
    font-size: 0.75rem;
    padding: 0.15rem 0.5rem;
    border-radius: 3px;
    letter-spacing: 0.06em;
  }
  .warn {
    color: #f2b134;
    font-weight: 700;
    font-size: 1.3rem;
  }
  .banner {
    background: #7a2b1d;
    padding: 0.4rem 0.8rem;
    display: flex;
    gap: 0.8rem;
    align-items: center;
    font-size: 1.1rem;
  }
  .ride {
    position: relative;
    flex: 1;
    min-height: 0;
  }
  .uturn {
    position: absolute;
    right: 0.6rem;
    bottom: 0.6rem;
    padding: 0.5rem 0.8rem;
    font-size: 0.95rem;
    color: #e6e9ec;
    background: #2a323b;
    border: 1px solid #3a444f;
    border-radius: 0.5rem;
    cursor: pointer;
  }
  .uturn:hover {
    background: #343e49;
  }
  .seg {
    display: flex;
    gap: 0.25rem;
  }
</style>
