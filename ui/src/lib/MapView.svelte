<script lang="ts">
  // Offline MapLibre view: the graph as GeoJSON lines, no basemap tiles and no
  // glyphs (build plan §4.4: no live map service, ever).
  import { keep } from './choices'
  import { onDestroy, onMount } from 'svelte'
  import {
    clampTilt,
    firstPersonCamera,
    followCentre,
    glide,
    SWING,
    TILT,
    type View,
  } from './camera'
  import { createScenery, type SourceFeature } from './scenery'
  import { groundTiles, serveGround } from './ground'
  import { riddenLayers, roadLayers, stretchLayer } from './mapLayers'
  import MiniMap from './MiniMap.svelte'
  import { createTrail, TRAIL } from './trail'
  import { jersey, place, riderFromAbove, riderFromBehind, sizeFromSaddle } from './company'
  import { STRETCH } from './stretches'
  import type { Companion, RoadsRidden, StretchMark } from './types'
  import { riddenLines } from './ridden'
  import { landmarkData, landmarkLayers, NAME_SCALE, namePicture, type Landmark } from './landmarks'
  import { Map as MLMap, Marker, setWorkerUrl, type GeoJSONSource } from 'maplibre-gl'
  import 'maplibre-gl/dist/maplibre-gl.css'
  // MapLibre 6 parses GeoJSON in a worker it cannot locate once bundled;
  // without this the map stays blank.
  import workerUrl from 'maplibre-gl/dist/maplibre-gl-worker.mjs?worker&url'

  setWorkerUrl(workerUrl)
  serveGround()

  const UPRIGHT = ['hedge', 'tree']

  type Roads = Parameters<GeoJSONSource['setData']>[0]

  interface Props {
    /** WGS84 FeatureCollection of the road graph. */
    geojson: unknown | null
    /** Rider or chosen point, [lon, lat]. */
    position?: [number, number] | null
    /** Compass bearing the marker points, degrees. */
    bearing?: number
    /** Keep the camera on the marker (riding). */
    follow?: boolean
    /** One part of a page that scrolls: the wheel is the page's, and buttons zoom. */
    inPage?: boolean
    /** Where to start looking when not following, [lon, lat]. */
    centre?: [number, number] | null
    /** Where the road ahead leaves the map, [lon, lat]. */
    end?: [number, number] | null
    /** Terrain tiles for the pitched map (§8 Stage B); null keeps it flat. */
    dem?: { url: string; maxZoom: number } | null
    /** Camera: flat, tilted 3D, or street-level first person. */
    mode?: '2d' | '3d' | 'fp'
    /** Buildings and woodland GeoJSON (§8 Stage B). */
    overlays?: unknown | null
    /** A planned route, [lon, lat], and its length in metres. */
    route?: { line: [number, number][]; distance_m: number } | null
    /** Metres of the route still to ride. */
    remaining?: number
    /** Stretches of the route skipped: metres left of it at each end. */
    skipped?: [number, number][]
    /** The other riders. */
    company?: Companion[]
    /** Climbs and sprints to race. */
    stretches?: StretchMark[]
    /** Roads ridden already; the map opens on those. */
    ridden?: Pick<RoadsRidden, 'on' | 'off'> | null
    /** Places picked, numbered in this order, `[lon, lat]`. */
    pins?: [number, number][]
    /** Named on the map, and clicked for themselves; null for a map without names. */
    landmarks?: Landmark[] | null
    onLandmark?: (landmark: Landmark) => void
    onMovePin?: (index: number, lon: number, lat: number) => void
    onPick?: (lon: number, lat: number) => void
    /** Whether something it was given is still not all on show. */
    onBusy?: (busy: boolean) => void
  }

  let {
    geojson,
    position = null,
    bearing = 0,
    follow = false,
    inPage = false,
    centre = null,
    end = null,
    dem = null,
    mode = '2d',
    overlays = null,
    route = null,
    remaining = 0,
    skipped = [],
    company = [],
    stretches = [],
    ridden = null,
    pins = [],
    landmarks = null,
    onLandmark,
    onMovePin,
    onPick,
    onBusy,
  }: Props = $props()

  let node = $state<HTMLDivElement | null>(null)
  let map = $state.raw<MLMap | null>(null)
  let ready = $state(false)
  let rider: Marker | null = null
  let endMarker: Marker | null = null
  // The camera as drawn; `eye` mirrors its place for the minimap.
  let shown: View | null = null
  let shownMode = ''
  let zoomWanted = 16
  let eye = $state.raw<{ position: [number, number]; bearing: number } | null>(null)
  let tilt = $state(clampTilt(Number(localStorage.getItem('tilt') ?? TILT.initial)))
  // Where the trees and hedges were last built round.
  let planted: [number, number] | null = null
  let filteredFor: boolean | null = null
  /** How much taller the ground is drawn at street level. */
  const STREET_STRETCH = 1.2
  // Indexing a whole area takes a moment, so only when the data changes.
  let scenery = $derived.by(() => {
    planted = null
    // Only a ride is drawn with trees, and indexing holds everything up.
    if (!geojson || !follow) return null
    const features = (g: unknown) => (g as { features: SourceFeature[] }).features
    return createScenery(features(geojson), overlays ? features(overlays) : [])
  })

  let trail = $derived(route ? createTrail(route.line, route.distance_m) : null)
  // Redrawn every 10 m, not every frame.
  let left = $derived(Math.ceil(remaining / 10) * 10)
  let trailLine = $derived(trail?.ahead(left) ?? [])

  function tiltBy(delta: number) {
    tilt = clampTilt(tilt + delta)
    keep('tilt', String(tilt))
  }

  function element(className: string, html: string): HTMLDivElement {
    const el = document.createElement('div')
    el.className = className
    el.innerHTML = html
    return el
  }

  // The other riders as drawn, eased like the camera so they do not jitter.
  const others: Record<string, { marker: Marker; street: boolean; shown: View | null }> = {}

  function drawCompany(m: MLMap, dt: number, me: View) {
    const street = mode === 'fp'
    for (const [name, o] of Object.entries(others)) {
      if (o.street === street && company.some((c) => c.name === name)) continue
      o.marker.remove()
      delete others[name]
    }
    company.forEach((c, i) => {
      const o = (others[c.name] ??= {
        marker: new Marker({
          element: element(
            'other',
            street ? riderFromBehind(jersey(c)) : riderFromAbove(jersey(c)),
          ),
          anchor: street ? 'bottom' : 'center',
          rotationAlignment: street ? 'viewport' : 'map',
          opacity: c.ghost ? '0.55' : '1',
        }),
        street,
        shown: null,
      })
      const [lon, lat] = place(c, i)
      const to = { lon, lat, bearing: c.bearing_deg, pitch: 0, zoom: 0, ground: 0 }
      const s = (o.shown = glide(o.shown, to, dt, street ? SWING.street : SWING.map))
      if (street) {
        const eye: [number, number] = [me.lon, me.lat]
        const high = m.getContainer().clientHeight
        // A ghost has no side of the road: any nearer and it fills the view.
        const near = c.ghost ? 8 : 2.5
        const tall = sizeFromSaddle(eye, me.bearing, [s.lon, s.lat], high, near)
        const el = o.marker.getElement()
        el.style.height = `${tall}px`
        el.style.width = `${(tall * 60) / 105}px`
        if (!tall) {
          o.marker.remove()
          return
        }
      } else {
        o.marker.setRotation(s.bearing)
      }
      o.marker.setLngLat([s.lon, s.lat]).addTo(m)
    })
  }

  function riderMarker(): Marker {
    const arrow =
      '<svg viewBox="-20 -20 40 40" width="44" height="44"><circle r="17" fill="#c4127e" fill-opacity="0.22"/><path d="M0 -15 L11 12 L0 6 L-11 12 Z" fill="#c4127e" stroke="#fff" stroke-width="2.5" stroke-linejoin="round"/></svg>'
    return new Marker({ element: element('rider', arrow), rotationAlignment: 'map' })
  }

  onMount(() => {
    if (!node) return
    const m = new MLMap({
      container: node,
      style: {
        version: 8,
        // A warm afternoon sun from the south-west, fixed to the map so the
        // shading turns with the road.
        light: { anchor: 'map', position: [1.3, 225, 40], color: '#fff0d0', intensity: 0.45 },
        sources: {},
        layers: [{ id: 'bg', type: 'background', paint: { 'background-color': '#e6ebd2' } }],
        sky: {
          'sky-color': '#1f6fd0',
          'horizon-color': '#a9d8fb',
          'fog-color': '#b9d3e6',
          'sky-horizon-blend': 0.85,
          // Haze only in the far distance, or the whole view turns milky.
          'horizon-fog-blend': 0.2,
          'fog-ground-blend': 0.85,
        },
      },
      center: [-2.6, 52.4],
      zoom: 9,
      maxPitch: 85,
      // Off by default; without it thin edges crawl as the camera moves.
      canvasContextAttributes: { antialias: true },
      attributionControl: false,
    })
    m.on('load', () => {
      ready = true
    })
    m.on('click', (e) => {
      const layers = ['landmark-dots', 'landmark-names'].filter((id) => m.getLayer(id))
      const near = layers.length ? m.queryRenderedFeatures(e.point, { layers }) : []
      const landmark = landmarks?.[Number(near[0]?.properties.i ?? -1)]
      if (landmark && onLandmark) onLandmark(landmark)
      else onPick?.(e.lngLat.lng, e.lngLat.lat)
    })
    map = m

    // One camera owner while following: every frame eases toward the ride.
    let last = performance.now()
    let frame = requestAnimationFrame(function tick(now: number) {
      frame = requestAnimationFrame(tick)
      const dt = Math.min(0.1, (now - last) / 1000)
      last = now
      if (ready) drive(m, dt)
    })
    return () => cancelAnimationFrame(frame)
  })

  // Asked now and then: the map has no event for it that comes while riding.
  onMount(() => {
    const sources = ['graph', 'overlays', 'bridges', 'dem', 'shade']
    const timer = window.setInterval(() => {
      const loading = (id: string) => !!map?.getSource(id) && !map.isSourceLoaded(id)
      onBusy?.(!ready || sources.some(loading))
    }, 250)
    return () => window.clearInterval(timer)
  })

  onDestroy(() => {
    map?.remove()
  })

  function drive(m: MLMap, dt: number) {
    if (!follow || !position) return
    if (mode !== shownMode) {
      shownMode = mode
      shown = null
      zoomWanted = 16
    }
    const next = glide(
      shown,
      {
        lon: position[0],
        lat: position[1],
        bearing,
        pitch: mode === '3d' ? tilt : 0,
        zoom: zoomWanted,
        ground: m.queryTerrainElevation(position) ?? 0,
      },
      dt,
      mode === 'fp' ? SWING.street : SWING.map,
    )
    drawCompany(m, dt, next)
    if (next === shown) return
    shown = next
    const at: [number, number] = [next.lon, next.lat]
    const height = m.getContainer().clientHeight
    if (mode === 'fp') {
      // The camera is the rider: no marker in your own face.
      rider?.remove()
      m.jumpTo(firstPersonCamera(at, next.bearing, height, next.ground))
      eye = { position: at, bearing: next.bearing }
      return
    }
    rider ??= riderMarker()
    rider.setLngLat(at).setRotation(next.bearing).addTo(m)
    m.jumpTo({
      center: followCentre(at, next.bearing, height, next.pitch, next.zoom),
      zoom: next.zoom,
      pitch: next.pitch,
      bearing: next.bearing,
      elevation: next.ground,
    })
  }

  $effect(() => {
    if (!ready || !map || !geojson) return
    const existing = map.getSource('graph') as GeoJSONSource | undefined
    if (existing) {
      existing.setData(geojson as Roads)
      return
    }
    map.addSource('graph', { type: 'geojson', data: geojson as Roads })
    // Footways and cycles read as thin tracks, unsurfaced ways as dashed earth;
    // the rest of the network is coloured by class (build-plan §4.4: offline GeoJSON only).
    for (const layer of roadLayers()) map.addLayer(layer as Parameters<typeof map.addLayer>[0])
    if (centre) {
      map.jumpTo({ center: centre, zoom: 15 })
    } else if (!follow) {
      const g = geojson as { features: { geometry: { coordinates: [number, number][] } }[] }
      const pts = ridden?.on.length ? ridden.on.flat() : g.features.flatMap((f) => f.geometry.coordinates)
      if (pts.length > 0) {
        // A loop, not Math.min(...): a real area has too many points to spread.
        let [w, s, e, n] = [180, 90, -180, -90]
        for (const [lon, lat] of pts) {
          w = Math.min(w, lon)
          e = Math.max(e, lon)
          s = Math.min(s, lat)
          n = Math.max(n, lat)
        }
        map.fitBounds(
          [
            [w, s],
            [e, n],
          ],
          { padding: 48, duration: 0 },
        )
      }
    }
  })

  // Railway bridges over the roads. Their shape is exact: simplified, the walls
  // would stand at the wrong height.
  $effect(() => {
    if (!ready || !map || !overlays) return
    const all = overlays as { features: SourceFeature[] }
    const data = {
      type: 'FeatureCollection',
      features: all.features.filter((f) => f.properties.kind === 'bridge'),
    } as unknown as Roads
    const existing = map.getSource('bridges') as GeoJSONSource | undefined
    if (existing) {
      existing.setData(data)
      return
    }
    map.addSource('bridges', { type: 'geojson', data, tolerance: 0 })
    map.addLayer({
      id: 'bridges',
      type: 'fill-extrusion',
      source: 'bridges',
      paint: { 'fill-extrusion-color': ['get', 'color'] },
    })
  })

  // They meet the banks, so they stretch as the ground does.
  $effect(() => {
    if (!ready || !map || !overlays) return
    const stretch = mode === 'fp' ? STREET_STRETCH : 1
    map.setPaintProperty('bridges', 'fill-extrusion-base', ['*', ['get', 'base'], stretch])
    map.setPaintProperty('bridges', 'fill-extrusion-height', ['*', ['get', 'height'], stretch])
  })

  // Landuse and water sit under the roads; buildings extrude above them.
  // Declared after the roads so `roads-paths` exists to sit below.
  $effect(() => {
    if (!ready || !map || !overlays) return
    const existing = map.getSource('overlays') as GeoJSONSource | undefined
    if (existing) existing.setData(overlays as Roads)
    else map.addSource('overlays', { type: 'geojson', data: overlays as Roads })
    const below = map.getLayer('roads-paths') ? 'roads-paths' : undefined
    const names = map.getLayer('road-names') ? 'road-names' : undefined
    // In drawing order: landuse first, so parks and water show over towns.
    const fills: [string, string][] = [
      ['urban', '#dcd5c8'],
      ['farm', '#ebdf9e'],
      ['green', '#b5da7e'],
      ['wood', '#80b862'],
      ['water', '#62aee6'],
    ]
    for (const [kind, color] of fills) {
      if (map.getLayer(kind)) continue
      map.addLayer(
        {
          id: kind,
          type: 'fill',
          source: 'overlays',
          filter: ['==', ['get', 'kind'], kind],
          paint: { 'fill-color': color },
        },
        below,
      )
    }
    if (!map.getLayer('buildings')) {
      map.addLayer({
        id: 'buildings',
        type: 'fill-extrusion',
        source: 'overlays',
        filter: ['==', ['get', 'kind'], 'building'],
        paint: {
          'fill-extrusion-base': 0,
          'fill-extrusion-height': ['get', 'height_m'],
          'fill-extrusion-color': '#c99b78',
        },
      }, names)
    }
  })

  $effect(() => {
    if (!ready || !map || !dem) return
    // The map has grown: its terrain is a new set of tiles. The terrain and
    // hill shading effect below puts back what is taken away here.
    if (map.getSource('dem')) {
      map.setTerrain(null)
      if (map.getLayer('hill')) map.removeLayer('hill')
      map.removeSource('dem').removeSource('shade')
    }
    // Two sources over the same tiles: sharing one between terrain and hill
    // shading degrades both.
    for (const id of ['dem', 'shade']) {
      map.addSource(id, {
        type: 'raster-dem',
        tiles: [groundTiles(dem.url)],
        encoding: 'terrarium',
        tileSize: 256,
        maxzoom: dem.maxZoom,
      })
    }
  })

  // At street level bare paper reads as snow, so the ground turns to grass.
  $effect(() => {
    if (!ready || !map) return
    map.setPaintProperty('bg', 'background-color', mode === 'fp' ? '#abca77' : '#e6ebd2')
  })

  // 3D gets the terrain plus hillshade so the relief reads; 2D stays flat.
  $effect(() => {
    if (!ready || !map) return
    // `dem` is read so that terrain arriving after the map loads still shows:
    // the source alone is not reactive.
    const on = mode !== '2d' && !!dem && !!map.getSource('dem')
    // At true scale even a steep hill looks mild from the saddle, so the
    // picture stretches heights there by a fifth (by half was too much on a
    // real ride). Gradients and resistance stay real.
    if (on) map.setTerrain({ source: 'dem', exaggeration: mode === 'fp' ? STREET_STRETCH : 1 })
    else map.setTerrain(null)
    if (on && !map.getLayer('hill')) {
      // Above the roads, so a slope shades the tarmac as well as the fields.
      const before = map.getLayer('buildings') ? 'buildings' : undefined
      map.addLayer(
        {
          id: 'hill',
          type: 'hillshade',
          source: 'shade',
          paint: {
            'hillshade-exaggeration': 0.55,
            'hillshade-illumination-direction': 225,
            'hillshade-illumination-anchor': 'map',
            'hillshade-shadow-color': '#1f2a1c',
            'hillshade-highlight-color': '#fff3cf',
          },
        },
        before,
      )
    } else if (!on && map.getLayer('hill')) {
      map.removeLayer('hill')
    }
  })

  // Not following: a marker where the rider is choosing to start.
  $effect(() => {
    if (!map || !position || follow) return
    rider ??= riderMarker()
    rider.setLngLat(position).setRotation(bearing).addTo(map)
  })

  // The planned route still ahead: a line on the roads from above, a painted
  // ribbon at street level.
  $effect(() => {
    if (!ready || !map || !trail || !map.getLayer('roads')) return
    const street = mode === 'fp'
    const line = {
      type: 'Feature',
      properties: {},
      geometry: { type: 'LineString', coordinates: trailLine },
    }
    const shapes = street ? trail.ribbon(left, 300) : trailLine.length > 1 ? [line] : []
    const data = { type: 'FeatureCollection', features: shapes } as Roads
    const source = map.getSource('trail') as GeoJSONSource | undefined
    if (source) source.setData(data)
    else map.addSource('trail', { type: 'geojson', data })
    if (!map.getLayer('trail')) {
      // Over the road, under the hill shading and everything that stands up.
      const above = ['hill', 'shadows', 'buildings', 'scenery']
      const before = map.getLayersOrder().find((id) => above.includes(id))
      map.addLayer(
        {
          id: 'trail',
          type: 'line',
          source: 'trail',
          filter: ['==', ['geometry-type'], 'LineString'],
          layout: { 'line-cap': 'round', 'line-join': 'round' },
          paint: {
            'line-color': TRAIL,
            'line-width': ['interpolate', ['linear'], ['zoom'], 11, 2.5, 14, 3.5, 17, 6, 20, 14],
          },
        },
        before,
      )
      map.addLayer(
        {
          id: 'trail-surface',
          type: 'fill',
          source: 'trail',
          filter: ['==', ['geometry-type'], 'Polygon'],
          paint: { 'fill-color': TRAIL, 'fill-antialias': false },
        },
        before,
      )
    }
  })

  $effect(() => {
    if (!ready || !map || !ridden || !map.getLayer('roads') || map.getSource('ridden')) return
    map.addSource('ridden', { type: 'geojson', data: riddenLines(ridden) as Roads })
    const before = map.getLayersOrder().find((id) => ['buildings', 'landmark-dots'].includes(id))
    for (const layer of riddenLayers()) map.addLayer(layer as Parameters<typeof map.addLayer>[0], before)
  })

  // Climbs and sprints to race: a band of colour, wider than the route on top of
  // it, with a name where each starts.
  $effect(() => {
    if (!ready || !map || !map.getLayer('roads')) return
    const data = {
      type: 'FeatureCollection',
      features: stretches.map(({ kind, line }) => ({
        type: 'Feature',
        properties: { kind },
        geometry: { type: 'LineString', coordinates: line },
      })),
    } as Roads
    const source = map.getSource('stretches') as GeoJSONSource | undefined
    if (source) source.setData(data)
    else if (stretches.length) {
      map.addSource('stretches', { type: 'geojson', data })
      const above = ['trail', 'trail-surface', 'hill', 'shadows', 'buildings', 'scenery']
      const before = map.getLayersOrder().find((id) => above.includes(id))
      map.addLayer(stretchLayer() as Parameters<typeof map.addLayer>[0], before)
    }
  })
  $effect(() => {
    if (!ready || !map || mode === 'fp') return
    const m = map
    const flags = stretches.map(({ name, kind, line }) => {
      const el = element('stretch-flag', '')
      el.textContent = name
      el.style.background = STRETCH[kind]
      return new Marker({ element: el, anchor: 'bottom-left' }).setLngLat(line[0]).addTo(m)
    })
    return () => flags.forEach((f) => f.remove())
  })

  // What was skipped of it, in grey; not worth painting at street level.
  $effect(() => {
    if (!ready || !map || !trail || !map.getLayer('trail')) return
    const lines = mode === 'fp' ? [] : skipped.map(([from, to]) => trail.ahead(from, from - to))
    const data = {
      type: 'FeatureCollection',
      features: lines
        .filter((line) => line.length > 1)
        .map((coordinates) => ({
          type: 'Feature',
          properties: {},
          geometry: { type: 'LineString', coordinates },
        })),
    } as Roads
    const source = map.getSource('skipped') as GeoJSONSource | undefined
    if (source) {
      source.setData(data)
      return
    }
    if (!data.features.length) return
    map.addSource('skipped', { type: 'geojson', data })
    map.addLayer(
      {
        id: 'skipped',
        type: 'line',
        source: 'skipped',
        layout: { 'line-cap': 'round', 'line-join': 'round' },
        paint: {
          'line-color': '#7d868b',
          'line-width': ['interpolate', ['linear'], ['zoom'], 11, 2.5, 14, 3.5, 17, 6, 20, 14],
        },
      },
      'trail',
    )
  })

  // Trees and hedges (tilted and first-person views), rebuilt round the
  // rider every 80 m.
  $effect(() => {
    if (!ready || !map || !scenery || !position) return
    const show = mode !== '2d'
    const street = mode === 'fp'
    // At street level the road is drawn as a surface; map lines smear there.
    const visible: [string, boolean][] = [
      ['scenery', show],
      ['road-surface', street],
      ['shadows', show],
      // Road edges break into crawling dots in the tilted distance.
      ['roads-casing', mode === '2d'],
      ['roads', !street],
      ['roads-rough', !street],
      ['roads-rough-dashes', mode === '2d'],
      // Hair-thin paths crawl when tilted; they stay on the flat map.
      ['roads-paths', mode === '2d'],
    ]
    const apply = () => {
      for (const [id, on] of visible)
        if (map?.getLayer(id)) map.setLayoutProperty(id, 'visibility', on ? 'visible' : 'none')
    }
    apply()
    // From above, hedges are thinner than a pixel and flicker: street only.
    if (map.getLayer('scenery') && filteredFor !== street) {
      filteredFor = street
      map.setFilter('scenery', ['in', ['get', 'kind'], ['literal', street ? UPRIGHT : ['tree']]])
    }
    if (!show) return
    const [lon, lat] = position
    const moved =
      !planted ||
      Math.hypot((lon - planted[0]) * 70_000, (lat - planted[1]) * 111_000) > 80
    if (!moved) return
    planted = position
    const data = { type: 'FeatureCollection', features: scenery(position) } as Roads
    const source = map.getSource('scenery') as GeoJSONSource | undefined
    if (source) {
      source.setData(data)
      return
    }
    map.addSource('scenery', { type: 'geojson', data })
    map.addLayer(
      {
        id: 'road-surface',
        type: 'fill',
        source: 'scenery',
        filter: ['==', ['get', 'kind'], 'road'],
        layout: { 'fill-sort-key': ['get', 'height'] },
        // No antialiasing: it outlines every piece and seams the tarmac.
        paint: { 'fill-color': ['get', 'color'], 'fill-antialias': false },
      },
      ['trail', 'hill', 'buildings'].find((id) => map?.getLayer(id)),
    )
    map.addLayer(
      {
        id: 'shadows',
        type: 'fill',
        source: 'scenery',
        filter: ['==', ['get', 'kind'], 'shadow'],
        paint: { 'fill-color': ['get', 'color'], 'fill-antialias': false },
      },
      map.getLayer('buildings') ? 'buildings' : undefined,
    )
    map.addLayer({
      id: 'scenery',
      type: 'fill-extrusion',
      source: 'scenery',
      filter: ['in', ['get', 'kind'], ['literal', street ? UPRIGHT : ['tree']]],
      paint: {
        'fill-extrusion-base': ['get', 'base'],
        'fill-extrusion-height': ['get', 'height'],
        'fill-extrusion-color': ['get', 'color'],
      },
    })
    apply()
  })

  $effect(() => {
    if (!map) return
    if (!end) {
      endMarker?.remove()
      return
    }
    endMarker ??= new Marker({ element: element('map-end', 'End of Map') })
    endMarker.setLngLat(end).addTo(map)
  })

  // Places picked, to drag about. A click on one is not a click on the road.
  $effect(() => {
    if (!map) return
    const m = map
    const markers = pins.map((at, i) => {
      const el = element('pin', String(i + 1))
      el.addEventListener('click', (e) => e.stopPropagation())
      const marker = new Marker({ element: el, draggable: true }).setLngLat(at).addTo(m)
      marker.on('dragend', () => {
        const { lng, lat } = marker.getLngLat()
        onMovePin?.(i, lng, lat)
      })
      return marker
    })
    return () => markers.forEach((marker) => marker.remove())
  })

  // Landmarks and names, over everything that lies flat.
  $effect(() => {
    if (!ready || !map || !landmarks || !map.getLayer('roads')) return
    const data = landmarkData(landmarks) as Roads
    const existing = map.getSource('landmarks') as GeoJSONSource | undefined
    if (existing) {
      existing.setData(data)
      return
    }
    const m = map
    m.setMissingStyleImageResolver((id) => {
      const picture = m.hasImage(id) ? null : namePicture(id)
      if (picture) m.addImage(id, picture, { pixelRatio: NAME_SCALE })
    })
    m.addSource('landmarks', { type: 'geojson', data })
    for (const layer of landmarkLayers()) m.addLayer(layer as Parameters<typeof m.addLayer>[0])
    for (const id of ['landmark-dots', 'landmark-names']) {
      m.on('mouseenter', id, () => (m.getCanvas().style.cursor = 'pointer'))
      m.on('mouseleave', id, () => (m.getCanvas().style.cursor = ''))
    }
  })

  // While following, the camera is the rider: no dragging the map around,
  // the wheel only changes the zoom, and the height is ours to set.
  $effect(() => {
    if (!map) return
    map.setCenterClampedToGround(!follow)
    for (const gesture of [map.dragPan, map.scrollZoom]) {
      if (follow || (inPage && gesture === map.scrollZoom)) gesture.disable()
      else gesture.enable()
    }
  })

  function zoomBy(delta: number) {
    if (!follow) {
      map?.zoomTo(map.getZoom() + delta)
      return
    }
    zoomWanted = Math.min(19, Math.max(12, zoomWanted + delta))
  }

  function onWheel(ev: WheelEvent) {
    if (follow && mode !== 'fp') zoomBy(-ev.deltaY / 300)
  }
