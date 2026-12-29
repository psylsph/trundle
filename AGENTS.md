# AGENTS.md — Trundle

Desktop cycling app: a Tauri 2 + Svelte window that drives a Wahoo KICKR CORE
over FTMS so trainer resistance follows real road gradient. Windows first,
home in England, personal use, no server/accounts/multiplayer, no ERG mode
in v1. Read `README`-style orientation here before changing anything.

## Plans and precedence

One planning doc at the repo root — `PLAN.md` (merged from the old
`local-ride-plan.md`, `implementation-plan.md` and `SPIKES.md`, which are
deleted; history still has them). Read the relevant section before work:
product shape, physics spec (§6), graph rules (§7), riding rules (§8),
engineering conventions (§3), spike findings and live status (§11).

The app is **Trundle** (formerly local-ride). Its identifier is
`local.trundle`; `src-tauri/src/migrate.rs` moves a data dir left under an
earlier identifier on first start. Never put the owner's account handle in
identifiers, paths or anything else the app writes. Crates are `ride-*`.

## Layout

| Path | What it is |
| --- | --- |
| `crates/ride-core/` | Physics, road graph, nav, engine, GPX, path search, generated routes, friends/ghost, area types. Pure: no IO/async/clock/networking/Tauri. |
| `crates/ride-trainer/` | FTMS codec (`ftms`, pure/sync), simulator (`sim`), trainer state machine over a `Link` (`driver`, no radio), heart rate strap (`heart`, no radio), Spike A program + `BtleLink`/`BtleHeart` (`ble`; the only module that touches the radio). |
| `crates/ride-data/` | Coordinate transforms, DTM sampling, 5 km tile grid, `Source` trait + Overpass/EA LIDAR sources, persistent cache + SQLite DTM catalogue, edge prefetch, and the graph build (`graphbuild`: OSM→`Graph` topology + §5.4 elevation/gradient + `build_area` → `AreaPack`). |
| `crates/ride-record/` | Ride log (`log`: one checksummed file per ride), writer thread (`recorder`), past and unfinished rides and summaries (`rides`), FIT export (`fit`). |
| `crates/ride-cli/` | `ride-cli spike ble` / `spike hill`; `run <script.toml>` scripted rides; `build-village` writes the fixture area pack. |
| `ui/` | Svelte 5 + Vite + TS app: connection screen, 20 Hz frame channel, keyboard map (`lib/keys.ts`), offline MapLibre map (`lib/MapView.svelte`), debug panel. |
| `src-tauri/` | Tauri 2 shell — the only crate that knows Tauri exists. 20 Hz tokio loop steps the engine, speaks FTMS bytes to the sim, pushes frames over an IPC channel. |
| `fixtures/` | Committed test data: `ftms/` (byte layout + vectors), `dtm/` (Hardknott profile), `overpass/` (cached OSM geometry), `village/` (hand-built area pack + ride script). |
| `cache/` | Gitignored runtime data (DTM GeoTIFFs etc.). Never commit; never read in tests. |

## Commands

```sh
cargo fmt
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run -p ride-cli -- spike hill <tile.tif> --line "<BNG line>"
cargo run -p ride-cli -- build-village   # writes fixtures/village/pack.bin
cargo run -p ride-cli -- run fixtures/village/hill-loop.toml
cargo run -p ride-cli -- build-area "lat,lon" --radius-km 10   # live services, into cache/
cargo run -p ride-data --example tilebox -- --margin-m 300 <lat,lon ...>
cd ui && npm run lint && npm run test:run && npm run build
cd ui && npm run test:layout   # measures the screens in WebKitGTK (python3-gi, xvfb)
./scripts/run.sh               # Linux: rebuild and start this checkout
./scripts/install-desktop.sh   # Linux: build + desktop icon / menu entry
powershell -ExecutionPolicy Bypass -File scripts/install-desktop.ps1   # Windows: build + desktop shortcut
```

CI (`.github/workflows/ci.yml`) runs exactly those plus the UI scripts on
three OSes. **No CI step may call a live map service.** Tests read `fixtures/`
only.

## Conventions

- UI labels, buttons, headings, menu choices and tooltips use Title Case (small
  words like "a", "the", "of", "to" stay lower case). Full sentences and units
  stay as normal.
- Check layout in WebKitGTK (`test:layout`), not Chrome: it draws form controls
  differently. `select` is styled in `App.svelte` because its own menu list
  clips the text.
- `ride-core` is sync and deterministic: `f64` floats, metres / m·s⁻¹ / watts
  internally, WGS84 only at edges, `thiserror` typed errors, seeded for golden
  tests. Same inputs + same seed ⇒ byte-identical outputs.
