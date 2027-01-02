// TypeScript mirrors of the Rust types that cross the IPC boundary
// (src-tauri/src/lib.rs `Frame`, `MsgLog`, `RideCmd`). Kept hand-written and
// minimal: the UI only reads what it displays.

export interface Exit {
  segment: number
  /** "Forward" | "Reverse" — Rust `Dir` serialises as the variant name. */
  dir: string
  name: string | null
  dev_deg: number
  uturn: boolean
}

export interface JunctionView {
  node: number
  exits: Exit[]
  chosen: number | null
  locked: boolean
  distance_m: number
  /** Entering a roundabout: `exits` are its exits in the order passed. */
  roundabout: boolean
  /** Index taken if the rider does nothing. */
  default_exit: number
  dead_end: boolean
}

export interface RouteStatus {
  on_route: boolean
  done: boolean
  remaining_m: number
}

export interface Snapshot {
  /** [easting, northing] BNG metres. */
  position: [number, number]
  heading: number
  speed: number
  power: number
  cadence: number
  gradient_ahead: number
  distance: number
  surface: 'paved' | 'fineGravel' | 'gravel' | 'ground'
  junction: JunctionView | null
  /** Only on a GPX ride. */
  route?: RouteStatus
  /** Only while being taken home. */
  home?: RouteStatus
  /** Seconds of the cool-down left, 0 once it is over. */
  cooldown_left_s?: number
  /** How much of the wind the riders in front take, 0 to 1. */
  shelter: number
  trainer: { connected: boolean; simulated: boolean }
}

/** A ride written as a FIT file. */
export interface Exported {
  path: string
  /** What the ride is called in it. */
  name: string
}

export interface ForceBreakdown {
  gravity: number
  rolling: number
  air: number
  drive: number
  brake: number
}

export interface DebugInfo {
  elev_m: number
  elev_smooth_m: number
  true_grade_pct: number
  scaled_grade_pct: number
  sent_grade_pct: number
  override_grade_pct: number | null
  forces: ForceBreakdown
  segment: number
  at_m: number
  paused: boolean
  braking: boolean
}

export interface Telemetry {
  power_w: number
  cadence_rpm: number
  speed_mps: number
  connected: boolean
}

/** Start screen choice; `sim` only goes with the simulated bike. */
export type HeartChoice = 'off' | 'strap' | 'sim'

export interface HeartStatus {
  /** Null while there is no fresh reading. */
  bpm: number | null
  connected: boolean
  name: string | null
}

/** Someone else on the road: a riding friend, or the ghost being raced. */
export interface Companion {
  name: string
  ghost: boolean
  /** [lon, lat] */
  position_wgs84: [number, number]
  bearing_deg: number
  /** Metres ahead of the rider; behind is negative. */
  ahead_m: number
  /** Ghosts: seconds the rider is ahead; behind is negative. */
  lead_s: number | null
  /** Ghosts: the race is over and `lead_s` is the result. */
  finished: boolean
  /** In the rider's own group, close together on a road. */
  close: boolean
  says: string | null
}

/** A climb or sprint on the road, against the rider's best time on it. */
export interface StretchView {
  name: string
  kind: 'climb' | 'sprint'
  phase: 'ahead' | 'on' | 'done'
  length_m: number
  gain_m: number
  /** To its start when ahead, else to its end. */
  left_m: number
  time_s: number
  best_s: number
  /** Seconds the rider is ahead of their best; behind is negative. */
  lead_s: number
}

/** A climb or sprint, and every time on it, oldest first. */
export interface Stretch {
  name: string
  kind: 'climb' | 'sprint'
  length_m: number
  gain_m: number
  efforts: { file: string; started_unix_ms: number; time_s: number }[]
}

