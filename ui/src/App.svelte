<script lang="ts">
  // Trundle main window: start screen, first-run setup, ride.
  import { keep } from './lib/choices'
  import {
    addRoute,
    appInfo,
    backupStatus,
    connect,
    disconnect,
    leftOff,
    listRoutes,
    fetchRouteMap,
    openRoute,
    makeRoutes,
    quit,
    stopDownloads,
    rideMap,
    saveUnfinished,
  } from './lib/bridge'
  import { FRIENDS, pacesOf } from './lib/company'
  import { display, fillScreen } from './lib/display.svelte'
  import { describeLeftOff, describeRide, formatDistance, rideDate, readFtp, readMaxHeart } from './lib/format'
  import Areas from './lib/Areas.svelte'
  import Backup from './lib/Backup.svelte'
  import Fitness from './lib/Fitness.svelte'
  import Downloading from './lib/Downloading.svelte'
  import Generate from './lib/Generate.svelte'
  import Menu, { type Place } from './lib/Menu.svelte'
  import Ride from './lib/Ride.svelte'
  import RouteOffMap from './lib/RouteOffMap.svelte'
  import RoutePreview from './lib/RoutePreview.svelte'
  import Pins from './lib/Pins.svelte'
  import type { Pin } from './lib/pins'
  import { readFavourites } from './lib/favourites'
  import { backdrop, picture } from './lib/backdrop'
  import Rides from './lib/Rides.svelte'
  import Routes from './lib/Routes.svelte'
  import Summary from './lib/Summary.svelte'
  import Setup from './lib/Setup.svelte'
  import type {
    AppInfo,
    BackupStatus,
    Frame,
    HeartChoice,
    LeftOff,
    MadeRoute,
    OpenArea,
    OpenRoute,
    Progress,
    RideMap,
    RideSummary,
    RouteCard,
    RouteWish,
    TrainerInfo,
  } from './lib/types'

  let app = $state<AppInfo | null>(null)
  let settingUp = $state(false)
  let showRides = $state(false)
  let showFitness = $state(false)
  let showAreas = $state(false)
  let showBackup = $state(false)
  let backup = $state.raw<BackupStatus | null>(null)
  /** A kept area being moved to. */
  let opened = $state.raw<OpenArea | null>(null)
  /** The ride whose summary is open. */
  let viewing = $state<string | null>(null)
  let showRoutes = $state(false)
  /** Looking out for routes downloaded in the browser. */
  let looking = $state(false)
  /** The route open for a look before riding. */
  let route = $state.raw<OpenRoute | null>(null)
  let wish = $state.raw<RouteWish>({
    metres: 20_000,
    terrain: 'rolling',
    shape: 'loop',
    offRoad: false,
    quiet: false,
    fill: false,
    ...JSON.parse(localStorage.getItem('wish') ?? '{}'),
    seed: Date.now() % 1_000_000,
  })
  /** Routes just made up, and the one being looked at. */
  let made = $state.raw<MadeRoute[]>([])
  let look = $state(0)
  /** Places a made-up route must pass, until Trundle is closed. */
  let pins = $state.raw<Pin[]>([])
  let showPins = $state(false)
  /** Where made-up routes start, when not at home. */
  let away = $state<string | null>(null)
  let progress = $state<Progress | null>(null)
  /** Said when the places alone take it well past the distance asked for. */
  const long = $derived(
    pins.length && made[look]?.preview.distance_m > wish.metres * 1.15
      ? `Your places make this longer than the ${wish.metres / 1000} km you asked for.`
      : null,
  )
  /** How much of a route that fills in the map is new. */
  const fresh = $derived.by(() => {
    const m = made[look]?.new_m
    if (m == null) return null
    if (m < 500) return 'You have ridden nearly all of this before. Ask for a longer route to find new roads.'
    return `${formatDistance(m)} of it is on roads you have not ridden yet.`
  })
  const begins = $derived.by(() => {
    const m = made[look]?.from_home_m
    return m ? `It starts ${formatDistance(m)} from ${away ?? 'home'}.` : null
  })
  const notes = $derived([fresh, begins, long].filter(Boolean).join(' ') || null)
  let frame = $state.raw<Frame | null>(null)
  let info = $state<TrainerInfo | null>(null)
  let map = $state.raw<RideMap | null>(null)
  let seed = $state(7)
  let busy = $state(false)
  let real = $state(localStorage.getItem('trainer') === 'kickr')
  let heart = $state<HeartChoice>((localStorage.getItem('heart') as HeartChoice | null) ?? 'off')
  let friends = $state(localStorage.getItem('friends') ?? 'none')
  let err = $state<string | null>(null)
  let saved = $state<RideSummary | null>(null)
  /** That setup was saved, until something else is done. */
  let settled = $state<string | null>(null)
  /** Saved routes, newest first. */
  let routes = $state.raw<RouteCard[]>([])
  /** Names of the starred ones, which come first in the Route menu. */
  let favourites = $state.raw(readFavourites())
  const starred = $derived(routes.filter((r) => favourites.includes(r.name)))
  const others = $derived(routes.filter((r) => !favourites.includes(r.name)))
  /** The route last chosen, on either trainer: '' for none, null if never chosen. */
  let chosen = $state(localStorage.getItem('testRoute'))
  /** What the ride button follows. Until one is chosen, test mode takes the newest route. */
  const following = $derived.by(() => {
    if (chosen === '') return ''
    return routes.find((r) => r.name === chosen)?.name ?? (real ? '' : (routes[0]?.name ?? ''))
  })
  const unfinished = $derived(app?.unfinished[0] ?? null)
  /** The route that could be ridden next: the one being looked at, else the one chosen. */
  const next = $derived(route ? (route.map ? '' : route.name) : following)
  /** Where the last ride of it stopped, and the trainer and route that is for. */
  let stopped = $state.raw<LeftOff | null>(null)
  $effect(() => {
    stopped = null
    if (!next || info || !app?.has_area) return
    let current = true
    leftOff(next, !real).then(
      (l) => {
        if (current) stopped = l
      },
      // It is only an offer.
      () => {},
    )
    return () => (current = false)
  })

  /** Which of the menu's screens is showing, or the one that what is showing came from. */
  const place = $derived<Place>(
    showBackup
      ? 'backup'
      : settingUp
        ? 'setup'
        : showRoutes
          ? 'routes'
          : showAreas
            ? 'areas'
            : showRides
              ? 'rides'
              : showFitness
                ? 'fitness'
                : 'ride',
  )
  /** Not over a ride or a closer look at something, nor before there is a home to come back to. */
  const menu = $derived(
    !info &&
      (showBackup || settingUp
        ? !!app?.setup
        : !viewing && !route && !made.length && !showPins),
  )
  /** What the screen showing is doing, if leaving would spoil it. */
  let working = $state<unknown>(null)
  $effect(() => {
    void place
    working = null
  })
  const places = $derived<{ to: Place; label: string; disabled?: boolean }[]>([
    { to: 'ride', label: 'Ride' },
    { to: 'routes', label: 'Routes', disabled: !app?.setup || !app.has_area },
    { to: 'rides', label: 'Past Rides' },
    { to: 'fitness', label: 'Fitness' },
    { to: 'areas', label: 'Saved Maps' },
    {
      to: 'setup',
      label: !app?.setup ? 'Set Up Home' : app.has_area ? 'Rider and Home' : 'Make the Map Again',
    },
    ...(backup?.available ? [{ to: 'backup' as const, label: 'Backup' }] : []),
  ])

  async function load() {
    // Home may have moved to another map.
    pins = []
    away = null
    try {
      app = await appInfo()
      display.feel = app.feel_pct
      // First run goes straight to setup.
      settingUp = !app.setup || !app.has_area
      opened = null
      routes = await listRoutes()
    } catch (e) {
      err = String(e)
    }
  }
  load()

  // It backs up by itself, so the start screen looks now and then how that went.
  const idle = $derived(!info && !showBackup)
  $effect(() => {
    if (!idle) return
    const look = () =>
      backupStatus().then(
        async (s) => {
          const came = s.arrived !== (backup?.arrived ?? 0)
          backup = s
          // What came from another computer: routes join the menu.
          if (came) routes = await listRoutes()
        },
        () => {},
      )
    look()
    const timer = setInterval(look, 10_000)
    return () => clearInterval(timer)
  })

  if (display.full) fillScreen(true)

  function onKey(ev: KeyboardEvent) {
    if (ev.code !== 'F11' || ev.repeat) return
    ev.preventDefault()
    fillScreen(null)
  }

  interface Ride {
    /** An unfinished ride to carry on with. */
    resume?: string
    /** A saved route to follow. */
    route?: string
    /** Begin with the way from home to its start. */
    fromHome?: boolean
    /** Begin this far along it, metres. */
    startM?: number
    /** A finished ride to race. */
    ghost?: string
  }

  async function ride({ resume, route: along, fromHome, startM, ghost }: Ride = {}) {
    busy = true
    err = null
    saved = null
    settled = null
    try {
      if (!resume) keep('trainer', real ? 'kickr' : 'sim')
      keep('heart', heart)
      // Kept once ridden, so that a route added later does not take its place.
      if (along && along === following) keep('testRoute', along)
      const trainer = await connect(
        {
          seed: Number(seed) || 7,
          real,
          feelPct: display.feel,
          heart,
          maxHeartBpm: heart === 'off' ? null : readMaxHeart(localStorage.getItem('maxHeart')),
          ftpW: readFtp(localStorage.getItem('ftp')),
          resume: resume ?? null,
          route: along,
          fromHome,
          startM,
          ghost,
          friends: pacesOf(friends),
        },
        (f) => {
          frame = f
        },
      )
      map = await rideMap()
      info = trainer
      route = null
      made = []
      viewing = null
      showRides = false
      showRoutes = false
    } catch (e) {
      err = String(e)
      // Offer the map it needs rather than only say so.
      if (along && err.includes('off your map')) {
        try {
          route = await openRoute(along)
          err = null
        } catch {
          // What went wrong first is still on show.
        }
      }
    } finally {
      busy = false
    }
  }

  /** Make up some routes; each time different ones. */
  async function generate() {
    busy = true
    err = null
    saved = null
    settled = null
    try {
      wish = { ...wish, seed: wish.seed + 1 }
      keep('wish', JSON.stringify(wish))
      made = await makeRoutes(
        wish,
        pins.map((p) => p.at),
        away !== null,
      )
      look = 0
    } catch (e) {
      err = String(e)
    } finally {
      busy = false
    }
  }

  function another() {
    if (look + 1 < made.length) look += 1
    else generate()
  }

  /** Keep the made-up route on show, then ride it if asked. */
  async function keepMade(riding: boolean) {
    busy = true
    err = null
    try {
      let kept = await addRoute(`${made[look].name}.gpx`, made[look].gpx)
      // Away from home it needs a map of its own, mostly downloaded already.
      if (kept.map) kept = await fetchRouteMap(kept, (p) => (progress = p))
      const { name } = kept
      if (riding) {
        await ride({ route: name })
      } else {
        made = []
        showRoutes = true
      }
    } catch (e) {
      err = String(e)
    } finally {
      busy = false
      progress = null
    }
  }

  async function redraw() {
    try {
      map = await rideMap()
    } catch {
      // The ride has just ended.
    }
  }

  /** Back to the start screen, keeping a place chosen but not yet confirmed. */
  async function cancelSetup() {
    settingUp = false
    opened = null
    try {
      app = await appInfo()
    } catch (e) {
      err = String(e)
    }
  }

  /** From one main screen to another, by the menu. */
  async function go(to: Place) {
    if (to === place) return
    const from = place
    err = null
    settled = null
    opened = null
    settingUp = to === 'setup'
    showRoutes = to === 'routes'
    showRides = to === 'rides'
    showFitness = to === 'fitness'
    showAreas = to === 'areas'
    showBackup = to === 'backup'
    if (from === 'routes') {
      looking = false
      stopDownloads().catch(() => {})
    }
    if (from === 'areas') {
      await load()
      // Without its map, home has to be set up again before a ride.
      settingUp = to === 'setup' || (to === 'ride' && settingUp)
      return
    }
    try {
      app = await appInfo()
      routes = await listRoutes()
    } catch (e) {
      err = String(e)
    }
  }

  async function finish() {
    try {
      saved = await disconnect()
      viewing = saved?.file ?? null
      app = await appInfo()
      routes = await listRoutes()
    } catch (e) {
      err = String(e)
    }
    frame = null
    info = null
    map = null
  }

  async function keepRide(file: string) {
    busy = true
    err = null
    try {
      saved = await saveUnfinished(file)
      app = await appInfo()
    } catch (e) {
      err = String(e)
    } finally {
      busy = false
    }
  }
