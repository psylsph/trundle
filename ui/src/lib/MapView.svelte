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
    onPick?: (lon: number, lat: number) => void
  }

  let {
    geojson,
    position = null,
    bearing = 0,
    follow = false,
    centre = null,
    end = null,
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
      if (!following) map.jumpTo({ center: position, zoom: 16 })
      else map.easeTo({ center: position, duration: 60, easing: (t) => t })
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
