<script lang="ts">
  // Trundle main window: start screen, first-run setup, ride.
  import { keep } from './lib/choices'
  import {
    addRoute,
    appInfo,
    connect,
    disconnect,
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
  import DisplaySettings from './lib/DisplaySettings.svelte'
  import { describeRide, rideDate, readMaxHeart } from './lib/format'
  import Areas from './lib/Areas.svelte'
  import Downloading from './lib/Downloading.svelte'
  import Generate from './lib/Generate.svelte'
  import Ride from './lib/Ride.svelte'
  import RouteOffMap from './lib/RouteOffMap.svelte'
  import RoutePreview from './lib/RoutePreview.svelte'
  import Pins from './lib/Pins.svelte'
  import type { Pin } from './lib/pins'
  import Rides from './lib/Rides.svelte'
  import Routes from './lib/Routes.svelte'
  import Summary from './lib/Summary.svelte'
  import Setup from './lib/Setup.svelte'
  import type {
    AppInfo,
    Frame,
    HeartChoice,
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
  let showAreas = $state(false)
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
  const longer = $derived(
    pins.length && made[look]?.preview.distance_m > wish.metres * 1.15
      ? `Your places make this longer than the ${wish.metres / 1000} km you asked for.`
      : null,
  )
  let frame = $state.raw<Frame | null>(null)
  let info = $state<TrainerInfo | null>(null)
  let map = $state.raw<RideMap | null>(null)
  let seed = $state(7)
  let busy = $state(false)
  let real = $state(localStorage.getItem('trainer') === 'kickr')
  let heart = $state<HeartChoice>((localStorage.getItem('heart') as HeartChoice | null) ?? 'off')
  let maxHeart = $state<number | null>(readMaxHeart(localStorage.getItem('maxHeart')))
  let friends = $state(localStorage.getItem('friends') ?? 'none')
  let feel = $state(50)
  let err = $state<string | null>(null)
  let saved = $state<RideSummary | null>(null)
  /** That setup was saved, until something else is done. */
  let settled = $state<string | null>(null)
  /** Saved routes, newest first. */
  let routes = $state.raw<RouteCard[]>([])
  /** The route last chosen for test mode: '' for none, null if never chosen. */
  let testRoute = $state(localStorage.getItem('testRoute'))
  /** What the ride button follows. Test mode rides a saved route if there is one. */
  const practice = $derived.by(() => {
    if (real || testRoute === '') return ''
    return routes.find((r) => r.name === testRoute)?.name ?? routes[0]?.name ?? ''
  })
  const unfinished = $derived(app?.unfinished[0] ?? null)

  async function load() {
    // Home may have moved to another map.
    pins = []
    away = null
    try {
      app = await appInfo()
      feel = app.feel_pct
      // First run goes straight to setup.
      settingUp = !app.setup || !app.has_area
      opened = null
      routes = await listRoutes()
    } catch (e) {
      err = String(e)
    }
  }
  load()
  if (display.full) fillScreen(true)

  function onKey(ev: KeyboardEvent) {
    if (ev.code !== 'F11' || ev.repeat) return
    ev.preventDefault()
    fillScreen(null)
  }

  interface Ride {
    demo?: boolean
    /** An unfinished ride to carry on with. */
    resume?: string
    /** A saved route to follow. */
    route?: string
    /** Begin with the way from home to its start. */
    fromHome?: boolean
    /** A finished ride to race. */
    ghost?: string
  }

  async function ride({ demo = false, resume, route: along, fromHome, ghost }: Ride = {}) {
    busy = true
    err = null
    saved = null
    settled = null
    try {
      if (!resume) keep('trainer', real ? 'kickr' : 'sim')
      keep('heart', heart)
      // Kept once ridden, so that a route added later does not take its place.
      if (along && along === practice) keep('testRoute', along)
      const trainer = await connect(
        {
          seed: Number(seed) || 7,
          demo,
          real,
          feelPct: feel,
          heart,
          maxHeartBpm: heart === 'off' ? null : readMaxHeart(maxHeart),
          resume: resume ?? null,
          route: along,
          fromHome,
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

  async function closeRoutes() {
    showRoutes = false
    looking = false
    stopDownloads().catch(() => {})
    try {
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

<svelte:window onkeydown={onKey} />

<main>
  {#if info}
    <Ride {frame} {info} geojson={map?.roads ?? null} route={map?.route} onFinish={finish} onMapGrown={redraw} />
  {:else if settingUp}
    <Setup
      previous={app?.setup ?? null}
      draft={app?.draft ?? null}
      {opened}
      hasMap={app?.has_area ?? false}
      onDone={(said) => {
        settled = said
        load()
      }}
      onCancel={cancelSetup}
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
    />
  {:else if route?.preview}
    {#if err}<p class="err" data-testid="connect-error">{err}</p>{/if}
    <RoutePreview
      name={route.title}
      route={route.preview}
      {busy}
      onRide={(fromHome) => ride({ route: route?.name, fromHome })}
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
      note={longer}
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
      onClose={closeRoutes}
      onOpen={(r) => (route = r)}
    />
  {:else if showAreas}
    <Areas
      onClose={() => {
        showAreas = false
        // Without its map, home has to be set up again.
        load()
      }}
      onMove={(area) => {
        opened = area
        showAreas = false
        settingUp = true
      }}
    />
  {:else if showRides}
    <Rides onClose={() => (showRides = false)} onOpen={(file) => (viewing = file)} />
  {:else}
    <section class="start">
      <div class="column">
        <h1>Trundle</h1>
        <p class="lede">The roads round home, on the turbo.</p>
      {#if saved}
        <p class="note" data-testid="ride-saved">Ride saved: {describeRide(saved)}.</p>
      {/if}
      {#if settled}
        <p class="note" data-testid="settled">{settled}</p>
      {/if}
      {#if app && !(app.setup && app.has_area)}
        <!-- Why most of the buttons below cannot be pressed. -->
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
        onclick={() => ride({ route: practice || undefined })}
        disabled={busy || !app?.setup || !app.has_area}
        data-testid="ride-home"
      >
        {#if busy}
          {real ? 'Finding Trainer…' : 'Loading…'}
        {:else}
          {practice ? 'Ride the Route' : 'Ride from Home'}
        {/if}
      </button>
      {#if app?.setup && app.has_area}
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
      {/if}
      <button
        class="ghost"
        onclick={() => (showRoutes = true)}
        disabled={busy || !app?.setup || !app.has_area}
      >
        Import or Open a Route
      </button>
      <button class="ghost" onclick={() => {
        settled = null
        settingUp = true
      }} disabled={busy}>
        {!app?.setup ? 'Set Up Home' : app.has_area ? 'Change Home or Weight' : 'Make the Map Again'}
      </button>
      <button class="ghost" onclick={() => ride({ demo: true })} disabled={busy} data-testid="connect-sim">
        Try the Demo Village
      </button>
      <button class="ghost" onclick={() => (showRides = true)} disabled={busy}>
        Past Rides
      </button>
      <button class="ghost" onclick={() => (showAreas = true)} disabled={busy}>
        Saved Maps
      </button>
      {#if display.full}
        <!-- The window's own close button is out of sight. -->
        <button class="ghost" onclick={quit}>Quit Trundle</button>
      {/if}
      </div>
      <div class="column kit">
      <h2>Before You Ride</h2>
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
      {#if heart !== 'off'}
        <label class="row">
          Maximum Heart Rate
          <input
            type="number"
            min="100"
            max="230"
            placeholder="For Zones"
            bind:value={maxHeart}
            onchange={() => {
              // Anything that cannot be one is cleared, not quietly ignored.
              maxHeart = readMaxHeart(maxHeart)
              keep('maxHeart', String(maxHeart ?? ''))
            }}
            disabled={busy}
            data-testid="max-heart"
          />
        </label>
      {/if}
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
      <DisplaySettings disabled={busy} />
      <label class="row">
        Gradient Feel
        <span class="slider">
          <input type="range" min="0" max="100" step="5" bind:value={feel} disabled={busy} />
          <span class="value">{feel}%</span>
        </span>
      </label>
      <p class="muted small hint">100% is the real hill. It changes only what the trainer pushes back.</p>
      {#if !real && routes.length}
        <label class="row">
          Route
          <select
            value={practice}
            onchange={(e) => {
              testRoute = e.currentTarget.value
              keep('testRoute', testRoute)
            }}
            disabled={busy}
            data-testid="test-route"
          >
            {#each routes as { name, title } (name)}
              <option value={name}>{title}</option>
            {/each}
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
  .start {
    margin: auto;
    width: min(56rem, 100% - 3rem);
    display: grid;
    grid-template-columns: minmax(18rem, 5fr) minmax(24rem, 7fr);
    gap: 2.5rem;
    align-items: stretch;
    padding: 1.5rem 0;
  }
  .column {
    display: flex;
    flex-direction: column;
    gap: 0.7rem;
  }
  .kit {
    background: var(--panel);
    border-radius: 10px;
    padding: 1.4rem 1.5rem;
    gap: 1rem;
  }
  /* One column of names and one of equal-width controls. */
  .kit :global(.row) {
    display: grid;
    grid-template-columns: 7rem minmax(0, 1fr);
    align-items: center;
    gap: 0.8rem;
  }
  .kit :global(.row select),
  .kit :global(.row input[type='number']) {
    box-sizing: border-box;
    width: 100%;
  }
  .slider {
    display: flex;
    align-items: center;
    gap: 0.7rem;
  }
  .slider input {
    flex: 1;
    min-width: 0;
    margin: 0;
  }
  .value {
    min-width: 3rem;
    text-align: right;
    font-variant-numeric: tabular-nums;
  }
  .hint {
    margin: -0.5rem 0 0 7.8rem;
  }
  /* Narrower than the app window allows, but not than a browser tab. */
  @media (max-width: 760px) {
    .start {
      grid-template-columns: minmax(0, 1fr);
    }
  }
  h1 {
    margin: 0;
    font: 700 4rem/1 var(--figures);
  }
  h2 {
    margin: 0 0 0.4rem;
    padding-bottom: 0.7rem;
    border-bottom: 1px solid var(--edge);
    font-size: 1.35rem;
  }
  .lede {
    margin: 0 0 0.8rem;
    color: var(--muted);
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