</script>

{#snippet choices(some: RouteCard[])}
  {#each some as { name, title } (name)}
    <option value={name}>{title}</option>
  {/each}
{/snippet}

<svelte:window onkeydown={onKey} />

<main>
  {#if menu}
    <Menu
      at={place}
      {places}
      disabled={busy || !!working}
      onGo={go}
      onQuit={display.full ? quit : undefined}
    />
  {/if}
  {#if info}
    <Ride {frame} {info} geojson={map?.roads ?? null} route={map?.route} onFinish={finish} onMapGrown={redraw} />
  {:else if showBackup}
    <Backup
      bind:busy={working}
      alone={!menu}
      onClose={(rider) => {
        showBackup = false
        // Settings are read as the screens start, so start them again.
        if (rider) location.reload()
        else load()
      }}
    />
  {:else if settingUp}
    <Setup
      bind:busy={working}
      previous={app?.setup ?? null}
      draft={app?.draft ?? null}
      {opened}
      hasMap={app?.has_area ?? false}
      onDone={(said) => {
        settled = said
        load()
      }}
      onCancel={cancelSetup}
      onRestore={backup?.available ? () => (showBackup = true) : undefined}
    />
  {:else if viewing}
    {#if err}<p class="err" data-testid="connect-error">{err}</p>{/if}
    <Summary
      file={viewing}
      starting={busy}
      onRace={(ghost) => ride({ ghost })}
      onClose={() => {
        viewing = null
        err = null
      }}
    />
  {:else if route?.map}
    <RouteOffMap
      {route}
      onFetched={(r) => (route = r)}
      onAsItIs={() => (route = route && { ...route, map: null })}
      onCancel={() => (route = null)}
      onSaved={() => {
        route = null
        showRoutes = true
      }}
    />
  {:else if route?.preview}
    {#if err}<p class="err" data-testid="connect-error">{err}</p>{/if}
    <RoutePreview
      name={route.title}
      route={route.preview}
      {busy}
      onRide={(fromHome) => ride({ route: route?.name, fromHome })}
      {stopped}
      onCarryOn={() => ride({ route: route?.name, startM: stopped?.gone_m })}
      onCancel={() => {
        route = null
        err = null
      }}
    />
  {:else if made.length}
    {#if err}<p class="err" data-testid="connect-error">{err}</p>{/if}
    {#if progress}<Downloading {progress} />{/if}
    <RoutePreview
      name={made[look].name}
      route={made[look].preview}
      note={notes}
      {busy}
      onRide={() => keepMade(true)}
      onSave={() => keepMade(false)}
      onAnother={another}
      onCancel={() => {
        made = []
        err = null
      }}
    />
  {:else if showPins}
    <Pins bind:pins bind:away home={app?.setup?.home ?? null} {wish} onDone={() => (showPins = false)} />
  {:else if showRoutes}
    <Routes
      home={app?.setup?.home ?? null}
      bind:looking
      bind:favourites
      bind:busy={working}
      onOpen={(r) => (route = r)}
    />
  {:else if showAreas}
    <Areas
      bind:busy={working}
      onMove={(area) => {
        opened = area
        showAreas = false
        settingUp = true
      }}
    />
  {:else if showRides}
    <Rides arrived={backup?.arrived ?? 0} onOpen={(file) => (viewing = file)} />
  {:else if showFitness}
    <Fitness arrived={backup?.arrived ?? 0} />
  {:else}
    <section
      class="start"
      style:background-image="linear-gradient(#14232bd9, #14232b00 32%), url({picture(backdrop(display.season, display.weather, new Date()))})"
    >
      <header>
        <div>
          <h1>Trundle</h1>
          <p class="lede">The roads round home, on the turbo.</p>
        </div>
      </header>
      <div class="panels">
      <div class="panel kit">
      {#if saved}
        <p class="note" data-testid="ride-saved">Ride saved: {describeRide(saved)}.</p>
      {/if}
      {#if settled}
        <p class="note" data-testid="settled">{settled}</p>
      {/if}
      {#if backup?.urgent && backup.problem}
        <div class="note" data-testid="backup-trouble">
          <p>Your rides are not being backed up. {backup.problem.said}</p>
          <button class="ghost" onclick={() => go('backup')} disabled={busy}>Open Backup</button>
        </div>
      {/if}
      {#if app && !(app.setup && app.has_area)}
        <!-- Why the ride button cannot be pressed. -->
        <p class="note" data-testid="no-area">
          {app.setup
            ? 'The map round your home has been deleted. Make it again to ride or open a route.'
            : 'Set up home to ride or open a route.'}
        </p>
      {/if}
      {#if unfinished}
        <div class="note" data-testid="unfinished">
          <p>
            Your ride on {rideDate(unfinished.started_unix_ms)} was cut short: {describeRide(unfinished)}{unfinished.route
              ? `, following ${unfinished.route}`
              : ''}.
          </p>
          <button class="ghost" onclick={() => ride({ resume: unfinished.file })} disabled={busy}>
            Carry On ({unfinished.simulated ? 'Simulated Bike' : 'KICKR'})
          </button>
          <button class="ghost" onclick={() => keepRide(unfinished.file)} disabled={busy}>
            Save It as It Is
          </button>
        </div>
      {/if}
      <button
        class="go"
        onclick={() => ride({ route: following || undefined })}
        disabled={busy || !app?.setup || !app.has_area}
        data-testid="ride-home"
      >
        {#if busy}
          {real ? 'Finding Trainer…' : 'Loading…'}
        {:else}
          Ride Now
        {/if}
      </button>
      {#if stopped}
        <div class="left-off" data-testid="left-off">
          <p class="small">{describeLeftOff(stopped)}</p>
          <button
            class="ghost"
            onclick={() => ride({ route: following, startM: stopped?.gone_m })}
            disabled={busy}
          >
            Carry On from {formatDistance(stopped.gone_m)}
          </button>
        </div>
      {/if}
      <label class="row">
        Trainer
        <select
          value={real ? 'kickr' : 'sim'}
          onchange={(e) => (real = e.currentTarget.value === 'kickr')}
          disabled={busy}
          data-testid="trainer"
        >
          <option value="sim">Simulated Bike (Test Mode)</option>
          <option value="kickr">KICKR CORE (Bluetooth)</option>
        </select>
      </label>
      <label class="row">
        Heart Rate
        <select bind:value={heart} disabled={busy} data-testid="heart-choice">
          <option value="off">None</option>
          <option value="strap">Bluetooth Strap or Watch</option>
          {#if !real || heart === 'sim'}
            <option value="sim">Simulated (Test Mode)</option>
          {/if}
        </select>
      </label>
      <label class="row">
        Ride With
        <select
          bind:value={friends}
          onchange={() => keep('friends', friends)}
          disabled={busy}
          data-testid="friends"
        >
          {#each FRIENDS as f (f.value)}
            <option value={f.value}>{f.label}</option>
          {/each}
        </select>
      </label>
      {#if routes.length}
        <label class="row">
          Route
          <select
            value={following}
            onchange={(e) => {
              chosen = e.currentTarget.value
              keep('testRoute', chosen)
            }}
            disabled={busy}
            data-testid="route-choice"
          >
            {#if starred.length}
              <optgroup label="Favourites">{@render choices(starred)}</optgroup>
              {#if others.length}
                <optgroup label="Other Routes">{@render choices(others)}</optgroup>
              {/if}
            {:else}
              {@render choices(routes)}
            {/if}
            <option value="">None, Start from Home</option>
          </select>
        </label>
      {/if}
      {#if !real}
        <label class="row small muted">
          Simulator Seed
          <input type="number" bind:value={seed} data-testid="seed" />
        </label>
      {/if}
      {#if err}<p class="err" data-testid="connect-error">{err}</p>{/if}
      </div>
      {#if app?.setup && app.has_area}
      <div class="panel">
        <h2>Somewhere New</h2>
        <Generate
          bind:wish
          {busy}
          places={pins.length}
          from={away}
          onPlaces={() => {
            err = null
            showPins = true
          }}
          onGenerate={generate}
        />
      <button
        class="ghost"
        onclick={() => go('routes')}
        disabled={busy || !app?.setup || !app.has_area}
      >
        Import or Open a Route
      </button>
      </div>
      {/if}
      </div>
    </section>
  {/if}
</main>

<style>
  main {
    font-family: var(--font);
    font-size: 1.05rem;
    color: var(--text);
    background: var(--ink);
    height: 100vh;
    display: flex;
    flex-direction: column;
    overflow: auto;
  }
  /* The road ahead: a panel either side of it, and the riders between. */
  .start {
    box-sizing: border-box;
    flex: 1 0 auto;
    display: flex;
    flex-direction: column;
    justify-content: space-between;
    gap: 1.5rem;
    padding: 1.8rem 2.5rem 2.5rem;
    background-position: 100% 100%;
    background-size: cover;
  }
  .start header {
    padding: 0;
    background: none;
  }
  .panels {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 24.5rem));
    justify-content: space-between;
    align-items: end;
    gap: 1rem;
  }
  .left-off {
    display: flex;
    flex-direction: column;
    gap: 0.5rem;
  }
  .left-off p {
    margin: 0;
  }
  .panel {
    display: flex;
    flex-direction: column;
    gap: 0.7rem;
    padding: 1.2rem;
    border-radius: 12px;
    background: var(--panel);
  }
  /* One column of names and one of equal-width controls. */
  .kit :global(.row) {
    display: grid;
    grid-template-columns: 6.6rem minmax(0, 1fr);
    align-items: center;
    gap: 0.8rem;
  }
  .kit :global(.row select),
  .kit :global(.row input[type='number']) {
    box-sizing: border-box;
    width: 100%;
  }
  @media (max-width: 1000px) {
    .start {
      padding: 1rem;
    }
  }
  /* Narrower than the app window allows, but not than a browser tab. */
  @media (max-width: 760px) {
    .panels {
      grid-template-columns: minmax(0, 1fr);
    }
  }
  h1 {
    margin: 0;
    font: 700 4rem/1 var(--figures);
  }
  h2 {
    margin: 0;
    font-size: 1.35rem;
  }
  .lede {
    margin: 0.3rem 0 0;
    font-size: 1.2rem;
  }
  /* The ride button is a green direction sign. */
  main :global(button.go) {
    font: 700 2.2rem/1 var(--figures);
    padding: 1.3rem;
    background: var(--sign-green);
    border: 3px solid #fff;
    border-radius: 12px;
    box-shadow: 0 0 0 3px var(--sign-green);
    margin: 3px;
  }
  /* Controls shared by every screen. */
  main :global(input),
  main :global(select) {
    font: inherit;
    background: var(--ink);
    color: var(--text);
    border: 1px solid var(--edge);
    border-radius: 6px;
    padding: 0.45rem 0.6rem;
    accent-color: var(--sign-yellow);
  }
  /* Drawn here: WebKitGTK's own menu list pads the text until it is cut off. */
  main :global(select) {
    appearance: none;
    font-size: 0.95rem;
    line-height: 1.3;
    text-overflow: ellipsis;
    padding-right: 1.8rem;
    background: var(--ink)
      url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='12' height='8'%3E%3Cpath d='M1 1l5 5 5-5' fill='none' stroke='%23a9bcc5' stroke-width='2'/%3E%3C/svg%3E")
      no-repeat right 0.6rem center;
    cursor: pointer;
  }
  main :global(input[type='range']) {
    padding: 0;
    border: none;
  }
  main :global(input[type='number']) {
    width: 6rem;
  }
  main :global(button) {
    font: 600 1rem/1.2 var(--font);
    background: var(--sign-green);
    color: #fff;
    border: 2px solid transparent;
    border-radius: 6px;
    padding: 0.55rem 0.9rem;
    cursor: pointer;
  }
  main :global(button:hover:not(:disabled)) {
    filter: brightness(1.15);
  }
  main :global(:focus-visible) {
    outline: 3px solid var(--sign-yellow);
    outline-offset: 2px;
  }
  main :global(button:disabled) {
    opacity: 0.55;
    cursor: default;
  }
  .note {
    background: var(--panel);
    border-left: 4px solid var(--sign-yellow);
    border-radius: 4px;
    padding: 0.6rem 0.8rem;
    margin: 0;
  }
  .note p {
    margin: 0 0 0.5rem;
  }
  .note button {
    margin: 0 0.3rem 0.4rem 0;
  }
  main :global(button.ghost) {
    background: var(--panel);
    border-color: var(--edge);
  }
  main :global(button.chosen) {
    background: var(--sign-yellow);
    border-color: var(--sign-yellow);
    color: var(--ink);
  }
  main :global(header) {
    display: flex;
    align-items: center;
    gap: 0.8rem;
    padding: 0.6rem 0.9rem;
    background: var(--ink);
    flex-wrap: wrap;
  }
  main :global(.spacer) {
    flex: 1;
  }
  main :global(.muted) {
    color: var(--muted);
  }
  main :global(.small) {
    font-size: 0.9rem;
    margin-block: 0;
  }
  main :global(.err) {
    color: #ff9d86;
  }
</style>