export interface Frame {
  snap: Snapshot
  /** [lon, lat] */
  position_wgs84: [number, number]
  /** Compass bearing of travel, degrees. */
  bearing_deg: number
  /** [distance_m, elevation_m] along the path ahead. */
  ahead: [number, number][]
  /** The start of the same path: east, north and height, metres. */
  road: [number, number, number][]
  /** The roads that is along, each from one of its points on. */
  ways?: { from: number; id: number; cls: string | null; one_way: boolean }[]
  elapsed_s: number
  /** [lon, lat] where the road ahead leaves the map, if it does. */
  end_of_map: [number, number] | null
  /** More map is on its way. */
  map_loading: boolean
  /** Goes up when the map has grown and should be drawn again. */
  map_version: number
  /** Goes up when the way home changes, starts or is called off. */
  home_version: number
  company: Companion[]
  stretch: StretchView | null
  /** The power being held instead of the hills (ERG). */
  hold: HoldView | null
  debug: DebugInfo
  tel: Telemetry
  trainer_problem: string | null
  /** Why the ride is not being saved, if it is not. */
  record_problem: string | null
  /** Null when riding without a heart rate monitor. */
  heart: HeartStatus | null
  /** 1 to 5, when there is a reading and the rider has set their maximum. */
  heart_zone: number | null
  simulated: boolean
  time_scale: number
}

/** Every road the rider has been along, over the map round home. */
export interface RoadsRidden {
  /** How many rides it is from. */
  rides: number
  /** Simulated ones, for want of any other. */
  pretend: boolean
  roads: unknown
  start: [number, number] | null
  /** Along the map's roads, each stretch once, `[lon, lat]`. */
  on: [number, number][][]
  /** Where the map has no road. */
  off: [number, number][][]
  ridden_m: number
  roads_m: number
}

/** A climb or a sprint to race on this ride, for the maps and the road. */
export interface StretchMark {
  name: string
  kind: 'climb' | 'sprint'
  line: [number, number][]
  /** Its start and its finish: east, north and height, and the way it is
   * ridden, radians. */
  ends: { at: [number, number, number]; heading: number; cls: string | null }[]
}

export interface HoldView {
  target_w: number
  phase: 'waiting' | 'building' | 'holding' | 'relief' | 'follow'
  /** Time pedalled. */
  ridden_s: number
}

export interface MsgLog {
  at_s: number
  to: boolean
  hex: string
  decoded: string
}

export interface TrainerInfo {
  name: string
  simulated: boolean
}

/** The key map (§5) in wire form; see `keys.ts`. */
export type RideCmd =
  | { kind: 'powerDelta'; watts: number }
  | { kind: 'preset'; index: number }
  | { kind: 'stop' }
  | { kind: 'coast'; held: boolean }
  | { kind: 'sprint' }
  | { kind: 'gear'; delta: number }
  | { kind: 'cadenceDelta'; rpm: number }
  | { kind: 'modeToggle' }
  | { kind: 'timeScaleStep'; step: number }
  | { kind: 'brake'; held: boolean }
  | { kind: 'selectExit'; index: number }
  | { kind: 'uturn' }
  | { kind: 'pauseToggle' }
  | { kind: 'camera' }
  | { kind: 'goHome'; quiet?: boolean }
  | { kind: 'coolDown'; on: boolean }
  /** Hold this power (ERG); null goes back to the hills. */
  | { kind: 'holdPower'; watts: number | null }
  | { kind: 'fault'; name: string }
  | { kind: 'override'; pct: number | null }

/** Where to skip to along the route: a click is on the map. */
export type SkipTo =
  | { kind: 'junction' }
  | { kind: 'metres'; m: number }
  | { lon: number; lat: number }

/** The six fault buttons (§5), in display order. */
export const FAULTS: { name: string; label: string; expected: string }[] = [
  { name: 'drop_data', label: 'Drop Data 3 s', expected: 'power fades and recovers' },
  { name: 'disconnect', label: 'Disconnect', expected: 'banner, reconnect, gradient restored' },
  { name: 'refuse_control', label: 'Refuse Control', expected: 'message, no crash' },
  { name: 'delay_replies', label: 'Delay Replies 2 s', expected: 'old gradients dropped' },
  { name: 'power_spike', label: '2,500 W Spike', expected: 'rejected by sanity filter' },
  { name: 'malformed', label: 'Malformed Frame', expected: 'logged and ignored' },
]
export interface HomeChoice {
  lat: number
  lon: number
  bearing_deg: number
}

export interface Setup {
  mass_kg: number
  radius_km: number
  home: HomeChoice
}

/** Setup under way: the place chosen, before the road is confirmed. */
export interface SetupDraft {
  name: string
  lat: number
  lon: number
  mass_kg: number
  radius_km: number
}

