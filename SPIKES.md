# Stage 0 spike findings

Records the three Stage 0 spikes from `implementation-plan.md` §3 and the gate
decision. Status as of the first working tree: the code side of all three is
built; A and C need the bike-side hardware, B needs a home hill with a known
gradient.

| Spike | What it proves | Status |
|---|---|---|
| A | KICKR CORE controllable over FTMS (resistance sweep, power readback, clean disconnect) | control, sweep and disconnect work on the real trainer, rider confirmed the feel; Wahoo app power check pending |
| B | EA 1 m DTM gives gradients that match the road | pipeline + real-tile run done; home-hill ±0.5 pp check pending |
| C | Tauri 2 + WebGL runs on the Windows bike machine | pending hardware |

## Spike A — BLE control of the KICKR CORE

Program: `cargo run -p ride-cli -- spike ble` (options: `--scan-secs`,
`--min-pct`, `--max-pct`, `--step-pct`, `--hold-secs`).

What it does: scan for the FTMS service (8 s default) → connect → subscribe to
Indoor Bike Data → sweep resistance −5 % → +10 % in 2.5 % steps, holding each
point 4 s while reading power back → check every `ControlResponse` result code →
disconnect at 0 %.

The FTMS codec it rides on (`crates/ride-trainer/src/ftms.rs`) is unit-tested
against spec-derived vectors in `fixtures/ftms/test-vectors.toml`. The byte
layout, the corrected flags convention (only bit 0 inverted, per FTMS D05r11
Table 4.10 and the Bluetooth SIG GSS) and the seven open conformance questions
(the KICKR's actual flags bytes, Total Distance width, expended-energy gating,
resistance presence/range, power signedness, `0x11` indication latency, time
widths) live in `fixtures/ftms/byte-layout.md` §7. The spike run fills those in
on real hardware.

Pass criteria (plan §3): resistance audibly changes across the sweep; power
readback within ~5 % of the Wahoo app; clean disconnect at 0 %.

### Hardware run, 2026-12-29 (Windows 11, Realtek Bluetooth 5.3, KICKR CORE)

Default sweep with a rider pedalling; exit code 0. No pairing needed. The scan
found the trainer in about 4 s; connecting and subscribing took about 5 s more.
Request Control, Start and all eight simulation writes returned Success; the first
simulation write was answered in about 121 ms, the other seven in 66–79 ms
each. Bike Data arrived at about 1 Hz.

| Gradient | Mean power (4 frames) | Cadence | Speed |
|---|---|---|---|
| −5 % | 90 W | 0–56 rpm (starting up) | 17.0–21.8 km/h |
| −2.5 % | 71 W | 61–74 rpm | 23.4–23.7 km/h |
| 0 % | 68 W | 74–75 rpm | 23.6–23.8 km/h |
| 2.5 % | 112 W | 73–76 rpm | 22.4–24.1 km/h |
| 5 % | 221 W | 68–72 rpm | 21.1–22.2 km/h |
| 7.5 % | 313 W | 63–67 rpm | 19.5–20.9 km/h |
| 10 % | 371 W | 57–62 rpm | 17.8–19.1 km/h |

From 0 % up, power rose while cadence fell, so the load really increased. Within
the 2.5–7.5 % holds power was still climbing, so 4 s is too short to read a
settled value.

- **Clean disconnect at 0 %:** pass (0 % acknowledged, then disconnected).
- **Resistance changes:** pass (rider felt each step, and the release at the end).
- **Power within ~5 % of the Wahoo app:** not tested.

### First ride through the app, 2026-12-29 (Stage 3, not the spike program)

Demo village, 50 % feel, about 4 minutes and 0.9 km on the KICKR CORE, logged
from the screen about once a second.

- **Climb:** true 10 %, sent 5 %. Over the crest the sent gradient ramped from
  5 % to −2.5 % in about 4 s, and from −2.5 % to 2.5 % in about 3 s in the dip.
- **Trainer unplugged:** power read 0 W first; the "connection lost" banner came
  about 9 s after power began to fall, then the ride paused itself at a standstill.
- **Plugged back in:** the banner and the pause cleared without a click, about
  25 s after the banner appeared, and power drove the bike again. The resent
  gradient was not seen in the message log (it had scrolled off).
- **Finish** returned to the start screen.
- **Unexplained:** earlier, on the climb, 12 s of stale and then zero power
  with no banner. Either the rider paused or the signal was poor.

First connections can fail with "bluetooth: Not connected": 1 of 10 runs of
`BtleLink::open` did. The trace shows the link up, down 0.27 s later and up again
0.1 s after that, which btleplug reports as a failure. The trainer reads about
−72 to −78 dBm here. `driver.rs` now tries a dropped first connection three
times; the next six connections all worked first time, so the retry itself is
proven only against the simulator.

