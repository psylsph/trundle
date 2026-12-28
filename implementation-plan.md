# local-ride: implementation plan

Status: draft, 28 December 2026. Companion to `local-ride-plan.md`.

Where the two disagree: the build plan wins on product questions (what to build, in which order, with which checks); this document wins on engineering detail (how, with which crates, with which tests). Section references like §4 mean the build plan.

Decisions already folded in (§16 of the build plan): Windows first, home in England, obey one-ways, personal use, Svelte UI.

## 1. Conventions

These apply everywhere and save arguing later.

| Thing | Rule |
|---|---|
| Language editions | Rust edition 2024, pinned in `rust-toolchain.toml`; Node LTS for the UI |
| Coordinates in the engine | Local metric frame: metres, easting/northing-like, origin at the area pack root. WGS84 appears only at the edges: downloads, map display, FIT export |
| Floats | `f64` in the engine and recorder; `f32` in Three.js only |
| Units | Metres, m/s and watts internally; the UI converts to km/h and km |
| Time | `Duration` passed in; `ride-core` never reads a clock. Test mode can run faster than real time |
| Errors | `thiserror` in libraries, typed variants the UI can match on (see §5) |
| Async | Only in `ride-trainer`, `ride-data`, `ride-record` I/O and `src-tauri`. `ride-core` stays sync and deterministic |
| Determinism | Everything seeded. Same inputs plus same seed equals byte-identical outputs, so scripted rides can be golden-tested |

## 2. Repository and tooling

```text
local-ride/
  Cargo.toml             workspace
  rust-toolchain.toml    stable, edition 2024
  crates/
    ride-core/           physics, graph, nav, gpx, engine, area types
    ride-trainer/        Trainer trait, ftms codec, simulator, BLE
    ride-data/           download, cache, area building
    ride-record/         ride log, recovery, FIT export
    ride-cli/            headless rides, area tools, FIT inspection
  src-tauri/             commands, events, settings, window
  ui/                    Svelte + Vite + TypeScript
  fixtures/              village map, GPX files, ride scripts
  cache/                 gitignored; areas, DTM tiles, ride logs live here
```

Crate rules:

- `ride-core`: no IO, no async, no networking, no Tauri, no clock. Pure data in, pure data out.
- `ride-trainer`: async allowed. The `ftms` and `sim` modules stay pure and sync; only `ble` touches the radio.
- `ride-data`, `ride-record`: async I/O behind traits so tests use fixture implementations.
- `src-tauri`: the only crate that knows Tauri exists. It translates commands and events into `ride-core` calls.

Third-party dependencies, kept short:

| Crate | Used by | For |
|---|---|---|
| `tokio` (rt, time, sync) | trainer, data, record, tauri | async runtime; `ride-core` never sees it |
| `btleplug` | trainer/ble | BLE on Windows, macOS, Linux |
| `serde`, `serde_json`, `toml` | all | settings, fixtures, scripts, area packs |
| `rusqlite` (bundled) | data, tauri | settings, area catalogue, ride summaries |
| `quick-xml` | core/gpx, record/fit | GPX parsing; FIT is binary, not XML |
| `georaster` | data | reading EA LIDAR GeoTIFFs |
| `ostn15` | data | WGS84 ↔ British National Grid, the correction §7 of the build plan asks for |
| `rtree2` or a simple grid | core/graph | spatial index for snapping and proximity |
| `thiserror`, `rand` (seeded), `tracing` | various | errors, determinism, logs |
| `proptest` (dev) | core | property tests |
| `tauri` 2 | src-tauri | shell |
| Svelte 5, Vite, TypeScript, MapLibre GL, Three.js | ui | screens, 2D and 3D |

Tooling tasks:

1. `cargo workspace` with the five crates and empty `lib.rs` files.
2. `rust-toolchain.toml`, `rustfmt.toml`, `clippy` defaults.
3. CI: GitHub Actions, matrix `[windows-latest, ubuntu-latest, macos-latest]`. Steps: `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test --workspace`, then UI: `npm ci`, lint, `vitest run`, `vite build`. No step may touch a live map service; tests use fixture sources (§4.2).
4. UI scaffold: Vite + Svelte + TS, Vitest, ESLint. Playwright later, only if UI tests need a real browser.
5. `.gitignore`: `target/`, `node_modules/`, `cache/`, `ui/dist/`.

## 3. Stage 0: prove the risky parts

Three independent spikes. Each ends with a pass/fail against the build plan's Stage 0 check.

### Spike A: control the KICKR CORE

Small Rust binary (`cargo run -p ride-cli -- spike ble`):