export interface AppInfo {
  setup: Setup | null
  /** Setup that was started and not finished. */
  draft: SetupDraft | null
  has_area: boolean
  /** Saved gradient-feel slider, 0–100. */
  feel_pct: number
  /** Rides cut short by a crash, newest first. */
  unfinished: RideSummary[]
}

/** The figures for one recorded ride. */
export interface RideSummary {
  file: string
  started_unix_ms: number
  simulated: boolean
  demo: boolean
  trainer: string
  duration_s: number
  /** Null is not known, never nought. */
  distance_m: number | null
  climbing_m: number | null
  average_power_w: number | null
  average_heart_rate_bpm: number | null
  /** The saved GPX route followed, by name. */
  route: string | null
  /** For a ride brought in from elsewhere. */
  imported?: Origin | null
}

/** Where a ride came from, and what it was called there. */
export interface Origin {
  kind: 'outdoor' | 'indoor' | 'virtual' | 'e_bike'
  name: string | null
  /** The service; null for a file by itself. */
  source: string | null
}

/** What there is to bring in. */
export interface Found {
  new: number
  /** Of those, ones with only figures. */
  no_file: number
  first_unix_ms: number | null
  last_unix_ms: number | null
  here: number
  /** Second recordings of a ride by another device. */
  twice: number
  /** Walks, swims and the like. */
  other: number
  failed: string[]
}

/** One finished ride, for its summary screen. Lines are `[lon, lat]`. */
export interface RideDetail extends RideSummary {
  average_speed_mps: number | null
  max_speed_mps: number | null
  max_power_w: number | null
  weighted_power_w: number | null
  /** The FTP they had set when they rode it. */
  ftp_w: number | null
  average_cadence_rpm: number | null
  max_heart_rate_bpm: number | null
  /** Seconds in each of the five heart rate zones. */
  zone_seconds: number[] | null
  line: [number, number][]
  graph: GraphPoint[]
}

/** A few seconds of a ride. Null is not known, never nought. */
export interface GraphPoint {
  time_s: number
  distance_m: number | null
  /** `[lon, lat]`. */
  at: [number, number] | null
  height_m: number | null
  speed_mps: number | null
  power_w: number | null
  cadence_rpm: number | null
  heart_rate_bpm: number | null
}

/** What lies under a past ride, and where on it the ride went. */
export interface RideGround {
  roads: unknown
  /** Woods, water and buildings, as far as they are kept. */
  ground: unknown | null
  /** In pieces, one more each time the rider skipped ahead. */
  track: [number, number][][]
}

/** A GPX file fitted to the roads. */
export interface RoutePreview {
  distance_m: number
  climbing_m: number
  matched_pct: number
  line: [number, number][]
  profile: [number, number][]
  /** Metres with no road on the map, ridden on the file's own line. */
  own_m: number
  /** Those parts of `line`. */
  own: [number, number][][]
  /** Metres by road from home to its start, if that is any way off. */
  to_start_m: number | null
}

/** What the ride screen draws. */
export interface RideMap {
  /** The road graph as WGS84 GeoJSON (BNG never leaves the shell). */
  roads: unknown
  route: RoutePreview | null
}

/** A saved route, to pick from a list or a map. */
export interface RouteCard {
  name: string
  title: string
  distance_m: number
  saved_unix_ms: number
  /** `[lon, lat]`, few points; none if the file cannot be read. */
  line: [number, number][]
  /** Whether it can be ridden with no more to download. */
  ready: boolean
}

/** A saved route, ready to look at and ride. */
/** Where the rider stopped on a route, the last time they rode it. */
export interface LeftOff {
  gone_m: number
  left_m: number
  started_unix_ms: number
}

export interface OpenRoute {
  /** Its file's: what it is known by. */
  name: string
  /** What the screens call it. */
  title: string
  /** Null when none of it is on the map. */
  preview: RoutePreview | null
  /** What a map of its own would take, in blocks, when it needs one. */
  map: Blocks | null
  /** The file, while the route is not saved: it is once its map is fetched. */
  gpx?: string
}

