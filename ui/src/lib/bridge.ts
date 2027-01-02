// The single seam to the Tauri shell. Everything the UI calls lives here so
// tests and the browser-dev fallback can stub it in one place.

import { Channel, invoke } from '@tauri-apps/api/core'
import type {
  BackupStatus,
  Blocks,
  HomeNow,
  AppInfo,
  OpenArea,
  SavedAreas,
  Exported,
  Fitness,
  Found,
  Frame,
  HeartChoice,
  LeftOff,
  MadeRoute,
  MsgLog,
  Place,
  Progress,
  Restored,
  Sent,
  RideCmd,
  RideDetail,
  RideGround,
  RideMap,
  RideSummary,
  Stretch,
  StretchMark,
  OpenRoute,
  RoadsRidden,
  RouteCard,
  RoutePreview,
  SkipTo,
  RouteWish,
  PlanMap,
  Setup,
  SetupDraft,
  Snap,
  TrainerInfo,
} from './types'
import { readFtp, readMaxHeart } from './format'
import type { Landmark } from './landmarks'

export async function appInfo(): Promise<AppInfo> {
  return invoke('app_info')
}

export async function searchPlace(query: string): Promise<Place[]> {
  return invoke('search_place', { query })
}

/** How backing up to Google Drive stands. */
export async function backupStatus(): Promise<BackupStatus> {
  return invoke('backup_status')
}

/** Sign in to Google in the browser, which turns backing up on. False if stopped. */
export async function backupSignIn(): Promise<boolean> {
  return invoke('backup_sign_in')
}

/** What was sent, and what came from other computers; null if stopped or gone wrong, which the status tells. */
export async function backupNow(): Promise<Sent | null> {
  return invoke('backup_now')
}

/** Bring back what is not on this computer; null if stopped. */
export async function backupRestore(): Promise<Restored | null> {
  return invoke('backup_restore')
}

export async function backupCancel(): Promise<void> {
  await invoke('backup_cancel')
}

/** Whether simulated rides are backed up too, and whether rides and routes come from other computers. */
export async function backupChoose(simulated: boolean, share: boolean): Promise<void> {
  await invoke('backup_choose', { simulated, share })
}

/** Turn it off and forget the sign-in; what is in Google Drive stays. */
export async function backupOff(): Promise<void> {
  await invoke('backup_off')
}

/** Close the app. */
export async function quit(): Promise<void> {
  await invoke('quit')
}

/** Fill the screen or not; with no choice, the other of the two. Says which it is now. */
export async function fullScreen(on: boolean | null): Promise<boolean> {
  return invoke('full_screen', { on })
}

/** Home as it is set; null before there is one with a map. */
export async function homeNow(): Promise<HomeNow | null> {
  return invoke('home_now')
}

/** Elevation blocks an area needs, and how many are not downloaded yet. */
export async function areaBlocks(
  lat: number,
  lon: number,
  radiusKm: number,
): Promise<Blocks> {
  return invoke('area_blocks', { lat, lon, radiusKm })
}

/** The map data kept on this computer. */
export async function savedAreas(): Promise<SavedAreas> {
  return invoke('saved_areas')
}

export async function deleteArea(id: string): Promise<void> {
  await invoke('delete_area', { id })
}

/** The map of an area already kept, to pick a new home on. */
export async function openArea(id: string): Promise<OpenArea> {
  return invoke('open_area', { id })
}

export async function prepareArea(
  place: SetupDraft,
  refresh: boolean,
  onProgress: (p: Progress) => void,
): Promise<unknown> {
  const progress = new Channel<Progress>()
  progress.onmessage = onProgress
  return invoke('prepare_area', { place, refresh, progress })
}

export async function snapRoad(lon: number, lat: number): Promise<Snap> {
  return invoke('snap_road', { lon, lat })
}

/** Change the weight without going through the map again. */
export async function saveMass(massKg: number): Promise<void> {
  await invoke('save_mass', { massKg })
}

/** Keep the Gradient Feel, and use it at once on a ride under way. */
export async function saveFeel(feelPct: number): Promise<void> {
  await invoke('save_feel', { feelPct })
}

export async function saveSetup(setup: Setup): Promise<void> {
  await invoke('save_setup', { setup })
}

export interface RideOptions {
  seed: number
  real: boolean
  feelPct: number
  heart: HeartChoice
  /** The rider's highest heart rate, for the zones. */
  maxHeartBpm?: number | null
  /** The rider's FTP, kept with the ride for its training load. */
  ftpW?: number | null
  /** An unfinished ride to carry on with; it decides `real`. */
  resume: string | null
  /** The name of a saved GPX route to follow. */
  route?: string | null
  /** Begin with the way from home to where that route starts. */
  fromHome?: boolean
  /** Begin this far along that route instead, metres. */
  startM?: number | null
  /** A finished ride to race, by file name. */
  ghost?: string | null
  /** Friends to ride with, by pace. */
  friends?: string[]
}

