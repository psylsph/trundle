<script lang="ts">
  // Offline MapLibre view: the graph as GeoJSON lines, no basemap tiles and no
  // glyphs (build plan §4.4: no live map service, ever).
  import { onDestroy, onMount } from 'svelte'
  import { Map as MLMap, Marker, setWorkerUrl, type GeoJSONSource } from 'maplibre-gl'
  import 'maplibre-gl/dist/maplibre-gl.css'
  // MapLibre 6 parses GeoJSON in a worker it cannot locate once bundled;
  // without this the map stays blank.
  import workerUrl from 'maplibre-gl/dist/maplibre-gl-worker.mjs?worker&url'

  setWorkerUrl(workerUrl)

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
    onPick?: (lon: number, lat: number) => void
  }

  let {
    geojson,
    position = null,
    bearing = 0,
    follow = false,
    centre = null,
    end = null,
    dem = null,
    mode = '2d',
    overlays = null,
    onPick,
  }: Props = $props()

  let node = $state<HTMLDivElement | null>(null)
  let map = $state.raw<MLMap | null>(null)
  let ready = $state(false)
  let rider: Marker | null = null
  let endMarker: Marker | null = null
  let following = false
  let prevMode = ''
  // Mirrors for the map event handlers, which cannot read props.
  let followMir = false
  let posMir: [number, number] | null = null
  let bearingMir = 0
  let modeMir: '2d' | '3d' | 'fp' = '2d'

  function element(className: string, html: string): HTMLDivElement {
    const el = document.createElement('div')
    el.className = className
    el.innerHTML = html
    return el
  }

  onMount(() => {
    if (!node) return
    const m = new MLMap({
      container: node,
      style: {
        version: 8,
        sources: {},
        layers: [{ id: 'bg', type: 'background', paint: { 'background-color': '#14181d' } }],
        sky: {
          'sky-color': '#6fa8dc',
          'horizon-color': '#d7e3ee',
          'fog-color': '#d7e3ee',
          'sky-horizon-blend': 0.6,
          'horizon-fog-blend': 0.4,
        },
      },
      center: [-2.6, 52.4],
      zoom: 9,
      maxPitch: 85,
      attributionControl: false,
    })
    m.on('load', () => {
      ready = true
    })
    m.on('click', (e) => onPick?.(e.lngLat.lng, e.lngLat.lat))
    // Wheel zoom aims at the cursor, so the centre drifts off the bike;
    // once the gesture ends, put the camera back on the rider.
    m.on('moveend', () => {
      if (!followMir || !posMir) return
      const pitch = modeMir === 'fp' ? 85 : modeMir === '3d' ? 55 : 0
      m.easeTo({ center: posMir, pitch, bearing: bearingMir, duration: 150 })
    })
    map = m
  })

  onDestroy(() => {
    map?.remove()
  })

  $effect(() => {
    if (!ready || !map || !geojson) return
    const existing = map.getSource('graph') as GeoJSONSource | undefined
    if (existing) {
      existing.setData(geojson as Roads)
      return
    }
    map.addSource('graph', { type: 'geojson', data: geojson as Roads })
    // Footways and cycles read as thin dashed tracks; the rest of the
    // network is coloured by class (build-plan §4.4: offline GeoJSON only).
    const PATHS = ['footway', 'cycleway', 'path', 'steps']
    map.addLayer({
      id: 'roads-paths',
      type: 'line',
      source: 'graph',
      filter: ['in', ['get', 'class'], ['literal', PATHS]],
      layout: { 'line-cap': 'round', 'line-join': 'round' },
      paint: {
        'line-color': '#7d9077',
        'line-width': ['interpolate', ['linear'], ['zoom'], 11, 0.8, 17, 3.5],
        'line-dasharray': [2, 1.5],
      },
    })
    map.addLayer({
      id: 'roads',
      type: 'line',
      source: 'graph',
      filter: ['!in', ['get', 'class'], ['literal', PATHS]],
      layout: { 'line-cap': 'round', 'line-join': 'round' },
      paint: {
        'line-color': [
          'match',
          ['get', 'class'],
          'motorway', '#e78f76',
          'trunk', '#e2a377',
          'primary', '#e8c186',
          'secondary', '#d8c07e',
          'tertiary', '#cfd4d9',
          '#d7dde3',
        ],
        'line-width': ['interpolate', ['linear'], ['zoom'], 11, 1, 17, 9],
      },
    })
    if (centre) {
      map.jumpTo({ center: centre, zoom: 15 })
    } else if (!follow) {
      const g = geojson as { features: { geometry: { coordinates: [number, number][] } }[] }
      const pts = g.features.flatMap((f) => f.geometry.coordinates)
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

  // Landuse and water sit under the roads; buildings extrude above them.
  // Declared after the roads so `roads-paths` exists to sit below.
  $effect(() => {
    if (!ready || !map || !overlays) return
    const existing = map.getSource('overlays') as GeoJSONSource | undefined
    if (existing) existing.setData(overlays as Roads)
    else map.addSource('overlays', { type: 'geojson', data: overlays as Roads })
    const below = map.getLayer('roads-paths') ? 'roads-paths' : undefined
    const fills: [string, string][] = [
      ['wood', '#22392c'],
      ['water', '#2a4d71'],
      ['green', '#2c4a34'],
      ['farm', '#4d4a30'],
      ['urban', '#242c35'],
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
          'fill-extrusion-color': '#434c56',
        },
      })
    }
  })

  $effect(() => {
    if (!ready || !map || !dem) return
    if (!map.getSource('dem')) {
      map.addSource('dem', {
        type: 'raster-dem',
        tiles: [`${dem.url}/{z}/{x}/{y}.png`],
        encoding: 'terrarium',
        tileSize: 256,
        maxzoom: dem.maxZoom,
      })
    }
  })

  // 3D gets the terrain plus hillshade so the relief reads; 2D stays flat.
  $effect(() => {
    if (!ready || !map) return
    const on = mode !== '2d' && !!map.getSource('dem')
    if (on) map.setTerrain({ source: 'dem' })
    else map.setTerrain(null)
    if (on && !map.getLayer('hill')) {
      const before = ['roads-paths', 'wood', 'buildings'].find((id) => map.getLayer(id))
      map.addLayer(
        {
          id: 'hill',
          type: 'hillshade',
          source: 'dem',
          paint: { 'hillshade-exaggeration': 0.4, 'hillshade-illumination-direction': 315 },
        },
        before,
      )
    } else if (!on && map.getLayer('hill')) {
      map.removeLayer('hill')
    }
  })

  $effect(() => {
    if (!map || !position) return
    if (mode === 'fp') {
      // The camera is the rider: no marker in your own face.
      rider?.remove()
    } else {
      rider ??= new Marker({
        element: element(
          'rider',
          '<svg viewBox="-12 -12 24 24" width="26" height="26"><path d="M0 -11 L8 9 L0 4 L-8 9 Z" fill="#e85d24" stroke="#fff" stroke-width="1.5"/></svg>',
        ),
        rotationAlignment: 'map',
      })
      rider.setLngLat(position).setRotation(bearing).addTo(map)
    }
    followMir = follow
    posMir = position
    bearingMir = bearing
    modeMir = mode
    if (follow) {
      // Direction of travel up the screen in every view.
      const pitch = mode === 'fp' ? 85 : mode === '3d' ? 55 : 0
      const zoom = mode === 'fp' ? 20 : 16
      if (!following || prevMode !== mode) {
        map.jumpTo({ center: position, zoom, pitch, bearing })
        prevMode = mode
      } else
        // No zoom here: the 20 Hz follow ease must not undo wheel/button zoom.
        map.easeTo({
          center: position,
          pitch,
          bearing,
          duration: 60,
          easing: (t) => t,
        })
      following = true
    }
  })

  $effect(() => {
    if (!map) return
    if (!end) {
      endMarker?.remove()
      return
    }
    endMarker ??= new Marker({ element: element('map-end', 'End of map') })
    endMarker.setLngLat(end).addTo(map)
  })

  // While following, the camera is the rider: no dragging the map around.
  $effect(() => {
    if (!map) return
    if (follow) map.dragPan.disable()
    else map.dragPan.enable()
  })

  function zoomBy(delta: number) {
    if (!map) return
    const z = Math.min(22, Math.max(12, map.getZoom() + delta))
    map.easeTo({ zoom: z, duration: 200 })
  }
