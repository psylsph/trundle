# AGENTS.md — Trundle

Desktop cycling app: a Tauri 2 + Svelte window that drives a Wahoo KICKR CORE
over FTMS so trainer resistance follows real road gradient. Windows first,
home in England, personal use, no server/accounts/multiplayer, ERG and
workouts being built (PLAN.md §8). Read `README`-style orientation here before changing anything.

## Plans and precedence

Two docs at the repo root. `PLAN.md` is the stable spec: product shape,
physics spec (§6), graph rules (§7), riding rules (§8), engineering
conventions (§3). `ROADMAP.md` carries the priority order, live status, the
stage table and the spike validation record. Read the relevant section
before work.

The app is **Trundle** (formerly local-ride). Its identifier is
`local.trundle`; `src-tauri/src/migrate.rs` moves a data dir left under an
earlier identifier on first start. Never put the owner's account handle in
identifiers, paths or anything else the app writes. Crates are `ride-*`.

## Layout

| Path | What it is |
| --- | --- |
| `crates/ride-core/` | Physics, road graph, nav, engine, GPX, path search, generated routes, friends/ghost, climbs and sprints to race (`stretch`), holding a power (`workout`), area types. Pure: no IO/async/clock/networking/Tauri. |
| `crates/ride-trainer/` | FTMS codec (`ftms`, pure/sync), simulator (`sim`), trainer state machine over a `Link` (`driver`, no radio), heart rate strap (`heart`, no radio), Spike A program + `BtleLink`/`BtleHeart` (`ble`; the only module that touches the radio). |
| `crates/ride-data/` | Coordinate transforms, DTM sampling, 5 km tile grid, `Source` trait + OpenStreetMap (`extract`)/EA LIDAR sources, persistent cache + SQLite DTM catalogue, edge prefetch, and the graph build (`graphbuild`: OSM→`Graph` topology + §5.4 elevation/gradient + `build_area` → `AreaPack`). |
| `crates/ride-record/` | Ride log (`log`: one checksummed file per ride), writer thread (`recorder`), past and unfinished rides and summaries (`rides`), FIT export (`fit`). Rides from elsewhere: readers (`read`: FIT, GPX, TCX), the import (`import`), `history/` in the data dir (`history`). Zips of many of those for the backup (`bundle`). Training load of every ride (`fitness`), from figures kept in `measured.sqlite`. `--example look_in -- <zip>` tries a real copy, printing counts only. |
| `crates/ride-backup/` | Copies to the rider's own Google Drive and back: what to send (`sync`), Google's sign-in and files (`google`), a cloud in memory for tests (`pretend`). `src-tauri/src/backup.rs` picks the files and the times. |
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
Windows and Ubuntu (macOS is out of CI for now, matching release.yml). **No CI step may call a live map service.** Tests read `fixtures/`
only.

## Before pushing to GitHub

**MUST run Clippy on all Rust code before pushing to GitHub** — that is, across
the entire workspace and all targets, not just the changed crate. Also run the
full applicable test suite before every push; do not push with failing or
incomplete checks.

- Rust:
  ```sh
  cargo fmt --check
  cargo clippy --workspace --all-targets -- -D warnings
  cargo test --workspace
  ```
- UI, when UI code changes:
  ```sh
  cd ui && npm run lint && npm run test:run && npm run build
  cd ui && npm run test:layout   # when layout is affected; use WebKitGTK
  ```
- Review `git status` and the diff; include only intended changes. Never commit
  `cache/`, the rider's home location, or unrelated local edits.
- If a check fails or cannot be run, do not claim it passed; fix it or report
  the limitation.
- Keep commits small and focused. Follow the CI rule: no live map service;
  tests read only `fixtures/`.

## Releasing a version

When the rider says "publish" or "release", they mean all of this, not only a push.
Pushing to `main` alone publishes no app (it does update the website, `site/`).

1. Pick the number: new features raise the middle one (1.0.0 → 1.1.0), fixes alone
   the last (1.1.0 → 1.1.1). **After 1.2.0 comes 2.3.0**, whatever is in it, so that
   Trundle and the Microsoft Store have the same number from then on.
2. Put it in every place:
   - `Cargo.toml` (`[workspace.package]`) and `src-tauri/tauri.conf.json`, which must
     agree or the release stops; then `cargo update --workspace --offline` for `Cargo.lock`.
   - `ROADMAP.md`: the "Status as of" line (date too) and stage table row 12.
   - `CHANGELOG.md`: "Not Yet Released" becomes `## X.Y.Z (date)`. Between releases,
     every change a rider would notice is added under "Not Yet Released".
   - `store/listing.md`: the title. Read the rest, certification notes above all: it
     must match the app's present screens.
   - `site/privacy.html`: only if what the app sends or keeps has changed.
3. Run every check in "Before pushing to GitHub", commit as "Version X.Y.Z", push, and
   wait for CI to pass.
4. `git tag vX.Y.Z && git push origin vX.Y.Z`. `release.yml` builds the installers and
   makes the release public only once all are there. Watch it to the end, then check
   that `gh release view` lists the MSI, MSIX, deb, rpm and AppImage. The MSIX step is
   allowed to fail without stopping the release, so look for it.