export async function connect(
  options: RideOptions,
  onFrame: (frame: Frame) => void,
): Promise<TrainerInfo> {
  const channel = new Channel<Frame>()
  channel.onmessage = onFrame
  return invoke('connect', { options, channel })
}

/** Where the last ride of a route stopped; null if it was never ridden, or ridden to its end. */
export async function leftOff(name: string, simulated: boolean): Promise<LeftOff | null> {
  return invoke('left_off', { name, simulated })
}

/** Finish the ride. Null if it never got going. */
export async function disconnect(): Promise<RideSummary | null> {
  return invoke('disconnect')
}

/** Have the rider pick files and see what rides are in them; null if they did not, or stopped it. */
export async function importLook(onPercent: (p: number) => void): Promise<Found | null> {
  const progress = new Channel<number>()
  progress.onmessage = onPercent
  return invoke('import_look', { progress })
}

/** Bring in the rides just found; says how many that was, if it was stopped part way too. */
export async function importRides(onPercent: (p: number) => void): Promise<number> {
  const progress = new Channel<number>()
  progress.onmessage = onPercent
  return invoke('import_rides', { progress })
}

export async function importStop(): Promise<void> {
  await invoke('import_stop')
}

/** Every real ride with its training load. Told of each percent if many are new and have to be read. */
export async function fitness(onPercent: (p: number) => void = () => {}): Promise<Fitness> {
  const progress = new Channel<number>()
  progress.onmessage = onPercent
  return invoke('fitness', {
    thresholdBpm: readMaxHeart(localStorage.getItem('thresholdHeart')),
    ftpW: readFtp(localStorage.getItem('ftp')),
    progress,
  })
}

export async function listRides(): Promise<RideSummary[]> {
  return invoke('list_rides')
}

/** Delete rides made with the simulated bike. Real ones are refused. */
export async function deleteSimulatedRides(files: string[]): Promise<void> {
  await invoke('delete_simulated_rides', { files })
}

export async function rideDetail(file: string): Promise<RideDetail> {
  return invoke('ride_detail', { file })
}

/** The map it was ridden on; null if that is not kept. */
export async function rideGround(file: string): Promise<RideGround | null> {
  return invoke('ride_ground', { file })
}

/** Climbs and sprints ridden. Pretend rides are kept apart. */
export async function listStretches(simulated: boolean, demo: boolean): Promise<Stretch[]> {
  return invoke('list_stretches', { simulated, demo })
}

/** Every road ridden so far. */
export async function roadsRidden(): Promise<RoadsRidden> {
  return invoke('list_ridden')
}

/** Those there are to race on the ride under way. */
export async function rideStretches(): Promise<StretchMark[]> {
  return invoke('ride_stretches')
}

/** Fit a GPX file to the saved map, and keep it for later if it is on it. */
export async function addRoute(file: string, gpx: string): Promise<OpenRoute> {
  const route = await invoke<OpenRoute>('add_route', { file, gpx })
  return route.preview ? route : { ...route, gpx }
}

/** Keep a route off the saved map as it is; its own map can be fetched later. */
export async function saveRoute({ name, gpx }: OpenRoute): Promise<void> {
  await invoke('save_route', { file: name, gpx })
}

/** Fetch a map of its own for a route off the saved one. */
export async function fetchRouteMap(
  { name, gpx }: OpenRoute,
  onProgress: (p: Progress) => void,
): Promise<OpenRoute> {
  const progress = new Channel<Progress>()
  progress.onmessage = onProgress
  return invoke('fetch_route_map', { name, gpx: gpx ?? null, progress })
}

/** Make up routes from home, best first. */
export async function makeRoutes(
  wish: RouteWish,
  /** Places to pass through in this order, `[lon, lat]`. */
  via: [number, number][],
  /** From the start fetched by `planAway`, not from home. */
  away: boolean,
): Promise<MadeRoute[]> {
  return invoke('make_routes', { wish, via, away })
}

/** The map routes are made up on: home's, or the one `planAway` fetched. */
export async function planMap(away: boolean): Promise<PlanMap> {
  return invoke('plan_map', { away })
}