1. Scan for FTMS service `0x1826`; connect; discover services.
2. Subscribe: Indoor Bike Data `0x2AD2`, Machine Status `0x2ADA`, Control Point indication `0x2AD9`.
3. Request Control (`0x00`), Start (`0x07`), wait for success responses.
4. Send Set Indoor Bike Simulation Parameters; sweep −5% to +10%; read power back at 1 Hz.

Before coding, write the byte layout down from the Bluetooth FTMS specification (Indoor Bike Control Point) and check it against the build plan's example packet `11 00 00 5E 01 32 27` for 3.5%, no wind, Crr 0.005, drag 0.39. If spec and example disagree, the spec and the real trainer win; record the finding in `fixtures/` as a test vector.

**Pass:** resistance audibly changes with the sweep; power readback within ~5% of the Wahoo app's reading; clean disconnect with gradient set to 0%.

### Spike B: one real hill

1. Pick a hill near home with a known gradient (road sign or a previous GPS ride).
2. Download the matching EA 1 m DTM tile (data.gov.uk collection from build plan §7).
3. Sample along a line up the hill: WGS84 → BNG via `ostn15`, median of centre and ±1.5 m offsets, gradient over a 20 m window.
4. Output CSV; plot it (any plot tool).

**Pass:** mid-slope gradient within ±0.5 percentage points of the sign or GPS reference; no spikes above 5% on a smooth hill after the §7 cleaning steps.

### Spike C: Tauri + WebGL on Windows

Minimal Tauri 2 app with a Three.js rotating cube, on the bike-side Windows machine.

**Pass:** window opens, 60 fps, no console errors. macOS and Linux are optional for now (personal use, Windows first); revisit in Stage 6 if desired.

**Gate:** all three pass, or the plan changes now (§12 of the build plan).

## 4. Stage 1: simulated bike and engine

Built before Bluetooth. Everything else is developed against it.

### 4.1 `ride-core` modules

| Module | Contents |
|---|---|
| `physics` | force breakdown (gravity, rolling, air, brake), integration, steady-state helper for unit tests |
| `graph` | `Node`, `Segment { id, from, to, points: Vec<[f64; 2]>, tags }`, `Graph`, spatial index |
| `nav` | junction lookahead, exit ranking, selection lock, dead ends, U-turn, roundabout logic |
| `engine` | `Engine`, `RideConfig`, `RideAction`, `Snapshot`; the 20 Hz fixed step |
| `gpx` | parse to an intermediate `GpxTrack` (matching wired in Stage 4) |
| `area` | `AreaPack`: roads, nodes, elevations, gradients; load and save |
| `config` | rider settings (§6 defaults), gradient-feel settings, units |

Core shapes, deliberately small:

```rust
pub enum RideAction {
    SelectExit(i32),      // ← / → at a junction
    UTurn,
    GoHome,
    Pause, Resume,
    Brake(bool),
    Camera,
    Teleport { segment: SegmentId, at_m: f64 },  // debug only
}

pub struct Snapshot {
    pub position: [f64; 2],
    pub heading: f64,
    pub speed: f64,          // m/s, virtual
    pub power: f64,          // W delivered
    pub cadence: f64,
    pub gradient_ahead: f64, // true gradient over the next ~20 m
    pub distance: f64,
    pub junction: Option<JunctionView>,  // exits, names, chosen index
    pub trainer: TrainerStatus,
}
```

Engine API: `Engine::new(config, area, start)`, then `step(&mut self, dt, power_w, action) -> Snapshot`. No IO inside. The Tauri layer and the CLI both drive it the same way.

Physics rules from §6 encoded as tests: the steady-state table (±0.2 km/h), never rolls backwards, descent limit 70 km/h, brake force, wheel inertia.

### 4.2 `ride-trainer`

- `Trainer` trait exactly as §4 of the build plan.
- `ftms` module, pure and sync: `encode(ControlCommand) -> Vec<u8>` and `decode_bike_data(&[u8]) -> BikeData`. Bike Data flags parsed per field, bit 0 inverted (0 means speed present). Test vectors: the §4 example packet, a flags-heavy packet, truncated packets, garbage. Only one Control Point command outstanding is the caller's rule; the codec just encodes.
- `sim` module, the simulated bike:
  - `SimulationMode::DirectPower` (default) and `RiderModel`.
  - Rider model: effort, cadence and gear in; cadence drops on hills unless shifted or pushed harder; power delivered follows the gradient it was sent.
  - EMA smoothing on power, slight noise, fixed `StdRng` seed from the script.
  - Time scale 1×/2×/5×/10×/20× via the `,`/`.` keys; the engine receives scaled `dt`.
  - Fault injection as scripted events: drop data 3 s, disconnect, refuse control, delay replies 2 s, 2,500 W spike, malformed data. Each maps to a §5 fault-button behaviour.
  - The simulator sits behind the FTMS codec: it decodes the bytes the app would send to a KICKR and encodes Bike Data back, so test mode exercises everything except the radio.

