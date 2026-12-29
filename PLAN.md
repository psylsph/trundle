# Trundle: the plan

One document replacing `local-ride-plan.md`, `implementation-plan.md` and
`SPIKES.md` (consolidated 29 December 2026). Where this document's product
voice and its engineering voice used to live in separate files and disagree,
the product question was settled by the build plan and the engineering detail
by the implementation plan; both are folded in here as one plan.

Status is as of the working tree on 29 December 2026; §11 carries the live
task order and what is left.

**The app is named Trundle** (renamed 29 December 2026), after the iOS app
[LocalRide](https://apps.apple.com/app/id6756280821) conflict. A data dir
under an earlier identifier is moved to
`local.trundle` on first start.

## 1. What it is

A cross-platform desktop app that connects to a Wahoo KICKR CORE and lets you
ride the real roads around your home. Resistance follows the real gradient.
You can roam freely, choosing a direction at each junction, or follow a GPX
file.

### In version 1

- Set home once; free rides start there
- Free ride with junction choices, U-turns and "take me home"
- Load and follow a GPX file, and leave it at any time
- KICKR CORE control over Bluetooth, with a gradient-feel setting
- **Test mode:** a simulated bike driven from the keyboard
- Ride recording that survives a crash, and FIT export
- 2D map first, then a 3D view
- Offline riding in any area already downloaded

### Not in version 1

- Multiplayer, accounts or any server of ours
- Structured workouts and ERG mode
- Automatic Strava upload (§10 explains why)
- Free steering across the road, traffic, or collisions
- Mobile versions

### Success test

Open the app, press Ride, pedal out of your own road, turn wherever you like,
feel the hills you know in the right places, and finish with a file Strava
accepts.

## 2. Main decisions

| Area | Choice | Reason |
|---|---|---|
| App shell | Tauri 2 | Small native installers for macOS, Windows and Linux |
| Ride logic | Rust, independent of Tauri | Testable without a window, a trainer or a network |
| Bluetooth | `btleplug` | [Supports Windows, macOS and Linux](https://docs.rs/crate/btleplug/0.12.0); avoids Web Bluetooth, which Tauri's system webviews don't consistently offer |
| UI | TypeScript, Vite, Svelte 5 | Light, and suits a frequently updated display |
| 2D map | MapLibre GL | Open source, vector maps, pitched view, offline GeoJSON |
| 3D view | Three.js (Stage C) | Full control over a stylised world; pitched MapLibre (Stage B) tried first as the cheap trial |
| Roads | OpenStreetMap | Open, routable, tagged with surface, bridges and one-ways |
| Gradient data | 1 m LIDAR in England, coarser fallback elsewhere | Accuracy here decides whether the ride feels right |
| Storage | SQLite plus one append-only log per ride | Simple, local and recoverable |

**The key rule:** Rust owns the ride. The UI draws what it is told and sends
back intentions such as "turn left". That lets the same ride run in the app,
in a test, or from the command line.

Answered 28 December 2026: main computer Windows (WebView2, so the Linux
graphics uncertainty does not bite); home in England (EA 1 m DTM); one-ways
obeyed; personal use only (Overpass fine, no public release work); Svelte
kept.

## 3. Architecture and conventions

```text
 KICKR CORE ──BLE──┐
                   ├─ Trainer trait ─► Ride engine ─► snapshots ─► UI
 Simulated bike ───┘        ▲              │                       │
      ▲                     └── gradient ──┤                       │
      └──────── simulator keys ────────────┼───────────────────────┤
                                           │◄──── ride actions ────┘
 OSM + elevation ─► area builder ─► area pack
                                           └─► recorder ─► FIT file
```

### Repository layout

```text
trundle/
  crates/
    ride-core/      physics, road graph, navigation, GPX, engine, area types
    ride-trainer/   Trainer trait, FTMS codec, simulator, BLE
    ride-data/      map and elevation download, area building, cache, DEM tiles
    ride-record/    ride log, recovery, FIT export
    ride-cli/       headless rides, spike programs, area tools
  src-tauri/        commands, events, settings, window — the only crate that
                    knows Tauri exists
  ui/               Svelte screens, MapLibre, Three.js (Stage C)
  fixtures/         village area pack, GPX files, FTMS vectors, ride scripts
  cache/            gitignored; areas, DTM tiles; ride logs live in the app data
                    dir (TRUNDLE_DATA overrides), never in the repo
```

Crate rules:

- `ride-core`: no IO, no async, no networking, no clock, no Tauri. Pure data
  in, pure data out; time passed in.
- `ride-trainer`: async allowed. `ftms` and `sim` stay pure and sync; only
  `ble` touches the radio.
- `ride-data`, `ride-record`: async I/O behind traits so tests use fixture
  implementations.
- No CI step may call a live map service; tests read `fixtures/` only.

Conventions:

| Thing | Rule |
|---|---|
| Language editions | Rust edition 2024, pinned in `rust-toolchain.toml`; Node LTS for the UI |
| Coordinates in the engine | Local metric frame, metres; WGS84 only at the edges: downloads, map display, FIT export. BNG via the `lonlat_bng` wrapper in `ride-data::coords` (there is no `ostn15` crate) |
| Floats | `f64` in the engine and recorder; `f32` in Three.js only |
| Units | Metres, m/s and watts internally; the UI converts to km/h and km |
| Time | `Duration` passed in; `ride-core` never reads a clock |
| Errors | `thiserror` in libraries, typed variants the UI can match on (§4.4) |
| Determinism | Everything seeded. Same inputs plus same seed equals byte-identical outputs |

Dependencies, kept short: `tokio` (trainer/data/record/tauri), `btleplug`,
`serde`/`serde_json`/`toml`, `rusqlite` (bundled), `quick-xml` (GPX),
`georaster` (GeoTIFF), `thiserror`, `rand` (seeded), `tracing`, `proptest`
(dev), `tauri` 2, Svelte 5 + Vite + TypeScript + MapLibre GL (+ Three.js in
Stage C).

### Loops

| Loop | Rate | Does |
|---|---|---|
| Engine | 20 Hz fixed step | Physics, position, junction logic |
| UI snapshot | 20 Hz | State over a Tauri channel; UI interpolates to screen refresh |
| Gradient command | At most 2 Hz | Only meaningful changes to the trainer |
| Recorder | 1 Hz | One sample to the ride log |

Rates are starting points. Tune the gradient rate on the real trainer.

## 4. Trainer control

### Common interface

```rust
trait Trainer {
    async fn connect(&mut self) -> Result<TrainerInfo>;
    async fn set_simulation(&mut self, p: SimParams) -> Result<()>;
    fn telemetry(&self) -> Receiver<Telemetry>; // power, cadence, wheel speed
    fn status(&self) -> watch::Receiver<TrainerStatus>;
    async fn disconnect(&mut self) -> Result<()>;
}
```

### FTMS, the standard protocol

| Item | UUID | Use |
|---|---|---|
| Fitness Machine Service | `0x1826` | Discovery |
| Indoor Bike Data | `0x2AD2` | Power, cadence, speed |
| Control Point | `0x2AD9` | Commands and their replies |
| Machine Status | `0x2ADA` | Changes and loss of control |
| Supported Inclination Range | `0x2AD5` | Real gradient limits, if exposed |

Connection sequence: scan for `0x1826`, connect and discover; subscribe to
bike data, status and Control Point indications; Request Control (`0x00`) and
wait for success; Start (`0x07`); simulation parameters (`0x11`) as the
gradient changes; on finish set 0 % then disconnect. Only one Control Point
command may be outstanding — if gradients queue up, send only the latest.

Example for a 3.5 % climb, no wind, Crr 0.005, drag 0.39 kg/m:
`11 00 00 5E 01 32 27`.

Details that will bite: Bike Data fields are optional and flagged — parse the
flags, never fixed offsets; **bit 0 of the flags is inverted** (0 means speed
is present); another connected app can hold control — show "Close Zwift or the
Wahoo app" rather than a generic error; macOS needs
`NSBluetoothAlwaysUsageDescription`; support for Wahoo's older Bluetooth
protocol is fallback only. Open conformance questions (KICKR's actual flags
bytes, Total Distance width, expended-energy gating, resistance range, power
signedness, `0x11` latency, time widths) live in `fixtures/ftms/byte-layout.md`
§7; the KICKR reported no Supported Inclination Range, so the default stands.

### Gradient feel

- **Gradient feel** slider, 0–100 %, default 50 %. Scales what the trainer
  receives, not the on-screen gradient or virtual speed.
- Pipeline: engine target → 0.5 s look-ahead (tunable) → feel scale →
  rate-limit 2 pp/s → clamp to reported range → send at ≤2 Hz on change.
- The KICKR CORE can't drive the wheel downhill; virtual speed carries on
  while you coast.

### Lost connection

Hold last power 1 s, fade to zero over 2 s; clear banner and retry 1/2/5/10 s;
auto-pause at zero virtual speed; on reconnect request control again and
resend the gradient. Typed errors the UI acts on: `ControlHeldByOther`
("Close Zwift…"), `BluetoothOff`/`AdapterMissing` (instructions, no retry
loop), `DeviceGone` (banner, backoff), `MalformedResponse` (log, ignore).

Bike-side state machine: `Idle → Scanning → Connecting → Discovered →
Subscribed → ControlHeld → Running`, with `Lost → Reconnecting` from any
state. First connections can fail with "bluetooth: Not connected" (1 in 10 on
the real KICKR at −72…−78 dBm); `driver.rs` retries a dropped first
connection three times.

## 5. Test mode: the simulated bike

Built **before** Bluetooth; everything else is developed against it. Chosen on
the connection screen or `--sim`; a permanent **TEST MODE** badge; simulated
rides stored separately, FIT device "Trundle simulator", Strava upload
always disabled for them.

Two behaviours: **Direct power** (default — you set watts, best for maps and
UI) and **Rider model** (effort/cadence/gear in; a hill slows cadence unless
you shift or push harder — best for feel). Configurable smoothing and slight
noise; a fixed seed gives identical results. The simulator sits behind the FTMS
codec: it reads the bytes the app would send to the KICKR and encodes Bike
Data back, so test mode exercises everything except the radio.

### Route

Test mode follows a saved GPX route when there is one, so that it has real hills
and turns to ride. It is picked on the start screen; the one last ridden is kept.
Routes stay in the app data dir, never in the repo: they show where the rider
lives.

### Keyboard

Simulator keys (test mode only): `↑`/`↓` power ±10 W (Shift ±50 W); `1`–`5`
jump to 100–300 W; `0` stop pedalling; `Space` hold to coast; `S` 5 s sprint at
700 W; `[`/`]` shift (rider model); `-`/`=` cadence ±5 rpm; `M` swap modes;
`,`/`.` time 1×/2×/5×/10×/20×.

Ride keys (any trainer): `←`/`→` junction exit; `B` hold brake; `U` U-turn;
`H` take me home; `N` skip to the next junction; `P` pause; `C` camera; `F1` debug panel. Window blur
releases every held key; shortcuts ignored while typing in a text field.

### Debug panel and faults

Raw and smoothed elevation; true, scaled and sent gradient; force breakdown;
current segment and distance along it; next junction and chosen exit; last
messages both directions as decoded values and hex; teleport by clicking a
road; gradient override. Fault buttons: drop data 3 s (fade/recover),
disconnect (banner/reconnect), refuse control (message), delay replies 2 s
(old gradients dropped), 2 500 W spike (rejected by sanity filter), malformed
data (logged, ignored).

### Scripted rides

```toml
area  = "fixtures/village"
start = "home"
seed  = 42

[[step]]
at = "0s"
power = 200

[[step]]
at = "junction:1"
turn = "left"

[[step]]
at = "2km"
fault = "disconnect"

[expect]
distance_m = { min = 4900, max = 5100 }
```

`ride-cli run hill-loop.toml` runs headlessly, including in CI; `--json`
emits a golden trace. Same seed must produce identical traces.

## 6. Physics

Speed comes from power, not from the trainer's wheel speed.

```text
gravity = m · g · sin(slope)
rolling = Crr · m · g · cos(slope)
air     = ½ · ρ · CdA · v²
drive   = power · efficiency / max(v, 1 m/s)

acceleration = (drive − gravity − rolling − air − brake) / (m + wheel inertia)
```

| Setting | Default |
|---|---|
| Rider plus bike | 85 kg (ask on first run) |
| CdA | 0.32 m² |
| Crr | 0.005 on tarmac |
| Air density | 1.225 kg/m³ |
| Drivetrain efficiency | 0.97 |
| Wheel inertia | 1.5 kg equivalent |

Steady-state unit tests (±0.2 km/h): 100 W/0 % → 25.3 km/h; 200 W/0 % →
33.3; 300 W/0 % → 38.8; 200 W/5 % → 14.3; 200 W/10 % → 7.9; 0 W/−5 % → 49.8.

Rules: the bike never rolls backwards (it stops and holds); optional descent
limit 70 km/h; automatic slowing for sharp bends off at first; rough surfaces
may raise Crr, behind a setting.

## 7. Map and elevation data

### Setting home

Search by postcode or click the map, confirm the exact road, snap to the
nearest rideable road, choose the starting direction; stored only on this
computer (app data dir, never the repo). Setup saves the chosen place as a
draft before downloading so a failed download loses nothing.

### Loading an area

Default 10 km radius, 5–25 km changeable. ~5 km tiles; within 2 km of the
edge the next tile prefetches in the background (decisions exist in
`tiles`/`cache`; nothing merges new tiles mid-ride yet). If unavailable, clear
end-of-map marker and a U-turn offer. Whole tiles requested, never a radius
centred exactly on home (privacy).

### Roads and sources

Include normal roads, lanes, cycleways, permitted tracks; exclude motorways,
private roads, steps, footpaths. Filtering lives in
`RoadFilter` at graph-build time.

**Off-road / mountain biking (built).** The rider MTBs on byways and
bridleways, so tracks and bridleways are in the map. Footpaths need bikes to be
permitted; a public bridleway, restricted byway or byway open to all traffic
(`designation`) counts as that, even over private ground. `surface::Surface`
sorts roads by the `surface` tag, else `tracktype` (at graph build), else road
class, and adds to the rolling resistance: paved 0.005, fine gravel 0.006,
gravel 0.009, ground 0.010. This changes speed, for friends too, not what the
trainer is sent. Unpaved ways are dashed earth lines on the flat map and plain
earth when tilted, where dashes crawl. At a junction the way straight on never
leaves tarmac by default if there is a paved way out. Generated routes keep to
tarmac, or seek tracks with **Off-Road** ticked. Raise `loader::REVISION` when
the same downloads would build a different map: saved ones are then built again
from the cache at the next start.

**Source caution:** public Overpass suits personal use, but its guidance for
regular use is under 100 queries / 10 MB a day across an app's users. Personal
version: Overpass with permanent caching and manual refresh (if
overpass-api.de can't be reached, `OverpassSource` falls back to
overpass.private.coffee — that operator then sees the area's bounding box; a
busy reply does not switch). Public version: Geofabrik extract or prepared
area packs. The downloader sits behind a `Source` trait
(`roads`/`elevation`) with `OverpassSource`, `EaLidarSource`, `CachedSource`
and `FixtureSource` implementations, so this can change without touching ride
code. Overpass needs `User-Agent` and `Accept: application/json` or it returns
406.

### Elevation

| Place | Source |
|---|---|
| England | Environment Agency 1 m DTM, [~99 % coverage](https://www.data.gov.uk/collections/environment/lidar), OGL |
| Scotland, Wales, NI | National LIDAR where available; confirm once home is known |
| Gaps | Global tile set such as Mapterhorn; AWS ~30 m tiles only as last resort |

EA LIDAR arrives as 2.5 km blocks via GeoServer WCS 2.0.1 GetCoverage (the
50 MB cap means never a whole 5 km tile); axis labels are `E`/`N`
(EPSG:27700); needs a `User-Agent`. Coverage id and bbox recipe in git history
of the old `SPIKES.md`.

### Graph build and gradient

1. Split ways wherever they meet; keep one-way, bridge, tunnel, layer, name,
   class, surface, roundabout tags; `junction=roundabout` becomes one one-way
   ring node with exits.
2. Never join roads crossing at different levels (same layer only).
3. Merge tiny segments (<10 m through degree-2 nodes); resample every 5 m.
4. Elevation: sample centre ±1.5 m, median; interpolate bridges/tunnels; drop
   spikes; smooth along continuous roads (30 m window, unbiased ghost-point
   ends) — never per segment, or junctions jump; equalise junction heights;
   grade over ~20 m; flag/clamp >25 %.
5. Spatial index; save `AreaPack` (`build_area` is the pure entry point).

Map fixtures: bridge, roundabout, dual carriageway, dead end, one-way pair —
all green as unit tests.

**Reality check (still to do, before any deeper 3D work):** compare three
known local hills against a GPS ride or signed gradient via the debug panel.
Validated so far on Hardknott Pass only (see §11.1 spike B).

## 8. Riding and navigation

### Free ride

- From 150 m before a junction, show exits with road names and arrows;
  default = same road name first, then straightest; `←`/`→` change selection;
  locks 10 m before the junction; riding on with no input always works.
- Dead end: turn round automatically. Roundabout: choose exit, travel
  clockwise. One-ways obeyed.
- "Take me home": Dijkstra on the graph, preselect each turn; a chosen
  off-route exit reroutes; arriving at home offers to finish. **Built
  2026-12-29** (`ride-core::home`, on the shared search in `path`): `H` or the
  button; turning round, in the road or a dead end, must save 250 m; it is
  not kept across a crash.

### GPX

Accept tracks and routes, multi-segment (`quick-xml`). Parse and preview
distance, climbing, profile; match to the graph sampling every ~15 m with
direction and continuity scoring, candidates within 30 m; highlight unmatched
parts before starting; use our elevation, never the GPX heights. Not starting
at home: "Ride to the start" or "Start there". Unmatched sections become
temporary polyline roads; turns preselected; choosing another way switches to
free ride with "Return to route"; at the end, carry on or finish.

**Built 2026-12-29** (`ride-core::gpx`, `src-tauri/src/routes.rs`): parse,
Viterbi match, preview, saved routes (`routes/` in the data dir), turns
preselected, out-and-back turns made in the road, rejoining by riding back onto
the route, and the route ahead drawn in purple in every view. **Not built:**
"Ride to the start" (it always starts at the route's start) and polyline roads
for unmatched parts (the preview gives the matched share). The ride log names
the route and how far along it was, so a ride cut short carries on along it.

## 9. Screens and visuals

Screens: first run (home, weight, trainer or sim); start (Free ride / Load
GPX, trainer status, recent rides, crash-recovery offer); ride (world,
essential figures, elevation strip, junction panel); summary (map, distance,
time, climbing, average power, export); settings. The ride screen must be
readable from two metres: power, speed, gradient largest.

Visual stages:

- **Stage A — 2D map:** done. Rider marker, junction arrows, profile, offline
  GeoJSON.
- **Stage B — pitched map:** done and live. MapLibre with EA-DEM terrain,
  hillshade trial (removed when it proved suspect under software GL),
  Overpass buildings/woodland/water/parks overlays, first-person camera mode.
  It is the cheap test of whether 3D adds enough.
- **Stage C — local world:** a prototype was made on 2026-12-29 for the rider to
  judge, outside the app; nothing goes in until they decide. Three.js: terrain chunks ~250 m with
  LOD; road surfaces over smoothed terrain, rider on the left; buildings from
  map outlines with estimated heights; hedges, verges, walls, trees, fields
  instanced from a fixed seed (Blender available for assets); fog; moving
  coordinate origin; low/medium/high presets. Recognisable from road shape,
  hills and building positions; not photoreal. Target 60 fps main machine,
  30 fps on low.

  Stage C look checklist (from Eric Michaud's "Claude Games Look INSANE When
  You Set Them Up Right", youtube.com/watch?v=sZBHbOFP4QM — 13–15 effects
  with measured fps costs; Three.js equivalents noted). Switch effects on
  one at a time and measure against the fps targets; everything on at once
  came out washed out, so tune each conservatively.

  - Nearly free, take all: skylighting (hemisphere/ambient light tinted by
    the sky and time of day); PBR materials (`MeshStandardMaterial` is PBR
    out of the box); normal maps from Poly Haven (CC0) for asphalt grain and
    wall texture; emissive windows and lamps with bloom; fog (measured at
    ~15 % of the frame there); ACES tone mapping, sparingly.
  - Costly, gate on the presets: soft shadows (the heaviest single item —
    high preset only; real shadows were already deferred to Stage C);
    ambient occlusion (scene-dependent — high only); volumetric sunbeams
    through trees (skip or high only).
  - Character: particles for rain, snow and leaves (pairs with the weather
    backlog item); wet-road and water reflections optional. Motion blur is
    out — the rider hates it.

## 10. Recording, storage, privacy, Strava

- Append one checksummed record per ride per second to the app data dir;
  crash recovery offers resume or save (Windows check: <1 s lost). Past-rides
  screen; FIT export to Downloads with optional first/last 200 m trim; Strava
  accepted an upload on 2026-12-29.
- Record time, position, elevation, distance, speed, power, cadence, gradient
  sent, trainer state; monotonic elapsed time, wall clock only for start;
  simulated time at test speeds. Heart rate saved in the log and FIT.
- SQLite holds settings, the area catalogue and ride summaries. The
  summary screen (after a ride, or from Past Rides) works its figures out from
  the log; summaries in SQLite are not built and not needed so far.
- Privacy: no analytics or account; map downloads reveal the rough area to the
  services, so request whole tiles; offer to trim 200 m on export.
- Strava v1: export FIT, button opens the upload page. Direct upload later,
  optional: Standard Tier has needed a paid subscription since June 2026; if
  added, request only `activity:write`, OS credential store, system browser
  sign-in, no embedded secret, and note `api-v3.strava.com` from 4 January
  2027.

## 11. Build stages, spikes and status

Each stage ends with something you can run. Don't start the next until its
check passes.

### 11.1 Stage 0 spikes — findings

**Spike A — BLE control of the KICKR CORE** (`ride-cli spike ble`): scan FTMS
`0x1826`, connect, subscribe, sweep −5…+10 % in 2.5 % steps reading power
back, clean disconnect at 0 %. FTMS codec unit-tested against
`fixtures/ftms/test-vectors.toml`.

Hardware run 2026-12-29 (Windows 11, Realtek BT 5.3): scan ~4 s, connect +
subscribe ~5 s; all Control responses Success; first sim write ~121 ms, rest
66–79 ms; Bike Data ~1 Hz. Power rose with gradient (90 W at −5 % → 371 W at
+10 % at ~60–75 rpm) — load real. 4 s holds are too short for settled power.
Clean disconnect: pass. Resistance changes: pass. Power within ~5 % of the
Wahoo app: **not tested (open)**.

First ride through the app 2026-12-29: 50 % feel, ~4 min; sent gradient ramped
correctly over crest and dip; trainer unplugged → power 0 W, banner ~9 s later,
auto-pause at standstill; replugged → banner and pause cleared unaided ~25 s
after; finish returned to start. One unexplained 12 s stale/zero-power window
with no banner.

Long ride 2026-12-29: a GPX route of 24 km, 56 min trimmed, 240 m climbed. The
FIT has a sample and a heart rate for every second, about 20 sharp turns, and
never leaves the route, which doubles back once.

**Spike B — one real hill, real DTM** (`ride-cli spike hill <tile.tif>`):
pipeline resamples every step, median of centre ±offset, moving average,
central-difference grade. Hardknott Pass run: DTM summit 393.4 m vs published
393 m; cleaned max grade +25.3 % vs BBC's 25 %; raw per-metre LiDAR strip-seam
sawtooth (±0.5 m at 1–2 m period) fully removed by the cleaning pipeline;
zero consecutive grade jumps >15 pp in output. Profile in
`fixtures/dtm/hardknott-profile.svg`. The ±0.5 pp sign/GPS half of the pass
criteria **needs a home hill (open)**. A first sign: on the long ride, the
steepest 200 m was 7.0 % against 7.2 % in the route's own GPX heights, and the
climbing 240 m against 231 m.

**Spike C — Tauri + WebGL on Windows:** **not run** on the bike machine; the
app has since run on Windows daily (rides, crash checks), which is de-facto
evidence the shell works there.

Gate: not formally closed — A needs the Wahoo app power check, C its Windows
run, B the home-hill check. Everything code-side is built and committed.

### 11.2 Stage status

1. ✅ Workspace, toolchain, CI, UI scaffold.
2. ✅ Stage 0 spikes (gates open as above).
3. ✅ `ride-core`: physics, graph, nav, engine, area pack, settings.
4. ✅ `ride-trainer`: FTMS both directions, simulator (DirectPower, RiderModel,
   six faults), `Trainer` trait; `ride-cli run` with `fixtures/village` and a
   determinism integration test.
5. ✅ Stage 1: `src-tauri` shell (20 Hz loop, `RideCmd` IPC, message ring,
   gradient override, fault injection) and full UI (connection screen with
   TEST MODE badge, keyboard map, debug panel, offline map). Golden-trace test
   normalises CRLF and tolerates serde_json's one-ULP float parser.
6. ✅ Task 6 `ride-data`: `Source` trait, Overpass + EA LIDAR sources, tile
   grid + prefetch, `AreaCache` + SQLite DTM catalogue, `CachedSource`,
   `FixtureSource`; no test touches a live service.
7. ✅ Task 7 graph build + elevation + `AreaPack`; §13 map fixtures green.
   Reality check (§7) still to do.
8. ⏳ Task 8: first run, loader, offline relaunch, 2D ride UI, junction panel,
   elevation strip, end-of-map U-turn all done. Stage 2 gate: ✅ 10 km /
   10-turn ride (2026-12-29); **home-hill check open**. Live area extension mid-ride built.
   Not built: cached-area viewer/delete.
9. ✅ Task 9: `FtmsTrainer` + `BtleLink`, reconnect/fade/auto-pause, power
   sanity filter, trainer choice and feel slider; first real KICKR ride
   2026-12-29. ✅ Stage 3 gate: 45-minute ride (56 min, 2026-12-29).
10. ⏳ Task 10 (v1): recorder + crash recovery, past rides + FIT export, heart
    rate, summary screen, GPX routes and take me home done. Stage 4 gate = v1.
11. ⏳ Stage 5: Stage B live (see §9); Stage C not started.
12. ⏳ Stage 6: packaging/rename/backlog — deferred, personal use.

### 11.3 Next steps, in order

1. Ride-gate items that need the bike: home-hill reality check, Wahoo power
   check.
2. The backlog (§14), each feature agreed with the rider first.
3. Stage B lessons learned on real rides, then decide Stage C.

## 12. Testing

| Level | Tooling | What |
|---|---|---|
| Unit | `cargo test` | physics table, FTMS vectors, gradient smoothing, GPX parse, graph build rules, wire names (`RideCmd` serde names pinned against the UI) |
| Property | `proptest` | position always on the graph; distance never decreases; outputs finite |
| Map fixtures | committed fixtures | bridge, roundabout, dual carriageway, dead end, one-ways |
| Scripted rides | `ride-cli run` + golden traces | journeys, faults, GPX following, exact repeatability |
| UI | Vitest (+ Playwright later) | keymap, focus loss releases keys, junction display, map layer specs (`mapLayers.ts`) |
| Hardware | manual checklist | KICKR checklist before each release |

CI (`.github/workflows/ci.yml`) runs the automated levels on Windows, Ubuntu
and macOS: `cargo fmt`, `clippy -D warnings`, `cargo test --workspace`, and
the UI lint/tests/build. No CI step calls a live map service.

## 13. Main risks

| Risk | Response |
|---|---|
| Gradients feel jerky or wrong | Proven one hill in Stage 0; raw and smoothed data visible in debug |
| Complex junctions offer silly choices | Merge nearby nodes; collect awkward local examples as fixtures |
| Bluetooth differs by OS | Tested early, isolated behind the trainer trait |
| Map service limits | Cache now; replaceable source; no public release on Overpass |
| 3D takes over the project | Version 1 is complete without it |
| Linux/Windows graphics slow | 2D remains a permanent, supported option; software GL proved fragile for hillshade |
| Name conflict | Rename before release |

## 14. Backlog

- ~~Generate route~~ (built 2026-12-29, `ride-core::generate`): distance,
  terrain (flat, rolling, hilly) and shape (loop, one way) on the start
  screen; a pure, seeded function on the same search as "take me home", scored
  on distance error, climb per km, repeats and main roads. "Show Another" goes
  through up to six, then uses a new seed. Saved in `routes/` only when ridden
  or kept. Terrain is the nearest the map has: a hilly area has no flat 20 km
  loop, and the preview shows the climbing.
- **AI riding friends** (first step built 2026-12-29, `ride-core::company`):
  Robin, Alex and Jo hold an easy, steady or brisk pace, wait or press on to
  stay within sight, and say canned lines about the road. Or a group of three,
  four or five (Sam and Kit join) matches the rider's pace: they go by the
  rider's speed, not watts, so the group stays whole. Still to do, ask
  first: small local models for conversation or pacing advice. Offline-first
  like the map: no cloud, local model behind a trait, optional. Never blocks
  the ride; the engine doesn't depend on the friend existing.
- **Waypoints** (planned): pin points on the map — a summit, a café, a view —
  that a generated or loaded route must pass through; routing runs
  start → waypoint → … → end. The natural extension of Generate route, and
  the same "via" points work on GPX routes.
- **Quiet roads and surfaces** (planned): routing and generation that prefer
  quiet lanes and known surfaces from the OSM `highway`/`surface` tags the
  graph already carries; a "quiet roads" switch that accepts a longer route
  to keep off main roads. Extends `RoadFilter`.
- **Voice junction calls** (planned): spoken turn announcements ("in 150 m,
  turn left onto …") over the junction banners, using the system TTS; no
  audio assets, mute switch in settings.
- **Ambient sound and bike noises** (planned): a low background layer so a
  ride feels less silent — wind that grows with speed, tyre hum on tarmac,
  and freehub/cassette clicks on coasting, mixed at a modest volume. Short
  looped clips under the data dir (a few hundred KB each, downloaded once
  alongside the area pack or bundled), generated procedurally if asset size
  matters. Speed-driven like the gradient slider: a sound toggle and volume
  in settings, off by default. Never blocks or pauses the ride; the engine
  does not depend on it. Stage C (§9) companion to the 3D scene.
- ~~Heart rate zones~~ (built 2026-12-29): with a maximum heart rate set on the
  start screen, five zones (a tenth of it each, from half) are coloured on the
  ride screen, and the summary shows the time in each. The maximum is kept with
  the ride, and the heart rate each second, so zones are worked out, not stored.
- **Route flyover preview** (planned): an animated rider's-eye flyover of a
  generated or GPX route over the Stage B terrain before committing; reuses
  the route-ahead line and the cached DEM tiles.
- **Scenery that follows the seasons** (planned, not built): trees, hedges,
  houses, grass, crops and farm animals generated by rule from the map's own
  land use, and dressed for the time of year. Trees bud, fill out, turn and
  go bare; verges and meadows grow and are mown; crop fields go from plough to
  green to gold to stubble; lambs in spring, cattle out from spring to autumn.
  Houses are built up from the OSM outlines (roof, chimney, windows, garden
  hedge). The same place always gets the same trees and houses (seed taken from
  its position), only their dress changes. The date is passed in, never read
  from the clock, so it can be tested and a season can also be picked by hand.
  Real crops are not in OSM, so the crop is a likely one, not the true one.
  Part of Stage C (§9), and needs a detail setting for slower graphics.
- ~~Ride-end choice~~ (built 2026-12-29): at the end of a route, or home:
  finish, cool down, or keep riding. A cool-down lasts five minutes; the hills
  fade out of the trainer over the first, then the ride finishes by itself.
- ~~Skip along route~~ (built 2026-12-29): `N` for the next junction, or Skip
  Ahead for 1 km, 5 km or a click on the route. Off the route, it leads back
  onto it. What is skipped turns grey and counts as neither distance nor
  climbing. Not offered in a race.
- ~~Mark FIT exports as indoor~~ (built 2026-12-29): a ride is exported as a
  virtual activity with a map, or, if ticked, as plain indoor cycling
  (`sub_sport = 6`) without positions. How Strava shows each: not checked.
- ~~ESP32 handlebar buttons~~ (not wanted, rider's decision 2026-12-29)
- ~~Heart rate strap~~ (built: matched a watch 2026-12-29; one 28 s gap to
  explain — strap events now shown in debug and saved as log notes)
- ERG mode and structured workouts
- ~~Ghost of a previous ride~~ (built 2026-12-29: "Race This Ride" on a past
  ride's summary)
- "Roads ridden" map
- Real local weather and wind (particles for rain, snow and leaves tie into
  the Stage C look checklist, §9)
- Climb detection and personal bests
- TV display with a phone remote

## 15. Decisions deferred to build time

| Decision | When | How |
|---|---|---|
| Area pack binary format | Stage 1 (done — bincode, `pack.bin`) | load speed on a 25 km area |
| FTMS byte layout confirmation | Spike A (done on real hardware; §7 open questions remain) | spec + real trainer |
| Gradient feel lookahead and rate | Stage 3 (done — tune on the bike) | values in settings |
| FIT writer: hand-rolled vs crate | Stage 4 (done — hand-rolled, `fitparser` round-trip in tests) | CRC/decoder pain |
| Stage B worth doing before C | Stage 5 (Stage B live; decide after real rides) | measure against Stage C effort |
| Geocoder: Nominatim vs cached alternatives | Stage 2 (done — fine for personal use) | revisit if public |