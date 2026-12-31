<script lang="ts">
  // The detailed view (PLAN §9 Stage C), from the saddle or behind the bike:
  // follows the ride through scenery built from the map as it goes.
  import { keep } from '../choices'
  import { onMount, untrack } from 'svelte'
  import { sceneHills, sceneOpen, sceneSquare, sceneWay } from '../bridge'
  import { glide, SWING, type LonLat, type View } from '../camera'
  import MiniMap from '../MiniMap.svelte'
  import { display } from '../display.svelte'
  import type { Frame, StretchMark } from '../types'
  import { chaseOf, eyeOf, fromChase, fromView, keepLeft, nextLevel, ownEyes, toView } from './eye'
  import { hourAt, type Hour } from './hour'
  import { Line } from './line'
  import { dayOf, SEASONS } from './season'
  import { Traffic } from './traffic'
  import type { Weather } from './weather'
  import { LEVELS, World, type Level } from './world'

  interface Props {
    frame: Frame | null
    geojson: unknown
    /** Buildings and woods; more may arrive during the ride. */
    overlays: { features: unknown[] } | null
    /** The planned route still ahead. */
    trail: LonLat[]
    /** Metres of it left, and what changes when it does. */
    left: number
    route: unknown
    /** Third person: from behind the bike, with the rider on it. */
    chase?: boolean
    /** Climbs and sprints to race. */
    stretches?: StretchMark[]
    /** Show how fast it draws. */
    debug: boolean
    /** It cannot be shown after all. */
    onProblem: (problem: string) => void
  }

  let {
    frame,
    geojson,
    overlays,
    trail,
    left,
    route,
    chase = false,
    stretches = [],
    debug,
    onProblem,
  }: Props = $props()

  let host: HTMLDivElement
  let world = $state.raw<World | null>(null)
  let ready = $state(false)
  let speed = $state('')

  function levelNow(): Level {
    if (display.detail !== 'auto') return display.detail
    const saved = localStorage.getItem('sceneryLevel') ?? ''
    return saved in LEVELS ? (saved as Level) : 'medium'
  }
  let level = levelNow()

  function setLevel(to: Level) {
    if (!world || to === level) return
    level = to
    world.setLevel(to)
    world.resize(host.clientWidth, host.clientHeight)
  }
  $effect(() => {
    // Changed during the ride.
    setLevel(levelNow())
  })

  function hourNow(): Hour {
    if (display.time !== 'now') return display.time
    const [lon, lat] = frame?.position_wgs84 ?? [-1.5, 52]
    return hourAt(new Date(), lat, lon)
  }
  let hour: Hour | null = null
  let sky: Weather | null = null
  $effect(() => {
    const [w, chosen, weather] = [world, display.time, display.weather]
    if (!w) return
    const set = () => {
      const now = untrack(hourNow)
      if (now === hour && weather === sky) return
      ;[hour, sky] = [now, weather]
      w.setHour(now, weather)
    }
    set()
    // The sun goes on moving outside, and changeable weather changing.
    const again = chosen === 'now' ? setInterval(set, 60_000) : 0
    const drift = weather === 'changeable' ? setInterval(() => w.drift(), 500) : 0
    return () => {
      clearInterval(again)
      clearInterval(drift)
    }
  })

  onMount(() => {
    // For the whole ride: another season is another world (`Ride.svelte`).
    const day = display.season === 'now' ? dayOf(new Date()) : SEASONS[display.season]
    let made: World
    try {
      const supply = { square: sceneSquare, hills: sceneHills }
      made = new World(host, supply, onProblem, level, hourNow(), day, display.weather)
    } catch (e) {
      onProblem(String(e))
      return
    }
    const fit = new ResizeObserver(() => made.resize(host.clientWidth, host.clientHeight))
    fit.observe(host)
    world = made

    let last = performance.now()
    let shown: View | null = null
    let behind: View | null = null
    const line = new Line()
    const traffic = new Traffic()
    let out: number | null = null
    let drawn = 0
    let since = last
    let running = requestAnimationFrame(function tick(now: number) {
      running = requestAnimationFrame(tick)
      const dt = Math.min(0.1, (now - last) / 1000)
      last = now
      if (!frame) return
      if (!frame.debug.paused) line.move(frame, dt * frame.time_scale)
      shown = glide(shown, toView(eyeOf(frame, line)), dt, SWING.street)
      behind = glide(behind, toView(chaseOf(frame, line)), dt, SWING.street)
      out = keepLeft(out, frame.snap.surface, dt)
      try {
        const { road, debug: ride, time_scale } = frame
        if (road.length && !ride.paused) traffic.move(frame, dt * time_scale, made.homes(road[0][0], road[0][1]))
        // Out of the way of whoever is on the road.
        const at = out + traffic.aside(0)
        const eyes = fromView(shown, at)
        const others = [...line.company(frame, traffic.aside), ...traffic.cyclists()]
        const horses = () => traffic.horses(made.spotOf)
        const wave = traffic.wave
        const me = line.rider(frame, at)
        if (chase) made.draw(fromChase(behind, at), dt, left, [...others, { ...me, wave }], eyes, horses)
        else made.draw(eyes, dt, left, [...others, { ...me, ...ownEyes(eyes), wave }], eyes, horses)
      } catch (e) {
        cancelAnimationFrame(running)
        onProblem(String(e))
        return
      }
      ready = made.ready
      drawn++
      if (now - since < 4000) return
      const fps = (1000 * drawn) / (now - since)
      host.dataset.stats = JSON.stringify({ fps: Math.round(fps * 10) / 10, ...made.stats() })
      speed = `${Math.round(fps)} frames a second, ${level} detail`
      // Loading is slower than riding, and a hidden window hardly draws.
      const tuning = display.detail === 'auto' && made.ready && !document.hidden
      const lower = tuning ? nextLevel(level, fps) : level
      if (lower !== level) {
        keep('sceneryLevel', lower)
        setLevel(lower)
      }
      drawn = 0
      since = now
    })
    return () => {
      cancelAnimationFrame(running)
      fit.disconnect()
      made.dispose()
    }
  })

  $effect(() => world?.setMarks(stretches))

  // The route on the road, and again when it or the map changes.
  $effect(() => {
    const w = world
    void [route, geojson]
    if (!w) return
    let over = false
    sceneWay()
      .then((way) => {
        if (!over) w.follow(way)
      })
      .catch(() => {})
    return () => {
      over = true
    }
  })

  // Open the map, and again whenever there is more of it or more on it.
  let opened: unknown = null
  $effect(() => {
    const [w, map] = [world, geojson]
    void overlays
    if (!w) return
    sceneOpen()
      .then(() => {
        const first = opened === null
        w.refresh(!first && opened !== map)
        opened = map
      })
      .catch((e: unknown) => untrack(() => onProblem(String(e))))
  })
</script>

<div class="world" bind:this={host} role="img" aria-label="The Road Ahead" data-testid="world">
  {#if !ready}<p>Building the scenery…</p>{/if}
  {#if debug && speed}<output>{speed}</output>{/if}
  {#if frame}
    <div class="mini">
      <MiniMap {geojson} position={frame.position_wgs84} bearing={frame.bearing_deg} {trail} {stretches} />
    </div>
  {/if}
</div>

<style>
  .world {
    position: absolute;
    inset: 0;
    overflow: hidden;
    background: #a9c4dc;
  }
  .world :global(canvas) {
    display: block;
  }
  output {
    position: absolute;
    left: 50%;
    top: 8px;
    transform: translateX(-50%);
    padding: 4px 10px;
    border-radius: 6px;
    background: #15222bcc;
    color: #fff;
  }
  p {
    position: absolute;
    inset: 40% 0 auto;
    margin: 0;
    text-align: center;
    font-weight: 600;
    color: #15222b;
  }
</style>
