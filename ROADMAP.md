# Trundle: roadmap

What to do next, in priority order, plus live status. The stable spec — what
the app is, the decisions behind it, and how it is built — is in
[PLAN.md](PLAN.md).

Status as of 1 January 2027, version 2.7.0. What each version
brought is in [CHANGELOG.md](CHANGELOG.md).

## Where we are

Every version 1 feature is built and has been ridden: free ride with junction
choices, GPX routes, take me home, generated routes, riding friends and the
ghost of a past ride, heart rate (strap matched the watch), ride recording
with crash recovery, FIT export (Strava accepted an upload), the summary
screen, the pitched Stage B 3D map, and off-road riding (bridleways and
byways, surface-aware resistance, Off-Road routes). Windows is the main
machine; releases ship MSI, MSIX, DEB, RPM and AppImage, and it is
in the [Microsoft Store](https://apps.microsoft.com/detail/9nhptb3ztbjp).

What is left is mostly verification on the bike, small gaps, and a backlog.

## Priority order

### P0 — verify on the bike (the open gates)

None open. The **home-hill reality check** (PLAN.md §7) passed on 31 December:
over a route the rider knows well, the hills at the default 50 % felt right
and the times matched real rides, so the simulated speed holds too. It was
judged by feel and time, not against signed gradients.

### P1 — close the small gaps

- **Stage C, in steps** (PLAN.md §9; the rider said yes on 2026-12-29): built.
  Step 1 is the live world; step 2 the route line on the road, turning at
  junctions, friends and ghost, and railway bridges. Step 3, the check on
  Windows, passed on 2026-12-30: on the high setting it held 60 fps almost constantly with a GTX 1650 Super.

### P2 — backlog, in order

Each feature agreed with the rider before it is built.

**Next: workouts in ERG** — one feature, as the rider prefers (2026-12-31). The plan is in
PLAN.md §8, agreed. Step 1, ERG with Hold Power, is out in 2.4.0, marked Beta; **it waits to be tried on the
KICKR** before the rest is built.

**Then: ride history and stats** (asked for by the rider, 2027-01-01). The plan is in
PLAN.md §8. The rider has a power meter outdoors, so FTP over time can be estimated from those
rides too. Each step gets its own yes:

- Step 1, backup to Google Drive and restore: out in 2.5.0. The rider's sign-in and first backup
  worked, and routes pass between two computers. Rides do the same by themselves from 2.6.1,
  as the rider expected. Still to be seen for real: that, and Restore
- Step 2, the import from Garmin: built 2027-01-02, not yet released. Tried on the rider's own copy:
  2,162 rides from 2019 on, in about 8 s, none unreadable, and none again the second time. The rider
  has brought them in. They are backed up, and go to the other computers, in bundles (asked for
  by the rider, 2027-01-02); still to be seen for real
- Step 3: map and graphs in the Ride Summary: out in 2.7.0 for Trundle's own rides, ahead of
  step 2 as the rider asked (2027-01-01); not yet seen on the Windows computer. Imported rides have
  the same
- Step 4, the Fitness screen: built 2027-01-02, not yet released. Load for every ride, Fitness, Fatigue and
  Form, heart rate, and distance, time and climbing by month and year and added up. The rider left for
  later: a look ahead at Form, FTP over time, time in heart rate zones, best power by year
- Step 5: ride a past ride again as a route; outdoor rides in Roads Ridden and Fill In the Map
- Perhaps after: send rides to intervals.icu, which is free

**Fill In the Map** (made-up routes over roads not ridden yet) is out in 2.6.0, not yet
ridden. Only rides made in Trundle count until outdoor ones can be imported (step 5). Loops of
80 km were not found on the rider's map, by this or by ordinary made-up routes.

**Carry On with a route** and **Save for Later** for a route with no map (both asked for by the rider,
2027-01-02) are built, not yet released. Where a route was left is read from the last ride of it, real
and simulated rides apart.

1. **Waypoints on GPX routes** — generated routes have them (Places to Pass);
   a loaded route could be led through picked places the same way.
3. **Voice junction calls** — spoken turn announcements ("in 150 m, turn left
   onto …") over the junction banners, using the system TTS; no audio assets,
   mute switch in settings.
4. **Route flyover preview** — an animated rider's-eye flyover of a generated
   or GPX route over the Stage B terrain before committing; reuses the
   route-ahead line and the cached DEM tiles.
6. **AI riding friends** — small local models for conversation or pacing
   advice on top of the built-in friends. Offline-first like the map: no
   cloud, local model behind a trait, optional. Never blocks the ride.
9. **Weather** (agreed 2026-12-31). Part 1, looks and sounds only, is built:
    Cloudy, Mist, Rain, Snow and Changeable. Part 2, not agreed
    yet: as it is outside, from an online service, and wind you can feel.
11. **TV display with a phone remote.**

Decided out of version 1: multiplayer and
accounts, free steering, traffic, mobile. Rejected: ESP32 handlebar buttons
(rider's decision, 2026-12-29); reading komoot's
routes directly (partners only, and its terms allow only its own export).

## Recently done (29–31 December)

- **Roads Ridden**, a tab of Past Rides: the map with every road ridden coloured
  in, and how much of it that is (PLAN.md §8)
- **Quiet Roads**: a tick box for made-up routes, and a choice for Take Me Home
  under Settings (PLAN.md §8). Not yet ridden
- Rain and snow stay out from under bridges, puddles mirror houses and cars, and
  clipped hedges look right in snow (PLAN.md §9)
- **One map of England** (Geofabrik, 1.7 GB) in place of the Overpass servers,
  which were too often busy: it comes with the first map made, carries on if
  interrupted, and is fetched again on a refresh only when over a week old
  (PLAN.md §7). Checked against 44 saved tiles: the same roads and buildings
- **Saved Maps** (was Downloaded Maps) lists the England map and clears up
  unfinished downloads; setup shows where home is, asks for no area size, and
  says when it has saved
- The website and README show the scenery as it is now
- **Corners and drives** in the detailed scenery: kerbs go round where roads
  meet, side roads ramp up to the road they join, and drives and paths reach
  the road over a dropped kerb with no hedge in the way (PLAN.md §9). A ride
  now starts in 1st person.
- **Life on the road** in the detailed scenery: birds, parked cars, people and
  their dogs on the pavements, other cyclists, who wave, and people on horseback
  (PLAN.md §9); not yet seen on the Windows computer
- **Climbs and sprints are marked**: start and finish lines with flags on the
  road, and coloured, named bands on the maps
- **Seasons in the detailed scenery**: trees, hedges, verges, gardens and fields
  dressed for the time of year, sheep, lambs and cattle in the pastures, and a
  Time of Year setting (PLAN.md §9); not yet seen on the Windows computer
- **Climbs and sprints**, picked out of past rides, each with the rider's best
  time to race: a card and a ghost on the ride, results in the summary, and a
  list in Past Rides (PLAN.md §8); not yet ridden on the bike
- **Places to Pass**: up to ten places picked on the map, or found by name,
  that a generated route goes through in order, the distance made up between
  them (PLAN.md §7); not yet ridden. The map there shows landmarks, road and
  village names, woods and water, and a route can start anywhere in England
- From the rider's notes on a real ride, not yet ridden: **automatic braking**
  for bends and rough ground, **drafting** behind friends, and a group that
  stays close on tarmac (PLAN.md §6)
- **Rooms behind the windows**, bungalows, town houses and more kinds of street
- One kind of FIT export, with the map, named after the route or the places
  ridden through; Quit Trundle on the start screen in full screen
- A lower bar at the top of the ride, with cadence and heart rate as large as
  power, and heart rate filled with its zone's colour; Display is now Settings
- Railway bridges are brick again and no longer flicker; riders have drop bars
  and hands; the route line in third person runs on under the bike
- **Third person view** (3rd, or C): the detailed scenery from behind the bike,
  with the rider on it; not yet ridden, nor tried on Windows
- Grass in the detailed scenery no longer springs up beside the road: it rises
  slowly from much further off, with fewer tufts on Low and Medium to pay for it
- Cliffs that now and then stood beside the road in 3D on Linux: two ground
  tiles had swapped pictures while loading (`ui/src/lib/ground.ts`)
- Houses of many kinds in the detailed scenery: brick of four colours, flint,
  render, timber, tiles and boards, five roofs with thatch among them, doors,
  porches and chimneys. Stronger daylight: shadows as far as 300 m or more,
  shadows of clouds, darker shade (PLAN.md §9)
- Gardens: walls, fences, hedges, paths, drives, lawns and flowers, and blades
  of grass close to the road
- Nothing solid stands on a road, by one rule for everything drawn; leaves no
  longer shimmer; the middle of the track is ridden off road.
- **My Komoot Routes** opens komoot in the browser, and a GPX file downloaded
  there is picked up by itself. Saved routes have readable names, can be
  renamed and starred, and are shown on a map of where they are
- A route's own path keeps to the file's line until it meets a road, and a
  building that a road runs right through is not drawn: no more riding through
  houses. A second map job waits its turn, and buildings load in the background
- The ride says what the map is still doing (loading, drawing the hills,
  downloading buildings), and settings are shared by every copy of the app
- A route off the map is offered a map of its own: the strip along it, kept
  apart from home's, ridden from where the route starts
- Home's map is 10 km round and grows by itself; frames a second
  shown in the corner of the ride
- Ride sounds: wind and tyre noise that grow with speed, loose stones off road,
  and freewheel clicks when coasting, all made in `ui/src/lib/sound.ts`; on at
  the quiet level unless changed under Display (Ride Sounds)
- Drawing the 3D ground takes a quarter of the memory and a third of the disk
  reading; a leafy lane draws in a fifth less time
- Stage C step 2, finished: friends and the ghost ride in the round on the
  left of the road, the ghost seen through; railway bridges carry their real
  heights into the scenery — brick walls, iron deck and parapets; corners
  are turned in a curve, the eyes aimed into them the faster the ride; other
  riders get a proper body and shirt
- The look checklist built into Stage C (PLAN.md §9): light by time of day
  (a display setting), tarmac with real grain and relief, brick and render
  relief, windows and street lamps that light up at dusk, a bike light, leaves
  near trees, glow round the lights (medium and up), softer corner shade
  (high only); measured against the fps targets
- Pavements from OSM's tags or the houses along a street; they meet a side
  road along its edge, and no grass shows through where roads join
- GPX routes: parts with no road near them ride on the file's own line as a
  track (white in the preview); a route starting away from home offers to
  ride there first or start there, and a ride cut short on the way carries on
- Saved Maps: see, delete and move home to kept areas, so a kept area
  opens for picking a home with no internet; 1920x1000 window

## Recently done (2026-12-29)

- Detailed scenery (Stage C step 2, begun): the route painted on the road in
  the Rider's View, following the ride and the way home; houses level on
  slopes, long ones stepping down the hill
- Buildings from Ordnance Survey OpenMap Local where OSM has none: whole
  estates were unmapped, so roads ran through empty ground; the building layer
  of each 100 km square is fetched by byte range and kept, overlaps dropped
  (PLAN.md §7)
- Display settings during a ride, full screen (F11), and a bigger window
- 3D ground: road heights without steps, open underpasses, far hills kept on
  disk
- Generate route: distance, terrain (flat, rolling, hilly) and shape (loop,
  one way), seeded and scored; "Show Another" through up to six seeds
  (`ride-core::generate`)
- Riding friends: Robin, Alex and Jo at easy/steady/brisk pace, or a group of
  three to five that matches the rider's speed (`ride-core::company`)
- Ghost of a past ride — "Race This Ride" on a past ride's summary
- Heart rate strap (matched a watch) and heart rate zones on the ride screen
  and in the summary
- Training load and weighted power in the summary, against the FTP kept with each ride
- Ride-end choice: finish, cool down, or keep riding
- Skip ahead along the route: `N`, or 1 km / 5 km / a click on the route
- Take me home, recorded rides with crash recovery, past rides, summary
  screen, GPX routes
- Off-road riding: bridleways and byways in the map, surface-aware rolling
  resistance, dashed unpaved ways, Off-Road tick box in the route generator
  (spec in PLAN.md §7)
- Packaging: MSI, MSIX, DEB, RPM and AppImage release assets; renamed to
  Trundle with data-dir migration

## Stage status

| # | Stage | Status |
|---|---|---|
| 1 | Workspace, toolchain, CI, UI scaffold | ✅ |
| 2 | Stage 0 spikes | ✅ code; gates open (P0 above) |
| 3 | `ride-core`: physics, graph, nav, engine, area pack, settings | ✅ |
| 4 | `ride-trainer`: FTMS both ways, simulator, `Trainer` trait, scripted rides | ✅ |
| 5 | Stage 1: `src-tauri` shell + full UI (connection screen, debug panel, map) | ✅ |
| 6 | `ride-data`: sources, tile grid, cache, prefetch | ✅ |
| 7 | Graph build + elevation + `AreaPack` | ✅ (home-hill check passed) |
| 8 | First run, loader, offline relaunch, 2D ride UI, junction panel, live area extension | ✅ |
| 9 | Real trainer: `FtmsTrainer` + `BtleLink`, reconnect/fade/auto-pause, feel slider | ✅ (Stage 3 gate met: 56-minute ride) |
| 10 | v1: recorder + crash recovery, past rides + FIT, heart rate, summary, GPX, take me home, generated routes, friends/ghost | ✅ |
| 11 | Stage B pitched map live; Stage C built and checked on Windows | ✅ |
| 12 | Packaging: rename, data-dir migration, release installers | ✅ (v2.7.0) |

## Validation record (Stage 0 spikes and real rides)

Everything code-side from the spikes is built and committed; what is open is
listed in P0.

**Spike A — BLE control of the KICKR CORE** (`ride-cli spike ble`). Hardware
run 2026-12-29 (Windows 11, Realtek BT 5.3): scan ~4 s; connect + subscribe
~5 s; all Control responses Success; first sim write ~121 ms, rest 66–79 ms;
Bike Data ~1 Hz. Power rose with gradient (90 W at −5 % → 371 W at +10 % at
~60–75 rpm) — load real. 4 s holds are too short for settled power. Clean
disconnect: pass. Resistance changes: pass. Power against the
Wahoo app: compared by the rider on 2026-12-30 and good (no figures noted).

**First ride through the app** 2026-12-29: 50 % feel, ~4 min; sent gradient
ramped correctly over crest and dip; trainer unplugged → power 0 W, banner
~9 s later, auto-pause at standstill; replugged → banner and pause cleared
unaided ~25 s after. One unexplained 12 s stale/zero-power window with no
banner.

**Long ride** 2026-12-29: a GPX route of 24 km, 56 min trimmed, 240 m
climbed. The FIT has a sample and a heart rate for every second, about 20
sharp turns, and never leaves the route, which doubles back once.

**Spike B — one real hill, real DTM** (`ride-cli spike hill <tile.tif>`):
Hardknott Pass — DTM summit 393.4 m vs published 393 m; cleaned max grade
+25.3 % vs BBC's 25 %; raw per-metre LiDAR strip-seam sawtooth (±0.5 m at
1–2 m period) fully removed by the cleaning pipeline; zero consecutive grade
jumps >15 pp in output. Profile in `fixtures/dtm/hardknott-profile.svg`. The
±0.5 pp sign/GPS half of the pass criteria was never measured; the rider judged
known hills by feel and time instead, and they passed (2026-12-31).

**Spike C — Tauri + WebGL on Windows:** never formally run; the app has since
run on Windows daily (rides, crash checks), which is de-facto evidence the
shell works there.

**Strava ride name** 2026-12-30: an exported FIT with its name in the workout
message came out as "Evening Ride". Strava's upload docs list no name among
the FIT fields it uses; only its API takes one. So the name is pasted by hand.

**Heart rate:** matched the rider's watch on a 1:20 KICKR ride on
2026-12-29, with no trainer drop-outs. The one gap (0:16–0:44) is explained:
the rider walked away from the Bluetooth adapter — out of range, not a bug.

Open FTMS conformance questions (KICKR flags bytes, Total Distance width,
expended-energy gating, resistance range, power signedness) live in
`fixtures/ftms/byte-layout.md` §7.
