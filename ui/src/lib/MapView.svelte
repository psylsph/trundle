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
    /** Tilt the camera and drape roads over real ground. */
    threeD?: boolean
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
    threeD = false,
    overlays = null,
    onPick,
  }: Props = $props()

  let node = $state<HTMLDivElement | null>(null)
  let map = $state.raw<MLMap | null>(null)
  let ready = $state(false)
  let rider: Marker | null = null
  let endMarker: Marker | null = null
  let following = false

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
      attributionControl: false,
    })
    m.on('load', () => {
      ready = true
    })
    m.on('click', (e) => onPick?.(e.lngLat.lng, e.lngLat.lat))
    map = m
  })

  onDestroy(() => {
    map?.remove()
  })

  // Woodland sits under the roads; buildings extrude above everything.
  $effect(() => {
    if (!ready || !map || !overlays) return
    const existing = map.getSource('overlays') as GeoJSONSource | undefined
    if (existing) {
      existing.setData(overlays as Roads)
      return
    }
    map.addSource('overlays', { type: 'geojson', data: overlays as Roads })
    map.addLayer(
      {
        id: 'wood',
        type: 'fill',
        source: 'overlays',
        filter: ['==', ['get', 'kind'], 'wood'],
        paint: { 'fill-color': '#22392c' },
      },
      map.getLayer('roads') ? 'roads' : undefined,
    )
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
  })

  $effect(() => {
    if (!ready || !map || !geojson) return
    const existing = map.getSource('graph') as GeoJSONSource | undefined
    if (existing) {
      existing.setData(geojson as Roads)
      return
    }
    map.addSource('graph', { type: 'geojson', data: geojson as Roads })
    map.addLayer({
      id: 'roads',
      type: 'line',
      source: 'graph',
      layout: { 'line-cap': 'round', 'line-join': 'round' },
      paint: {
        'line-color': '#d7dde3',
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

  $effect(() => {
    if (!ready || !map) return
    if (threeD && map.getSource('dem')) {
      map.setTerrain({ source: 'dem' })
    } else {
      map.setTerrain(null)
    }
  })

  $effect(() => {
    if (!map || !position) return
    rider ??= new Marker({
      element: element(
        'rider',
        '<svg viewBox="-12 -12 24 24" width="34" height="34"><path d="M0 -11 L8 9 L0 4 L-8 9 Z" fill="#e85d24" stroke="#fff" stroke-width="1.5"/></svg>',
      ),
      rotationAlignment: 'map',
    })
    rider.setLngLat(position).setRotation(bearing).addTo(map)
    if (follow) {
      // Direction of travel up the screen in both flat and tilted views.
      const pitch = threeD ? 55 : 0
      if (!following) map.jumpTo({ center: position, zoom: 16, pitch, bearing: -bearing })
      else
        map.easeTo({
          center: position,
          pitch,
          bearing: -bearing,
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
</script>

<div bind:this={node} class="map" role="img" aria-label="Road map"></div>

<style>
  .map {
    width: 100%;
    height: 100%;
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
