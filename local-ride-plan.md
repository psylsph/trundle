# local-ride: build plan

Status: draft for review, 28 December 2026. Nothing has been built.

Detailed engineering plan: [implementation-plan.md](implementation-plan.md).

`local-ride` is a working name. An existing iOS app called [LocalRide](https://apps.apple.com/app/id6756280821) does something very similar, so choose another name before any public release.

## 1. What it is

A cross-platform desktop app that connects to a Wahoo KICKR CORE and lets you ride the real roads around your home. Resistance follows the real gradient. You can roam freely, choosing a direction at each junction, or follow a GPX file.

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
- Automatic Strava upload (section 11 explains why)
- Free steering across the road, traffic, or collisions
- Mobile versions

### Success test

Open the app, press Ride, pedal out of your own road, turn wherever you like, feel the hills you know in the right places, and finish with a file Strava accepts.

## 2. Main decisions

| Area | Choice | Reason |
|---|---|---|
| App shell | Tauri 2 | Small native installers for macOS, Windows and Linux |
| Ride logic | Rust, independent of Tauri | Testable without a window, a trainer or a network |
| Bluetooth | `btleplug` | [Supports Windows, macOS and Linux](https://docs.rs/crate/btleplug/0.12.0). Avoids relying on Web Bluetooth, which Tauri's system webviews don't consistently offer |
| UI | TypeScript, Vite, Svelte | Light, and suits a frequently updated display |
| 2D map | MapLibre GL | Open source, vector maps, pitched view |
| 3D view | Three.js | Full control over a stylised world |
| Roads | OpenStreetMap | Open, routable, tagged with surface, bridges and one-ways |
| Gradient data | 1m LIDAR in England, coarser fallback elsewhere | Accuracy here decides whether the ride feels right |
| Storage | SQLite plus one append-only log per ride | Simple, local and recoverable |

**The key rule:** Rust owns the ride. The UI draws what it is told and sends back intentions such as "turn left". That lets the same ride run in the app, in a test, or from the command line.

## 3. Architecture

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
local-ride/
  crates/
    ride-core/      physics, road graph, navigation, GPX, engine
    ride-trainer/   Trainer trait, FTMS codec, Bluetooth, simulator
    ride-data/      map and elevation download, area building, cache
    ride-record/    ride log, recovery, FIT export
    ride-cli/       headless rides and data inspection
  src-tauri/        commands, events, settings, packaging
  ui/               Svelte screens, MapLibre, Three.js
  fixtures/         small map area, GPX files, scripted rides
```

`ride-core` has no async code, networking, clock access or Tauri dependency. Time is passed in, so tests are repeatable and can run faster than real time.

### Loops

| Loop | Rate | Does |
|---|---|---|
| Engine | 20 Hz fixed step | Physics, position, junction logic |
| UI snapshot | 20 Hz | Sends state over a Tauri channel; UI interpolates to screen refresh |
| Gradient command | At most 2 Hz | Sends only meaningful changes to the trainer |
| Recorder | 1 Hz | Appends one sample to the ride log |

Rates are starting points. Tune the gradient rate on the real trainer.

## 4. Trainer control

### Common interface

Both the KICKR and the simulated bike implement one trait:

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

Connection sequence:

1. Scan for `0x1826`, connect and discover services.
2. Subscribe to bike data, status and Control Point indications.
3. Send Request Control (`0x00`) and wait for success.
4. Send Start (`0x07`) and wait for success.
5. Send simulation parameters (`0x11`) as the gradient changes.
6. On finish, set the gradient to 0%, then disconnect.

Example for a 3.5% climb, no wind, Crr 0.005, drag 0.39 kg/m:

```text
11 00 00 5E 01 32 27
```

Only one Control Point command may be outstanding. If several gradients queue up, send only the latest.

### Details that will bite

- Bike Data fields are optional and flagged. Parse the flags, never fixed offsets.
- Bit 0 of those flags is inverted: 0 means speed **is** present.
- Another connected app can hold control. Show "Close Zwift or the Wahoo app" rather than a generic error.
- macOS needs [`NSBluetoothAlwaysUsageDescription`](https://docs.rs/crate/btleplug/0.12.0/source/README.md) in the app bundle.
- Support for Wahoo's older Bluetooth protocol is a fallback only. Prefer asking for a firmware update.

### Gradient feel

- **Gradient feel** slider, 0 to 100%, default 50%. It scales what the trainer receives, not the on-screen gradient or virtual speed.
- Limit the rate of change, initially to 2 percentage points per second.
- Clamp to the trainer's reported range.
- Look ahead slightly to offset trainer delay; start at 0.5 seconds and tune.
- The KICKR CORE can't drive the wheel downhill. Virtual speed carries on while you coast.

### Lost connection

1. Hold the last power for 1 second, then fade it to zero over 2 seconds.
2. Show a clear banner and retry with increasing delays.
3. Auto-pause when virtual speed reaches zero.
4. On reconnection, request control again and resend the current gradient.

## 5. Test mode: the simulated bike

This is built **before** Bluetooth. Everything else is developed against it.

### Starting it

- Choose "Simulated bike" on the connection screen, or launch with `--sim`.
- A permanent **TEST MODE** badge appears on screen.
- Simulated rides are stored separately and marked as simulated. The FIT device name is "local-ride simulator", and Strava upload is always disabled for them.

### Two behaviours

**Direct power (default).** You set watts and the bike delivers them. Best for testing maps, junctions and UI.

**Rider model.** You control effort, cadence and gear. The bike applies the gradient it was sent, so a hill slows cadence unless you shift or push harder. Best for testing gradient control and feel.

Both add configurable smoothing and slight noise. A fixed random seed gives identical results each time.

### Keyboard

Simulator keys work only in test mode:

| Key | Action |
|---|---|
| `↑` / `↓` | Power up or down 10 W (`Shift` for 50 W) |
| `1` to `5` | Jump to 100, 150, 200, 250 or 300 W |
| `0` | Stop pedalling |
| `Space` (hold) | Coast; power returns on release |
| `S` | 5-second sprint at 700 W |
| `[` / `]` | Shift down or up (rider model) |
| `-` / `=` | Cadence down or up 5 rpm |
| `M` | Swap direct power and rider model |
| `,` / `.` | Slower or faster time: 1×, 2×, 5×, 10×, 20× |

Ride keys work with any trainer:

| Key | Action |
|---|---|
| `←` / `→` | Choose the previous or next exit at the coming junction |
| `B` (hold) | Brake |
| `U` | U-turn |
| `H` | Take me home |
| `P` | Pause or resume |
| `C` | Change camera |
| `F1` | Debug panel |

If the window loses focus, release every held key. This prevents a stuck brake or sprint. Ignore shortcuts while typing in a text field.

### Debug panel

- Raw and smoothed elevation; true, scaled and sent gradient
- Force breakdown: gravity, rolling, air and brake
- Current road segment, distance along it, next junction and chosen exit
- Last messages in both directions, shown as decoded values and hex
- **Teleport:** click any road on the map
- **Gradient override:** fix a gradient regardless of terrain

### Fault buttons

| Fault | Expected result |
|---|---|
| Drop data for 3 s | Power fades and recovers |
| Disconnect | Banner, reconnect, gradient restored |
| Refuse control | Useful message, no crash |
| Delay replies by 2 s | Old gradients dropped, latest sent |
| Send a 2,500 W spike | Rejected by the sanity filter |
| Send malformed data | Logged and ignored |

### Testing the real protocol

The simulator sits behind the FTMS codec. It reads the bytes the app would send to the KICKR and returns encoded Indoor Bike Data, so test mode exercises everything except the radio.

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

`ride-cli run hill-loop.toml` runs these headlessly, including in CI. You can also save a keyboard session as a script, so any bug you find can become a regression test.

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

Steady-state values, calculated for use as unit tests (±0.2 km/h):

| Power | Gradient | Speed |
|---|---|---|
| 100 W | 0% | 25.3 km/h |
| 200 W | 0% | 33.3 km/h |
| 300 W | 0% | 38.8 km/h |
| 200 W | 5% | 14.3 km/h |
| 200 W | 10% | 7.9 km/h |
| 0 W | −5% | 49.8 km/h |

Rules:

- The bike never rolls backwards. It stops and holds.
- An optional descent limit defaults to 70 km/h.
- Automatic slowing for sharp bends is off at first, as it takes away effort you've earned.
- Rough surfaces may raise Crr, behind a setting.

## 7. Map and elevation data

### Setting home

- Search by postcode or click the map, then confirm the exact road.
- Snap to the nearest rideable road and choose the starting direction.
- Store it only on this computer.

### Loading an area

The default is a 10 km radius, changeable from 5 to 25 km. Data is split into tiles of about 5 km. When you come within 2 km of the edge, the next tile loads in the background. If it isn't available, show a clear end-of-map marker and offer a U-turn.

### Roads

Include normal roads, lanes, cycleways and permitted tracks. Exclude motorways, private roads, steps and footpaths. Show bridleways as an option.

**Source caution:** the public Overpass service suits personal use, but its [guidance for regular use](https://wiki.openstreetmap.org/Overpass_API) is under 100 queries and 10 MB a day, summed across an app's users. So:

- Personal version: Overpass, with permanent caching and manual refresh
- Public version: import a Geofabrik regional extract, or host prepared area packs

The downloader sits behind a trait so this can change without touching the ride code.

### Building the graph

1. Split roads wherever they meet.
2. Keep one-way, bridge, tunnel, layer, name, class, surface and roundabout tags.
3. Never join roads that merely cross at different levels.
4. Merge tiny segments and complex junctions into one decision point.
5. Resample each segment every 5 m.
6. Attach elevation and calculate gradient.
7. Build a spatial index and save the finished area pack.

### Elevation

| Place | Source |
|---|---|
| England | Environment Agency 1m terrain model, [about 99% coverage](https://www.data.gov.uk/collections/environment/lidar), Open Government Licence |
| Scotland, Wales, Northern Ireland | National LIDAR where available; confirm once home is known |
| Gaps and elsewhere | A global terrain tile set such as [Mapterhorn](https://protomaps.com/blog/mapterhorn-terrain/) |

The older AWS terrain tiles are easy to use, but are [about 30m resolution](https://raw.githubusercontent.com/wiki/louis-e/arnis/Data-Sources.md). Use them only as a last resort for gradient.

Convert coordinates to British National Grid with the OSTN15 correction. A simple conversion can be several metres out, enough to sample the bank beside a lane.

### Turning height into a believable gradient

1. Sample the road centre and 1.5 m either side; take the median.
2. On bridges, interpolate between the two ends. In tunnels, do the same.
3. Remove isolated spikes.
4. Smooth along the road, starting with a 30 m window.
5. Give every road at a junction the same height there.
6. Calculate gradient over about 20 m.
7. Flag anything over 25% for inspection, and clamp it.

Smooth along continuous roads, not separately on each segment, or gradients will jump at junctions.

**Reality check:** compare three local hills you know with a previous GPS ride or a signed gradient. Do this before investing in 3D.

## 8. Riding and navigation

### Free ride

- From 150 m before a junction, show the exits with road names and arrows.
- The default is the natural continuation: same road name first, then straightest line.
- `←` and `→` change the selection. It locks 10 m before the junction.
- Riding on with no input always works; the app never stops you to ask.
- At a dead end, turn round automatically.
- On a roundabout, choose the exit and travel clockwise.
- One-way streets are respected by default.
- "Take me home" finds a route and preselects each turn. Choosing another exit causes a reroute.

### GPX

Accept tracks and routes, including files with several segments.

1. Parse and preview distance, climbing and profile.
2. Match the line to the road graph, considering direction and continuity as well as distance.
3. Highlight any unmatched parts before starting.
4. Use our elevation, not the often noisy GPX heights.

If the GPX doesn't start at home, offer:

- **Ride to the start** from home
- **Start there** immediately

Unmatched sections follow the original line as a temporary road. During the ride, turns are preselected. Choosing another way switches to free ride, with "Return to route" available. At the end, carry on in free ride or finish.

## 9. Screens and visuals

### Screens

1. **First run:** home, weight, trainer or simulated bike
2. **Start:** large Free ride and Load GPX buttons, trainer status, recent rides
3. **Ride:** the world, essential figures, elevation ahead, junction choices
4. **Summary:** map, distance, time, climbing, average power, export
5. **Settings:** rider, trainer feel, area, units, graphics, data

The ride screen must be readable from two metres away. Power, speed and gradient are largest; distance, time and cadence are secondary.

### Visual stages

**Stage A: 2D map.** Rider marker, route, junction arrows and profile. This is complete enough to train with.

**Stage B: pitched map.** MapLibre with terrain and simple buildings. It is a cheap test of whether 3D adds enough.

**Stage C: local world.** Three.js with:

- Terrain in chunks of about 250 m, with less detail further away
- Road surfaces laid over smoothed terrain, with the rider on the left
- Buildings from map outlines; estimated heights where tags are missing
- Hedges, verges, walls, trees and fields, repeatable from a fixed seed
- Instanced scenery, fog and a moving coordinate origin to prevent jitter
- Low, medium and high settings

It will feel recognisable from road shape, hills and building positions. It won't look like photographs. A few custom landmarks near home could help greatly.

Target 60 fps on your main machine and at least 30 fps on low settings. Linux's system webview is the main graphics uncertainty, so test it early.

## 10. Recording and storage

- Append each sample to disk once a second.
- After a crash, offer to resume or save the unfinished ride.
- Record time, position, elevation, distance, speed, power, cadence, gradient sent and trainer state.
- Use elapsed monotonic time for the ride and wall-clock time only for its start.
- At faster test speeds, record simulated time.

SQLite holds settings, the area catalogue and ride summaries. Cached areas can be viewed and deleted.

FIT export includes position, altitude, distance, speed, power and cadence, marked as virtual cycling. Check files with an independent FIT decoder and a real manual Strava upload.

### Privacy

- No analytics or account.
- Map downloads reveal the rough area to those services. Request whole tiles rather than a radius centred exactly on home.
- Rides start at your front door. Offer to trim the first and last 200 m on export.

## 11. Strava

**Version 1:** export a FIT file, then a button opens Strava's upload page. This needs no API access.

**Later, optional:** direct upload. Strava's uploads support [FIT files and the VirtualRide type](https://developers.strava.com/docs/uploads/). However, [Standard Tier developers have needed a paid Strava subscription](https://communityhub.strava.com/developers-api-7/new-strava-api-update-what-the-message-means-13433) since June 2026.

If you add it:

- Request only `activity:write`.
- Keep tokens in the operating system's credential store.
- Open the system browser for sign-in.
- Don't embed a client secret in a distributed app. Each user supplies their own credentials, or you run a small token service.
- Use the new API address: `https://api-v3.strava.com` is due from [4 January 2027](https://developers.strava.com/docs/changelog/).

## 12. Build stages

Each stage ends with something you can run. Don't start the next until its check passes.

### Stage 0: prove the risky parts (small)

- Set a gradient on your KICKR CORE from a tiny Rust program and read power back.
- Get LIDAR for one known local hill and plot its gradient.
- Open a basic WebGL scene in Tauri on each operating system you care about.

**Check:** all three work, or the plan changes now.

### Stage 1: simulated bike and engine (medium)

- Project skeleton, trainer trait and FTMS codec
- Physics, both simulator behaviours, scripts and faults
- Tiny made-up road network
- Basic window with keyboard controls and debug panel

**Check:** ride the made-up network from the keyboard; speeds match section 6; scripts repeat exactly.

### Stage 2: real roads (large)

- Set home, download and cache an area
- Build the graph, elevation and gradient
- 2D map, junction choices, U-turn and dead ends

**Check:** in test mode, ride 10 km from home with at least 10 turns, then repeat offline. Known hills look right.

### Stage 3: real trainer (medium)

- Scan, connect, control, reconnect and tune feel

**Check:** complete a 45-minute ride; survive a deliberate power cut to the trainer; gradient changes feel smooth.

### Stage 4: record and GPX (medium)

- Ride log, crash recovery, summary and FIT export
- GPX matching, ride-to-start, leave and rejoin
- Take me home

**Check:** kill the app mid-ride and lose no more than 2 seconds; Strava accepts the file; five varied GPX files work.

**This is version 1: a useful training app.**

### Stage 5: 3D (large)

- Pitched map trial, then the Three.js world

**Check:** ride 20 km without visible gaps, jitter or steadily growing memory use.

### Stage 6: packaging and extras (medium)

- Native installers, signing and notarisation, update checks
- Then choose from the backlog

## 13. Testing

| Level | Covers |
|---|---|
| Unit | Physics, FTMS bytes, gradient smoothing, GPX parsing |
| Property | Position always stays on the graph; distance never decreases; no invalid numbers |
| Map fixtures | Bridges, roundabouts, dual carriageways, dead ends, one-ways |
| Scripted rides | Complete journeys, faults and GPX following |
| UI | Key handling, focus loss, junction display |
| Hardware | Real KICKR checklist before each release |

CI runs the first five levels on macOS, Windows and Linux. No automated test calls live map services.

## 14. Main risks

| Risk | Response |
|---|---|
| Gradients feel jerky or wrong | Prove one hill in Stage 0; keep raw and smoothed data visible |
| Complex junctions offer silly choices | Merge nearby nodes; collect awkward local examples as fixtures |
| Bluetooth differs by operating system | Test early; isolate it behind the trainer trait |
| Map service limits | Cache now; replaceable source; no public release on Overpass |
| 3D takes over the project | Version 1 is complete without it |
| Linux graphics are slow | 2D remains a permanent, supported option |
| Name conflict | Rename before release |

## 15. Backlog

- ESP32 handlebar buttons for turns, braking and U-turn
- Heart rate monitor support: a Bluetooth strap or watch (standard Heart Rate service, `0x180D`) connected alongside the trainer, shown on the ride screen and saved in the ride log and FIT file (built; matched a watch on a short ride, one 28 s gap still to explain)
- ERG mode and structured workouts
- Ghost of a previous ride
- "Roads ridden" map, for completing every local road
- Real local weather and wind
- Climb detection and personal bests
- TV display with a phone remote

## 16. Decisions

Answered 28 December 2026.

1. **Main computer:** Windows. Tauri uses the system WebView2 on Windows, so the Linux graphics uncertainty in section 9 does not apply; test Linux later only if desired.
2. **Home nation:** England. Use the Environment Agency 1m terrain model (section 7) for gradient data; no other nation's LIDAR needed.
3. **One-way streets:** no preference. Keep the default: obey.
4. **Audience:** personal use only. Overpass is fine for personal use (section 7); no packaging or release work needed, though the plan keeps it possible.
5. **Svelte:** confirmed after explanation. Keeping Svelte.
