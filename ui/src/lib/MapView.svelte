<script lang="ts">
  // Offline MapLibre view: the graph as GeoJSON lines, no basemap tiles
  // (build plan §4.4 — no live map service, ever).
  import { onDestroy, onMount } from 'svelte'
  import { Map as MLMap, type GeoJSONSource } from 'maplibre-gl'
  import 'maplibre-gl/dist/maplibre-gl.css'

  interface Props {
    /** WGS84 FeatureCollection of the road graph. */
    geojson: unknown | null
    /** Rider position [lon, lat], or null before the first frame. */
    rider: [number, number] | null
    /** Map click: teleport onto the nearest road (§4.4 debug). */
    onTeleport?: (lon: number, lat: number) => void
  }

  let { geojson, rider, onTeleport }: Props = $props()

  let node = $state<HTMLDivElement | null>(null)
  let map: MLMap | null = null
  let ready = $state(false)
  let fitted = false
  let teleport = $derived(onTeleport)

  onMount(() => {
    if (!node) return
    map = new MLMap({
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
    map.on('load', () => {
      ready = true
    })
    map.on('click', (e) => {
      teleport?.(e.lngLat.lng, e.lngLat.lat)
    })
  })

  onDestroy(() => {
    map?.remove()
    map = null
  })

  $effect(() => {
    if (!ready || !map || !geojson) return
    const existing = map.getSource('graph') as GeoJSONSource | undefined
    if (!existing) {
      map.addSource('graph', { type: 'geojson', data: geojson })
      map.addLayer({
        id: 'roads',
        type: 'line',
        source: 'graph',
        paint: { 'line-color': '#d7dde3', 'line-width': 3 },
      })
      map.addSource('rider', {
        type: 'geojson',
        data: { type: 'FeatureCollection', features: [] },
      })
      map.addLayer({
        id: 'rider-dot',
        type: 'circle',
        source: 'rider',
        paint: {
          'circle-radius': 6,
          'circle-color': '#e85d24',
          'circle-stroke-color': '#ffffff',
          'circle-stroke-width': 2,
        },
      })
      const g = geojson as {
        features: { geometry: { coordinates: [number, number][] } }[]
      }
      const pts = g.features.flatMap((f) => f.geometry.coordinates)
      if (pts.length > 0 && !fitted) {
        fitted = true
        const lons = pts.map((p) => p[0])
        const lats = pts.map((p) => p[1])
        map.fitBounds(
          [
            [Math.min(...lons), Math.min(...lats)],
            [Math.max(...lons), Math.max(...lats)],
          ],
          { padding: 48, duration: 0 },
        )
      }
    } else {
      existing.setData(geojson)
    }
  })

  $effect(() => {
    if (!ready || !map || !rider) return
    const src = map.getSource('rider') as GeoJSONSource | undefined
    src?.setData({
      type: 'FeatureCollection',
      features: [
        { type: 'Feature', properties: {}, geometry: { type: 'Point', coordinates: rider } },
      ],
    })
    map.panTo(rider)
  })
</script>

<div bind:this={node} class="map" role="img" aria-label="Ride map"></div>

<style>
  .map {
    width: 100%;
    height: 100%;
  }
</style>