/** Fetch a map to make up routes on, starting near a place away from home. */
export async function planAway(
  { lat, lon }: Place,
  radiusKm: number,
  onProgress: (p: Progress) => void,
): Promise<PlanMap> {
  const progress = new Channel<Progress>()
  progress.onmessage = onProgress
  return invoke('plan_away', { lat, lon, radiusKm, progress })
}

/** Somewhere to head for on that map, downloaded the first time. */
export async function planLandmarks(
  away: boolean,
): Promise<{ landmarks: Landmark[]; problem: string | null }> {
  return invoke('plan_landmarks', { away })
}

/** Its buildings, woods and water: what is kept, or with `download` the rest too. */
export async function planGround(away: boolean, download: boolean): Promise<Overlays> {
  return invoke('plan_ground', { away, download })
}

/** Get the ride's map ready for the first-person scenery. */
export async function sceneOpen(): Promise<void> {
  await invoke('scene_open')
}

/** One square of scenery, for `world/square.ts`. */
export async function sceneSquare(x: number, y: number): Promise<ArrayBuffer> {
  return invoke('scene_square', { x, y })
}

/** The way being followed: east, north, height and metres from its start. */
export async function sceneWay(): Promise<number[][]> {
  return invoke('scene_way')
}

/** Heights of the hills round a place, for `world/hills.ts`. */
export async function sceneHills(e: number, n: number): Promise<ArrayBuffer> {
  return invoke('scene_hills', { e, n })
}

/** The saved routes, newest first. */
export async function listRoutes(): Promise<RouteCard[]> {
  return invoke('list_routes')
}

/** Call a route something else; nothing goes back to its file's name. */
export async function renameRoute(name: string, title: string): Promise<void> {
  await invoke('rename_route', { name, title })
}

/** Open komoot in the browser, and look out for GPX files downloaded there. */
export async function openKomoot(): Promise<void> {
  await invoke('open_komoot')
}

/** The next GPX file downloaded since then, if there is one. */
export async function nextDownload(): Promise<{ file: string; gpx: string } | null> {
  return invoke('next_download')
}

export async function stopDownloads(): Promise<void> {
  await invoke('stop_downloads')
}

export async function openRoute(name: string): Promise<OpenRoute> {
  return invoke('open_route', { name })
}

export async function deleteRoute(name: string): Promise<void> {
  await invoke('delete_route', { name })
}

/** Write a ride as a FIT file; resolves to where, and what it is called. */
export async function exportRide(
  file: string,
  label: string,
  trim: boolean,
): Promise<Exported> {
  return invoke('export_ride', { file, label, trim })
}

export async function showExport(): Promise<void> {
  await invoke('show_export')
}

export async function openStrava(): Promise<void> {
  await invoke('open_strava')
}

/** Keep a ride that a crash cut short as it stands. */
export async function saveUnfinished(file: string): Promise<RideSummary> {
  return invoke('save_unfinished', { file })
}

export async function rideCommand(cmd: RideCmd): Promise<void> {
  await invoke('ride_command', { cmd })
}

/** The roads and route of the ride in progress. */
export async function rideMap(): Promise<RideMap> {
  return invoke('ride_map')
}

/** The way home; null unless being taken there. */
export async function homeLine(): Promise<RoutePreview | null> {
  return invoke('home_line')
}

/** Terrain for the pitched map (§8 Stage B): where the DEM tiles live. */
export interface DemInfo {
  tiles_dir: string
  max_zoom: number
  tiles: number
}

export async function demTiles(): Promise<DemInfo> {
  return invoke('dem_tiles')
}

/** Buildings, woods and fields for the 3D map (§8 Stage B). */
export interface Overlays {
  geojson: { features: unknown[] }
  /** Map sections not downloaded yet. */
  missing: number
  /** Why, if a download was tried and failed. */
  problem: string | null
}

/** What is saved; with `download`, fetch the rest first. */
export async function mapOverlays(download: boolean): Promise<Overlays> {
  return invoke('map_overlays', { download })
}

export async function teleportAt(lon: number, lat: number): Promise<void> {
  await invoke('teleport_at', { lon, lat })
}

/** Skip ahead along the route: the metres left of it before and after. */
export async function skipAhead(to: SkipTo): Promise<[number, number]> {
  return invoke('skip_ahead', { to })
}

/** What the heart rate strap did this ride: [ride time, words], oldest first. */
export async function fetchStrapEvents(): Promise<[number, string][]> {
  return invoke('strap_events')
}

export async function fetchMessages(): Promise<MsgLog[]> {
  return invoke('messages')
}

/** Delete the map of England. The maps made from it stay. */
export async function deleteEngland(): Promise<void> {
  await invoke('delete_england')
}
