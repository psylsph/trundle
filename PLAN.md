# Trundle: the plan

The stable spec: what the app is, the decisions behind it, and how it is
built. What to do next, in priority order, plus live status and the spike
validation record, lives in **ROADMAP.md**.

(Consolidated 29 December 2026 from the old `local-ride-plan.md`,
`implementation-plan.md` and `SPIKES.md`, which are deleted; history still has
them. Where the product voice and the engineering voice used to disagree, the
product question was settled by the build plan and the engineering detail by
the implementation plan.)

**The app is named Trundle** (renamed 29 December 2026), after the iOS app
[LocalRide](https://apps.apple.com/app/id6756280821) conflict. Its identifier
is `local.trundle`; a data dir left under an earlier identifier is moved on
first start.

## 1. What it is

A cross-platform desktop app that connects to a Wahoo KICKR CORE and lets you
ride the real roads around your home. Resistance follows the real gradient.
You can roam freely, choosing a direction at each junction, or follow a GPX
file.

### In version 1

All built and ridden; version 1.0.0 came out on 31 December 2026.

- Set home once; free rides start there
- Free ride with junction choices, U-turns and "take me home"
- Load and follow a GPX file, and leave it at any time
- Made-up routes by distance, terrain and shape, past chosen places
- Riding friends, the ghost of a past ride, and climbs and sprints to race
- KICKR CORE control over Bluetooth, with a gradient-feel setting, and a
  heart rate strap
- **Test mode:** a simulated bike driven from the keyboard
- Ride recording that survives a crash, and FIT export
- Four views: 2D map, 3D map, 3rd person and 1st person, with detailed scenery
  through the seasons, the time of day and the weather
- Offline riding in any area already downloaded

### Not in version 1

- Multiplayer, accounts or any server of ours
- Structured workouts and ERG mode (planned since: §8, Workouts)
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
| Buildings | OpenStreetMap, then OS OpenMap Local where it has none | Whole estates are unmapped in OSM; OS outlines cover Great Britain (simplified, OGL) |
| Gradient data | 1 m LIDAR in England, coarser fallback elsewhere | Accuracy here decides whether the ride feels right |
| Storage | SQLite plus one append-only log per ride | Simple, local and recoverable |

**The key rule:** Rust owns the ride. The UI draws what it is told and sends
back intentions such as "turn left". That lets the same ride run in the app,
in a test, or from the command line.

Answered 28 December 2026: main computer Windows (WebView2, so the Linux
graphics uncertainty does not bite); home in England (EA 1 m DTM); one-ways
obeyed; Svelte kept. It was to be for personal use only; since then it has
become a public release (GitHub, and a Microsoft Store listing in `store/`).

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
| Errors | `thiserror` in libraries, typed variants the UI can match on (§4) |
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

- **Gradient feel** slider, 0–100 %, default 50 %, under Rider and Home and in
  Settings during a ride. Scales what the trainer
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

The start screen has a menu of saved routes, whichever trainer is used, and keeps
the choice. Until one is chosen the KICKR starts from home, and test mode follows
the newest route, so that it has real hills and turns to ride. Routes starred in
Saved Routes come first in it (`favourites.ts`).
Routes stay in the app data dir, never in the repo: they show where the rider
lives.

### Keyboard

Simulator keys (test mode only): `↑`/`↓` power ±10 W (Shift ±50 W); `1`–`5`
jump to 100–300 W; `0` stop pedalling; `Space` hold to coast; `S` 5 s sprint at
700 W; `[`/`]` shift (rider model); `-`/`=` cadence ±5 rpm; `M` swap modes;
`,`/`.` time 1×/2×/5×/10×/20×.

Ride keys (any trainer): `←`/`→` junction exit; `B` hold brake; `U` U-turn;
`H` take me home; `E` hold a power, `Page Up`/`Page Down` harder or easier; `N` skip to the next junction; `P` pause; `C` next view (2D, 3D, 3rd, 1st; a ride starts in 1st); `F1`
debug panel. Window blur releases every held key; shortcuts ignored while
typing in a text field.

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

Rules: the bike never rolls backwards (it stops and holds); descent limit
70 km/h; rough surfaces raise Crr by the surface tag (§7).

**Automatic braking** (`pace.rs`; the rider asked for it, 30 December 2026). The
road ahead is looked at as far as it takes to stop. A bend may be taken at
√(grip × radius), grip 3.5 m/s² on tarmac down to 1.8 on bare ground, and the
bike brakes for it in time (2.5 to 1.5 m/s²). A turn-round or the end of a road
is 9 km/h. Off road, however straight, it goes no faster than 45 km/h on fine
gravel, 38 on gravel and 32 on ground. The screen says Braking; friends brake too.

**Drafting** (`company.rs`). Behind another rider CdA is up to 35 % less, fading
over about 6 m and gone by 20; more riders in front add a little, to 40 % at
most. A Match My Pace group keeps within 4 to 7 m on tarmac, two by two, and
strings out off road. The screen says how much less wind there is. Friends with
their own pace sit up once 40 m ahead (80 off road), and while the rider stands
still so does everyone else, those behind coming up first.

## 7. Map and elevation data

### Setting home

Search by postcode or click the map, confirm the exact road, snap to the
nearest rideable road, choose the starting direction; stored only on this
computer (app data dir, never the repo). Setup saves the chosen place as a
draft before downloading so a failed download loses nothing. The setup screen
says and shows where home is now (`home_now`), apart from any draft.

### Loading an area

A new home gets 10 km round it, with no choice to make: the map grows as it is
ridden (maps saved at up to 25 km still open). ~5 km tiles; within 2 km of the
edge the next tile prefetches in the background. If unavailable, clear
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
tarmac, or seek tracks with **Off-Road** ticked. With **Quiet Roads** ticked they
keep off main roads: a metre of A road counts as 6 of lane, a trunk road as 9
(`wary` in `generate`). They pass the places the rider
picked, in order; a one way route then ends at the last. The places win over the
distance: if they alone are longer, that is the route. They are forgotten when
Trundle closes. Places are picked on a map of the roads, woods, water and
buildings with landmarks (cafés, pubs, sights, viewpoints, villages) from
OpenStreetMap, kept per tile in `landmarks.json`; names are drawn as pictures, as
MapLibre has no letters without a server. Anywhere in England can be the start
instead of home: a map of 4–10 km round it is fetched (`plan_away`), and a route
kept from it gets a map of its own. Raise `loader::REVISION` when
the same downloads would build a different map: saved ones are then built again
from the cache at the next start.

**Roads source:** OpenStreetMap of England as one file from Geofabrik (1.7 GB,
made daily), kept as `areas/england.osm.pbf`; the public Overpass servers used
before were too often busy. `extract::fill` cuts roads, shapes, railway bridges
and landmarks from it for all the tiles wanted at once: the file is in order of
number, not place, so each cut reads all of it (13 s for 44 tiles on six
threads). An interrupted download carries on; a refresh fetches the file again
if it is over a week old. It comes with the first map made, not at
install. Saved Maps lists it with the rest and can delete it; tiles left without
heights by a stopped download are deleted at the next start (`areas::tidy`).
Nobody is told which part of England is wanted. The
downloader sits behind a `Source` trait (`prepare`/`roads`/`elevation`) with
`LiveSource`, `EaLidarSource`, `CachedSource` and `FixtureSource`
implementations, so this can change without touching ride code.

### Buildings

OpenStreetMap first, then Ordnance Survey's OpenMap Local where OSM has none:
whole estates are unmapped in OSM, and without this roads ran through empty
ground. OS outlines cover Great Britain (simplified, OGL), one zip per 100 km
square; only the building layer is fetched, by byte range (about a third of
the zip), and kept whole, so a growing map needs no second download. An OS
building is left out where any OSM one overlaps it; a building of unknown
height is drawn as a two-storey house. The same buildings feed the map views
and the Stage C world.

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

Gradient data is validated on Hardknott Pass (ROADMAP.md, validation record).
**Open gate:** compare three known local hills against a GPS ride or signed
gradient via the debug panel before any deeper 3D work.

## 8. Riding and navigation

### Free ride

- From 150 m before a junction, show exits with road names and arrows;
  default = same road name first, then straightest; `←`/`→` change selection;
  locks 10 m before the junction; riding on with no input always works.
- Dead end: turn round automatically. Roundabout: choose exit, travel
  clockwise. One-ways obeyed.
- "Take me home" (`ride-core::home`, on the shared search in `path`): Dijkstra
  on the graph, preselect each turn; a chosen off-route exit reroutes;
  arriving at home offers to finish. `H` or the button; turning round, in the
  road or a dead end, must save 250 m; it is not kept across a crash. Under
  Settings it goes the shortest way or by **Quiet Roads**, with the same costs as
  a made-up route: on the rider's map a quarter further on average, two thirds at
  worst.

### Climbs and sprints

`ride-core::stretch` ("segment" is a road in the graph). Nothing new is saved:
stretches and times are worked out from the ride logs when a ride starts and
for the screens that list them. A climb is at least 300 m long, 15 m high and
3 %, and goes on over dips of up to 6 m against a 2 % slope. A sprint is the
fastest straight, flat 300 m of a ride of 3 km or more: one from each ride at
most. The oldest ride over a stretch settles its ends; a later one that mostly
covers the same ground only adds a time. They run one way. Turning round,
skipping ahead or leaving the road spoils a try, and there are none in a
cool-down. Simulated, demo and real rides race only their own kind.

On the ride a card says when one is within 200 m, then the time, the gap to the
rider's best and the way left, then the result. The best rides along as a ghost,
unless a whole ride is being raced. The summary gives the ride's results
against the rides before it, and Past Rides lists every stretch.

### Roads ridden

A tab of Past Rides colours every road ridden on the map round home, and says how
much of the map that is. `ride-core::ridden` fits each ride to today's roads by
where it went, as road numbers change when a map is rebuilt; each stretch counts
once, and skipping ahead leaves a gap. Rides off that map are drawn as they went
but not counted. Simulated rides show only until there is a real one. Nothing is
saved: it is worked out from the ride logs each time.

**Fill In the Map**, a tick box for made-up routes, looks for roads that tab does not colour yet
(`ride-core::generate`, given a `Ridden`). A road ridden before seems four times as long, and
how little of a route is new counts most against it. Besides home it starts from three of the
nearest patches of map that are mostly new, a start elsewhere counting a little against a
route, so that it works outwards. Dead ends are left out, as in any made-up route. Tried on the
rider's map with pretend rides, twenty of 20 km covered 374 km of different roads; ordinary
made-up routes covered 74 km, and filling in from home alone 242 km.

### Workouts (agreed 2026-12-31; step 1 built, not yet tried on the KICKR)

One feature, not two: a workout is ridden in ERG, where the trainer holds the power
of the step whatever the cadence or gear. Plain ERG is the shortest workout: Hold
Power, one step of so many watts.

**On the road.** A workout goes over any ride: free, a route, with friends. The hills
on screen no longer reach the trainer, but speed still comes from the power really
ridden and the real gradient (§6), so a climb is slow and a descent fast. That keeps
climb and sprint times honest, and they count as usual. Gradient Feel has no effect
until the workout ends; then the hills come back over 10 s.

**Steps** are a length, and a power or a ramp from one to another as shares of FTP
(Hold Power is in watts), with an optional cadence to aim for, which is only shown.
A free step gives the hills back. No FTP, no workout but Hold Power and the FTP test.

**What ERG must get right**
- A new target is eased in over 3 s, so that a jump is not a wall.
- Nothing starts until the rider pedals. Stop, and the step's clock stops and the
  trainer lets go; pedal again and the power builds back over 5 s.
- Bogged down (under 50 rpm for 4 s, with power short of the target): the target drops
  until the legs come back, then builds up again. Otherwise ERG grinds to a halt.
- A trainer that drops out gets its target again on reconnecting. One that refuses it
  says so, and the ride goes on with hills and the target on screen to follow.
- The target stays within 0 W to twice FTP, and within the trainer's own range.

**On the ride:** target and actual power, time left in the step, what comes next, and
the whole workout as a strip of blocks that fills up. A sound marks the last three
seconds of a step. Buttons and keys: harder and easier by 5 %, skip a step, end the
workout. At the end: finish, cool down or keep riding, as now.

**Choosing one:** a Workout menu beside Route on the start screen, None by default. A few
come with Trundle: Hold Power, Endurance, Tempo, Sweet Spot, Threshold, VO2 Max, and an
FTP test (a ramp, a minute at a time, until the rider stops; 75 % of the best minute is
offered as the new FTP). Others come from `.zwo` files, the commonest kind. An editor
only if those are not enough.

**Afterwards:** the log keeps the workout and the target of each second, so that a
ride cut short carries on in the same step, and older rides still read. The summary
draws power against target. The FIT has a lap for each step.

**In the code:** steps, clock, easing and the bogged-down rule in `ride-core::workout`
(pure, tested without a trainer); FTMS Set Target Power (`0x05`) and Supported Power
Range (`0x2AD8`) in `ride-trainer`, with `driver.rs` wanting either a gradient or a
power; the simulated bike learns ERG too, and scripted rides can run a workout.

**Order**
1. *Built:* ERG itself, with Hold Power only: a button on the ride screen (`E`), 5 W at a
   time (`Page Up`, `Page Down`), the last power remembered. It says Beta until then. **The rider tries it on the KICKR before the rest
   is built**: the easing and bogged-down figures above are guesses until then.
2. Steps, the workouts that come with it, and the ride screen.
3. Log, summary, FIT laps, carrying on after a crash.
4. The FTP test and `.zwo` files.

**From other platforms.** TrainingPeaks' API is for partners only, but its site exports
any planned power workout as a `.zwo`, one at a time from the calendar. So it goes as komoot's
routes do: a button opens the site in the browser, and Trundle picks up the file from
Downloads. intervals.icu gives planned workouts as `.zwo` through its API: a list of the
coming days inside Trundle, only if the rider uses it. That needs the same sign-in as
uploading rides to it (Ride history and stats, below).

### Ride history and stats (planned 2027-01-01; steps 1 to 3 are built, each later step waits for the rider's yes)

Years of rides from Garmin, brought in once from the copy of a rider's data that Garmin sends
on request, beside the rides made in Trundle: to look back on, to draw graphs from and to ride
again. It is all read on this computer. Strava came first in this plan, but on 2027-01-01 its
archive would not download and its API refused the rider's app as inactive; Garmin has the same
rides. Neither service's API is used.

**What the Garmin copy holds** (looked at 2027-01-02): a zip with six more inside, of 29,666 files. Only
2,417 of the FIT files are activities, told by the kind in their first message; the rest are sleep, steps
and settings. Lists in JSON give 2,430 activities with their names and kinds, 2,208 of them on a
bike, in centimetres, milliseconds and tenths of a metre a second. Nothing links a file to its line
in the list, so they are matched by start time and length. All but 3 rides have a file. File names hold
the account's email address, which is never kept or shown. 46 rides are second recordings, by a watch,
of a ride an app recorded more fully.

**Bringing it in.** Import Rides, in Past Rides: pick the zip, see what is in it
(rides, years, how many are here already), then import with a bar and a Cancel button.
- Cycling only: outdoor, indoor and e-bike rides. Runs, walks and swims are counted
  and left.
- Figures come from the recorded files. Garmin's lists give only the name, the kind and
  which file, and the figures of rides with no file.
- Again with a newer copy adds only what is new. A ride is left out if rides that
  are kept cover most of its riding time: one made in Trundle and uploaded elsewhere, or one
  recorded by two devices, of which the one that measured more is kept. Stops do not count, as a
  device left on overnight would seem to cover the next day's ride.
- A file that cannot be read is listed by name at the end and does not stop the rest.
- Single `.fit`, `.tcx` and `.gpx` files go in the same way, for rides after that copy, or from
  another service.

**Keeping it.** `history/` in the data dir holds each original file, untouched, and
`history.sqlite` a row for each ride with its figures. Names and kinds come
from Garmin's lists, so making the database again takes the zip. Imported rides do not become `.ride` logs: those need BNG positions, which
only Great Britain has, a power for every second, and a road of the map, and a power that
was never measured must not read as 0 W. Trundle's own rides are
to get a row too, with the stats (step 4): the lists still read every log whole, which hundreds of rides would
make slow.

`history/` is backed up with the rest, in bundles (`ride_record::bundle`): zips of about 32 MB of files
each, with a list of the names and figures. A bundle never changes, so it is known by its sum as any
other file is, and a table in `history.sqlite` says which rides are in which. Rides in no
bundle that is in the cloud are sent, after what others sent has been fetched, so that two
computers with the same zip from Garmin do not both send it. A second recording of a ride
that is there already is left out on arrival too.

**Looking at a ride.** Past Rides lists both kinds, by year, with where each is from. An
imported ride opens in the summary screen with its map, and every ride gets a graph of heart
rate, power, cadence, speed and height against time or distance. What a ride did not record is
left out, never drawn as nought. Built for Trundle's own rides: `ride_ground` finds the kept map
with most of the ride on it (home's or a route's own), else the summary draws the bare line.
Graphs (`RideGraphs.svelte`, `graph.ts`) have up to 600 points, each the mean of a few seconds, so their
peaks are lower than Top Power. One reading goes across all of them, and the map marks the place.

**Fitness**, a screen of its own in the menu (built 2027-01-02, chosen by the rider from a list; `ride_record::fitness`, `fitness.ts`),
for the last 12 months, a year or all time:
- **Training load** of every ride: an hour as hard as can be kept up for an hour is 100. From weighted
  power where the FTP is known: the one set when it was ridden, or today's for the last year. Else from
  heart rate: each second counts (2 × heart rate / threshold − 1)², as power goes up in a line with
  heart rate from none at about half of threshold. Against the power of 267 of the rider's own rides, the
  middle one came within 7 %. An FTP guessed from best efforts was far too low,
  so it is used only for rides with no heart rate.
- Threshold heart rate is 95 % of the best 20 minutes among the hardest rides, or what the rider sets.
- **Fitness** is the load averaged over 42 days and **Fatigue** over 7, each fading day by day; **Form**
  is yesterday's one less the other, in words: Fresh from 5, Steady from −10, Tired from −30, else
  Overreaching. All rides count, wherever they were.
- Distance, time and climbing by month or year, indoors and outdoors together or apart, and added up
  through each year, one against another. Average and highest heart rate (held 5 s, as straps slip).
- What is measured of each ride is kept in `measured.sqlite` in the data dir, made again if it is
  deleted or `fitness::REVISION` is raised. Reading 2,162 rides takes about 3 s.

Still to come on it, each with a yes of its own:
- Where Form goes over the next two weeks with rest.
- Heart rate: time in each zone by month, average and highest by ride, and heartbeats for the
  power given on steady rides, which falls as fitness grows.
- **FTP over time**, two lines kept apart: the FTP set in Trundle, and an estimate, 95 % of the
  best 20 minutes in the 90 days before. It is a low guess when no ride in that
  time was a hard one, and the screen says so. Only measured power counts: rides
  with no power meter give no estimate, nor do e-bikes.
- Best power for 5 s, 1, 5, 20 and 60 minutes, by year.

Simulated and demo rides are never counted. Graphs are SVG drawn by our own code, with
no chart library.

**Routes from it.** Ride This Route on any imported ride with a track saves it as a GPX route, and
from there all is as in GPX below, a map of its own included (England only, as there are
no roads or heights beyond). Rides over the same ground are grouped, so that the ones ridden most
come first. Roads
Ridden and Fill In the Map get a choice to include outdoor rides.
Climbs and Sprints leaves them out: wind, traffic and GPS make those times another race.

**In the code:** readers for FIT, TCX and GPX with times, the archive, and the database in
`ride-record` (`fitparser` moves from the tests to the app; `zip`, `quick-xml`, `flate2` and
`rusqlite` are added there). The figures (best power, estimated FTP, load) are pure functions in
`ride-record::stats`. Samples are put on a one-second clock first, as many devices record only
now and then, and a gap of over 10 s is a stop. The zip is read in place: names inside it are
never used as paths, and there are limits to how large a file may unpack and how deep zips may nest. Tests use made-up
files only: **the rider's archive, which shows their home, never goes in the repo.**

**Order**, each of use by itself
1. Backup to Google Drive, and restore (below). Out in 2.5.0.
2. The import from Garmin, and imported rides in the Past Rides list. Built 2027-01-02.
3. The map and graphs of a ride.
4. Fitness: load, distance, time, climbing and heart rate. Built 2027-01-02. Then FTP over time, zones and best power.
5. Routes from past rides, and outdoor rides in Roads Ridden and Fill In the Map.

`site/privacy.html` and the store listing changed with step 1, the first thing to
send rides out, and change again for the import.

**A home for rides other than Strava** (looked into 2027-01-01). Trundle's own folder is the
main store, so no service has to last. The first is built; the others are proposed, in order:
- **Google Drive: a full backup** (step 1, out in 2.5.0). Simulated rides stay out unless asked
  for, and a tick box keeps rides and routes the same on each computer. Sign in once in the browser; after each ride, and
  at each start, Trundle adds what is new to a Trundle Backup folder there: ride logs, imported rides,
  routes, settings and pavement corrections, never maps. Restore puts them back, on a new
  computer too. With the [`drive.file`](https://developers.google.com/workspace/drive/api/guides/api-specific-auth)
  scope Trundle sees only files it made, and Google does not class it as sensitive. A desktop app
  signs in with [PKCE](https://developers.google.com/identity/protocols/oauth2/native-app). Google still
  wants the "client secret" sent (tried), though it protects nothing in a desktop app; it is built in
  from outside the repo, never committed.
  The app must be published in Google's console, not left in Testing, where sign-ins last 7 days. Tokens go
  in the system's credential store. Nothing is sent until the rider turns it on. Deleting
  a ride here does not delete the copy.
- **[intervals.icu](https://www.intervals.icu/pricing/): rides, and a second set of graphs.** Free with no
  time limit, private by default, takes FIT, TCX and GPX and gives the originals back. Its
  [sign-in](https://forum.intervals.icu/t/intervals-icu-oauth-support/2759) has public clients for
  desktop apps, with PKCE and no secret; Trundle must be registered and approved first, and its
  [terms](https://www.intervals.icu/api-terms/) rule out asking each user for a key. It holds rides only, not
  routes or settings. What it gets from Strava is not given out by its API, so files go to it directly.
- **A folder of the rider's choosing**, for those with another cloud or a USB disk: the same
  files, no sign-in.

Looked at and left:
- OneDrive: the permission for an app's own folder was
  [reported broken](https://github.com/OneDrive/onedrive-api-docs/issues/1930) for personal accounts in
  August 2026, which leaves asking for the whole drive. The folder above does for it.
- Dropbox: would work much as Google Drive does (an app folder, PKCE), but is smaller when free and
  needs its approval once 50 people have linked it.
- Wahoo: [takes FIT uploads](https://cloud-api.wahooligan.com/), but is said not to give back files of
  rides made in other apps, so it is no backup. Apps are reviewed.
- Ride with GPS: takes rides, but its [sign-in](https://ridewithgps.com/api/v1/doc/getting_started/authentication)
  needs a secret, which a public desktop app cannot keep.
- Garmin Connect: the free personal key (October 2026)
  [only reads](https://developer.garmin.com/gc-developer-program/overview/), and no tier for businesses was
  found to take in finished rides. Its site takes a FIT
  [by hand](https://support.garmin.com/en-US/?faq=Ht3ZP52Kju075uKvqTqu99); not yet tried with one of ours.
- Runalyze: free accounts can upload but [not read back](https://runalyze.com/help/article/personal-api).

### GPX

Accept tracks and routes, multi-segment (`quick-xml`). Parse and preview
distance, climbing, profile; match to the graph sampling every ~15 m with
direction and continuity scoring, candidates within 30 m; highlight unmatched
parts before starting; use our elevation, never the GPX heights. Not starting
at home: "Ride to the start" or "Start there". Unmatched sections become
temporary polyline roads; turns preselected; choosing another way switches to
free ride with "Return to route"; at the end, carry on or finish.

What is built (`ride-core::gpx`, `src-tauri/src/routes.rs`): parse, Viterbi
match, preview, saved routes (`routes/` in the data dir), turns preselected,
out-and-back turns made in the road, rejoining by riding back onto the route,
and the route ahead drawn in purple in every view. The ride log names the
route and how far along it was, so a ride cut short carries on along it.
Where the map has no road within 30 m of the file's line, the ride gets a path
of its own along that line (`ride-data::paths`), with heights from the DTM and
eased onto the roads it joins. These paths belong to a copy of the area made for
that ride: the saved map never has them, and they are laid again when the map
grows or a cut-short ride carries on. The preview draws them in white and says
how far they run. Parts with no heights are off the map and stay unmatched.
A route with less than 98 % on the map is offered a map of its own
(`fetch_route_map`): the blocks within 1 km of its line, saved beside it in
`routes/<name>.map/` and never joined to home's, because the 3D ground of
everything in between would have to be drawn as well. Whatever rides that route
(or races an earlier ride of it) uses that map; it grows only for a rider who
leaves the route. An unsaved file is saved once its map is there. Heights kept
for one route never put another on home's map (`MapGround`); a home map with
ground not joined to it is put right at the next start. Deleting the
route deletes its map, and deleting the ground in Saved Maps does too, but
leaves the route. Save for Later keeps an unsaved file with nothing fetched; its map is offered again
when it is opened or ridden.
A route starting more than 100 m from home by road offers "Ride to the Start",
the shortest way there and then the route as one, or "Start There"; the ride
log says which.
A route left part-way can be carried on with another day (`left_off`): the last finished ride of it
says how far it got, less the way from home if it began with that, and the next starts on the route at
that place, even if the rider had turned off it. It is offered when at least 200 m lie either side, for rides on the
same kind of trainer, real or simulated. Ride Now still starts at the beginning.

## 9. Screens and visuals

Screens: first run (home, weight, trainer or sim); start (Free ride / Load
GPX, trainer status, recent rides, crash-recovery offer); ride (world,
essential figures, elevation strip, junction panel); summary (map, distance,
time, climbing, average power, training load, export); settings; Saved Maps (where they
are, delete, move home to one offline: `ride-data::areas`). The ride screen must be
readable from two metres: power, speed, gradient largest.

Visual stages:

- **Stage A — 2D map:** rider marker, junction arrows, profile, offline
  GeoJSON.
- **Stage B — pitched map:** MapLibre with EA-DEM terrain, OpenStreetMap
  buildings/woodland/water/parks overlays, first-person camera mode. The cheap
  test of whether 3D adds enough. (The hillshade trial was removed when it
  proved suspect under software GL.)
- **Stage C — local world:** Three.js: terrain chunks ~250 m with LOD; road
  surfaces over smoothed terrain, rider on the left; buildings from map
  outlines with estimated heights — OS OpenMap Local fills what OSM lacks
  (§7) — standing level on slopes, floors at the highest ground round them and
  long buildings stepping down a hill; hedges, verges, walls, trees, fields
  instanced from a fixed seed (Blender available for assets); fog; moving
  coordinate origin; low/medium/high presets. Recognisable from road shape,
  hills and building positions; not photoreal. Target 60 fps main machine,
  30 fps on low. The rider judged a prototype and said yes (29 December 2026).
  Built in steps, each ridden before the next: (1) the live world, **built**;
  (2) **built** — the route is now painted on the road in the detailed view
  too, it follows the way home, and corners are ridden round (`line.ts`: the
  road averaged 8 m either way, the eyes aimed further on the faster the
  ride). Friends and the ghost are riders in the round (`riders.ts`), and
  railway bridges come from `ride-data::bridges`, as on the 3D map; (3)
  settings, and a check on Windows (the display settings during a ride below
  are already built). It is a choice, "Rider's View", and the simple view
  stays for slower graphics and whenever the detailed one cannot draw.
  - 3rd is the same detailed scenery from behind the bike, whatever Rider's View
    is, with the rider drawn as a friend is, legs turning at the real cadence
    (`eye.ts`: `chaseOf`). The camera keeps to the road just ridden, and leaves
    close to it are not drawn. If the scenery cannot be drawn it shows the 3D map.
  - Ride sounds (`sound.ts`) are made with Web Audio, not recordings, and follow
    speed, surface and coasting (under 5 W). On, at the quiet level, by default; if they cannot be
    played the ride is silent and nothing else changes.
  - Settings (gradient feel, take me home, window, power shown, rider's view,
    scenery detail, sounds) are changed during a ride, and kept: Settings button
    or D. The start screen is a picture of one bend in the Peak District, never
    of home, in the rider's season and weather (`backdrop.ts`), with the ride on
    the left and new routes on the right. It asks only what a ride has to know first. Weight,
    highest heart rate, FTP, gradient feel and take me home are under Rider and Home. F11 fills the screen. Automatic
    detail steps down when slow; a chosen level stays.
  - `ride-data::scene` cuts the map into 240 m squares aligned to BNG metres
    (roads, shapes, heights on a 4 m grid); a web worker (`ui/src/lib/world/`)
    turns one into meshes and plant lists. Made-up detail is hashed from BNG
    position, so it is the same every ride and meets the square next door.
  - Beyond the squares, the whole map's hills at 40 m.
  - Seasons (`world/season.ts`): the day of the year decides how much is in leaf
    and its colour (oak, ash and hawthorn each keep their own dates), hawthorn
    blossom, grass colour and height with a cut in late July, cow parsley,
    garden flowers, leaf litter, leaves in the air, and what each field is at
    (plough, shoots, green, gold or rape, stubble; a third are pasture). It is a
    setting, Time of Year: as it is outside by default, or a season. The day is
    handed in when the scenery starts and held for the ride. What grows where
    never changes, only its dress; summer is how the scenery always looked.
    Bare trees are the same cards of leaves, fewer of them, with twigs painted
    on, so no season costs more to draw than summer. A bare hedge has no solid
    middle close by. In winter the sun is lower and weaker and the sky paler
    (`hour.ts`: `lightOn`), at every time of day but dusk.
  - Sheep and cattle (`world/animals.ts`) stand in pasture and in big meadows
    away from houses, a flock to a patch; lambs from March to July, and cattle
    are indoors from November to early April. They do not move.
  - Climbs and sprints to race (`world/marks.ts`) have a line across the road and
    a flag either side at both ends; on the maps, a band of colour and a name.
  - Life on the road is only there to be seen: nothing to steer round or brake
    for, and nothing about the ride depends on it. The worker places parked cars
    and the pavements people walk (`world/parking.ts`); cars stand on drives and
    half on the pavement in streets with room, clear of junctions and drives.
    Their paint and glass reflect the sky over a made-up skyline (`sky.ts`).
    Birds (`world/birds.ts`) belong to a place and a season: swallows in summer,
    crowds of rooks in winter. One stranger at a time is on the road
    (`world/traffic.ts`), a cyclist or, away from houses, a horse and rider, met
    or caught up with; the view and the friends move over to pass. Cyclists wave
    and the rider waves back, with a hand of their own in first person. Fewer people
    and no birds after dark. Moving cars stay out.
  - Whatever moves is kept out of the far shadows, which are drawn once and kept
    (`shade.ts`: `fleeting`), or its shadow would be left behind.
  - Measured in the app in WebKitGTK at 1920x1080 on Ryzen built-in graphics:
    low 57-58 fps, medium 49-57. Detail steps down by itself below 33 fps; F1
    Debug shows the rate.

Stage C look checklist (from Eric Michaud's "Claude Games Look INSANE When
You Set Them Up Right", youtube.com/watch?v=sZBHbOFP4QM — 13–15 effects with
measured fps costs; Three.js equivalents noted). Switch effects on one at a
time and measure against the fps targets; everything on at once came out
washed out, so tune each conservatively.

- Nearly free, take all: skylighting (hemisphere/ambient light tinted by the
  sky and time of day); PBR materials (`MeshStandardMaterial` is PBR out of
  the box); normal maps from Poly Haven (CC0) for asphalt grain and wall
  texture; emissive windows and lamps with bloom; fog (measured at ~15 % of
  the frame there); ACES tone mapping, sparingly.
- Costly, gate on the presets: soft shadows (the heaviest single item — high
  preset only); ambient occlusion (scene-dependent — high only); volumetric
  sunbeams through trees (skip or high only).
- Character: particles for rain, snow and leaves (pairs with the weather
  backlog item); wet-road and water reflections optional. Motion blur is out
  — the rider hates it.

Built from it (29 December 2026), with frame rates on Ryzen built-in graphics
at 1920x1000:

- **Every level:** light by time of day (`world/hour.ts`; a display setting,
  afternoon by default, or as the sun is outside); tarmac with real grain and
  relief (`road.ts`, Poly Haven Asphalt 02, CC0); wall and roof pictures with
  relief, and glass that reflects the sky (`facades.ts`); windows and street lamps
  (`lamps.ts`, where the map says town, or a pavement passes houses) that light
  up in the evening, and a bike light at dusk.
- **Medium and up:** glow round lights once lamps are lit (`post.ts`), and a
  few leaves near trees (`leaves.ts`). 57 fps by day and at dusk, against 60
  with none of this; 48-62 in a window on the rider's own desktop.
- **High only:** softer shadows and shade in corners (made from the depth
  picture; Three.js no longer ships a pass for it). 36 fps, 40 before.
- **Houses** (30 December 2026): `styles.ts` picks what each is built of from
  where it stands, so it is the same every ride: red, old, buff or brown brick,
  flint, render, timber frame, hung tiles, boards; clay, mossy, slate, pantile
  or thatched roofs (1 in 5 lone cottages, 1 in 25 in streets). Streets are
  alike within 130 m. The pictures are layers of one stack, so a square of
  houses is only a few draw calls. The map does not say what a house is made of.
  Bungalows, three-floor town houses and square Georgian ones are among them; a
  terrace is never on one floor.
- **Rooms** (30 December 2026; `facades.ts`): behind each pane is a made-up room,
  its own paint, furniture, pictures, curtains or blind. Nothing is built: the
  shader follows the line of sight into a box. Gone by 90 m.
- **Gardens** (30 December 2026; `gardens.ts`): the map has no plots, so each
  house gets the ground nearer to it than to its neighbours, as far as the
  road: a low wall, pickets, a clipped hedge or nothing in front (streets
  mostly alike), tall fences behind, a path to each front door, a drive where
  there is room, lawn, beds, bushes and small trees. Grass shows its blades
  within 32 m. About 2 ms a frame on a street full of houses.
- **Corners** (31 December 2026; `corners.ts`): where two roads meet the kerb
  goes round in a curve (4.5 m, 2.3 m into service roads, less where the map
  has short pieces), with its pavement. Its tarmac is laid in 1 m pieces over
  the heights of the roads there, which differ by up to 30 cm on a slope: a
  side road ramps up to the one it joins, and the edges reach down, or the
  ground shows underneath from the saddle.
- **Ways in** (31 December 2026; `gardens.ts`): drives and paths rise to the
  road and run in under its edge; the kerb is dropped there, and fences, hedges
  and plants keep off them.
- **Nothing solid on a road** (30 December 2026; `clear.ts`): houses draw their
  own walls in and leave out a porch with no room (`clearOf`); then, last of
  all, `sweep` takes any wall, step, fence or hedge still in a rider's way out
  of the finished meshes, whatever made it. Railway bridges are built after it.
  Tested on 400 random houses and roads.
- **No shimmer** (same day; `draw.ts`): medium and high draw four samples to a
  pixel and leaves are cut out by how much of one they cover. Nothing fades dot
  by dot, which showed black specks: grass sinks, hedge leaves tuck into their
  middle, trees drop whole leaves over their picture. Costs some speed; still
  to be measured with the graphics card otherwise idle.
- **Off road** the rider keeps to the middle of the track, and friends to one
  side of it.
- **Daylight** (30 December 2026; the rider found the day flat, and dusk
  better): the sky fills the shade with about a fifth of the sun's strength;
  far shadows come from a second map drawn only every 40 m (`shade.ts`, which
  edits Three.js's own light code, so check it when Three.js is updated); cloud
  shadows, darker ground at the foot of walls, light through leaves. 1-2 ms a
  frame more on medium.
- **Weather** (31 December 2026; `weather.ts`, a display setting, Clear by
  default): looks and sounds only, never the ride's feel. Rain: one grey
  cloud and a weak sun (`hour.ts`), streaks in a box round the rider that slant
  with their speed (`falling.ts`; 1,800, 3,500 or 7,000 by level), roads that
  mirror the sky, with puddles and rings where drops fall (`road.ts`), darker
  ground and walls, no birds, fewer people, rain and hissing tyres to hear.
  Mirrors and drops are left out altogether when dry. On high at 4K it drew as
  fast as in the dry, on a busy computer; the rider saw 60 fps on high. Nothing
  falls or lies under a bridge (`shelter.ts`: the nearest three decks), and the
  road there is drier. On medium and high, puddles also mirror houses, walls and
  cars: a second, small picture of those alone, drawn from under the road
  (`mirror.ts`).
- **Snow** (31 December 2026; `snow.ts`): one rule for every material lays it on
  what faces the sky, so nothing is built differently; `snowy` takes how much
  lies where. Wheels keep tracks open: two on quiet roads, all but the sides on
  busy ones (`SNOWED` in `road.ts`). Clipped hedges take an even
  dusting: leaf by leaf it looked like camouflage. Grass is pressed down, light comes back up
  off the ground, and tyres crunch. 57-60 fps on high. Any season can have it.
  A side road starts at the edge of the one it joins (`hidden` in `corners.ts`):
  its end used to show through, which only snow made plain. `patch` is a
  reserved word in shaders, and one that does not compile only goes missing.
- **Cloudy, Mist and Changeable** (31 December 2026): the first two are only
  light (`hour.ts`). Changeable (`airAt` in `weather.ts`) has one spell of sun
  and one of rain in every four, four minutes each in either order, with two of
  cloud between and 75 s to turn; roads dry over four minutes. It goes by the
  clock, not the ride, so sounds and scenery agree. Light follows twice a second;
  what cars and roads mirror only every few seconds, as that takes longer.
- **Summer sun** (31 December 2026): from June to mid-August the afternoon sun
  stands at 50° and not 30, a third stronger, under a deeper blue sky with fewer
  clouds (`summer` in `season.ts`, `dryOn` in `hour.ts`).
- **Helmets** (31 December 2026; `helmet.ts`): black, with ribs and vents cut
  between them, straps and a dial, in place of an egg.
- **Left out:** sunbeams through trees (costly).

## 10. Recording, storage, privacy, Strava

- Append one checksummed record per ride per second to the app data dir;
  crash recovery offers resume or save (checked on Windows: <1 s lost).
  Past-rides screen; FIT export to Downloads, always with the map, with
  optional first/last 200 m trim.
- An export is named after the route, or made up from the towns and villages
  ridden through (fetched like landmarks if not here yet, for 12 s at most),
  else the roads (`naming.rs`). The name is in the file's name
  and, as FIT has no title, in its workout message. Strava reads neither
  (tried 2026-12-30), so the name is also copied when its upload page is opened.
- Record time, position, elevation, distance, speed, power, cadence, gradient
  sent, trainer state; monotonic elapsed time, wall clock only for start;
  simulated time at test speeds. Heart rate saved in the log and FIT.
- SQLite holds settings, the area catalogue and ride summaries. The summary
  screen (after a ride, or from Past Rides) works its figures out from the
  log; summaries in SQLite are not built, and come with the ride history (§8).
- Privacy: no analytics or account; height and Ordnance Survey downloads reveal the
  rough area to the services, so request whole tiles; roads come as one file of all
  England, which reveals nothing; offer to trim 200 m on export.
- Strava v1: export FIT, button opens the upload page. Direct upload later,
  optional: Standard Tier has needed a paid subscription since June 2026; if
  added, request only `activity:write`, OS credential store, system browser
  sign-in, no embedded secret, and note `api-v3.strava.com` from 4 January
  2027.

## 11. Testing

| Level | Tooling | What |
|---|---|---|
| Unit | `cargo test` | physics table, FTMS vectors, gradient smoothing, GPX parse, graph build rules, wire names (`RideCmd` serde names pinned against the UI) |
| Property | `proptest` | position always on the graph; distance never decreases; outputs finite |
| Map fixtures | committed fixtures | bridge, roundabout, dual carriageway, dead end, one-ways |
| Scripted rides | `ride-cli run` + golden traces | journeys, faults, GPX following, exact repeatability |
| UI | Vitest (+ Playwright later) | keymap, focus loss releases keys, junction display, map layer specs (`mapLayers.ts`) |
| Hardware | manual checklist | KICKR checklist before each release |

CI (`.github/workflows/ci.yml`) runs the automated levels on Windows and
Ubuntu: `cargo fmt`, `clippy -D warnings`, `cargo test --workspace`, and
the UI lint/tests/build. No CI step calls a live map service. macOS is out of
CI and release for now (the rider is on Windows); re-add `macos-latest` if a
Mac build is wanted.

## 12. Main risks

| Risk | Response |
|---|---|
| Gradients feel jerky or wrong | Proven one hill in Stage 0; raw and smoothed data visible in debug |
| Complex junctions offer silly choices | Merge nearby nodes; collect awkward local examples as fixtures |
| Bluetooth differs by OS | Tested early, isolated behind the trainer trait |
| Map service limits | Cache now; replaceable source; roads from one file, not a map server |
| 3D takes over the project | Version 1 is complete without it |
| Linux/Windows graphics slow | 2D remains a permanent, supported option; software GL proved fragile for hillshade |
| Name conflict | Renamed to Trundle before release |

## 13. Decisions settled at build time

| Decision | Resolution |
|---|---|
| Area pack binary format | bincode, `pack.bin`; load speed fine on a 25 km area |
| FTMS byte layout | Confirmed on real hardware; conformance open questions remain in `fixtures/ftms/byte-layout.md` §7 |
| Gradient feel lookahead and rate | Tuned on the bike; values in settings |
| FIT writer | Hand-rolled; `fitparser` round-trip in tests |
| Geocoder | Nominatim, fine for personal use; revisit only if the app ever goes public |
| Stage B before C | Stage B is live; the rider said yes to Stage C on 29 December 2026 (§9) |