- `ride-trainer::ftms` and `ride-trainer::sim` stay pure/sync; only `ble.rs`
  touches the radio. Trainer logic goes in `driver.rs`, tested with a
  simulator-backed `Link`, never in `ble.rs`.
- Gradient feel: the slider is the share of the true gradient sent to the
  trainer (100 % = real hill, default 50 %).
- FTMS decoding follows spec Table 4.10 literally: **only bit 0 of the flags
  is inverted**; Total Distance is UINT24; Resistance is raw UINT8; bit 8 gates
  expended energy. See `fixtures/ftms/byte-layout.md` §7 for open questions.
- Coordinates: use `lonlat_bng` wrapped by `ride-data::coords` (there is no
  `ostn15` crate); GeoTIFFs via `georaster`.
- Geometry work happens in BNG metres; segments are directed; one-ways are
  respected in `Graph::outgoing_at`.
- Plots: no matplotlib in this environment — hand-roll SVG in Python if a
  picture is needed (see `fixtures/dtm/hardknott-profile.svg`).
- Commits: small and focused per milestone.
- Git: **always work on `main`** — make all changes directly on `main` unless
  specifically told not to (no feature branches unless asked).

## Data routes (detail in PLAN.md §7/§11.1)

- EA LIDAR requests are capped at **50 MB**, so download 2.5 km blocks
  (26 MB), never a whole 5 km tile.
- The webview may only read files under the data dir's `dem/` (Tauri's asset
  protocol, allowed in `run()`); anything else loaded by path fails silently.
- The 3D ground is levelled to each road's own heights (`dem::level_roads`): its
  points are ~6 m apart, too coarse for the gap where a road passes under a
  railway. Raise `dem::REVISION` when tiles are drawn differently, or old ones stay.
- MapLibre 6 needs `setWorkerUrl` (see `MapView.svelte`) or the map is blank.
- MapLibre 6 filter shapes bite at `addLayer` time: `['in', expr, ['literal', [...]]]`
  for the haystack, but `!in` is legacy-only (`['!in', 'prop', 'v1', ...]`, string
  property). A throw here crashes the Svelte effect flush — locked GUI, dead
  buttons. Shapes pinned in `ui/src/lib/mapLayers.ts` + test.
- MapLibre 6 fires `moveend` synchronously when one camera move interrupts
  another, so an `easeTo` inside `moveend` recurses forever and locks the app
  (seen switching to 2D). Guard with `m.isMoving()`.
- EA LIDAR DTM 1 m via GeoServer **WCS 2.0.1 GetCoverage**; axis labels are
  **E/N** (EPSG:27700), not long/lat; needs a `User-Agent` header; coverage id
  and bbox recipe in `PLAN.md`.