</script>

<div class="wrap">
  <div bind:this={node} class="map" role="img" aria-label="Road map"></div>
  {#if follow && mode !== 'fp'}
    <div class="zoom">
      <button type="button" aria-label="Zoom in" onclick={() => zoomBy(1)}>+</button>
      <button type="button" aria-label="Zoom out" onclick={() => zoomBy(-1)}>−</button>
    </div>
  {/if}
  {#if follow}
    <div class="compass" title="North" aria-hidden="true">
      <svg viewBox="0 0 40 40" width="42" height="42">
        <circle cx="20" cy="20" r="18" fill="#1b2128" fill-opacity="0.8" stroke="#333c45" />
        <!-- Rotate inside the SVG: CSS-rotated text rasterises soft. -->
        <g transform={`rotate(${-bearing} 20 20)`}>
          <text
            x="20"
            y="11"
            fill="#e6e9ec"
            font-size="8"
            font-weight="700"
            text-anchor="middle"
            font-family="system-ui"
          >
            N
          </text>
          <path d="M20 13 L23.5 26 L20 23 L16.5 26 Z" fill="#e85d24" />
          <path d="M20 27 L23.5 26 L20 23 L16.5 26 Z" fill="#55606b" />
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
    width: 2.1rem;
    height: 2.1rem;
    font-size: 1.2rem;
    line-height: 1;
    color: #e6e9ec;
    background: #2a323b;
    border: 1px solid #3a444f;
    border-radius: 0.4rem;
    cursor: pointer;
  }
  .compass {
    position: absolute;
    top: 0.6rem;
    right: 0.6rem;
    pointer-events: none;
  }
  :global(.map-end) {
    background: #7a2b1d;
    color: #fff;
    border: 2px solid #fff;
    border-radius: 4px;
    padding: 0.2rem 0.5rem;
    font-weight: 700;
  }
</style>