5. The Microsoft Store is by hand: the rider uploads the `Windows-Store-MSIX` file in
   Partner Center, with "What's new" from `CHANGELOG.md`. The Store's version is the same
   with `.0` after it. Up to 1.2.0 it was one major number higher (2.2.0.0), so
   `scripts/prepare-msix.py` takes nothing below 2.3.0.

Never move or reuse a tag that has been pushed: fix the fault and release the next number.

**Google Drive backup** needs Google's client file built in, never committed: releases take it from
the repo's `TRUNDLE_GOOGLE_CLIENT` secret (the release stops without it), builds at home from
`~/.config/trundle/google-client.json`. Other builds have no Backup button. Tests use a pretend
Google; none may call the real one.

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

## Data routes (detail in PLAN.md §7; validation record in ROADMAP.md)

- EA LIDAR requests are capped at **50 MB**, so download 2.5 km blocks
  (26 MB), never a whole 5 km tile.
- The webview may only read files under the data dir's `dem/` (Tauri's asset
  protocol, allowed in `run()`); anything else loaded by path fails silently.
- The 3D ground is levelled to each road's own heights (`dem::level_roads`): its
  points are ~6 m apart, too coarse for the gap where a road passes under a
  railway. Raise `dem::REVISION` when tiles are drawn differently, or old ones stay.
- Road heights are smoothed as a continuous line (`graphbuild::smooth_chain`), never
  as a mean of points: points 5 m apart sit on the window's ends, and rounding made
  steps on every slope. Raise `loader::REVISION` when built maps change.
- Heights for the far hills are kept beside each raster (`*.far`, `scene::far_block`).
- Read height rasters in blocks as big as their own chunks (`dtm::CACHE_PX`, 512) and keep
  few open: smaller ones read a map many times over, which hammers the disk.
- Ground tiles go through `ground.ts`, not MapLibre's own loader: its worker canvas makes
  WebKitGTK now and then swap two tiles' pictures, which drew cliffs beside the road.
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
- OSM comes as one file of England from Geofabrik (`extract`, 1.7 GB, kept as
  `areas/england.osm.pbf`; rider's choice, 2026-12-31, as Overpass was too often busy).
  Cutting reads the whole file, so ask for many tiles at once (`extract::fill`), never one
  by one. A refresh fetches it again only if it is over a week old.
  It comes with the first map made, not at install. Tiles without heights that no map uses
  are deleted at start (`areas::tidy`): they can be cut again. Heights are never deleted
  unasked. To test without the
  download, hard-link a copy into `<TRUNDLE_DATA>/areas/`.
- Buildings OSM lacks come from OS OpenMap Local (`openmap`): a zip per 100 km
  square, of which only `_Building.shp` is fetched by byte range (47 MB for SU) and
  kept in `areas/`. An OS building is left out if any OSM one overlaps it.
- A route off the map gets a map of its own (`routes/<name>.map/`, blocks within 1 km of
  the line), never joined to home's `area/`. During a ride use `AppState::map_dir`, not
  `area_dir`, which is always home's.
- A route is known by its file's name (`name`: rides, maps and settings refer to it) and
  shown by its `title` (`routes::title`: the rider's own in `routes/titles.json`, else the
  one in the GPX, tidied). Never rename the file.
- Garmin's copy (`ride_record::import`): most of its FIT files are not activities, and nothing says
  which file is which line of its lists, so they are matched by time. Lists are in cm and ms. File
  names hold the account's email address: never show or keep them. One ride is often there twice, from
  a watch and an app; the fuller is kept, and only if it covers most of the other. All-nought power
  means no power meter. Never commit or print what is in the rider's copy.
- komoot's API is for partners only and its terms allow only its own export: never sign in
  to it or read it from the app. `routes::Downloads` waits for the browser's GPX file.
- On Linux the app picks the graphics card itself (`src-tauri/src/gpu.rs` sets `DRI_PRIME`
  at start): a monitor on the motherboard otherwise means the slow built-in graphics.
  `DRI_PRIME=0` turns that off.
- `ui/src/lib/britain.json` (coast, roads, towns) is made by `scripts/britain.py`.
- Settings the screens remember go through `keep()` (`ui/src/lib/choices.ts`), not
  `localStorage` alone: dev, installed and release copies each have their own web storage.
- Pavements (`pavements`): OSM `sidewalk` tags, else street lights and houses near the
  road. LIDAR cannot tell which side a kerb is on (tried). The rider's corrections are
  in `areas/pavements.json` in the data dir: `{ "Road Name": "north" }`, or `east`,
  `south`, `west`, `both`, `none`. Never commit that file.
- `fixtures/overpass/` is OSM road geometry captured from Overpass, for tests.
- Validated on Hardknott Pass: DTM summit 393.4 m vs published 393 m; cleaned
  max grade +25.3 % (BBC's "25 %" figure); LiDAR strip-seam sawtooth fully
  removed by the cleaning pipeline.

## Status (detail in ROADMAP.md)

All v1 features are built and ridden. `ROADMAP.md` gives the current version and carries the
stage table, the priority order (P0 bike gates → P1 gaps → P2 backlog) and
the spike validation record. The home-hill reality check (P0) passed on
2026-12-31; Stage C (Three.js scenery, `ui/src/lib/world/`
+ `ride-data::scene`) is finished, its Windows check included.

Never commit the rider's home location: it lives in the app data dir
(`TRUNDLE_DATA` overrides) or gitignored `cache/`.

Git: public repo `psylsph/trundle` on GitHub (`origin`, branch `main`).