The KICKR reported no Supported Inclination Range, so the app keeps its default.

## Spike B — one real hill, real DTM

Pipeline: `crates/ride-data/src/dtm.rs` — resample every `step_m`, median of
centre and ±`offset_m` cross-samples, moving average over `smooth_m`,
central-difference grade over `window_m`. Run with:

```
cargo run -p ride-cli -- spike hill <tile.tif> --line "lat,lon;lat,lon;..."
```

### Getting a tile without the portal UI

The data.gov.uk CKAN API for the "LIDAR Composite Digital Terrain Model (DTM) -
1m" collection exposes the raster as a GeoServer WCS 2.0.1 service, so tiles can
be fetched by bbox with plain HTTP:

```
https://environment.data.gov.uk/spatialdata/lidar-composite-digital-terrain-model-dtm-1m/wcs
  ?service=WCS&version=2.0.1&request=GetCoverage
  &coverageId=13787b9a-26a4-4775-8523-806d13af58fc__Lidar_Composite_Elevation_DTM_1m
  &subset=E(<minEasting>,<maxEasting>)&subset=N(<minNorthing>,<maxNorthing>)
  &format=image/tiff
```

Axis labels are `E`/`N` (EPSG:27700), not `long`/`lat` — the server rejects the
latter with "Invalid axis label provided". `DescribeCoverage` confirms
`axisLabels="E N"`. Bounding boxes come from `crates/ride-data/examples/tilebox`
(`cargo run -p ride-data --example tilebox -- --margin-m 300 lat,lon ...`),
which converts WGS84 → BNG through `coords.rs` (OSTN15-exact).

### Test run: Hardknott Pass

Line: the road ways named "Hardknott Pass" (OSM 160456411 → 600321484 →
600321473 → 1093001360 → 1093001359), cached from Overpass at
`fixtures/overpass/hardknott-pass.json`; the main way 600321473 (the hairpin
section, 320 vertices → 3027 m) was profiled. Tile: WCS subset
`E(320905,324146) N(500814,501910)` + 300 m margin → 22 MB GeoTIFF, 3241×1096,
32-bit float, in `cache/dtm/` (gitignored). Profile output:
`fixtures/dtm/hardknott-profile.csv`, plotted in
`fixtures/dtm/hardknott-profile.svg`.

Results against published figures (Hardknott is sold as England's steepest
road: "1 in 3 / 33 %", summit 393 m; BBC Travel: "a few hairpins reach 25 %"):

- **Vertical check:** DTM summit on the line 393.4 m vs published 393 m — within
  0.5 m.
- **Cleaned grade:** pipeline max +25.3 % / −21.6 % (30 m smoothing, 20 m
  window) — matches the BBC's 25 % hairpin figure within 0.5 pp.
- **Raw sustained grades:** steepest 20 m average +27.7 %, 100 m +22.9 %,
  200 m +21.1 %. The 33 % figure is an instantaneous peak, not a sustained
  average; per-metre raw max in the climb direction is +51.6 % on the hairpin
  aprons.
- **DTM seams:** raw per-metre differences show ±0.5 m sawtooth at 1–2 m period
  on the hairpin aprons and the descent (overlapping LiDAR strip seams). The
  §7 cleaning removes them completely: zero consecutive grade jumps above 15 pp
  in the output, and the cross-sample median leaves the tile untouched (no
  nodata holes on this tile).

Assessment against plan §3: the "no spikes above 5 % on a smooth hill after
cleaning" half is demonstrated in the inverse sense — on a hill that is anything
but smooth, the cleaning provably removes the seam artifacts and leaves a
continuous grade curve. The "mid-slope gradient within ±0.5 pp of the sign or
GPS reference" half **needs a home hill**: Hardknott has no posted gradient
sign, so only published figures were available as proxy. Run the same command
on Stuart's home hill with a sign or GPS-ride reference to close it.

## Spike C — Tauri + WebGL on Windows

Pending the bike-side Windows machine. The UI scaffold (`ui/`) builds clean
(`npm run build`, `npm run lint`, `npm run test:run`, `npm run check` all
green), so the remaining work is the minimal Tauri 2 shell with a rotating
Three.js cube and a 60 fps check on the Windows box (plan §3; macOS/Linux
optional).

## Gate

Not closed yet: A needs the Wahoo app power check, C needs its
Windows run, B needs the home-hill sign/GPS check. Everything code-side the
gate depends on — workspace, codec, BLE spike program, DTM pipeline, tile
download route, UI scaffold — is built, tested and committed.