### 4.3 Scripted rides (`ride-cli run`)

TOML schema as §5. Runner loads a fixture area, drives engine + simulator, applies steps by time / distance / junction id, applies faults, asserts the `expect` block, exits nonzero on failure. `--json` emits a trace for golden comparison; same seed must produce identical traces.

Fixtures to create in Stage 1:

- `fixtures/village`: hand-built graph, ~2 km of roads with a roundabout, a dead end, a one-way, a bridge over a crossing road, and a named hill. Written as a small Rust builder or GeoJSON, committed.
- `fixtures/scripts/hill-loop.toml`, `dead-end.toml`, `roundabout.toml`, `fault-disconnect.toml`.
- Two GPX files for Stage 4 to reuse.

### 4.4 Minimal window (`src-tauri` + `ui`)

- Tauri 2 app, single window, Svelte UI.
- Snapshot channel at 20 Hz (`tauri::ipc::Channel`); UI interpolates between snapshots to screen refresh.
- Ride screen: the fixture graph drawn as lines (MapLibre with a GeoJSON source, no basemap tiles needed yet), rider marker, power/speed/gradient readouts.
- Debug panel (F1): raw and smoothed elevation, true/scaled/sent gradient, force breakdown, current segment and distance along it, next junction and chosen exit, last messages both directions as decoded values and hex, teleport (click a road), gradient override.
- Keyboard map exactly as §5: simulator keys (arrows, 1–5, 0, Space, S, `[`/`]`, `-`/`=`, M, `,`/`.`) only in test mode; ride keys (←/→, B hold, U, H, P, C, F1) with any trainer. Window blur releases all held keys. Keys ignored while a text field has focus.

### 4.5 Acceptance (build plan §12, Stage 1)

- Ride the fixture network from the keyboard; free roam works; junction choices work.
- Steady speeds match the §6 table within ±0.2 km/h in unit tests.
- Scripts repeat exactly; golden traces green in CI.
- All six fault buttons behave as the §5 table says.

## 5. Stage 2: real roads

### 5.1 Home and first run

- First-run screen: weight, trainer choice (KICKR or simulated), home location.
- Home search: postcode via Nominatim (personal use, rate-limited, results cached in SQLite), or click the map; confirm the exact road; snap to nearest rideable segment; choose starting direction. Stored locally only.
- Nominatim sees the query; acceptable for personal use, noted in §10 of the build plan.

### 5.2 Area download (`ride-data`)

- `Source` trait: `roads(bbox)`, `elevation(bbox)`. Implementations: `OverpassSource`, `EaLidarSource`, `CachedSource`, and a fixture source for tests. Ride code never calls a service directly, so the source can change (§7 of the build plan).
- Tiles ~5 km. Default area 10 km radius, 5–25 km configurable. Whole tiles requested, never a radius centred exactly on home (§10 privacy).
- Overpass query: all `highway` ways in the bbox; filtering happens at graph build (exclude motorway, private, steps, footpaths; include bridleways only if the setting is on). Permanent cache under `cache/areas/<tile-id>/`; manual refresh button in settings.
- Background prefetch of the next tile when within 2 km of the edge (§7).
- DTM: EA 1 m GeoTIFF tiles stored raw in cache; catalogue (tile id, bbox, source, date) in SQLite; viewer and delete button for cached areas.

### 5.3 Graph build

Pipeline, in order, per §7 of the build plan:

1. Split ways wherever they meet another way or a node.
2. Keep tags: one-way, bridge, tunnel, layer, name, class, surface, roundabout, junction.
3. Never join roads crossing at different levels (bridge/tunnel/layer mismatch).
4. Merge segments under ~10 m and collapse complex junctions into one decision node.
5. `junction=roundabout` becomes one node with its exits.
6. Resample every 5 m.
7. Attach elevation (§5.4), compute gradients.
8. Build spatial index; save `AreaPack`.

Map fixtures (§13) exercised as unit tests: bridge over crossing road, roundabout, dual carriageway (two carriageways, no mid crossing), dead end, one-way pair.

### 5.4 Elevation and gradient