/** What kind of route to make up; the same wish and seed give the same ones. */
export interface RouteWish {
  metres: number
  terrain: 'flat' | 'rolling' | 'hilly'
  shape: 'loop' | 'oneWay'
  /** Seek out tracks and bridleways; else keep to tarmac. */
  offRoad: boolean
  /** Keep off main roads, even where that is much further. */
  quiet: boolean
  /** Take in roads not ridden yet. */
  fill: boolean
  seed: number
}

/** A map to make up routes on, and where on it they start. */
export interface PlanMap {
  roads: unknown
  start: [number, number] | null
}

/** A route made up from home; kept only if saved or ridden. */
export interface MadeRoute {
  name: string
  preview: RoutePreview
  gpx: string
  /** Metres not ridden before, if those were asked for. */
  new_m: number | null
  /** How far from home it starts, if not there. */
  from_home_m: number | null
}

/** Map data kept on this computer: neighbouring 5 km squares. */
export interface SavedArea {
  id: string
  kind: 'home' | 'away' | 'roads_only'
  /** Kilometres and compass bearing from home. */
  away: [number, number] | null
  bytes: number
  /** Ground with heights. */
  km2: number
  fetched_at: number | null
  on_map: boolean
  /** Routes whose own map lies on it. */
  routes: string[]
  tiles: [number, number][]
}

export interface SavedAreas {
  areas: SavedArea[]
  /** The map of England they are made from, or as much of it as has come. */
  england: { bytes: number; fetched_at: number | null; whole: boolean } | null
  /** Home, in the same squares. */
  home: [number, number] | null
}

/** A kept area's roads and middle, [lon, lat]. */
export interface OpenArea {
  roads: unknown
  centre: [number, number]
}

export interface Place {
  name: string
  lat: number
  lon: number
}

/** Map to fetch, in blocks of heights. */
export interface Blocks {
  total: number
  missing: number
  /** The map of England has to come as well. */
  england: boolean
}

export interface Progress {
  /** `england` counts in MB. */
  stage: 'england' | 'cutting' | 'roads' | 'elevation' | 'waiting'
  done: number
  total: number
}

/** Where home is. */
export interface HomeNow {
  road: string | null
  /** The town or village nearest to it. */
  near: string | null
  /** [lon, lat]. */
  position: [number, number]
  /** Its map. */
  roads: unknown
}

export interface Snap {
  /** [lon, lat] on the road. */
  position: [number, number]
  name: string | null
  /** Ways you could set off, compass degrees; one on a one-way road. */
  bearings: number[]
}

/** Backing up to Google Drive, as it stands. */
export interface BackupStatus {
  /** Whether this copy of Trundle can do it at all. */
  available: boolean
  on: boolean
  working: 'sign_in' | 'backing_up' | 'restoring' | null
  done: number
  total: number
  last_unix_ms: number | null
  /** What had a copy then, as far as is known. */
  covers: { rides: number; routes: number } | null
  /** Simulated rides are backed up too. */
  simulated: boolean
  /** Rides and routes come from the rider's other computers by themselves. */
  share: boolean
  /** How many have since Trundle opened. */
  arrived: number
  problem: { said: string; sign_in: boolean; offline: boolean } | null
  /** The problem needs the rider. */
  urgent: boolean
}

/** A ride, for the Fitness screen. */
export interface FitnessRide {
  file: string
  started_unix_ms: number
  duration_s: number
  distance_m: number | null
  climbing_m: number | null
  outdoor: boolean
  /** Null with neither power nor heart rate. */
  load: number | null
  load_from: 'power' | 'heart_rate' | null
  average_bpm: number | null
  highest_bpm: number | null
  /** How long there was a heart rate. */
  heart_s: number
}

export interface Fitness {
  /** Oldest first, real ones only. */
  rides: FitnessRide[]
  /** What loads from heart rate go by: the rider's own, or a guess. */
  threshold_bpm: number | null
}

/** What went to Google Drive, and what came from the rider's other computers. */
export interface Sent {
  rides: number
  routes: number
  arrived: { rides: number; routes: number }
}

/** What came back from Google Drive. */
export interface Restored {
  rides: number
  routes: number
  /** The rider's settings and home came too. */
  rider: boolean
  /** Files that could not be kept, each with why. */
  failed: string[]
}