- If overpass-api.de cannot be reached, `OverpassSource` switches to
  overpass.private.coffee (rider's choice, 2026-12-29: that operator then sees the
  area's bounding box). A busy reply does not switch.
- OSM road geometry via Overpass, cached permanently in `fixtures/overpass/`;
  overpass-api.de returns 406 without `User-Agent` and `Accept: application/json`.
- Validated on Hardknott Pass: DTM summit 393.4 m vs published 393 m; cleaned
  max grade +25.3 % (BBC's "25 %" figure); LiDAR strip-seam sawtooth fully
  removed by the cleaning pipeline.

## Status (§11 task order)

1. ✅ Workspace, toolchain, CI, UI scaffold.
2. ⏳ Stage 0 spikes: B done on real EA data; A (BLE) sweep ran on the real KICKR
   on 2026-12-29, rider confirmed the feel; **Wahoo app power check still open**; C
   (Windows Tauri) not run. Tracked in `PLAN.md` §11.
3. ✅ `ride-core`: physics, graph, nav, engine, area pack, settings. (`gpx`
   lands with Task 10 per §11.)
4. ✅ `ride-trainer`: FTMS codec both directions, simulator (DirectPower +
   RiderModel + six faults), `Trainer` trait; `ride-cli run` scripted rides
   with `fixtures/village` and an integration test that checks determinism.
5. ✅ Stage 1 gate: `src-tauri/` shell (20 Hz loop, `RideCmd` IPC, message
   ring, gradient override + fault injection) and the full UI (connection
   screen with TEST MODE badge, keyboard map, junction banner, debug panel,
   offline map). Golden-trace test compares serialised bytes — serde_json's
   float parser is not correctly rounded, so struct round-trips lose a ULP.
   (It also normalises CRLF→LF first: git checks the fixture out CRLF on
   Windows, serde_json emits LF.)
6. ✅ Task 6 `ride-data` data layer: `Source` trait (`roads`/`elevation`),
   `OverpassSource` (all `highway` ways — needs `User-Agent` +
   `Accept: application/json` or the server returns 406), `EaLidarSource`
   (GeoServer WCS 2.0.1, `E`/`N` axis labels), the 5 km `tiles` grid with
   prefetch decisions, `AreaCache` (`cache/areas/<tile-id>/` + SQLite DTM
   catalogue: tile id, bbox, source, date) and `CachedSource` (write-through,
   manual refresh, "next tile within 2 km of the edge" prefetch), and
   `FixtureSource` for tests. Filtering (motorway/private/steps/footpath out,
   bridleway opt-in) lives in `RoadFilter`, applied at graph-build time. No
   test touches a live service.
7. ✅ Task 7 graph build + elevation + `AreaPack` (`graphbuild`): split ways at
   junctions/touches/crossings (same layer only — bridges pass over), carry
   tags, `junction=roundabout` → one-way ring, resample 5 m, merge segments
   under 10 m through degree-2 nodes (§5.3 step 4). `attach_elevation` (§5.4):
   median-sample centre ±1.5 m, interpolate bridges/tunnels, drop spikes, smooth
   along continuous roads (30 m window, unbiased ghost-point ends), equalise
   junction heights, grade over ~20 m and clamp/flag >25 %. `build_area` is the
   pure entry point that assembles and validates an `AreaPack`. The five §13
   map fixtures (bridge, roundabout, dual carriageway, dead end, one-way pair)
   plus elevation/merge tests are green. **Reality check still to do (§5.4):**
   compare three known local hills against GPS/signs via the debug panel before
   any 3D work.

8. ⏳ Task 8 code done: first run (weight, radius, postcode/coords search,
   click your road, direction), `loader` (2.5 km DTM blocks, saved pack,
   offline relaunch), 2D ride UI, junction panel with look-ahead past
   pass-through nodes and roundabout exit choice, elevation strip, end-of-map
   U-turn. Stage 2 gate: 10 km / 10-turn ride done 2026-12-29; **open:** the home
   hill check. Live extension of a running area is built (`grow_map` in the
   shell: within 2 km of the edge more map is downloaded and swapped in
   mid-ride). Not built: cached-area viewer/delete screen.

9. ✅ Task 9 code done; first ride through the app on the real KICKR 2026-12-29,
   including unplug and self-reconnect (see `PLAN.md` §11.1): `FtmsTrainer` +
   `BtleLink`, reconnect/fade/auto-pause, power sanity filter, trainer choice
   and feel slider in the app. Stage 3 gate met 2026-12-29
   (56-minute ride).

10. ⏳ Task 10 started: every ride is recorded at 1 Hz to `rides/` in the app
   data dir (synced each second, no samples while paused); after a crash the start
   screen offers to carry on or save. Checked on Windows by killing the app
   mid-ride: under 1 s lost. Past rides screen exports FIT to Downloads (`exports/`
   under `TRUNDLE_DATA`), by default without the first and last 200 m; tests read
   it back with `fitparser`. Strava accepted an upload on 2026-12-29. Summary screen
   (figures worked out from the log) and GPX routes (`ride-core::gpx`, saved in
   `routes/`; what is left out is in `PLAN.md` §8) built. Also built:
   take me home (`home`), generated routes (`generate`), riding friends and the
   ghost of a past ride (`company`); see `PLAN.md` §8 and §14.

11. ⏳ Stage B (§8) code done, first check due on the next ride: pitched MapLibre
   with terrain rendered from the cached EA LIDAR DTM into Mapbox terrarium
   DEM tiles (`ride-data::dem` → `dem_tiles`, served from the data dir),
   building and woodland extrusions fetched from Overpass per 5 km tile
   (`ride-data::overlays`; missing tiles are retried during a ride, with a
   banner), sky, and a heading-up camera in both
   flat and tilted views; 3D toggle on the ride screen. Trees, hedges and
   real shadows are Stage C (Three.js) — a Blender glTF tree fits there.
   The elevation strip's vertical scale eases instead of re-normalising every
   frame, which stopped it flickering.

Heart rate (backlog item, brought forward): ✅ matched the rider's watch
on a 1:20 KICKR ride on 2026-12-29, with no trainer drop-outs. **Open:** readings
stopped once from 0:16 to 0:44, cause unknown; strap events are now shown in the
debug panel and saved as notes in the ride log to explain the next one. Optional on the start screen; `HeartMonitor` finds and reconnects the
strap in its own task, so it never holds up a ride. Saved in the ride log (older
logs without it still read) and FIT; the simulated bike can have a made-up heart.

Setup saves the chosen place as a draft (`Store::save_draft`) before downloading, so
a failed download or closed app does not lose it; confirming the road clears it.

Never commit the rider's home location: it lives in the app data dir
(`TRUNDLE_DATA` overrides) or gitignored `cache/`.

Git: public repo `psylsph/trundle` on GitHub (`origin`, branch `main`).