1. WGS84 → BNG via `ostn15` before sampling the DTM grid.
2. Sample road centre and ±1.5 m; take median.
3. Bridges and tunnels: interpolate between the two ends.
4. Remove isolated spikes (single-sample outliers against neighbours).
5. Smooth along the continuous road, 30 m window to start — never per segment, or junctions jump.
6. Equalise heights of all roads at a junction node.
7. Gradient over ~20 m; flag above 25% for inspection and clamp.

**Reality check task (before any 3D work):** compare three known local hills against a previous GPS ride or road signs, using the debug panel's raw/smoothed display.

### 5.5 Ride UI, 2D (Stage A)

- MapLibre GL with a GeoJSON source built from the `AreaPack`; no external tile server, so riding is fully offline once cached.
- Rider marker rotating with heading; route line; junction panel from 150 m out with road names and arrows; selection locks 10 m before the node; elevation-ahead strip.
- Navigation rules (§8): default exit = same road name, then straightest; no input always rides on; dead end turns round automatically; roundabout: choose exit, travel clockwise (UK); one-ways obeyed.
- End-of-map: clear marker and a U-turn offer when the prefetch tile is missing.

### 5.6 Acceptance (build plan §12, Stage 2)

- In test mode, ride 10 km from home with at least 10 turns.
- Kill the app, relaunch, ride the same area again fully offline.
- Known hills look right: debug gradients match signs/GPS within the Spike B tolerance.

## 6. Stage 3: real trainer

### 6.1 `BleTrainer`

State machine: `Idle → Scanning → Connecting → Discovered → Subscribed → ControlHeld → Running`, with `Lost → Reconnecting` from any state.

Typed errors the UI can act on:

| Error | UI behaviour |
|---|---|
| `ControlHeldByOther` | "Close Zwift or the Wahoo app", retry button |
| `BluetoothOff` / `AdapterMissing` | instruction text, no retry loop |
| `DeviceGone` | banner, reconnect with backoff |
| `MalformedResponse` | log, ignore, keep riding on last data |

Connection sequence per §4: subscribe, Request Control, Start, simulation parameters as gradient changes, 0% then disconnect on finish. Machine Status (`0x2ADA`) watched for control loss; Bike Data watchdog at 3 s silence triggers the fade sequence.

### 6.2 Feel pipeline

Engine gradient target → look ahead 0.5 s (tunable) → scale by gradient-feel slider → rate-limit 2 percentage points/s → clamp to machine's reported range → send at most 2 Hz, only when the change exceeds a small epsilon. All parameters in settings; the debug panel shows true/scaled/sent side by side so tuning is visible.

### 6.3 Reconnect and loss

Per §4: hold last power 1 s, fade over 2 s, banner, retry 1/2/5/10 s, auto-pause at zero virtual speed, on reconnect request control again and resend gradient.

### 6.4 Acceptance (build plan §12, Stage 3)

- Complete a 45-minute ride on the real KICKR CORE.
- Pull the trainer's power mid-ride: fade, banner, reconnect, gradient restored, no crash.
- Gradient changes feel smooth at 50% feel: no visible step jumps.

## 7. Stage 4: recording, GPX, take me home (this is v1)

### 7.1 Recorder (`ride-record`)

- Ride log: one append-only file per ride under `cache/rides/`. Header record (magic, version, start wall-clock, config, area id), then fixed-size records at 1 Hz: monotonic elapsed ms, position, elevation, distance, speed, power, cadence, gradient sent, trainer state. CRC per record. fsync each record so a crash loses at most ~1 s (check demands ≤ 2 s).
- At test time scales, record simulated time (§10).
- Recovery: on launch, scan for headers without a finish record; offer "resume" or "save unfinished". Resume continues distance and elapsed time.
- SQLite holds ride summaries (id, start, distance, duration, climbing, avg power, simulated flag).

### 7.2 FIT export

- Hand-rolled minimal FIT writer, ~300 lines: file header, device info (product "local-ride"; simulator rides use "local-ride simulator" and are always Strava-upload-disabled per §5), lap, record messages (semicircle positions, altitude, distance, speed, power, cadence), record and file CRCs. Sport marked as cycling; virtual flagged per FIT SDK.
- Validate: decode round-trip with an independent decoder (`fitcsvtool` or `fitparser`), then one real manual Strava upload per release (§13 hardware checklist).
- Summary screen: track drawn over the area, distance, time, climbing, average power, export button, and the "trim first/last 200 m" option (§10).

### 7.3 GPX

