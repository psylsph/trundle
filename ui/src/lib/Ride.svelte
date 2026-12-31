<script lang="ts">
  // The ride screen (build plan §9): map, the three big figures, elevation
  // ahead, junction choices, keyboard map and debug panel.
  import { convertFileSrc } from '@tauri-apps/api/core'
  import {
    demTiles,
    fetchMessages,
    fetchStrapEvents,
    homeLine,
    mapOverlays,
    rideCommand,
    rideStretches, saveFeel,
    skipAhead,
    teleportAt,
  } from './bridge'
  import Company from './Company.svelte'
  import StretchCard from './StretchCard.svelte'
  import DebugPanel from './DebugPanel.svelte'
  import { display, keepDisplay } from './display.svelte'
  import { airNow } from './world/weather'
  import DisplaySettings from './DisplaySettings.svelte'
  import RideSettings from './RideSettings.svelte'
  import { gradeColour, gradeInk } from './elevation'
  import ElevationStrip from './ElevationStrip.svelte'
  import { describeHeart, formatDistance, formatDuration, ZONE_COLOURS } from './format'
  import Fps from './Fps.svelte'
  import { firstHold, nextHold } from './hold'
  import HoldCard from './HoldCard.svelte'
  import JunctionPanel from './JunctionPanel.svelte'
  import { keyCmd } from './keys'
  import MapView from './MapView.svelte'
  import { rollingAverage } from './power'
  import { heard, startSounds, type Sounds } from './sound'
  import { createTrail } from './trail'
  import type { Frame, MsgLog, RideCmd, RoutePreview, SkipTo, StretchMark, TrainerInfo } from './types'

  interface Props {
    frame: Frame | null
    info: TrainerInfo
    geojson: unknown
    onFinish: () => void
    /** The map now reaches further: fetch it again. */
    onMapGrown: () => void
    /** The GPX route being followed. */
    route?: RoutePreview | null
  }

  const OVERLAY_RETRY_MS = 60_000

  let { frame, info, geojson, onFinish, onMapGrown, route = null }: Props = $props()

  let watts = $state(0)
  let average = $derived(rollingAverage(display.powerWindow))
  $effect(() => {
    if (frame) watts = average(performance.now() / 1000, frame.tel.power_w)
  })

  // Wind, tyres and freewheel. Without them the ride is just quiet.
  let sounds = $state.raw<Sounds | null>(null)
  let wantSounds = $derived(display.sounds !== 'off')
  $effect(() => {
    if (!wantSounds) return
    const made = startSounds()
    sounds = made
    return () => {
      sounds = null
      made?.stop()
    }
  })
  $effect(() => {
    if (frame) sounds?.play(heard(frame, airNow(inWorld ? display.weather : 'clear')), display.sounds)
  })

  let msgs = $state<MsgLog[]>([])
  let strapEvents = $state<[number, string][]>([])
  let debugOpen = $state(false)
  let displayOpen = $state(false)
  let err = $state<string | null>(null)
  let dem = $state<{ url: string; maxZoom: number } | null>(null)
  /** Drawn once for each map, which can take a while on the first ride. */
  let hills = $state<'drawing' | 'ready' | 'failed'>('drawing')
  let overlaysGeo = $state.raw<{ features: unknown[] } | null>(null)
  let overlays = $state<'loading' | 'downloading' | 'ready'>('loading')
  let mapBusy = $state(false)
  let sceneryProblem = $state<string | null>(null)
  const VIEWS = ['2d', '3d', 'tp', 'fp'] as const
  let view = $state<(typeof VIEWS)[number]>('fp')
  // The way home comes before the GPX route while being taken there.
  let home = $derived(frame?.snap.home ?? null)
  let progress = $derived(home ?? frame?.snap.route ?? null)
  let wayHome = $state.raw<RoutePreview | null>(null)
  let homeVersion = $derived(frame?.home_version ?? 0)
  $effect(() => {
    if (!homeVersion) return
    homeLine()
      .then((line) => {
        wayHome = line
      })
      .catch(() => {})
  })
  // At the end of a route or the way home: stop, wind down first, or ride on.
  let rideOn = $state(false)
  let arrived = $derived(home ? home.done : !!progress?.done && !rideOn)
  let coolDown = $derived(frame?.snap.cooldown_left_s ?? null)
  let over = false
  $effect(() => {
    // Finish by itself, so that nobody has to reach for the keyboard.
    if (coolDown !== 0 || over) return
    over = true
    onFinish()
  })
  function keepRiding() {
    rideOn = true
    if (coolDown !== null) send({ kind: 'coolDown', on: false })
    if (home?.done) send({ kind: 'goHome' })
  }
  let grade = $derived(frame?.snap.gradient_ahead ?? 0)

  // The climbs and sprints to race, marked on the maps and the road.
  let stretches = $state.raw<StretchMark[]>([])
  $effect(() => {
    rideStretches()
      .then((all) => {
        stretches = all
      })
      .catch(() => {})
  })

  // Terrain and 3D overlays (§8 Stage B), fetched at the start and whenever the
  // map grows; without them it simply stays flat.
  let version = $derived(frame?.map_version ?? 0)
  $effect(() => {
    if (version) onMapGrown()
    let over = false
    demTiles()
      .then((d) => {
        if (over) return
        dem = { url: convertFileSrc(d.tiles_dir), maxZoom: d.max_zoom }
        hills = 'ready'
      })
      .catch(() => {
        // The hills of the smaller map are still there after it grows.
        if (!over && !dem) hills = 'failed'
      })
    // Show what is saved at once, then fetch the rest, however long the map
    // service is out.
    let timer: number | undefined
    async function loadOverlays(download: boolean) {
      let missing = 1
      overlays = download ? 'downloading' : 'loading'
      try {
        const o = await mapOverlays(download)
        if (over) return
        missing = o.missing
        sceneryProblem = missing > 0 ? o.problem : null
        const have = overlaysGeo?.features.length ?? 0
        const now = o.geojson.features.length
        // Part of a map that has just grown is less than what is on show.
        if (now > have || (missing === 0 && now !== have)) overlaysGeo = o.geojson
      } catch (e) {
        sceneryProblem = String(e)
      }
      if (over) return
      overlays = 'ready'
      if (missing === 0) return
      timer = window.setTimeout(() => loadOverlays(true), download ? OVERLAY_RETRY_MS : 0)
    }
    loadOverlays(false)
    return () => {
      over = true
      window.clearTimeout(timer)
    }
  })

  // A map that is still filling in looks broken unless it says so.
  let doing = $derived.by(() => {
    if (frame?.map_loading) return 'Adding More Map…'
    if (overlays === 'loading' || (mapBusy && !inWorld)) return 'Loading the Map…'
    if (view !== '2d' && hills === 'drawing') return 'Drawing the Hills, Once for Each Map…'
    if (overlays === 'downloading') return 'Adding Buildings and Woods…'
    return null
  })

  // The detailed scenery: always behind the bike, and by choice from the saddle.
  // The map's own views are the fallback.
  let worldProblem = $state<string | null>(null)
  $effect(() => {
    // Chosen afresh: worth another try.
    void [display.scenery, display.detail]
    worldProblem = null
  })
  let inWorld = $derived(
    (view === 'tp' || (view === 'fp' && display.scenery === 'detailed')) && !worldProblem,
  )
  // Three.js is big: only for those who want it.
  let World = $state.raw<typeof import('./world/World.svelte').default | null>(null)
  $effect(() => {
    if (!inWorld || World) return
    import('./world/World.svelte')
      .then((m) => {
        World = m.default
      })
      .catch((e: unknown) => {
        worldProblem = String(e)
      })
  })
  let line = $derived(home ? wayHome : route)
  let trail = $derived(inWorld && line ? createTrail(line.line, line.distance_m) : null)
  // Redrawn every 10 m, not every frame.
  let trailLeft = $derived(Math.ceil((progress?.remaining_m ?? 0) / 10) * 10)
  let trailLine = $derived(trail?.ahead(trailLeft) ?? [])

  const report = (e: unknown) => {
    err = String(e)
  }

  function send(cmd: RideCmd) {
    if (cmd.kind === 'goHome' && display.homeBy === 'quiet') cmd = { ...cmd, quiet: true }
    rideCommand(cmd)
      .then(() => {
        err = null
      })
      .catch(report)
  }

  // Not in a race: the ghost would be left behind for nothing.
  let canSkip = $derived(
    !home && !!frame?.snap.route && !frame.snap.route.done && !frame.company.some((c) => c.ghost),
  )
  let skipping = $state(false)
  /** Stretches skipped: metres left of the route at each end. */
  let skipped = $state.raw<[number, number][]>([])
  function skip(to: SkipTo) {
    skipAhead(to)
      .then((stretch) => {
        skipped = [...skipped, stretch]
        skipping = false
        err = null
      })
      .catch(report)
  }

  // Holding a power instead of the hills. The last one asked for, so that quick
  // presses add up before the ride has answered.
  let hold = $derived(frame?.hold ?? null)
  let asked = 0
  function holdPower(on: boolean) {
    asked = firstHold()
    send({ kind: 'holdPower', watts: on ? asked : null })
  }
  function stepHold(steps: number) {
    if (!hold) return
    asked = nextHold(asked || hold.target_w, steps)
    send({ kind: 'holdPower', watts: asked })
  }

  function onKey(ev: KeyboardEvent) {
    if (ev.code === 'Escape') displayOpen = false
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
    } else if (cmd === 'display') {
      displayOpen = !displayOpen
    } else if (cmd === 'hold') {
      if (coolDown === null) holdPower(!hold)
    } else if (cmd === 'harder' || cmd === 'easier') {
      ev.preventDefault()
      stepHold(cmd === 'harder' ? 1 : -1)
    } else if (cmd === 'skip') {
      if (canSkip) skip({ kind: 'junction' })
    } else if (cmd) {
      ev.preventDefault()
      if (cmd.kind === 'camera') view = VIEWS[(VIEWS.indexOf(view) + 1) % VIEWS.length]
      else send(cmd)
    }
  }

  /** How long the pointer stays after it was last moved. */
  const POINTER_MS = 3000

  // Window blur releases every held key (§5): no stuck brake or sprint.
  function onBlur() {
    send({ kind: 'coast', held: false })
    send({ kind: 'brake', held: false })
  }

  // Full screen: the pointer goes once it has been still a while.
  $effect(() => {
    if (!display.full) return
    const page = document.documentElement.classList
    let [timer, x, y] = [0, NaN, NaN]
    const wake = (ev?: PointerEvent) => {
      // Something moving under a still pointer is reported as a move too.
      if (ev?.type === 'pointermove' && ev.screenX === x && ev.screenY === y) return
      if (ev) [x, y] = [ev.screenX, ev.screenY]
      page.remove('no-pointer')
      window.clearTimeout(timer)
      timer = window.setTimeout(() => page.add('no-pointer'), POINTER_MS)
    }
    wake()
    window.addEventListener('pointermove', wake)
    window.addEventListener('pointerdown', wake)
    return () => {
      window.removeEventListener('pointermove', wake)
      window.removeEventListener('pointerdown', wake)
      window.clearTimeout(timer)
      page.remove('no-pointer')
    }
  })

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
  <div class="big">
    <b>{Math.round(watts)}</b><small>Watts{display.powerWindow ? `, ${display.powerWindow} s` : ''}</small>
  </div>
  <div class="big">
    <b>{frame ? (frame.snap.speed * 3.6).toFixed(1) : '0.0'}</b><small>km/h</small>
  </div>
  <div class="big grade" style:background={gradeColour(grade)} style:color={gradeInk(grade)}>
    <b>{grade.toFixed(1)}</b><small>% Gradient</small>
  </div>
  <div class="big">
    <b data-testid="cadence">{frame ? Math.round(frame.tel.cadence_rpm) : 0}</b><small>rpm</small>
  </div>
  {#if frame?.heart}
    <!-- The zone's colour fills the cell, as the climb's does. -->
    <div
      class={['big', frame.heart_zone && 'zone']}
      style:background={frame.heart_zone ? ZONE_COLOURS[frame.heart_zone - 1] : null}
      title={frame.heart.bpm === null ? describeHeart(frame.heart) : (frame.heart.name ?? '')}
      data-testid="heart"
    >
      <b>{frame.heart.bpm ?? '—'}</b><small
        >{frame.heart.bpm === null
          ? frame.heart.connected
            ? 'No Pulse Yet'
            : 'Finding Heart'
          : `bpm${frame.heart_zone ? `, Zone ${frame.heart_zone}` : ''}`}</small
      >
    </div>
  {/if}
  <dl class="stats">
    <div>
      <dt>Distance</dt>
      <dd>{frame ? formatDistance(frame.snap.distance) : '—'}</dd>
    </div>
    <div>
      <dt>Time</dt>
      <dd>{formatDuration(frame?.elapsed_s ?? 0)}</dd>
    </div>
    {#if progress}
      <div data-testid="route-status">
        <dt>{home ? 'To Home' : progress.done || progress.on_route ? 'Route Left' : 'Off Route'}</dt>
        <dd>{progress.done ? 'Done' : formatDistance(progress.remaining_m)}</dd>
      </div>
    {/if}
  </dl>
  <!-- One under the other, so that braking for a bend never wraps the header. -->
  <div class="state">
    {#if frame?.simulated}<span class="badge" data-testid="test-badge">Test Mode</span>{/if}
    {#if (frame?.time_scale ?? 1) !== 1}<span>×{frame?.time_scale}</span>{/if}
    {#if frame?.debug.paused}<span class="warn">Paused</span>{/if}
    {#if frame?.debug.braking}<span class="warn">Braking</span>{/if}
  </div>
  <span class="spacer"></span>
  <div class="tools">
    <div class="seg" role="group" aria-label="Map View">
      <button
        class={view === '2d' ? 'chosen' : 'ghost'}
        onclick={() => (view = '2d')}
        data-testid="view-2d"
        >2D</button
      >
      <button
        class={view === '3d' ? 'chosen' : 'ghost'}
        onclick={() => (view = '3d')}
        data-testid="view-3d"
        >3D</button
      >
      <button
        class={view === 'tp' ? 'chosen' : 'ghost'}
        onclick={() => (view = 'tp')}
        data-testid="view-tp"
        title="Third Person: Behind Your Bike"
        >3rd</button
      >
      <button
        class={view === 'fp' ? 'chosen' : 'ghost'}
        onclick={() => (view = 'fp')}
        data-testid="view-fp"
        title="First Person"
        >1st</button
      >
    </div>
    {#if !info.simulated}<span class="muted small trainer">{info.name}</span>{/if}
    <button
      class={displayOpen ? 'chosen' : 'ghost'}
      onclick={() => (displayOpen = !displayOpen)}
      data-testid="display"
      title="Settings (D)">Settings</button
    >
    <button class="ghost" onclick={onFinish} data-testid="disconnect">Finish</button>
  </div>
</header>

{#if frame?.trainer_problem || (frame && !frame.tel.connected)}
  <div class="banner" data-testid="disconnect-banner">
    {frame.trainer_problem ?? 'Trainer connection lost.'} Reconnecting by itself.
  </div>
{/if}
{#if frame?.end_of_map}
  <div class="banner" data-testid="end-of-map">
    {frame.map_loading
      ? 'The map of the road ahead is still being made.'
      : 'The road ahead leaves your map.'}
    <button onclick={() => send({ kind: 'uturn' })}>U-Turn (U)</button>
  </div>
{/if}
{#if coolDown !== null}
  <div class="banner good" data-testid="cooldown-banner">
    Cooling down, {formatDuration(Math.ceil(coolDown))} left. The hills fade out, then the ride finishes
    by itself.
    <button onclick={onFinish}>Finish Now</button>
    <button class="ghost" onclick={keepRiding}>Keep Riding</button>
  </div>
{:else if arrived}
  <div class="banner good" data-testid="end-banner">
    {home ? 'You are home.' : 'That is the end of the route.'}
    <button onclick={onFinish}>Finish the Ride</button>
    <button class="ghost" onclick={() => send({ kind: 'coolDown', on: true })}>
      Cool Down for 5 Minutes
    </button>
    <button class="ghost" onclick={keepRiding}>Keep Riding</button>
  </div>
{/if}
{#if frame?.record_problem}
  <div class="banner" data-testid="record-banner">
    This ride is not being saved: {frame.record_problem}
  </div>
{/if}
{#if view !== '2d' && hills === 'failed'}
  <div class="banner quiet" data-testid="hills-banner">
    The hills could not be drawn, so the ground is flat. Your gradients are not affected.
  </div>
{/if}
{#if sceneryProblem}
  <div class="banner quiet" data-testid="scenery-banner">
    Some buildings and woods are missing: {sceneryProblem}. Trying again by itself.
  </div>
{/if}
{#if worldProblem}
  <div class="banner quiet" data-testid="world-banner">
    The detailed scenery stopped, so this is the simple view: {worldProblem}
  </div>
{/if}
{#if err}<div class="banner" data-testid="error-banner">{err}</div>{/if}

<div class="ride">
  {#if inWorld}
    {#if World}
      <!-- Smoothed edges can only be had from the start, so High starts again. -->
      {#key `${display.detail === 'high'} ${display.season}`}
      <World
        {frame}
        {geojson}
        overlays={overlaysGeo}
        trail={trailLine}
        left={progress?.remaining_m ?? 0}
        route={line}
        chase={view === 'tp'}
        {stretches}
        onProblem={(problem) => (worldProblem = problem)} debug={debugOpen} />
      {/key}
    {/if}
  {:else}
    <MapView
      {geojson}
      follow
      position={frame?.position_wgs84 ?? null}
      bearing={frame?.bearing_deg ?? 0}
      end={frame?.end_of_map ?? null}
      {dem}
      mode={view === 'tp' ? '3d' : view}
      overlays={overlaysGeo}
      route={home ? wayHome : route}
      remaining={progress?.remaining_m ?? 0}
      skipped={home ? [] : skipped}
      company={frame?.company ?? []}
      {stretches}
      onBusy={(busy) => (mapBusy = busy)}
      onPick={(lon, lat) => {
        if (skipping && canSkip) skip({ lon, lat })
        else if (debugOpen) teleportAt(lon, lat).catch(report)
      }}
    />
  {/if}
  {#if doing}<p class="doing" role="status" data-testid="doing"><i></i>{doing}</p>{/if}
  <Fps lower={!inWorld} />
  {#if frame?.company.length}
    <!-- The card tells of the rider's own best. -->
    <Company
      company={frame.stretch?.phase === 'on' ? frame.company.filter((c) => c.name !== 'Your Best') : frame.company}
      shelter={frame.snap.shelter}
    />
  {/if}
  {#if frame?.stretch}<StretchCard view={frame.stretch} />{/if}
  {#if hold}<HoldCard view={hold} onStep={stepHold} onStop={() => holdPower(false)} />{/if}
  {#if displayOpen}
    <!-- Focus left in a menu would swallow the ride keys. -->
    <div
      class="display"
      role="group"
      aria-label="Settings"
      onchange={() => (document.activeElement as HTMLElement | null)?.blur()}
      data-testid="display-settings"
    >
      <RideSettings
        bind:feel={display.feel}
        bind:homeBy={display.homeBy}
        onChange={() => {
          keepDisplay()
          saveFeel(display.feel).catch(report)
        }}
      />
      <DisplaySettings detailed={view === 'tp'} />
    </div>
  {/if}
  <div class="ways">
    {#if canSkip && skipping}
      <div class="skip" data-testid="skip-choices">
        <button onclick={() => skip({ kind: 'junction' })}>Next Junction</button>
        <button onclick={() => skip({ kind: 'metres', m: 1000 })}>1 km</button>
        <button onclick={() => skip({ kind: 'metres', m: 5000 })}>5 km</button>
        {#if !inWorld && view !== 'fp'}<p>Or click the route on the map.</p>{/if}
      </div>
    {/if}
    {#if canSkip}
      <button
        onclick={() => (skipping = !skipping)}
        data-testid="skip"
        title="Skip Ahead Along the Route (N for the Next Junction)"
        >{skipping ? '✕ Stay Here' : '⇥ Skip Ahead'}</button
      >
    {/if}
    {#if !hold && coolDown === null}
      <button
        onclick={() => holdPower(true)}
        data-testid="hold"
        title="Hold a Steady Power Instead of the Hills (E)">⚡ Hold Power <small class="beta">Beta</small></button
      >
    {/if}
    {#if !home?.done}
      <button
        onclick={() => send({ kind: 'goHome' })}
        data-testid="go-home"
        title={home ? 'Choose Your Own Way Again (H)' : `Follow ${display.homeBy === 'quiet' ? 'Quiet Roads' : 'the Shortest Way'} Home (H)`}
        >{home ? '✕ Stop Going Home' : '⌂ Take Me Home'}</button
      >
    {/if}
    <button onclick={() => send({ kind: 'uturn' })} data-testid="uturn" title="Turn Round (U)"
      >⟲ U-Turn</button
    >
  </div>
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
  :global(html.no-pointer, html.no-pointer *) {
    cursor: none !important;
  }
  /* Shown only once it has lasted a moment: tiles come and go all the time. */
  .doing {
    position: absolute;
    top: 0.8rem;
    left: 50%;
    z-index: 2;
    display: flex;
    align-items: center;
    gap: 0.6rem;
    margin: 0;
    padding: 0.5rem 1rem;
    border-radius: 999px;
    background: var(--panel);
    font-weight: 600;
    white-space: nowrap;
    pointer-events: none;
    transform: translateX(-50%);
    animation: appear 0.2s 0.6s both;
  }
  .doing i {
    width: 1.1rem;
    height: 1.1rem;
    border: 3px solid var(--muted);
    border-top-color: var(--sign-yellow);
    border-radius: 50%;
    animation: turn 0.9s linear infinite;
  }
  @keyframes appear {
    from {
      opacity: 0;
    }
  }
  @keyframes turn {
    to {
      transform: rotate(1turn);
    }
  }
  .big {
    display: flex;
    flex-direction: column;
    align-items: center;
    min-width: 8.5rem;
    padding: 0 0.6rem 0.35rem;
    border-radius: 8px;
    background: var(--panel);
    font-family: var(--figures);
    font-variant-numeric: tabular-nums;
  }
  .big b {
    font-size: 4.4rem;
    font-weight: 700;
    line-height: 1;
  }
  .big small {
    font: 600 1rem/1 var(--font);
    color: var(--muted);
  }
  /* The climb colour fills the cell, so a hill shows without reading. */
  .grade small,
  .zone small {
    color: inherit;
  }
  .stats {
    display: grid;
    grid-template-columns: auto auto;
    gap: 0.2rem 1.4rem;
    margin: 0 0 0 0.4rem;
    font-variant-numeric: tabular-nums;
  }
  dt {
    color: var(--muted);
    font-size: 0.85rem;
    line-height: 1.1;
  }
  dd {
    margin: 0;
    font: 600 1.7rem/1.1 var(--figures);
    white-space: nowrap;
  }
  .zone {
    color: var(--ink);
  }
  .badge {
    background: var(--sign-yellow);
    color: var(--ink);
    font-weight: 600;
    font-size: 0.8rem;
    padding: 0.15rem 0.5rem;
    border-radius: 4px;
  }
  .state {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 0.2rem;
  }
  .warn {
    line-height: 1.1;
    color: var(--sign-yellow);
    font-weight: 600;
    font-size: 1.5rem;
  }
  .banner {
    background: #b3261e;
    padding: 0.5rem 0.9rem;
    display: flex;
    gap: 0.8rem;
    align-items: center;
    font-size: 1.2rem;
  }
  .banner.quiet {
    background: #2a4d63;
    color: #fff;
    font-size: 0.9rem;
  }
  .ride {
    position: relative;
    flex: 1;
    min-height: 12rem;
  }
  .banner.good {
    background: var(--sign-green);
  }
  .banner.good button {
    border-color: #fff;
  }
  .display {
    position: absolute;
    z-index: 5;
    top: 0.6rem;
    right: 0.6rem;
    width: 25rem;
    max-width: calc(100% - 1.2rem);
    max-height: calc(100% - 1.2rem);
    overflow-y: auto;
    box-sizing: border-box;
    display: flex;
    flex-direction: column;
    gap: 0.6rem;
    padding: 0.9rem 1rem;
    border-radius: 10px;
    border: 1px solid var(--edge);
    background: var(--panel);
  }
  .display :global(.row) {
    display: grid;
    grid-template-columns: 8rem minmax(0, 1fr);
    align-items: center;
    gap: 0.6rem;
  }
  .ways {
    position: absolute;
    right: 0.6rem;
    bottom: 0.6rem;
    display: flex;
    flex-direction: column;
    align-items: stretch;
    gap: 0.5rem;
  }
  .ride .ways button {
    padding: 0.6rem 1rem;
    font-size: 1.1rem;
    color: var(--ink);
    background: #fff;
    border-color: var(--ink);
  }
  .beta {
    padding: 0.05rem 0.35rem;
    border-radius: 4px;
    background: var(--sign-yellow);
    font-size: 0.8rem;
  }
  .skip {
    display: flex;
    flex-direction: column;
    gap: 0.5rem;
    padding: 0.5rem;
    border-radius: 8px;
    background: rgb(20 35 43 / 0.9);
  }
  .skip p {
    margin: 0;
    max-width: 11rem;
    color: #fff;
  }
  header {
    padding-block: 0.4rem;
  }
  .tools {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: flex-end;
    gap: 0.4rem 0.6rem;
  }
  .seg {
    display: flex;
    gap: 0.25rem;
  }
  @media (max-width: 1400px) {
    header {
      column-gap: 0.55rem;
    }
    .big {
      min-width: 0;
      width: 6.2rem;
      padding-inline: 0.2rem;
    }
    .big b {
      font-size: 3.6rem;
    }
    .stats {
      margin: 0;
      column-gap: 0.9rem;
    }
    dd {
      font-size: 1.45rem;
    }
    .trainer {
      display: none;
    }
    .big small {
      font-size: 0.9rem;
    }
    /* In two rows, which leaves the figures room on one line. */
    .tools {
      width: 19.5rem;
    }
    .warn {
      font-size: 1.1rem;
    }
  }
  @media (max-width: 950px) {
    .big {
      width: 5.6rem;
    }
  }
  @media (max-height: 700px) {
    .ways {
      gap: 0.25rem;
    }
    .ride .ways button {
      padding: 0.2rem 0.7rem;
      font-size: 0.95rem;
    }
  }
</style>