</script>

<div class="wrap" onwheel={onWheel}>
  <div bind:this={node} class="map" role="img" aria-label="Road Map"></div>
  {#if follow && mode === 'fp' && eye && geojson}
    <MiniMap {geojson} position={eye.position} bearing={eye.bearing} trail={trailLine} {stretches} />
  {/if}
  {#if (follow && mode !== 'fp') || inPage}
    <div class="zoom">
      <button type="button" aria-label="Zoom In" onclick={() => zoomBy(1)}>+</button>
      <button type="button" aria-label="Zoom Out" onclick={() => zoomBy(-1)}>−</button>
    </div>
  {/if}
  {#if follow && mode === '3d'}
    <div class="zoom tilt">
      <button
        type="button"
        aria-label="Tilt to See Further Ahead"
        title="See Further Ahead"
        disabled={tilt >= TILT.max}
        onclick={() => tiltBy(TILT.step)}>▲</button
      >
      <button
        type="button"
        aria-label="Tilt to Look Down More"
        title="Look Down More"
        disabled={tilt <= TILT.min}
        onclick={() => tiltBy(-TILT.step)}>▼</button
      >
    </div>
  {/if}
  {#if follow}
    <div class="compass" title="North" aria-hidden="true">
      <svg viewBox="0 0 40 40" width="42" height="42">
        <circle cx="20" cy="20" r="18" fill="#14232b" fill-opacity="0.92" stroke="#fff" />
        <!-- Rotate inside the SVG: CSS-rotated text rasterises soft. -->
        <g transform={`rotate(${-bearing} 20 20)`}>
          <text
            x="20"
            y="11"
            fill="#e6e9ec"
            font-size="8"
            font-weight="700"
            text-anchor="middle"
            font-family="Barlow, sans-serif"
          >
            N
          </text>
          <path d="M20 13 L23.5 26 L20 23 L16.5 26 Z" fill="#ff5a4d" />
          <path d="M20 27 L23.5 26 L20 23 L16.5 26 Z" fill="#c9d1d6" />
        </g>
      </svg>
    </div>
  {/if}
</div>

<style>
  .wrap {
    position: relative;
    width: 100%;
    height: 100%;
  }
  .map {
    width: 100%;
    height: 100%;
  }
  .zoom {
    position: absolute;
    left: 0.6rem;
    bottom: 0.6rem;
    display: flex;
    flex-direction: column;
    gap: 0.25rem;
  }
  .zoom button {
    width: 2.6rem;
    height: 2.6rem;
    font: 600 1.5rem/1 var(--font);
    color: var(--ink);
    background: #fff;
    border: 2px solid var(--ink);
    border-radius: 6px;
    cursor: pointer;
  }
  .tilt {
    left: 3.6rem;
  }
  .tilt button:disabled {
    opacity: 0.5;
  }
  .compass {
    position: absolute;
    top: 0.6rem;
    right: 0.6rem;
    pointer-events: none;
  }
  /* You, on top of anyone beside you. */
  :global(.rider) {
    z-index: 1;
  }
  :global(.pin) {
    z-index: 2;
    width: 1.7rem;
    height: 1.7rem;
    box-sizing: border-box;
    border: 2px solid var(--ink);
    border-radius: 50%;
    background: var(--sign-yellow);
    color: var(--ink);
    font: 700 1rem/1.45rem var(--font);
    text-align: center;
    cursor: grab;
  }
  :global(.stretch-flag) {
    padding: 0.05rem 0.4rem;
    border-radius: 4px 4px 4px 0;
    color: #fff;
    font-size: 0.8rem;
    font-weight: 700;
    white-space: nowrap;
    pointer-events: none;
  }
  :global(.map-end) {
    background: #b3261e;
    color: #fff;
    border: 2px solid #fff;
    border-radius: 4px;
    padding: 0.2rem 0.5rem;
    font-weight: 700;
  }
</style>