- Parse tracks and routes, multi-segment files (`quick-xml`).
- Preview before riding: distance, climbing, profile sparkline.
- Matching: sample the line every ~15 m; candidates = segments within 30 m; score = distance + heading alignment + continuity with the previous match. Highlight unmatched parts before starting.
- Not starting at home: offer "Ride to the start" (routed) or "Start there".
- Unmatched sections become temporary polyline roads; turns preselected; choosing another way switches to free ride with "Return to route"; at the end, carry on or finish.
- Use our elevation, never the GPX heights (§8).

### 7.4 Take me home

- Dijkstra on the graph from current node to home node (small graph; no need for A*).
- Preselect each turn along the route; a chosen exit off-route triggers a reroute; arriving at the home node offers to finish.

### 7.5 Acceptance (build plan §12, Stage 4)

- Kill the app mid-ride: lose no more than 2 seconds of recording.
- Strava accepts the exported FIT (manual upload).
- Five varied GPX files ride correctly: flat loop, mountain route, route with an unmatched section, multi-segment, and one not starting at home.

## 8. Stage 5: 3D

- **Stage B first:** pitched MapLibre with terrain and simple buildings. Cheap trial; measure whether it earns Stage C.
- **Stage C:** Three.js world per §9: terrain chunks ~250 m with distance LOD; road surfaces over smoothed terrain with the rider on the left; buildings from map outlines, estimated heights where untagged; hedges, verges, walls, trees, fields instanced from a fixed seed; fog; moving coordinate origin to fight float jitter; low/medium/high presets.
- Performance: 60 fps on the main machine, 30 fps on low.
- Acceptance: 20 km ride with no visible gaps, no jitter, no steadily growing memory.

## 9. Stage 6: packaging and extras

- Rename before anything public (§1 name conflict).
- Tauri bundle for Windows: NSIS installer or plain MSI; personal use means signing/notarisation is optional.
- Update check: skip for personal use, or a simple "new version available" link.
- Then pick from the §15 backlog; first candidates: heart-rate strap, roads-ridden map.

## 10. Test strategy (build plan §13, made concrete)

| Level | Tooling | What |
|---|---|---|
| Unit | `cargo test` | physics table, FTMS vectors, gradient smoothing, GPX parse, graph build rules |
| Property | `proptest` | position always on the graph; distance never decreases; all outputs finite; no panics on random action sequences |
| Map fixtures | committed fixtures | bridge, roundabout, dual carriageway, dead end, one-ways |
| Scripted rides | `ride-cli run` + golden traces | journeys, faults, GPX following, exact repeatability |
| UI | Vitest (+ Playwright later) | keymap, focus loss releases keys, junction display, debug panel values |
| Hardware | manual checklist | KICKR checklist before each release |

CI runs all of the above on all three OSes. No CI step calls a live map service.

## 11. Task order

Dependencies only; parallel where not listed after a gate.

1. Workspace, toolchain, CI, UI scaffold (§2 tasks 1–5).
2. Stage 0 spikes A, B, C — in parallel. **Gate.**
3. `ride-core`: physics + tests, then graph + nav + engine.
4. `ride-trainer`: ftms codec, simulator, faults; `ride-cli run` scripted rides + fixtures/village.
5. Minimal Tauri window, 20 Hz channel, keyboard map, debug panel. **Stage 1 gate.**
6. `ride-data`: Source trait, Overpass + EA LIDAR sources, cache, tile prefetch.
7. Graph build + elevation pipeline + AreaPack; map fixtures green.
8. Home first-run UI; 2D ride UI; junction navigation; offline check. **Stage 2 gate.**
9. `BleTrainer`, feel pipeline, reconnect; hardware ride. **Stage 3 gate.**
10. Recorder + recovery; FIT writer + summary; GPX + take me home. **Stage 4 gate = v1.**
11. Stage B pitched-map trial, then Stage C Three.js world.
12. Packaging; rename; backlog.

## 12. Decisions deferred to build time

Not blockers; decide at the stated point.

| Decision | When | How |
|---|---|---|
| Area pack binary format (bincode vs custom) | Stage 1 | pick by load speed on a 25 km area |
| FTMS byte layout confirmation | Spike A | spec + real trainer; commit corrected vectors |
| Gradient feel lookahead and rate | Stage 3 | tune on the bike, values in settings |
| FIT writer: hand-rolled vs crate | Stage 4 | hand-roll first; switch if CRC or decoder pain |
| Stage B worth doing before C | Stage 5 | measure the pitched map against the Stage C effort |
| Geocoder: Nominatim vs cached alternatives | Stage 2 | fine for personal use; revisit if ever public |
