//! `ride-desktop` — the Tauri shell (build plan §4.4, §5).
//!
//! The only crate that knows Tauri exists (§2): everything here translates
//! between the window and the pure crates. One task steps the engine at
//! 20 Hz; the UI subscribes with a `tauri::ipc::Channel` and sends keys as
//! [`RideCmd`] messages.

mod backup;
mod fitness;
#[cfg(target_os = "linux")]
mod gpu;
mod history;
mod migrate;
mod naming;
mod routes;

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tauri::ipc::{Channel, Response};
use tauri::{Manager, State};
use tokio::sync::{Mutex as AsyncMutex, MutexGuard};

use ride_core::area::AreaPack;
use ride_core::company::{Companion, Friends, Ghost, Pace};
use ride_core::engine::{
    DebugInfo, Engine, RideAction, RideConfig, SkipTo, Snapshot, Start, WayAhead,
};
use ride_core::generate::Wish;
use ride_core::gpx::{Matched, Route};
use ride_core::graph::Dir;
use ride_core::ridden;
use ride_core::stretch::{self, Known, Races};
use ride_core::surface::Surface;
use ride_core::workout::{self, Hold};
use ride_data::cache::{AreaCache, CachedSource};
use ride_data::coords::{bng_to_wgs84, wgs84_to_bng};
use ride_data::dem::Ground;
use ride_data::extract;
use ride_data::geocode::{Geocoder, Place};
use ride_data::graphbuild::ElevationSource;
use ride_data::live::LiveSource;
use ride_data::loader::{self, Coverage, Progress, Snap, compass};
use ride_data::osm::Landmark;
use ride_data::scene::{Hills, Scene};
use ride_data::source::DataError;
use ride_data::store::{HomeChoice, Setup, SetupDraft, Store};
use ride_data::tiles::Bbox;
use ride_data::tiles::{TileId, tiles_in_radius};
use ride_data::{areas, openmap, overlays};
use ride_record::fit;
use ride_record::log::{Header, Note, Ride, RideLog, Sample};
use ride_record::recorder::Recorder;
use ride_record::rides::{self, Summary};
use ride_trainer::ble::{BtleHeart, BtleLink};
use ride_trainer::driver::Wire;
use ride_trainer::driver::{FtmsTrainer, Want, faded_power, plausible_power};
use ride_trainer::ftms::{
    BikeData, ControlCommand, ResultCode, SimParams, decode_bike_data, decode_control_response,
    decode_machine_status,
};
use ride_trainer::heart::{HeartMonitor, HeartStatus, SimHeart};
use ride_trainer::sim::{Fault, SimBike, SimulationMode, Telemetry};
use ride_trainer::{Trainer, TrainerInfo};

/// The 20 Hz loop period (§4.4).
const TICK: Duration = Duration::from_millis(50);

/// Time-scale ladder for `,` / `.` (§5): 1×, 2×, 5×, 10×, 20×.
pub const TIME_SCALES: [f64; 5] = [1.0, 2.0, 5.0, 10.0, 20.0];

/// Power presets for keys `1`–`5` (§5).
pub const PRESETS_W: [f64; 5] = [100.0, 150.0, 200.0, 250.0, 300.0];

/// Sprint power and length for `S` (§5).
const SPRINT_W: f64 = 700.0;
const SPRINT_S: f64 = 5.0;

/// The elevation strip: how far ahead, and how often it is sampled.
const AHEAD_M: f64 = 1000.0;
const AHEAD_STEP_M: f64 = 20.0;
/// Enough road to round a corner by, and how closely it is followed.
const ROAD_M: f64 = 24.0;
const ROAD_STEP_M: f64 = 2.0;
/// Always this much of it: strangers are met and caught on it.
const MEET_M: f64 = 200.0;
/// How closely the road ahead is searched for a climb or a sprint.
const NOTICE_STEP_M: f64 = 10.0;
/// Other riders further ahead than this are not drawn. Friends stay nearer.
const SIGHT_M: f64 = 160.0;
/// A dead end this close to unmapped ground is the end of the map.
const EDGE_MARGIN_M: f64 = 60.0;
/// An interrupted ride may be picked up on a road this close to where it
/// stopped, if the map has been rebuilt since.
const REJOIN_M: f64 = 50.0;
/// How close the same road on the same ground must be after a rebuild.
const SAME_PLACE_M: f64 = 5.0;
/// Wait before asking for more map again after a failure.
const GROW_RETRY: Duration = Duration::from_secs(60);
/// How long the hills take to come back once a power is no longer held.
const HILLS_BACK_S: f64 = 10.0;
/// What the trainer may be asked to hold.
const HOLD_W: std::ops::RangeInclusive<f64> = 30.0..=1000.0;
/// Rides shorter than this never got going and are not kept.
const MIN_RIDE_M: f64 = 1.0;
/// Left off each end of an export on request, to hide home (build plan §10).
const TRIM_M: f64 = 200.0;
/// The longest an export waits for the names of places nearby.
const NAMING: Duration = Duration::from_secs(12);
const STRAVA_UPLOAD: &str = "https://www.strava.com/upload/select";
/// No address leads to the routes of whoever is signed in: `/user/me` is a
/// person called Me.
const KOMOOT: &str = "https://www.komoot.com/";

/// One frame pushed to the UI at 20 Hz.
#[derive(Clone, Serialize)]
pub struct Frame {
    pub snap: Snapshot,
    /// Rider position in WGS84 [lon, lat] for the map; BNG stays internal.
    pub position_wgs84: [f64; 2],
    /// Compass bearing of travel, degrees.
    pub bearing_deg: f64,
    /// `[distance_m, elevation_m]` along the path ahead.
    pub ahead: Vec<[f64; 2]>,
    /// The start of that path, for taking corners and placing other riders:
    /// east, north and height, metres.
    pub road: Vec<[f64; 3]>,
    /// The roads those points are on.
    pub ways: Vec<WayAhead>,
    /// Ride time, excluding pauses.
    pub elapsed_s: f64,
    /// `[lon, lat]` of the edge of the map, when the road ahead runs out
    /// there.
    pub end_of_map: Option<[f64; 2]>,
    /// More map is on its way.
    pub map_loading: bool,
    /// Goes up when the map has grown and should be drawn again.
    pub map_version: u32,
    /// Goes up when the way home changes, starts or is called off.
    pub home_version: u32,
    /// Riding friends, and the ghost of an earlier ride.
    pub company: Vec<CompanionView>,
    /// The climb or sprint being raced, about to be, or just done.
    pub stretch: Option<stretch::View>,
    /// The power being held instead of the hills (ERG).
    pub hold: Option<workout::View>,
    pub debug: DebugInfo,
    pub tel: ride_trainer::sim::Telemetry,
    /// What the rider should do about the trainer, if anything.
    pub trainer_problem: Option<String>,
    /// Why the ride is not being saved, if it is not.
    pub record_problem: Option<String>,
    /// `None` when riding without a heart rate monitor.
    pub heart: Option<HeartStatus>,
    /// 1 to 5, when there is a reading and the rider has set their maximum.
    pub heart_zone: Option<usize>,
    pub simulated: bool,
    pub time_scale: f64,
}

/// Someone else on the road, for the map.
#[derive(Clone, Serialize)]
pub struct CompanionView {
    #[serde(flatten)]
    pub who: Companion,
    pub position_wgs84: [f64; 2],
    pub bearing_deg: f64,
}

/// One FTMS message in either direction, for the debug panel (§4.4).
#[derive(Clone, Serialize)]
pub struct MsgLog {
    pub at_s: f64,
    /// `true` = app → trainer.
    pub to: bool,
    pub hex: String,
    pub decoded: String,
}

/// Anything the UI can ask the shell to do (the UI owns the key map, §5).
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum RideCmd {
    /// `↑`/`↓`: ±watts (`Shift` = ±50).
    PowerDelta { watts: f64 },
    /// `1`–`5`: jump to a preset.
    Preset { index: u8 },
    /// `0`: stop pedalling.
    Stop,
    /// `Space` held/released: coast.
    Coast { held: bool },
    /// `S`: 5-second sprint at 700 W.
    Sprint,
    /// `[` / `]`.
    Gear { delta: i32 },
    /// `-` / `=`.
    CadenceDelta { rpm: i32 },
    /// `M`.
    ModeToggle,
    /// `,` / `.`: step the time scale.
    TimeScaleStep { step: i32 },
    /// `B` held/released.
    Brake { held: bool },
    /// Junction choice: absolute index into the ranked exits (`←`/`→`).
    SelectExit { index: usize },
    /// `U`. serde's camelCase would call this "uTurn"; the UI sends
    /// "uturn" (ui/src/lib/types.ts), so pin the wire name.
    #[serde(rename = "uturn")]
    UTurn,
    /// `P`: pause or resume.
    PauseToggle,
    /// `C`.
    Camera,
    /// `H`; `quiet`: by quiet roads rather than the shortest way.
    GoHome {
        #[serde(default)]
        quiet: bool,
    },
    /// At the end of a route: start winding down, or stop doing so.
    CoolDown { on: bool },
    /// Hold this power (ERG), or go back to the hills.
    HoldPower { watts: Option<f64> },
    /// Debug panel fault buttons (§5).
    Fault { name: String },
    /// Debug panel gradient override (§4.4); `None` clears it.
    Override { pct: Option<f64> },
}

/// What is being pedalled.
enum Bike {
    Sim(Box<SimBike>),
    Real(Box<FtmsTrainer<BtleLink>>),
}

/// The rider's choice on the start screen.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum HeartChoice {
    Off,
    Strap,
    /// Made up; only ever with the simulated bike.
    Sim,
}

/// What the start screen asks for.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RideOptions {
    seed: u64,
    real: bool,
    feel_pct: f64,
    heart: HeartChoice,
    #[serde(default)]
    max_heart_bpm: Option<u8>,
    #[serde(default)]
    ftp_w: Option<u16>,
    resume: Option<String>,
    /// The name of a saved GPX route to follow.
    #[serde(default)]
    route: Option<String>,
    /// Begin with the way from home to where that route starts.
    #[serde(default)]
    from_home: bool,
    /// Begin this far along that route instead, metres.
    #[serde(default)]
    start_m: Option<f64>,
    /// A finished ride to race, by file name.
    #[serde(default)]
    ghost: Option<String>,
    /// Friends to ride with.
    #[serde(default)]
    friends: Vec<Pace>,
}

/// What a ride is following: a GPX route, or the line of an earlier ride.
#[derive(Clone)]
struct Line {
    points: Vec<[f64; 2]>,
    /// The earlier ride, when it is a race: its time at each point.
    times: Option<Vec<f64>>,
    /// Begin with the way there from home.
    from_home: bool,
}

/// A [`Line`] laid on the roads of a map.
struct Laid {
    line: Line,
    /// That map, with paths where the line has no road. Only for this ride:
    /// it is never saved.
    area: AreaPack,
    path: Matched,
    preview: routes::RoutePreview,
    ghost: Option<Ghost>,
}

impl Line {
    /// The route or earlier ride named; `Ok(None)` when neither is.
    fn read(
        state: &AppState,
        route: Option<&String>,
        from_home: bool,
        ghost: Option<&String>,
    ) -> Result<Option<Self>, String> {
        if let Some(file) = ghost {
            let ride = rides::read_finished(&state.rides_dir(), file).map_err(|e| e.to_string())?;
            return Ok(Some(Self {
                points: ride.samples.iter().map(|s| s.position).collect(),
                times: Some(ride.samples.iter().map(|s| s.elapsed_s).collect()),
                from_home: false,
            }));
        }
        let Some(name) = route else {
            return Ok(None);
        };
        let points = routes::read(&state.routes_dir(), name)?;
        Ok(Some(Self {
            points,
            times: None,
            from_home,
        }))
    }

    /// No `ground`, no paths of its own.
    fn lay(
        self,
        area: &AreaPack,
        ground: Option<&mut dyn ElevationSource>,
    ) -> Result<Laid, String> {
        let mut area = area.clone();
        let (mut path, mut preview) = routes::fit(&mut area, &self.points, ground)?;
        if self.from_home {
            (path, preview) = routes::from_home(&area, &path)?;
        }
        let ghost = self.times.as_ref().and_then(|times| {
            let ride: Vec<_> = std::iter::zip(times.clone(), self.points.clone()).collect();
            Ghost::new(&area.graph, &path, &ride)
        });
        Ok(Laid {
            line: self,
            area,
            path,
            preview,
            ghost,
        })
    }
}

enum Heart {
    Off,
    Strap(HeartMonitor),
    Sim(SimHeart),
}

impl Heart {
    fn start(choice: HeartChoice, simulated_bike: bool) -> Self {
        match choice {
            HeartChoice::Strap => Heart::Strap(HeartMonitor::start(BtleHeart::default())),
            HeartChoice::Sim if simulated_bike => Heart::Sim(SimHeart::default()),
            HeartChoice::Sim | HeartChoice::Off => Heart::Off,
        }
    }

    fn latest(&mut self, dt: f64, power_w: f64) -> Option<HeartStatus> {
        match self {
            Heart::Off => None,
            Heart::Strap(monitor) => Some(monitor.latest()),
            Heart::Sim(heart) => Some(heart.step(dt, power_w)),
        }
    }
}

struct Session {
    engine: Engine,
    bike: Bike,
    heart: Heart,
    max_heart_bpm: Option<u8>,
    recorder: Recorder,
    /// Ride time of the next sample, once a second.
    next_record_s: f64,
    /// Last believable power, for the sanity filter.
    power_w: f64,
    /// When the simulated radio went quiet, and the power then.
    lost: Option<(f64, f64)>,
    /// Paused by us because the trainer went away.
    auto_paused: bool,
    channel: Channel<Frame>,
    /// The area being ridden, so the map and the engine can never disagree.
    area: AreaPack,
    /// What is being followed, and how it lies on the roads.
    route: Option<(Line, routes::RoutePreview)>,
    ghost: Option<Ghost>,
    races: Races,
    friends: Friends,
    /// `None` on the demo village, which has no edge.
    coverage: Option<Coverage>,
    /// Where that map is saved: home's, or one fetched for the route.
    map_dir: PathBuf,
    map_version: u32,
    /// The download of more map, near the edge of this one.
    growing: Option<tauri::async_runtime::JoinHandle<()>>,
    /// Not before this, after a failure.
    grow_after: Instant,
    /// Desired direct power while the sim is in DirectPower mode (§5).
    direct_w: f64,
    time_scale_idx: usize,
    coasting: bool,
    sprint_until_s: f64,
    elapsed_s: f64,
    /// Control held and the trainer started (build plan §4, steps 3–4).
    controlled: bool,
    /// Last thing asked of the simulator, so only changes go out.
    last_want: Option<Want>,
    /// The last reading.
    tel: Telemetry,
    /// The power being held instead of the hills.
    hold: Option<Hold>,
    /// The share of the hills the trainer gets.
    hills: f64,
    /// Earliest time to ask for control again after a refusal.
    retry_control_s: f64,
}

impl Session {
    /// What the trainer is to do for the next `dt` seconds.
    fn want(&mut self, dt: f64) -> Want {
        let mut power = None;
        if let Some(hold) = &mut self.hold {
            if let Bike::Real(trainer) = &self.bike
                && trainer.no_erg()
            {
                hold.only_follow();
            }
            let riding = self.tel.connected && !self.engine.debug().paused;
            let watts = hold.step(dt, self.tel.power_w, self.tel.cadence_rpm, riding);
            power = (!hold.follows_only()).then_some(watts);
        }
        self.hills = match power {
            Some(_) => 0.0,
            None => (self.hills + dt / HILLS_BACK_S).min(1.0),
        };
        self.engine.set_hills(self.hills);
        power.map_or_else(
            || {
                Want::Hill(SimParams {
                    grade_pct: self.engine.debug().sent_grade_pct,
                    ..SimParams::default()
                })
            },
            Want::Power,
        )
    }

    fn hold_power(&mut self, watts: Option<f64>) {
        let watts = watts.map(|w| w.clamp(*HOLD_W.start(), *HOLD_W.end()));
        match (&mut self.hold, watts) {
            (Some(hold), Some(w)) => hold.set_target(w),
            (hold, watts) => *hold = watts.map(|w| Hold::new(w, self.tel.power_w)),
        }
        self.recorder.note(Note {
            elapsed_s: self.elapsed_s,
            text: watts.map_or("no longer holding a power".into(), |w| {
                format!("holding {w:.0} W")
            }),
        });
    }

    fn map_loading(&self) -> bool {
        self.growing
            .as_ref()
            .is_some_and(|task| !task.inner().is_finished())
    }

    /// Near the edge of the map, start fetching what lies beyond. A map from
    /// an older version is built again the same way.
    fn grow_if_near_edge(&mut self, state: &AppState, [e, n]: [f64; 2]) {
        if self.map_loading() || Instant::now() < self.grow_after {
            return;
        }
        let within_m = if self.map_dir == state.area_dir() {
            loader::GROW_WITHIN_M
        } else {
            loader::GROW_WITHIN_STRIP_M
        };
        let had = self.coverage.as_ref();
        let Some(wanted) = had.and_then(|c| c.grown(e, n, within_m).or_else(|| c.outdated()))
        else {
            return;
        };
        let line = self.route.as_ref().map(|r| r.0.clone());
        let state = state.clone();
        self.growing = Some(tauri::async_runtime::spawn(async move {
            let result = grow_map(&state, wanted, line).await;
            if let Some(s) = state.session.lock().await.as_mut() {
                s.recorder.note(Note {
                    elapsed_s: s.elapsed_s,
                    text: match result {
                        Ok(()) => "map: more loaded".into(),
                        Err(e) => format!("map: no more loaded: {e}"),
                    },
                });
                s.grow_after = Instant::now() + GROW_RETRY;
            }
        }));
    }
}

/// The heights under one map. Others may be kept from elsewhere: a route there
/// is off this map, not a path on it with no road.
struct MapGround<'a, G = Ground> {
    kept: G,
    coverage: &'a Coverage,
}

impl<'a> MapGround<'a> {
    fn open(areas: &Path, coverage: &'a Coverage) -> Result<Self, String> {
        let kept = AreaCache::open(areas)
            .and_then(|cache| Ground::open(&cache))
            .map_err(|e| e.to_string())?;
        Ok(Self { kept, coverage })
    }
}

impl<G: ElevationSource> ElevationSource for MapGround<'_, G> {
    fn sample(&mut self, e: f64, n: f64) -> Option<f64> {
        self.coverage
            .contains(e, n)
            .then(|| self.kept.sample(e, n))?
    }
}

/// The map of `wanted`, downloading only what is not kept already, and `line`
/// laid on it.
async fn rebuild(
    state: &AppState,
    wanted: Coverage,
    line: Option<Line>,
) -> Result<(AreaPack, Coverage, Option<Laid>), String> {
    let cache = AreaCache::open(state.data_dir.join("areas")).map_err(|e| e.to_string())?;
    let source = CachedSource::new(LiveSource::new().map_err(|e| e.to_string())?, cache);
    let fetched = loader::fetch(&source, wanted, false, |_| {})
        .await
        .map_err(|e| e.to_string())?;
    let home = state.store.setup().map_err(|e| e.to_string())?;
    let areas = state.data_dir.join("areas");
    tauri::async_runtime::spawn_blocking(move || {
        let (mut area, coverage) =
            loader::build(fetched, &Default::default()).map_err(|e| e.to_string())?;
        if let Some(setup) = home {
            home_on(&mut area, &coverage, &setup.home)?;
        }
        let lay = |line: Line| {
            let mut ground = MapGround::open(&areas, &coverage)?;
            line.lay(&area, Some(&mut ground))
        };
        let laid = line.map(lay).transpose()?;
        Ok((area, coverage, laid))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Put home on a map, unless the map is of somewhere else.
fn home_on(
    area: &mut AreaPack,
    coverage: &Coverage,
    home: &HomeChoice,
) -> Result<Option<Start>, String> {
    let (e, n) = wgs84_to_bng(home.lat, home.lon).map_err(|e| e.to_string())?;
    if !coverage.contains(e, n) {
        return Ok(None);
    }
    let (home, dir) = loader::place_home(area, home.lat, home.lon, home.bearing_deg)
        .map_err(|e| e.to_string())?;
    Ok(Some(Start {
        segment: home.segment,
        dir,
        at_m: home.at_m,
    }))
}

/// Build the saved map again if an older version made it, or if it has ground
/// not joined to home: one version rode routes from far away on it.
async fn update_saved_map(state: &AppState) -> Result<(), String> {
    let _one_at_a_time = state.preparing.lock().await;
    let Ok(coverage) = loader::coverage(&state.area_dir()) else {
        return Ok(()); // no map yet
    };
    let joined = match state.store.setup().map_err(|e| e.to_string())? {
        Some(Setup { home, .. }) => {
            let (e, n) = wgs84_to_bng(home.lat, home.lon).map_err(|e| e.to_string())?;
            coverage.joined_to(e, n)
        }
        None => None,
    };
    let Some(wanted) = joined.or_else(|| coverage.outdated()) else {
        return Ok(());
    };
    let (area, coverage, _) = rebuild(state, wanted, None).await?;
    // A ride begun meanwhile has the old map, and changes it itself.
    let _not_now = state.starting.lock().await;
    let session = state.session.lock().await;
    if session.is_none() {
        drop_old_overlays(&state.area_dir(), &coverage);
        loader::save(&state.area_dir(), &area, &coverage).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Fetch the ground missing from `wanted`, rebuild the map with it, and lay
/// that under the ride in progress. Ending the ride cancels this.
async fn grow_map(state: &AppState, wanted: Coverage, line: Option<Line>) -> Result<(), String> {
    let _one_at_a_time = state.preparing.lock().await;
    let (plain, coverage, laid) = rebuild(state, wanted, line).await?;
    let area = laid.as_ref().map_or(&plain, |l| &l.area).clone();
    // A turn already picked is a place in the old map: let it be taken first.
    let mut session = loop {
        let guard = state.session.lock().await;
        match guard.as_ref() {
            None => return Ok(()),
            Some(s) if !s.engine.mid_turn() => break guard,
            Some(_) => {}
        }
        drop(guard);
        tokio::time::sleep(Duration::from_millis(200)).await;
    };
    let Some(s) = session.as_mut() else {
        return Ok(());
    };
    let (position, heading) = s.engine.pose();
    let (segment, dir, at_m) = area
        .graph
        .locate(position, heading, SAME_PLACE_M)
        .ok_or("the road here is not on the new map")?;
    let gone_m = s.engine.route_status().map_or(0.0, |r| r.gone_m);
    let follow = laid
        .as_ref()
        .map(|l| Route::resume(&l.path, &area.graph, (segment, dir), at_m, gone_m));
    // While the ride is held still, and before the screens ask for it.
    drop_old_overlays(&s.map_dir, &coverage);
    loader::save(&s.map_dir, &plain, &coverage).map_err(|e| e.to_string())?;
    let at = Start { segment, dir, at_m };
    s.engine.change_area(area.clone(), at, follow);
    if let Some(laid) = laid {
        s.route = Some((laid.line, laid.preview));
        // A race already run keeps its result.
        if !s.ghost.as_ref().is_some_and(Ghost::finished) {
            s.ghost = laid.ghost;
        }
    }
    s.area = area;
    s.coverage = Some(coverage);
    s.map_version += 1;
    Ok(())
}

/// What Trundle keeps in the way of downloaded map.
#[derive(Serialize)]
struct SavedAreas {
    areas: Vec<SavedAreaInfo>,
    /// The map of England that they are cut from.
    england: Option<extract::Kept>,
    /// Home, in 5 km tiles from the grid's corner.
    home: Option<[f64; 2]>,
}

#[derive(Serialize)]
struct SavedAreaInfo {
    id: String,
    kind: areas::Kind,
    /// From home: kilometres and compass bearing.
    away: Option<(f64, f64)>,
    bytes: u64,
    /// Ground with heights, square kilometres.
    km2: f64,
    fetched_at: Option<i64>,
    /// Some of it is on the map in use.
    on_map: bool,
    /// Routes whose own map lies on it.
    routes: Vec<String>,
    tiles: Vec<[i32; 2]>,
}

/// The areas kept, and home in BNG metres.
fn areas_kept(state: &AppState) -> Result<(Vec<areas::SavedArea>, Option<[f64; 2]>), String> {
    let cache = AreaCache::open(state.data_dir.join("areas")).map_err(|e| e.to_string())?;
    // A map lost or deleted leaves home's downloads like any other.
    let setup = state.store.setup().map_err(|e| e.to_string())?;
    let mut home = None;
    let mut ground = None;
    if let Some(s) = setup.filter(|_| state.has_area()) {
        let (e, n) = wgs84_to_bng(s.home.lat, s.home.lon).map_err(|e| e.to_string())?;
        home = Some([e, n]);
        ground = Some(coverage_of(s.home.lat, s.home.lon, s.radius_km)?);
    }
    let kept = areas::saved(&cache, ground.as_ref()).map_err(|e| e.to_string())?;
    Ok((kept, home))
}

#[tauri::command]
async fn saved_areas(state: State<'_, AppState>) -> Result<SavedAreas, String> {
    let (kept, home) = areas_kept(&state)?;
    let on_map = loader::coverage(&state.area_dir()).ok();
    let strips = state.route_maps();
    let dir = state.routes_dir();
    let areas = kept
        .iter()
        .map(|a| {
            let [e, n] = a.centre();
            SavedAreaInfo {
                id: a.id(),
                kind: a.kind,
                away: home.map(|[he, hn]| {
                    let (x, y) = (e - he, n - hn);
                    (x.hypot(y) / 1000.0, loader::compass(y.atan2(x)))
                }),
                bytes: a.bytes,
                km2: a.ground.blocks.len() as f64 * (loader::BLOCK_M / 1000.0).powi(2),
                fetched_at: a.fetched_at,
                on_map: on_map
                    .as_ref()
                    .is_some_and(|m| m.blocks.intersection(&a.ground.blocks).next().is_some()),
                routes: strips
                    .iter()
                    .filter(|(_, map)| map.without(&a.tiles).is_some())
                    .map(|(name, _)| routes::title(&dir, name, None))
                    .collect(),
                tiles: a.tiles.iter().map(|t| [t.tx, t.ty]).collect(),
            }
        })
        .collect();
    let cache = AreaCache::open(state.data_dir.join("areas")).map_err(|e| e.to_string())?;
    Ok(SavedAreas {
        areas,
        england: extract::kept(&cache),
        home: home.map(|p| p.map(|v| v / ride_data::tiles::TILE_M)),
    })
}

/// Delete the map of England. The maps made from it stay.
#[tauri::command]
async fn delete_england(state: State<'_, AppState>) -> Result<(), String> {
    let cache = AreaCache::open(state.data_dir.join("areas")).map_err(|e| e.to_string())?;
    extract::remove(&cache).await.map_err(|e| e.to_string())
}

/// Delete what stopped downloads left, once it can be cut again without one.
async fn tidy_downloads(state: &AppState) -> Result<(), String> {
    let _one_at_a_time = state.preparing.lock().await;
    let cache = AreaCache::open(state.data_dir.join("areas")).map_err(|e| e.to_string())?;
    if !extract::is_here(&cache) {
        return Ok(());
    }
    let mut in_use = BTreeSet::new();
    if state.has_area() {
        // Not knowing what the map stands on is a reason to delete nothing.
        let home = loader::coverage(&state.area_dir()).map_err(|e| e.to_string())?;
        in_use.extend(home.road_tiles());
    }
    for (_, map) in state.route_maps() {
        in_use.extend(map.road_tiles());
    }
    areas::tidy(&cache, &in_use).map_err(|e| e.to_string())
}

fn area_named(state: &AppState, id: &str) -> Result<areas::SavedArea, String> {
    let (kept, _) = areas_kept(state)?;
    kept.into_iter()
        .find(|a| a.id() == id)
        .ok_or_else(|| "that area is no longer kept".into())
}

/// Delete an area's downloads. Ground that was on the map comes off it first;
/// without home there is no map, and setup starts over.
#[tauri::command]
async fn delete_area(id: String, state: State<'_, AppState>) -> Result<(), String> {
    let _one_at_a_time = state.preparing.lock().await;
    if state.session.lock().await.is_some() {
        return Err("finish the ride first".into());
    }
    let area = area_named(&state, &id)?;
    let dir = state.area_dir();
    if area.kind == areas::Kind::Home {
        for file in [
            "pack.bin",
            "coverage.json",
            "overlays_v2",
            "buildings.geojson",
            DEM_KEY,
        ] {
            match std::fs::remove_file(dir.join(file)) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.to_string()),
                _ => {}
            }
        }
    } else if let Ok((_, had)) = loader::load(&dir)
        && let Some(left) = had.without(&area.tiles)
    {
        let (pack, left, _) = rebuild(&state, left, None).await?;
        drop_old_overlays(&dir, &left);
        loader::save(&dir, &pack, &left).map_err(|e| e.to_string())?;
    }
    // The routes stay, and can have their maps fetched again.
    for (name, map) in state.route_maps() {
        if map.without(&area.tiles).is_some() {
            std::fs::remove_dir_all(routes::map_dir(&state.routes_dir(), &name))
                .map_err(|e| e.to_string())?;
        }
    }
    *state.pending.lock().unwrap() = None;
    *state.scene.lock().unwrap() = None;
    *state.away.lock().unwrap() = None;
    let root = state.data_dir.join("areas");
    tauri::async_runtime::spawn_blocking(move || {
        areas::remove(&AreaCache::open(root)?, &area.tiles)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

/// The map of an area already kept, for the rider to pick a new home on.
#[tauri::command]
async fn open_area(id: String, state: State<'_, AppState>) -> Result<OpenArea, String> {
    let _one_at_a_time = state.preparing.lock().await;
    let area = area_named(&state, &id)?;
    let (pack, coverage, _) = rebuild(&state, area.ground.clone(), None).await?;
    let roads = geojson_of(&pack);
    // The middle of an odd shape can be a place with no roads at all.
    let centre = area.centre();
    let road = pack.graph.nearest(centre).and_then(|(id, at_m, _)| {
        let segment = pack.graph.segment(id)?;
        Some(segment.point_at(at_m).0)
    });
    *state.pending.lock().unwrap() = Some((pack, coverage));
    Ok(OpenArea {
        roads,
        centre: lonlat(road.unwrap_or(centre)),
    })
}

#[derive(Serialize)]
struct OpenArea {
    roads: serde_json::Value,
    centre: [f64; 2],
}

/// Beside a saved map: which folder of `dem` holds its 3D ground.
const DEM_KEY: &str = "dem";

/// Shared shell state; cheap to clone (all `Arc`s), so the ride loop and the
/// commands share one instance. Nothing awaits inside a std-mutex section.
#[derive(Clone)]
pub struct AppState {
    session: Arc<AsyncMutex<Option<Session>>>,
    messages: Arc<Mutex<VecDeque<MsgLog>>>,
    /// What the heart rate strap did this ride: ride time and words. Apart
    /// from `messages`, which trainer traffic flushes within a minute.
    strap_events: Arc<Mutex<VecDeque<(f64, String)>>>,
    /// Built but not yet confirmed: waiting for the rider to click home.
    pending: Arc<Mutex<Option<(AreaPack, Coverage)>>>,
    /// A map to make routes on somewhere other than home, starting at its `home`.
    away: Arc<Mutex<Option<(AreaPack, Coverage)>>>,
    /// Held for the length of a download, so two cannot run at once.
    preparing: Arc<AsyncMutex<()>>,
    fetching_overlays: Arc<AsyncMutex<()>>,
    /// Held while a ride starts: its map must not change on disk meanwhile.
    starting: Arc<AsyncMutex<()>>,
    /// What the first-person scenery is cut from, for the ride in progress.
    scene: Arc<Mutex<Option<Scene>>>,
    store: Arc<Store>,
    geocoder: Arc<Geocoder>,
    data_dir: PathBuf,
    export_dir: PathBuf,
    /// Looking out for routes downloaded in the browser.
    downloads: Arc<Mutex<Option<routes::Downloads>>>,
    last_export: Arc<Mutex<Option<PathBuf>>>,
    backup: Arc<backup::Backup>,
    importing: Arc<history::Importing>,
}

impl AppState {
    fn new(data_dir: PathBuf, export_dir: PathBuf) -> Result<Self, String> {
        let store = Store::open(&data_dir.join("settings.sqlite")).map_err(|e| e.to_string())?;
        Ok(Self {
            session: Arc::default(),
            messages: Arc::default(),
            strap_events: Arc::default(),
            pending: Arc::default(),
            away: Arc::default(),
            preparing: Arc::default(),
            fetching_overlays: Arc::default(),
            starting: Arc::default(),
            scene: Arc::default(),
            store: Arc::new(store),
            geocoder: Arc::default(),
            data_dir,
            export_dir,
            downloads: Arc::default(),
            last_export: Arc::default(),
            backup: Arc::default(),
            importing: Arc::default(),
        })
    }

    /// The map is worked on by one task at a time; say so while another has it.
    async fn wait_for_map(&self, progress: &Channel<Progress>) -> MutexGuard<'_, ()> {
        if let Ok(ours) = self.preparing.try_lock() {
            return ours;
        }
        let _ = progress.send(Progress {
            stage: "waiting",
            done: 0,
            total: 1,
        });
        self.preparing.lock().await
    }

    fn area_dir(&self) -> PathBuf {
        self.data_dir.join("area")
    }

    fn rides_dir(&self) -> PathBuf {
        self.data_dir.join("rides")
    }

    fn routes_dir(&self) -> PathBuf {
        self.data_dir.join("routes")
    }

    fn has_area(&self) -> bool {
        self.area_dir().join("pack.bin").exists()
    }

    /// Where a route's own map is, if one was fetched for it.
    fn route_map_dir(&self, name: &str) -> Option<PathBuf> {
        routes::find(&self.routes_dir(), name).ok()?;
        let dir = routes::map_dir(&self.routes_dir(), name);
        dir.join("pack.bin").exists().then_some(dir)
    }

    /// The routes with a map of their own, and what ground it covers.
    fn route_maps(&self) -> Vec<(String, Coverage)> {
        routes::saved(&self.routes_dir())
            .into_iter()
            .filter_map(|name| {
                let dir = self.route_map_dir(&name)?;
                Some((name, loader::coverage(&dir).ok()?))
            })
            .collect()
    }

    /// The map to ride on: the route's own, or one that all of an earlier ride
    /// being raced is on, or home's.
    fn map_dir_for(&self, route: Option<&str>, line: Option<&Line>) -> PathBuf {
        if let Some(line) = line.filter(|l| l.times.is_some()) {
            let holds = |c: &Coverage| line.points.iter().all(|p| c.contains(p[0], p[1]));
            if !loader::coverage(&self.area_dir()).is_ok_and(|c| holds(&c))
                && let Some((name, _)) = self.route_maps().iter().find(|(_, c)| holds(c))
            {
                return routes::map_dir(&self.routes_dir(), name);
            }
            return self.area_dir();
        }
        route
            .and_then(|name| self.route_map_dir(name))
            .unwrap_or_else(|| self.area_dir())
    }

    /// The map with the most of a past ride on it, if that is most of the ride.
    fn map_under(&self, places: &[[f64; 2]]) -> Option<PathBuf> {
        let on = |c: &Coverage| {
            let held = |p: &&[f64; 2]| c.contains(p[0], p[1]);
            places.iter().filter(held).count()
        };
        let routes = self.route_maps().into_iter();
        let mut maps: Vec<_> = routes
            .map(|(name, c)| (on(&c), routes::map_dir(&self.routes_dir(), &name)))
            .collect();
        // Last, so that it wins a draw.
        if let Ok(home) = loader::coverage(&self.area_dir()) {
            maps.push((on(&home), self.area_dir()));
        }
        let (held, dir) = maps.into_iter().max_by_key(|m| m.0)?;
        (held * 2 > places.len()).then_some(dir)
    }

    /// Where the map being ridden is saved; between rides, home's.
    async fn map_dir(&self) -> PathBuf {
        match self.session.lock().await.as_ref() {
            Some(s) => s.map_dir.clone(),
            None => self.area_dir(),
        }
    }

    /// The area being set up, else the one being ridden, else the saved one.
    async fn current_area(&self) -> Result<(AreaPack, Coverage), String> {
        if let Some(p) = self.pending.lock().unwrap().clone() {
            return Ok(p);
        }
        loader::load(&self.map_dir().await).map_err(|e| e.to_string())
    }

    fn plan_coverage(&self, away: bool) -> Result<Coverage, String> {
        if away {
            let kept = self.away.lock().unwrap().as_ref().map(|m| m.1.clone());
            return kept.ok_or("choose where to start again".into());
        }
        loader::coverage(&self.area_dir()).map_err(|_| "set your home first".into())
    }

    /// The map routes are made up on: home's, or the one away from it. With
    /// where to start.
    fn map_to_plan_on(&self, away: bool) -> Result<(AreaPack, Coverage), String> {
        if away {
            let kept = self.away.lock().unwrap().clone();
            return kept.ok_or("choose where to start again".into());
        }
        let setup = self.store.setup().map_err(|e| e.to_string())?;
        let h = setup.ok_or("set your home first")?.home;
        let (mut area, coverage) =
            loader::load(&self.area_dir()).map_err(|_| "set your home first")?;
        loader::place_home(&mut area, h.lat, h.lon, h.bearing_deg).map_err(|e| e.to_string())?;
        Ok((area, coverage))
    }

    fn strap_event(&self, at_s: f64, text: &str) {
        let mut q = self.strap_events.lock().unwrap();
        q.push_back((at_s, text.into()));
        while q.len() > 20 {
            q.pop_front();
        }
    }

    fn log(&self, at_s: f64, to: bool, bytes: &[u8], decoded: String) {
        let mut q = self.messages.lock().unwrap();
        q.push_back(MsgLog {
            at_s,
            to,
            hex: hex(bytes),
            decoded,
        });
        while q.len() > 40 {
            q.pop_front();
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The hand-built village, for trying test mode before setting home.
/// `TRUNDLE_AREA` points at another pack.
fn demo_area() -> Result<AreaPack, String> {
    let bytes = match std::env::var_os("TRUNDLE_AREA") {
        Some(p) => std::fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?,
        None => include_bytes!("../../fixtures/village/pack.bin").to_vec(),
    };
    let mut pack: AreaPack = bincode::deserialize(&bytes).map_err(|e| e.to_string())?;
    pack.graph.finish();
    Ok(pack)
}

fn describe_command(bytes: &[u8]) -> String {
    match ControlCommand::decode(bytes) {
        Ok(ControlCommand::RequestControl) => "RequestControl".into(),
        Ok(ControlCommand::Reset) => "Reset".into(),
        Ok(ControlCommand::Start) => "Start".into(),
        Ok(ControlCommand::Pause) => "Pause".into(),
        Ok(ControlCommand::Stop) => "Stop".into(),
        Ok(ControlCommand::SetTargetPower(watts)) => format!("SetTargetPower {watts} W"),
        Ok(ControlCommand::SetSimulation(p)) => format!(
            "SetSimulation grade {:.1}% wind {} m/s",
            p.grade_pct, p.wind_mps
        ),
        Err(e) => format!("undecodable: {e}"),
    }
}

fn describe_response(bytes: &[u8]) -> String {
    match decode_control_response(bytes) {
        Ok(r) => format!("control result {:?}", r.result),
        Err(e) => format!("undecodable: {e}"),
    }
}

fn describe_bike(b: &BikeData) -> String {
    let mut parts = Vec::new();
    if let Some(w) = b.instantaneous_power_w {
        parts.push(format!("{w} W"));
    }
    if let Some(kmh) = b.speed_kmh {
        parts.push(format!("{kmh:.1} km/h"));
    }
    if let Some(r) = b.instantaneous_cadence_rpm {
        parts.push(format!("{r:.0} rpm"));
    }
    if let Some(m) = b.total_distance_m {
        parts.push(format!("{m:.0} m"));
    }
    if parts.is_empty() {
        "no fields".into()
    } else {
        parts.join(", ")
    }
}

/// The 20 Hz ride loop (§4.4): drain keys, step the engine, speak FTMS to the
/// sim (the radio lands here behind `Trainer` in Stage 3), push one frame.
async fn run_loop(state: AppState) {
    let mut ticker = tokio::time::interval(TICK);
    loop {
        ticker.tick().await;
        {
            let mut guard = state.session.lock().await;
            let Some(s) = guard.as_mut() else {
                continue;
            };
            let dt = 0.05 * TIME_SCALES[s.time_scale_idx];
            let want = s.want(dt);
            let (tel, trainer_problem) = match &mut s.bike {
                Bike::Sim(_) => (drive_sim(&state, s, dt, want), None),
                Bike::Real(trainer) => {
                    trainer.want(want);
                    let at_s = s.elapsed_s;
                    for wire in trainer.drain_wire() {
                        state.log(at_s, wire.to, &wire.bytes, describe(&wire));
                    }
                    (trainer.latest(), trainer.problem())
                }
            };
            s.tel = tel;
            let snap = s.engine.step(dt, tel.power_w, RideAction::Camera);
            // Lost trainer: once the bike has rolled to a stop, pause; carry
            // on by ourselves when it is back (§6.3).
            if !tel.connected && !s.auto_paused && snap.speed < 0.1 && !s.engine.debug().paused {
                s.auto_paused = true;
                s.engine.press(RideAction::Pause);
            } else if tel.connected && s.auto_paused {
                s.auto_paused = false;
                s.engine.press(RideAction::Resume);
            }
            let debug = s.engine.debug();
            if !debug.paused {
                s.elapsed_s += dt;
                s.friends.step(dt, &s.engine, &snap);
                s.engine.set_shelter(s.friends.shelter());
            }
            let mut company = s.friends.companions(&s.engine);
            if let (Some(ghost), Some(route)) = (&mut s.ghost, &snap.route) {
                company.extend(ghost.at(s.elapsed_s, route.gone_m, route.done));
            }
            // A cool-down has no hills in it.
            let stretch = if snap.cooldown_left_s.is_some() {
                s.races.stop();
                None
            } else {
                let now = stretch::Point {
                    t_s: s.elapsed_s,
                    gone_m: snap.distance,
                    at: snap.position,
                    elev_m: debug.elev_smooth_m,
                };
                let road = s.engine.road_ahead(stretch::NOTICE_M, NOTICE_STEP_M);
                s.races.step(now, &road, NOTICE_STEP_M)
            };
            // One ghost at a time.
            if s.ghost.is_none() {
                company.extend(s.races.rival());
            }
            let heart = s.heart.latest(dt, tel.power_w);
            if let Heart::Strap(monitor) = &mut s.heart {
                while let Some(text) = monitor.next_event() {
                    state.strap_event(s.elapsed_s, &text);
                    s.recorder.note(Note {
                        elapsed_s: s.elapsed_s,
                        text: format!("heart rate: {text}"),
                    });
                }
            }
            if s.elapsed_s >= s.next_record_s {
                s.next_record_s = s.elapsed_s.floor() + 1.0;
                let place = s.engine.place();
                s.recorder.push(Sample {
                    elapsed_s: s.elapsed_s,
                    position: snap.position,
                    at_m: place.at_m,
                    elevation_m: debug.elev_smooth_m,
                    distance_m: snap.distance,
                    speed_mps: snap.speed,
                    power_w: tel.power_w,
                    cadence_rpm: tel.cadence_rpm,
                    grade_sent_pct: debug.sent_grade_pct,
                    segment: place.segment,
                    forward: place.dir == Dir::Forward,
                    connected: tel.connected,
                    heart_rate_bpm: heart.as_ref().and_then(|h| h.bpm),
                });
                if let Some(route) = &snap.route {
                    s.recorder.route_m(route.gone_m);
                }
                s.grow_if_near_edge(&state, snap.position);
            }
            // As far as the furthest rider who can still be made out.
            let road_m = company
                .iter()
                .map(|who| who.ahead_m)
                .filter(|&m| m < SIGHT_M)
                .fold(MEET_M - ROAD_M, f64::max)
                + ROAD_M;
            let frame = Frame {
                position_wgs84: lonlat(snap.position),
                bearing_deg: compass(snap.heading),
                ahead: s.engine.profile_ahead(AHEAD_M, AHEAD_STEP_M),
                road: s.engine.road_ahead(road_m, ROAD_STEP_M),
                ways: s.engine.ways_ahead(road_m, ROAD_STEP_M),
                elapsed_s: s.elapsed_s,
                end_of_map: end_of_map(s, &snap),
                map_loading: s.map_loading(),
                map_version: s.map_version,
                home_version: s.engine.way_home().0,
                company: company
                    .into_iter()
                    .map(|who| CompanionView {
                        position_wgs84: lonlat(who.position),
                        bearing_deg: compass(who.heading),
                        who,
                    })
                    .collect(),
                stretch,
                hold: s.hold.as_ref().map(Hold::view),
                snap,
                debug,
                tel,
                simulated: matches!(s.bike, Bike::Sim(_)),
                trainer_problem,
                record_problem: s.recorder.problem(),
                heart_zone: heart
                    .as_ref()
                    .and_then(|h| h.bpm)
                    .zip(s.max_heart_bpm)
                    .map(|(bpm, max)| rides::heart_zone(bpm, max)),
                heart,
                time_scale: TIME_SCALES[s.time_scale_idx],
            };
            // `Channel::send` only queues onto the webview bridge.
            let _ = s.channel.send(frame);
        }
    }
}

/// Advance the simulated bike one step, speaking FTMS bytes to it.
fn drive_sim(state: &AppState, s: &mut Session, dt: f64, want: Want) -> Telemetry {
    let Bike::Sim(sim) = &mut s.bike else {
        return Telemetry::default();
    };
    // Sprint expiry (S key: 5 s at 700 W — §5).
    if s.sprint_until_s > 0.0 && sim.elapsed_s() >= s.sprint_until_s {
        s.sprint_until_s = 0.0;
        s.direct_w = PRESETS_W[2];
        sim.set_direct_power(s.direct_w);
    }
    // Take control on connect, and again whenever it is lost.
    if !sim.connected() {
        s.controlled = false;
    } else if !s.controlled && sim.elapsed_s() >= s.retry_control_s {
        s.controlled = true;
        s.last_want = None;
        s.retry_control_s = sim.elapsed_s() + 1.0;
        send(
            state,
            sim,
            &mut s.controlled,
            ControlCommand::RequestControl,
        );
        send(state, sim, &mut s.controlled, ControlCommand::Start);
    }
    // Gradient or power out as FTMS bytes: the sim speaks the radio's codec, so test
    // mode exercises the real message path (§5).
    if s.controlled && s.last_want != Some(want) {
        s.last_want = Some(want);
        send(state, sim, &mut s.controlled, want.command());
    }
    for resp in sim.poll_responses() {
        receive(state, sim, &mut s.controlled, &resp);
    }
    if let Some(bytes) = sim.tick(dt) {
        let wire = Wire {
            to: false,
            status: false,
            bytes,
        };
        state.log(sim.elapsed_s(), false, &wire.bytes, describe(&wire));
    }
    let mut tel = sim.latest();
    tel.connected = sim.connected();
    if tel.connected {
        s.lost = None;
        s.power_w = plausible_power(tel.power_w, s.power_w);
        tel.power_w = s.power_w;
    } else {
        // Hold, then fade, as with a real trainer (§6.3).
        let (at, watts) = *s.lost.get_or_insert((sim.elapsed_s(), s.power_w));
        tel.power_w = faded_power(watts, sim.elapsed_s() - at);
        tel.cadence_rpm = 0.0;
    }
    tel
}

fn describe(wire: &Wire) -> String {
    if wire.to {
        return describe_command(&wire.bytes);
    }
    if wire.status {
        return match decode_machine_status(&wire.bytes) {
            Ok(status) => format!("status {status:?}"),
            Err(e) => format!("malformed status: {e}"),
        };
    }
    match wire.bytes.first() {
        Some(0x80) => describe_response(&wire.bytes),
        _ => match decode_bike_data(&wire.bytes) {
            Ok(b) => describe_bike(&b),
            Err(e) => format!("malformed: {e}"),
        },
    }
}

/// One command to the trainer, logged both ways.
fn send(state: &AppState, sim: &mut SimBike, controlled: &mut bool, command: ControlCommand) {
    let Ok(bytes) = command.encode() else {
        return;
    };
    state.log(sim.elapsed_s(), true, &bytes, describe_command(&bytes));
    match sim.control_response(&bytes) {
        Ok(Some(resp)) => receive(state, sim, controlled, &resp),
        Ok(None) => {}
        Err(e) => state.log(sim.elapsed_s(), false, &[], format!("control error: {e}")),
    }
}

/// A Control Point reply. A refusal means asking for control again.
fn receive(state: &AppState, sim: &SimBike, controlled: &mut bool, resp: &[u8]) {
    state.log(sim.elapsed_s(), false, resp, describe_response(resp));
    if decode_control_response(resp).is_ok_and(|r| r.result == ResultCode::ControlNotPermitted) {
        *controlled = false;
    }
}

fn lonlat(p: [f64; 2]) -> [f64; 2] {
    bng_to_wgs84(p[0], p[1])
        .map(|(lat, lon)| [lon, lat])
        .unwrap_or([0.0, 0.0])
}

fn end_of_map(s: &Session, snap: &Snapshot) -> Option<[f64; 2]> {
    let coverage = s.coverage.as_ref()?;
    let j = snap.junction.as_ref().filter(|j| j.dead_end)?;
    let p = s.area.graph.node(j.node)?.pos;
    coverage
        .near_edge(p[0], p[1], EDGE_MARGIN_M)
        .then(|| lonlat(p))
}

/// What the start screen needs to decide between first run and ready.
#[derive(Serialize)]
pub struct AppInfo {
    setup: Option<Setup>,
    /// Setup that was started and not finished.
    draft: Option<SetupDraft>,
    has_area: bool,
    /// The saved gradient-feel slider, 0–100.
    feel_pct: f64,
    /// Rides cut short by a crash, newest first.
    unfinished: Vec<Summary>,
}

#[tauri::command]
fn app_info(state: State<'_, AppState>) -> Result<AppInfo, String> {
    Ok(AppInfo {
        setup: state.store.setup().map_err(|e| e.to_string())?,
        draft: state.store.draft().map_err(|e| e.to_string())?,
        has_area: state.has_area(),
        feel_pct: state
            .store
            .get("feel")
            .map_err(|e| e.to_string())?
            .and_then(|v| v.parse().ok())
            .unwrap_or(RideConfig::default().feel.slider_pct),
        unfinished: titled(&state, rides::unfinished(&state.rides_dir())),
    })
}

/// Keep a ride that a crash cut short as it stands.
#[tauri::command]
fn save_unfinished(file: String, state: State<'_, AppState>) -> Result<Summary, String> {
    let saved = rides::save_unfinished(&state.rides_dir(), &file).map_err(|e| e.to_string())?;
    state.backup.soon();
    Ok(saved)
}

/// Past rides, newest first, and those brought in from elsewhere.
#[tauri::command(async)]
fn list_rides(state: State<'_, AppState>) -> Result<Vec<Summary>, String> {
    let mut all = titled(&state, rides::finished(&state.rides_dir()));
    let imported = state.history().all().map_err(|e| e.to_string())?;
    all.extend(imported.into_iter().map(Summary::from));
    all.sort_by_key(|r| std::cmp::Reverse(r.started_unix_ms));
    Ok(all)
}

/// Delete rides made with the simulated bike; real ones are refused.
#[tauri::command(async)]
fn delete_simulated_rides(files: Vec<String>, state: State<'_, AppState>) -> Result<(), String> {
    backup::delete_simulated(&state, &files)
}

/// Rides with their routes as the screens call them, not as their files are.
fn titled(state: &AppState, mut rides: Vec<Summary>) -> Vec<Summary> {
    let dir = state.routes_dir();
    let mut known = BTreeMap::new();
    for name in rides.iter_mut().filter_map(|r| r.route.as_mut()) {
        let title = known
            .entry(name.clone())
            .or_insert_with(|| routes::title(&dir, name, None));
        name.clone_from(title);
    }
    rides
}

/// Where the rider stopped on a route, the last time they rode it.
#[derive(Debug, Serialize)]
struct LeftOff {
    /// Metres along the route, from where its file starts.
    gone_m: f64,
    left_m: f64,
    /// When that ride was.
    started_unix_ms: i64,
}

/// Nearer than this to either end of a route, there is nothing to carry on with.
const WORTH_CARRYING_ON_M: f64 = 200.0;

/// `None` if the route was never ridden, or was ridden to its end the last time. Rides on
/// the simulated bike count only towards each other.
fn left_off_on(state: &AppState, name: &str, simulated: bool) -> Result<Option<LeftOff>, String> {
    let all = rides::read_all_finished(&state.rides_dir());
    let last = all.iter().map(|(_, ride)| ride).rfind(|ride| {
        ride.header.route.as_deref() == Some(name) && ride.header.simulated == simulated
    });
    let Some((ride, ridden_m)) = last.and_then(|ride| Some((ride, ride.route_m?))) else {
        return Ok(None);
    };
    let line = Line::read(state, Some(&name.into()), false, None)?;
    let dir = state.map_dir_for(Some(name), line.as_ref());
    let (mut area, coverage) = loader::load(&dir).map_err(|e| e.to_string())?;
    if let Some(setup) = state.store.setup().map_err(|e| e.to_string())? {
        home_on(&mut area, &coverage, &setup.home)?;
    }
    let mut ground = MapGround::open(&state.data_dir.join("areas"), &coverage)?;
    let Some(laid) = line.map(|l| l.lay(&area, Some(&mut ground))).transpose()? else {
        return Ok(None);
    };
    let long_m = laid.path.length_m(&laid.area.graph);
    // That ride counted the way from home to the start as part of the route.
    let way_m = match ride.header.from_home {
        true => routes::from_home(&laid.area, &laid.path)?.1.distance_m - long_m,
        false => 0.0,
    };
    let (gone_m, left_m) = (ridden_m - way_m, long_m + way_m - ridden_m);
    let worth = gone_m.min(left_m) >= WORTH_CARRYING_ON_M;
    Ok(worth.then_some(LeftOff {
        gone_m,
        left_m,
        started_unix_ms: ride.header.started_unix_ms,
    }))
}

#[tauri::command(async)]
fn left_off(
    name: String,
    simulated: bool,
    state: State<'_, AppState>,
) -> Result<Option<LeftOff>, String> {
    left_off_on(&state, &name, simulated)
}

/// Less of a route than this on the map, percent, and it is offered its own.
const MOSTLY_ON_PCT: f64 = 98.0;

/// Fit a route to its own map if it has one, else to home's; and say what a map
/// of its own would take if it needs one.
fn look_at(
    state: &AppState,
    name: String,
    title: String,
    track: &[[f64; 2]],
) -> Result<routes::OpenRoute, String> {
    let own = state.route_map_dir(&name);
    let dir = own.clone().unwrap_or_else(|| state.area_dir());
    let (mut area, coverage) = loader::load(&dir).map_err(|_| "set your home first")?;
    let mut ground = MapGround::open(&state.data_dir.join("areas"), &coverage)?;
    let fitted = routes::fit(&mut area, track, Some(&mut ground)).map(|f| f.1);
    let enough = fitted
        .as_ref()
        .is_ok_and(|p| p.matched_pct >= MOSTLY_ON_PCT);
    if own.is_some() || enough {
        let preview = Some(fitted?);
        return Ok(routes::OpenRoute {
            name,
            title,
            preview,
            map: None,
        });
    }
    let coverage = Coverage::along(track, loader::STRIP_M);
    let cache = AreaCache::open(state.data_dir.join("areas")).map_err(|e| e.to_string())?;
    Ok(routes::OpenRoute {
        name,
        title,
        preview: fitted.ok(),
        map: Some(blocks_of(&coverage, &cache)),
    })
}

/// Fetch a map of the ground along a route, for that route alone: home's stays
/// as it is. `gpx` when the route is not saved yet, and `name` its file's.
#[tauri::command]
async fn fetch_route_map(
    name: String,
    gpx: Option<String>,
    progress: Channel<Progress>,
    state: State<'_, AppState>,
) -> Result<routes::OpenRoute, String> {
    let _one_at_a_time = state.wait_for_map(&progress).await;
    if state.session.lock().await.is_some() {
        return Err("finish the ride first".into());
    }
    let dir = state.routes_dir();
    let track = match &gpx {
        Some(gpx) => routes::track(gpx)?,
        None => routes::read(&dir, &name)?,
    };
    let coverage = Coverage::along(&track, loader::STRIP_M);
    let (mut pack, coverage) = download_map(&state, coverage, false, progress).await?;
    if let Some(setup) = state.store.setup().map_err(|e| e.to_string())? {
        home_on(&mut pack, &coverage, &setup.home)?;
    }
    let name = match gpx {
        Some(gpx) => {
            routes::save(&dir, &name, &gpx).map_err(|e| format!("the route was not saved: {e}"))?
        }
        None => name,
    };
    state.backup.soon();
    loader::save(&routes::map_dir(&dir, &name), &pack, &coverage).map_err(|e| e.to_string())?;
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let title = routes::title(&dir, &name, None);
        look_at(&state, name, title, &track)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Take in a GPX file: fit it to the map, and keep it for later if any of it
/// fits. One that does not is kept once its map is fetched, or by [`save_route`].
#[tauri::command(async)]
fn add_route(
    file: String,
    gpx: String,
    state: State<'_, AppState>,
) -> Result<routes::OpenRoute, String> {
    let dir = state.routes_dir();
    let name = routes::name_for(&dir, &file, &gpx);
    let title = routes::title(&dir, &name, Some(&gpx));
    let route = look_at(&state, name, title, &routes::track(&gpx)?)?;
    if route.preview.is_some() {
        routes::save(&dir, &file, &gpx).map_err(|e| format!("the route was not saved: {e}"))?;
        state.backup.soon();
    }
    Ok(route)
}

/// Keep a GPX file without fetching anything for it: that can wait until it is ridden.
#[tauri::command(async)]
fn save_route(file: String, gpx: String, state: State<'_, AppState>) -> Result<(), String> {
    routes::track(&gpx)?;
    routes::save(&state.routes_dir(), &file, &gpx)
        .map_err(|e| format!("the route was not saved: {e}"))?;
    state.backup.soon();
    Ok(())
}

/// A map to pick places on, and where on it routes start, `[lon, lat]`.
#[derive(Serialize)]
struct PlanMap {
    roads: serde_json::Value,
    start: Option<[f64; 2]>,
}

fn plan_map_of(area: &AreaPack) -> PlanMap {
    PlanMap {
        roads: geojson_of(area),
        start: area.home.as_ref().map(|h| lonlat(h.position)),
    }
}

/// The map routes are made up on, with no ride under way.
#[tauri::command]
async fn plan_map(away: bool, state: State<'_, AppState>) -> Result<PlanMap, String> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        state
            .map_to_plan_on(away)
            .map(|(area, _)| plan_map_of(&area))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Fetch a map round somewhere away from home, to make up routes from there.
/// Home and its map stay as they are.
#[tauri::command]
async fn plan_away(
    lat: f64,
    lon: f64,
    radius_km: f64,
    progress: Channel<Progress>,
    state: State<'_, AppState>,
) -> Result<PlanMap, String> {
    let _one_at_a_time = state.wait_for_map(&progress).await;
    let coverage = coverage_of(lat, lon, radius_km)?;
    let (mut pack, coverage) = download_map(&state, coverage, false, progress).await?;
    loader::place_home(&mut pack, lat, lon, 0.0).map_err(|e| e.to_string())?;
    let map = plan_map_of(&pack);
    *state.away.lock().unwrap() = Some((pack, coverage));
    Ok(map)
}

#[derive(Serialize)]
struct Landmarks {
    landmarks: Vec<Landmark>,
    /// Why there may be more than these.
    problem: Option<String>,
}

/// Places, sights and somewhere to stop on the map routes are made up on;
/// asked for once, then kept with the map.
#[tauri::command]
async fn plan_landmarks(away: bool, state: State<'_, AppState>) -> Result<Landmarks, String> {
    let tiles = state.plan_coverage(away)?.road_tiles();
    let cache = AreaCache::open(state.data_dir.join("areas")).map_err(|e| e.to_string())?;
    let asked = extract::fill(&cache, &tiles, false, &mut |_| {}).await;
    let problem = asked.err().map(|e| e.to_string());
    let landmarks = overlays::saved_landmarks(&cache, &tiles).map_err(|e| e.to_string())?;
    Ok(Landmarks { landmarks, problem })
}

/// The buildings, woods and water on the map routes are made up on; with
/// `download`, fetch what is not kept yet first.
#[tauri::command]
async fn plan_ground(
    away: bool,
    download: bool,
    state: State<'_, AppState>,
) -> Result<Overlays, String> {
    let coverage = state.plan_coverage(away)?;
    let dir = state.area_dir();
    let problem = if download {
        let done = download_overlays(&state, &dir, &coverage, false).await;
        done.err().map(|e| e.to_string())
    } else {
        None
    };
    let areas = state.data_dir.join("areas");
    tauri::async_runtime::spawn_blocking(move || {
        let cache = AreaCache::open(areas)?;
        let tiles = coverage.road_tiles();
        let (geojson, missing) = match one_file_overlays(&dir).filter(|_| !away) {
            Some(geojson) => (geojson, 0),
            None => overlays::saved(&cache, &tiles)?,
        };
        Ok(Overlays {
            geojson,
            missing,
            problem,
        })
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e: DataError| e.to_string())
}

/// Make up routes through `via`, `[lon, lat]` each, from home or the start
/// `away` from it. Nothing is saved until one is chosen.
#[tauri::command]
async fn make_routes(
    wish: Wish,
    via: Vec<[f64; 2]>,
    away: bool,
    state: State<'_, AppState>,
) -> Result<Vec<routes::MadeRoute>, String> {
    let km = wish.metres / 1000.0;
    if !(1.0..=300.0).contains(&km) {
        return Err("choose a distance between 1 and 300 km".into());
    }
    let planning = state.inner().clone();
    let through = if via.is_empty() {
        ""
    } else {
        " through your places"
    };
    let made = tauri::async_runtime::spawn_blocking(move || {
        let (area, _) = planning.map_to_plan_on(away)?;
        let been = wish.fill.then(|| {
            let (_, _, tracks) = tracks_ridden(&planning.rides_dir());
            ridden::ridden(&area.graph, &tracks)
        });
        routes::make(&area, wish, &via, been.as_ref())
    })
    .await
    .map_err(|e| e.to_string())??;
    if made.is_empty() {
        return Err(format!(
            "No route of about {km} km{through} was found on your map. Try another distance."
        ));
    }
    Ok(made)
}

/// Saved routes, newest first.
#[tauri::command(async)]
fn list_routes(state: State<'_, AppState>) -> Vec<routes::RouteCard> {
    let home = loader::coverage(&state.area_dir()).ok();
    routes::cards(&state.routes_dir(), |name, line| {
        let on_home = |c: &Coverage| line.iter().all(|&[e, n]| c.contains(e, n));
        state.route_map_dir(name).is_some() || home.as_ref().is_some_and(on_home)
    })
}

#[tauri::command]
fn rename_route(name: String, title: String, state: State<'_, AppState>) -> Result<(), String> {
    routes::rename(&state.routes_dir(), &name, &title)?;
    state.backup.soon();
    Ok(())
}

/// Open komoot in the browser, and from now on look out for
/// GPX files downloaded there. komoot lets no app like this one read them.
#[tauri::command]
fn open_komoot(state: State<'_, AppState>) -> Result<(), String> {
    let dir = dirs::download_dir().ok_or("your Downloads folder was not found")?;
    *state.downloads.lock().unwrap() = Some(routes::Downloads::watch(dir));
    tauri_plugin_opener::open_url(KOMOOT, None::<&str>).map_err(|e| e.to_string())
}

/// The next GPX file downloaded since komoot was opened, with Trundle brought
/// to the front to show it.
#[tauri::command(async)]
fn next_download(
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
) -> Option<routes::Downloaded> {
    let found = state.downloads.lock().unwrap().as_mut()?.next()?;
    let _ = window.unminimize();
    let _ = window.set_focus();
    Some(found)
}

/// Look in the Downloads folder no more.
#[tauri::command]
fn stop_downloads(state: State<'_, AppState>) {
    *state.downloads.lock().unwrap() = None;
}

#[tauri::command(async)]
fn open_route(name: String, state: State<'_, AppState>) -> Result<routes::OpenRoute, String> {
    let dir = state.routes_dir();
    let track = routes::read(&dir, &name)?;
    let title = routes::title(&dir, &name, None);
    look_at(&state, name, title, &track)
}

/// Delete a route, and the map made for it. What that was made from stays
/// among the downloads.
#[tauri::command]
fn delete_route(name: String, state: State<'_, AppState>) -> Result<(), String> {
    if let Some(map) = state.route_map_dir(&name) {
        std::fs::remove_dir_all(map).map_err(|e| e.to_string())?;
    }
    routes::delete(&state.routes_dir(), &name)
}

/// One past ride, for its summary screen.
#[tauri::command(async)]
fn ride_detail(file: String, state: State<'_, AppState>) -> Result<routes::RideDetail, String> {
    if history::is_imported(&file) {
        return history::detail(&state, &file);
    }
    let dir = state.rides_dir();
    let ride = rides::read_finished(&dir, &file).map_err(|e| e.to_string())?;
    let summary = Summary::of(file, &ride);
    Ok(routes::detail(summary, &ride))
}

/// What lies under a past ride, and where on it the ride went, `[lon, lat]`.
#[derive(Serialize)]
struct RideGround {
    roads: serde_json::Value,
    /// Woods, water and buildings, as far as they are kept.
    ground: Option<serde_json::Value>,
    /// In pieces, one more each time the rider skipped ahead.
    track: Vec<Vec<[f64; 2]>>,
}

/// `None` if no map kept has most of the ride on it.
fn ride_ground_of(state: &AppState, file: &str) -> Result<Option<RideGround>, String> {
    let (demo, places, track) = if history::is_imported(file) {
        let Some(track) = history::track(state, file)? else {
            return Ok(None);
        };
        (false, history::on_the_grid(&track), track)
    } else {
        let ride = rides::read_finished(&state.rides_dir(), file).map_err(|e| e.to_string())?;
        let places = ride.samples.iter().map(|s| s.position).collect();
        let track = rides::tracks(&ride.samples)
            .into_iter()
            .map(|piece| piece.into_iter().map(lonlat).collect())
            .collect();
        (ride.header.demo, places, track)
    };
    let (roads, ground) = if demo {
        (geojson_of(&demo_area()?), None)
    } else {
        let Some(dir) = state.map_under(&places) else {
            return Ok(None);
        };
        let (area, coverage) = loader::load(&dir).map_err(|e| e.to_string())?;
        // Only there to look at: the map does without.
        let ground = one_file_overlays(&dir).or_else(|| {
            let cache = AreaCache::open(state.data_dir.join("areas")).ok()?;
            Some(overlays::saved(&cache, &coverage.road_tiles()).ok()?.0)
        });
        (geojson_of(&area), ground)
    };
    Ok(Some(RideGround {
        roads,
        ground,
        track,
    }))
}

#[tauri::command]
async fn ride_ground(
    file: String,
    state: State<'_, AppState>,
) -> Result<Option<RideGround>, String> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || ride_ground_of(&state, &file))
        .await
        .map_err(|e| e.to_string())?
}

/// Where the rider has been, over the map round home. Lines are `[lon, lat]`.
#[derive(Serialize)]
struct RoadsRidden {
    /// How many rides it is from.
    rides: usize,
    /// Simulated ones, for want of any other.
    pretend: bool,
    roads: serde_json::Value,
    start: Option<[f64; 2]>,
    on: Vec<Vec<[f64; 2]>>,
    off: Vec<Vec<[f64; 2]>>,
    ridden_m: f64,
    roads_m: f64,
}

/// Where past rides went, how many there are, and whether they are simulated ones, for
/// want of any other.
fn tracks_ridden(dir: &Path) -> (usize, bool, Vec<Vec<[f64; 2]>>) {
    let all = rides::read_all_finished(dir);
    let of = |simulated| -> Vec<_> {
        let kept = |r: &&(String, Ride)| !r.1.header.demo && r.1.header.simulated == simulated;
        all.iter().filter(kept).collect()
    };
    let mut from = of(false);
    let pretend = from.is_empty();
    if pretend {
        from = of(true);
    }
    let tracks: Vec<_> = from
        .iter()
        .flat_map(|(_, ride)| rides::tracks(&ride.samples))
        .collect();
    (from.len(), pretend && !from.is_empty(), tracks)
}

fn roads_ridden_in(dir: &Path, area: &AreaPack) -> RoadsRidden {
    let (rides, pretend, tracks) = tracks_ridden(dir);
    let graph = &area.graph;
    let found = ridden::ridden(graph, &tracks);
    let to_draw = |lines: Vec<Vec<[f64; 2]>>| {
        let line = |l: Vec<[f64; 2]>| l.into_iter().map(lonlat).collect();
        lines.into_iter().map(line).collect()
    };
    let map = plan_map_of(area);
    RoadsRidden {
        rides,
        pretend,
        roads: map.roads,
        start: map.start,
        on: to_draw(found.lines(graph)),
        ridden_m: found.length_m(),
        off: to_draw(found.off),
        roads_m: (0..graph.segment_count() as u32)
            .filter_map(|id| graph.segment(id))
            .map(|road| road.length_m())
            .sum(),
    }
}

#[tauri::command]
async fn list_ridden(state: State<'_, AppState>) -> Result<RoadsRidden, String> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let (area, _) = loader::load(&state.area_dir()).map_err(|e| e.to_string())?;
        Ok(roads_ridden_in(&state.rides_dir(), &area))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The climbs and sprints ridden, and the rides they are from, oldest first.
/// Pretend rides only ever race each other.
fn stretches(dir: &Path, simulated: bool, demo: bool) -> (Vec<(String, i64)>, Vec<Known>) {
    let (mut from, mut lines) = (Vec::new(), Vec::new());
    for (file, ride) in rides::read_all_finished(dir) {
        if (ride.header.simulated, ride.header.demo) != (simulated, demo) {
            continue;
        }
        from.push((file, ride.header.started_unix_ms));
        let point = |s: &Sample| stretch::Point {
            t_s: s.elapsed_s,
            gone_m: s.distance_m,
            at: s.position,
            elev_m: s.elevation_m,
        };
        lines.push(ride.samples.iter().map(point).collect());
    }
    (from, stretch::known(&lines))
}

/// A climb or a sprint, and every time on it.
#[derive(Serialize)]
struct StretchInfo {
    name: String,
    kind: stretch::Kind,
    length_m: f64,
    gain_m: f64,
    /// Oldest first.
    efforts: Vec<EffortInfo>,
}

#[derive(Serialize)]
struct EffortInfo {
    /// The ride it was on.
    file: String,
    started_unix_ms: i64,
    time_s: f64,
}

#[tauri::command]
async fn list_stretches(
    simulated: bool,
    demo: bool,
    state: State<'_, AppState>,
) -> Result<Vec<StretchInfo>, String> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let (from, all) = stretches(&state.rides_dir(), simulated, demo);
        // Without a map they only lose their names.
        let area = match demo {
            true => demo_area().ok(),
            false => loader::load(&state.area_dir()).ok().map(|m| m.0),
        };
        let graph = area.map(|a| a.graph).unwrap_or_default();
        let names = stretch::names(&all, &graph);
        std::iter::zip(all, names)
            .map(|(k, name)| StretchInfo {
                name,
                kind: k.stretch.kind,
                length_m: k.stretch.length_m(),
                gain_m: k.stretch.gain_m,
                efforts: k
                    .efforts
                    .iter()
                    .map(|(ride, effort)| EffortInfo {
                        file: from[*ride].0.clone(),
                        started_unix_ms: from[*ride].1,
                        time_s: effort.time_s(),
                    })
                    .collect(),
            })
            .collect()
    })
    .await
    .map_err(|e| e.to_string())
}

/// The FIT file for a stretch of a ride.
fn fit_file(ride: &Ride, kept: &[Sample], name: &str) -> Result<Vec<u8>, String> {
    fit::activity(&ride.header, kept, name, |[e, n]| bng_to_wgs84(e, n))
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "that ride is too short to trim: untick the 200 m option".into())
}

/// What to call a ride: its route's title, or one made up from where it went.
/// `kept` is all that is exported, so a name gives away nothing left out.
async fn ride_name(state: &AppState, header: &Header, kept: &[Sample]) -> String {
    if let Some(route) = &header.route {
        return routes::title(&state.routes_dir(), route, None);
    }
    if header.demo {
        return "Demo Village".into();
    }
    let line: Vec<_> = kept.iter().map(|s| s.position).collect();
    let tiles = line.iter().map(|p| TileId::from_bng(p[0], p[1])).collect();
    let landmarks = async {
        let cache = AreaCache::open(state.data_dir.join("areas"))?;
        // Without them the ride is named after its roads: nobody waits for the
        // whole map of England for that.
        if extract::is_here(&cache) {
            let mut quietly = |_| {};
            let asked = extract::fill(&cache, &tiles, false, &mut quietly);
            let _ = tokio::time::timeout(NAMING, asked).await;
        }
        overlays::saved_landmarks(&cache, &tiles)
    };
    let landmarks = landmarks.await.unwrap_or_default();
    let towns: Vec<_> = landmarks
        .into_iter()
        .filter(|l| l.kind == "town" || l.kind == "village")
        .filter_map(|l| {
            let (e, n) = wgs84_to_bng(l.at[1], l.at[0]).ok()?;
            Some(naming::Town {
                name: l.name,
                at: [e, n],
            })
        })
        .collect();
    naming::by_places(&line, &towns)
        .or_else(|| {
            let (area, _) = loader::load(&state.area_dir()).ok()?;
            naming::by_roads(roads_ridden(&area, kept))
        })
        .unwrap_or_else(|| "Trundle Ride".into())
}

/// The name of the nearest road every few samples, and the metres done since
/// the last. Not by its number, which is another road's once the map is rebuilt.
fn roads_ridden<'a>(
    area: &'a AreaPack,
    kept: &'a [Sample],
) -> impl Iterator<Item = (&'a str, f64)> {
    const EVERY: usize = 5;
    kept.windows(EVERY + 1).step_by(EVERY).filter_map(|w| {
        let (from, to) = (&w[0], &w[EVERY]);
        let (id, _, off) = area.graph.nearest(to.position)?;
        let name = area.graph.segment(id)?.tags.name.as_deref();
        Some((
            name.filter(|_| off < SAME_PLACE_M)?,
            to.distance_m - from.distance_m,
        ))
    })
}

#[derive(Serialize)]
struct Exported {
    path: String,
    /// What the ride is called in it.
    name: String,
}

/// Write a ride as a FIT file and return where. `label` is the ride's local
/// date and time, for the file name.
#[tauri::command]
async fn export_ride(
    file: String,
    label: String,
    trim: bool,
    state: State<'_, AppState>,
) -> Result<Exported, String> {
    let ride = rides::read_finished(&state.rides_dir(), &file).map_err(|e| e.to_string())?;
    let kept = fit::trimmed(&ride.samples, if trim { TRIM_M } else { 0.0 });
    let name = ride_name(&state, &ride.header, kept).await;
    let bytes = fit_file(&ride, kept, &name)?;
    let label: String = label
        .chars()
        .filter(|c| c.is_ascii_digit() || *c == '-')
        .collect();
    let mut stem = format!("trundle-{label}");
    let named = naming::for_file(&name);
    if !named.is_empty() {
        stem = format!("{stem}-{named}");
    }
    let cut = if trim { "-trimmed" } else { "" };
    let path = state.export_dir.join(format!("{stem}{cut}.fit"));
    std::fs::create_dir_all(&state.export_dir)
        .and_then(|()| std::fs::write(&path, bytes))
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let shown = path.display().to_string();
    *state.last_export.lock().unwrap() = Some(path);
    Ok(Exported { path: shown, name })
}

/// Show the last export in the file manager.
#[tauri::command]
fn show_export(state: State<'_, AppState>) -> Result<(), String> {
    let path = state.last_export.lock().unwrap().clone();
    let path = path.ok_or("nothing exported yet")?;
    tauri_plugin_opener::reveal_item_in_dir(path).map_err(|e| e.to_string())
}

/// Open Strava's upload page in the browser; the rider picks the file there.
#[tauri::command]
fn open_strava() -> Result<(), String> {
    tauri_plugin_opener::open_url(STRAVA_UPLOAD, None::<&str>).map_err(|e| e.to_string())
}

/// Where to pick up an interrupted ride. The same road at the same place, or
/// the nearest one if the map has been rebuilt since.
fn rejoin(area: &AreaPack, samples: &[Sample]) -> Result<Start, String> {
    let last = samples.last().ok_or("that ride is empty")?;
    let [e, n] = last.position;
    if let Some(seg) = area.graph.segment(last.segment) {
        let [se, sn] = seg.point_at(last.at_m).0;
        if (se - e).hypot(sn - n) < 1.0 {
            return Ok(Start {
                segment: last.segment,
                dir: if last.forward {
                    Dir::Forward
                } else {
                    Dir::Reverse
                },
                at_m: last.at_m,
            });
        }
    }
    // The map has changed since: go by where the bike was and was heading.
    let before = samples.iter().rev().map(|s| s.position);
    let heading = before
        .map(|[be, bn]| (e - be, n - bn))
        .find(|(de, dn)| de.hypot(*dn) > 2.0)
        .map_or(0.0, |(de, dn)| dn.atan2(de));
    match area.graph.locate(last.position, heading, REJOIN_M) {
        Some((segment, dir, at_m)) => Ok(Start { segment, dir, at_m }),
        None => Err("that ride was on a different map: save it as it is instead".into()),
    }
}

/// Postcode search. The query goes to Nominatim (build plan §10).
#[tauri::command]
async fn search_place(query: String, state: State<'_, AppState>) -> Result<Vec<Place>, String> {
    state
        .geocoder
        .search(&state.store, &query)
        .await
        .map_err(|e| e.to_string())
}

/// Fill the screen or not; `None` for the other of the two. Returns which.
#[tauri::command]
fn full_screen(on: Option<bool>, window: tauri::WebviewWindow) -> Result<bool, String> {
    let on = match on {
        Some(on) => on,
        None => !window.is_fullscreen().map_err(|e| e.to_string())?,
    };
    window.set_fullscreen(on).map_err(|e| e.to_string())?;
    Ok(on)
}

/// Close the app: full screen has no button for it.
#[tauri::command]
fn quit(app: tauri::AppHandle) {
    app.exit(0);
}

fn blocks_of(coverage: &Coverage, cache: &AreaCache) -> routes::Blocks {
    routes::Blocks {
        total: coverage.blocks.len(),
        missing: coverage.missing(cache),
        england: extract::needs_download(cache, &coverage.road_tiles()),
    }
}

#[tauri::command]
async fn area_blocks(
    lat: f64,
    lon: f64,
    radius_km: f64,
    state: State<'_, AppState>,
) -> Result<routes::Blocks, String> {
    let coverage = coverage_of(lat, lon, radius_km)?;
    let cache = AreaCache::open(state.data_dir.join("areas")).map_err(|e| e.to_string())?;
    Ok(blocks_of(&coverage, &cache))
}

fn coverage_of(lat: f64, lon: f64, radius_km: f64) -> Result<Coverage, String> {
    let (e, n) = wgs84_to_bng(lat, lon).map_err(|e| e.to_string())?;
    Ok(Coverage::around(e, n, radius_km.clamp(2.0, 25.0) * 1000.0))
}

/// Download (or read from cache) and build the area round a point. Returns
/// its roads for the rider to click their own.
#[tauri::command]
async fn prepare_area(
    place: SetupDraft,
    refresh: bool,
    progress: Channel<Progress>,
    state: State<'_, AppState>,
) -> Result<serde_json::Value, String> {
    let _one_at_a_time = state.wait_for_map(&progress).await;
    let coverage = coverage_of(place.lat, place.lon, place.radius_km)?;
    // Before the download, which can fail or be cut short.
    state.store.save_draft(&place).map_err(|e| e.to_string())?;
    let (pack, coverage) = download_map(&state, coverage, refresh, progress).await?;
    let geojson = geojson_of(&pack);
    *state.pending.lock().unwrap() = Some((pack, coverage));
    Ok(geojson)
}

/// Download (or read from cache) and build the map of `coverage`.
async fn download_map(
    state: &AppState,
    coverage: Coverage,
    refresh: bool,
    progress: Channel<Progress>,
) -> Result<(AreaPack, Coverage), String> {
    let cache = AreaCache::open(state.data_dir.join("areas")).map_err(|e| e.to_string())?;
    let source = CachedSource::new(LiveSource::new().map_err(|e| e.to_string())?, cache);
    let fetched = loader::fetch(&source, coverage, refresh, |p| {
        let _ = progress.send(p);
    })
    .await
    .map_err(|e| e.to_string())?;
    let (pack, coverage) =
        tauri::async_runtime::spawn_blocking(move || loader::build(fetched, &Default::default()))
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
    // Buildings and woodland for the 3D map (§8 Stage B) can take minutes when
    // the service is busy, and nobody has to wait for them: what is missing by
    // the next ride is fetched then.
    let (state, wanted) = (state.clone(), coverage.clone());
    tauri::async_runtime::spawn(async move {
        let _ = download_overlays(&state, &state.area_dir(), &wanted, refresh).await;
    });
    Ok((pack, coverage))
}

/// Fetch whatever the 3D map still lacks for an area; with `refresh`, all of
/// Ordnance Survey's part again.
async fn download_overlays(
    state: &AppState,
    map_dir: &Path,
    coverage: &Coverage,
    refresh: bool,
) -> Result<(), DataError> {
    let _one_at_a_time = state.fetching_overlays.lock().await;
    let cache = AreaCache::open(state.data_dir.join("areas"))?;
    let tiles = coverage.road_tiles();
    // Neither service being out keeps the other's from the rider.
    let os = openmap::download(&cache, &tiles, refresh).await;
    // With `refresh`, building the map has just fetched all of this again.
    extract::fill(&cache, &tiles, false, &mut |_| {}).await?;
    // What was just fetched takes its place.
    let _ = std::fs::remove_file(map_dir.join("overlays_v2"));
    os
}

/// Buildings, woodland, water and landuse for the pitched map.
#[derive(Serialize)]
struct Overlays {
    geojson: serde_json::Value,
    /// Map sections not downloaded yet.
    missing: usize,
    /// Why, if a download was tried and failed.
    problem: Option<String>,
}

/// What the 3D map has for the area; with `download`, fetch the rest first.
#[tauri::command]
async fn map_overlays(download: bool, state: State<'_, AppState>) -> Result<Overlays, String> {
    // The demo village without a home set up: nothing to fetch.
    let Ok((pack, coverage)) = state.current_area().await else {
        return Ok(Overlays {
            geojson: serde_json::json!({ "type": "FeatureCollection", "features": [] }),
            missing: 0,
            problem: None,
        });
    };
    let dir = state.map_dir().await;
    let problem = if download {
        let done = download_overlays(&state, &dir, &coverage, false).await;
        done.err().map(|e| e.to_string())
    } else {
        None
    };
    let cache = AreaCache::open(state.data_dir.join("areas")).map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        let tiles = coverage.road_tiles();
        let (geojson, missing) = saved_overlays(&dir, &cache, &tiles, &pack)?;
        Ok(Overlays {
            geojson,
            missing,
            problem,
        })
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e: DataError| e.to_string())
}

/// Earlier versions kept the buildings and woods of the whole area in one file.
fn one_file_overlays(dir: &Path) -> Option<serde_json::Value> {
    if !dir.join("overlays_v2").exists() {
        return None;
    }
    let text = std::fs::read_to_string(dir.join("buildings.geojson")).ok()?;
    serde_json::from_str(&text).ok()
}

/// The buildings, woods and fields kept for these tiles, and the railway
/// bridges over the roads of `area`; and how many tiles have none yet.
fn saved_overlays(
    dir: &Path,
    cache: &AreaCache,
    tiles: &BTreeSet<TileId>,
    area: &AreaPack,
) -> Result<(serde_json::Value, usize), DataError> {
    let (mut geojson, missing) = match one_file_overlays(dir) {
        Some(geojson) => (geojson, 0),
        None => overlays::saved(cache, tiles)?,
    };
    let unasked = openmap::fill_gaps(&mut geojson, cache, tiles)?;
    let (lines, no_bridges) = overlays::saved_rail_bridges(cache, tiles)?;
    if let Some(all) = geojson["features"].as_array_mut() {
        overlays::clear_of_roads(all, area);
        all.extend(ride_data::bridges::features(cache, &lines, area)?);
    }
    Ok((geojson, missing + unasked + no_bridges))
}

/// Get the ride's map ready to be cut into scenery, with whatever buildings
/// and woods are saved by now. Call again when there are more, or more map.
#[tauri::command]
async fn scene_open(state: State<'_, AppState>) -> Result<(), String> {
    let (area, coverage, dir) = {
        let guard = state.session.lock().await;
        let s = guard.as_ref().ok_or("not connected")?;
        (s.area.clone(), s.coverage.clone(), s.map_dir.clone())
    };
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let cache = AreaCache::open(state.data_dir.join("areas"))?;
        let tiles = coverage.map(|c| c.road_tiles()).unwrap_or_default();
        let (geojson, _) = saved_overlays(&dir, &cache, &tiles, &area)?;
        *state.scene.lock().unwrap() = Some(Scene::new(&cache, area, &geojson)?);
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e: DataError| e.to_string())
}

/// One square of the scenery; see [`Scene::square`].
#[tauri::command]
async fn scene_square(x: i32, y: i32, state: State<'_, AppState>) -> Result<Response, String> {
    let scene = state.scene.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let mut scene = scene.lock().unwrap();
        let square = scene.as_mut().ok_or("no scenery open")?.square(x, y);
        square.map(Response::new).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The hills round a place; see [`Hills::around`]. Seconds, for ground
/// not surveyed before.
#[tauri::command]
async fn scene_hills(e: f64, n: f64, state: State<'_, AppState>) -> Result<Response, String> {
    let area = {
        let guard = state.session.lock().await;
        guard.as_ref().ok_or("not connected")?.area.clone()
    };
    let dir = state.data_dir.join("areas");
    tauri::async_runtime::spawn_blocking(move || {
        Ok(Hills::survey(&AreaCache::open(dir)?, &area)?.around(e, n))
    })
    .await
    .map_err(|e| e.to_string())?
    .map(Response::new)
    .map_err(|e: DataError| e.to_string())
}

/// Forget the one-file overlays of earlier versions if the area is changing.
fn drop_old_overlays(dir: &Path, coverage: &Coverage) {
    let before = std::fs::read(dir.join("coverage.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<Coverage>(&b).ok());
    if before.is_none_or(|b| b.blocks != coverage.blocks) {
        let _ = std::fs::remove_file(dir.join("overlays_v2"));
        let _ = std::fs::remove_file(dir.join("buildings.geojson"));
    }
}

#[tauri::command]
async fn snap_road(lon: f64, lat: f64, state: State<'_, AppState>) -> Result<Snap, String> {
    let (pack, _) = state.current_area().await?;
    loader::snap(&pack, lat, lon).map_err(|e| e.to_string())
}

fn check_mass(mass_kg: f64) -> Result<(), String> {
    if (30.0..=250.0).contains(&mass_kg) {
        Ok(())
    } else {
        Err("weight must be between 30 and 250 kg".into())
    }
}

/// What the screens remember (trainer, display and so on), as they wrote it.
#[tauri::command]
fn kept_choices(state: State<'_, AppState>) -> Result<Option<String>, String> {
    state.store.get("choices").map_err(|e| e.to_string())
}

#[tauri::command]
fn keep_choices(json: String, state: State<'_, AppState>) -> Result<(), String> {
    state.store.put("choices", &json).map_err(|e| e.to_string())
}

/// Where home is, to say and to show.
#[derive(Serialize)]
struct HomeNow {
    /// The road it is on, if that has a name.
    road: Option<String>,
    /// The town or village nearest to it.
    near: Option<String>,
    /// `[lon, lat]`.
    position: [f64; 2],
    roads: serde_json::Value,
}

/// Home as it is set; `None` before there is one with a map.
#[tauri::command]
async fn home_now(state: State<'_, AppState>) -> Result<Option<HomeNow>, String> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let Some(Setup { home, .. }) = state.store.setup().map_err(|e| e.to_string())? else {
            return Ok(None);
        };
        // Not the one still being chosen, which `current_area` would give.
        let Ok((pack, _)) = loader::load(&state.area_dir()) else {
            return Ok(None);
        };
        let snap = loader::snap(&pack, home.lat, home.lon).map_err(|e| e.to_string())?;
        let (e, n) = wgs84_to_bng(home.lat, home.lon).map_err(|e| e.to_string())?;
        Ok(Some(HomeNow {
            road: snap.name,
            near: nearest_town(&state.data_dir.join("areas"), e, n),
            position: snap.position,
            roads: geojson_of(&pack),
        }))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The town or village nearest to a place, of those saved with the map.
fn nearest_town(areas: &Path, e: f64, n: f64) -> Option<String> {
    const FAR_M: f64 = 5000.0;
    let tiles = tiles_in_radius(e, n, FAR_M).into_iter().collect();
    let found = overlays::saved_landmarks(&AreaCache::open(areas).ok()?, &tiles).ok()?;
    found
        .into_iter()
        .filter(|l| l.kind == "town" || l.kind == "village")
        .filter_map(|l| {
            let (x, y) = wgs84_to_bng(l.at[1], l.at[0]).ok()?;
            Some(((x - e).hypot(y - n), l.name))
        })
        .filter(|(far, _)| *far < FAR_M)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, name)| name)
}

/// Change the weight without going through the map again.
#[tauri::command]
async fn save_mass(mass_kg: f64, state: State<'_, AppState>) -> Result<(), String> {
    check_mass(mass_kg)?;
    state.store.save_mass(mass_kg).map_err(|e| e.to_string())
}

/// Confirm home: anchor it on the area, save both, ready to ride offline.
#[tauri::command]
async fn save_setup(setup: Setup, state: State<'_, AppState>) -> Result<(), String> {
    check_mass(setup.mass_kg)?;
    let (mut pack, coverage) = state.current_area().await?;
    let HomeChoice {
        lat,
        lon,
        bearing_deg,
    } = setup.home;
    loader::place_home(&mut pack, lat, lon, bearing_deg).map_err(|e| e.to_string())?;
    drop_old_overlays(&state.area_dir(), &coverage);
    loader::save(&state.area_dir(), &pack, &coverage).map_err(|e| e.to_string())?;
    state.store.save_setup(&setup).map_err(|e| e.to_string())?;
    *state.pending.lock().unwrap() = None;
    Ok(())
}

/// Keep the Gradient Feel for next time, and use it at once on a ride under way.
#[tauri::command]
async fn save_feel(feel_pct: f64, state: State<'_, AppState>) -> Result<(), String> {
    let feel_pct = feel_pct.clamp(0.0, 100.0);
    state
        .store
        .put("feel", &feel_pct.to_string())
        .map_err(|e| e.to_string())?;
    if let Some(s) = state.session.lock().await.as_mut() {
        s.engine.set_feel(feel_pct);
    }
    Ok(())
}

/// Connect the chosen bike and start riding from home. `seed` fixes the noise stream so two runs are byte-identical (§5).
/// `resume` names an unfinished ride to carry on with; that ride then decides
/// the place and the kind of trainer.
#[tauri::command]
async fn connect(
    options: RideOptions,
    channel: Channel<Frame>,
    state: State<'_, AppState>,
) -> Result<TrainerInfo, String> {
    let RideOptions {
        seed,
        real,
        feel_pct,
        heart,
        max_heart_bpm,
        ftp_w,
        resume,
        route,
        from_home,
        start_m,
        ghost,
        friends,
    } = options;
    let _starting = state.starting.lock().await;
    let mut config = RideConfig::default();
    config.feel.slider_pct = feel_pct.clamp(0.0, 100.0);
    state
        .store
        .put("feel", &config.feel.slider_pct.to_string())
        .map_err(|e| e.to_string())?;
    // A move of home that was not finished.
    *state.pending.lock().unwrap() = None;
    // Let go of any earlier ride's trainer first.
    end_session(&state).await?;
    let interrupted = match &resume {
        Some(file) => {
            let path =
                rides::find_unfinished(&state.rides_dir(), file).map_err(|e| e.to_string())?;
            let ride = Ride::read(&path).map_err(|e| e.to_string())?;
            Some((path, ride))
        }
        None => None,
    };
    let (route, from_home, ghost) = match &interrupted {
        Some((_, ride)) => {
            let h = &ride.header;
            (h.route.clone(), h.from_home, h.ghost.clone())
        }
        None => (route, from_home, ghost),
    };
    // A ride carried on with keeps its zones.
    let max_heart_bpm = match &interrupted {
        Some((_, ride)) => ride.header.max_heart_bpm,
        None => max_heart_bpm,
    };
    let line = match Line::read(&state, route.as_ref(), from_home, ghost.as_ref()) {
        // A route deleted since is no reason to lose the ride.
        Err(_) if interrupted.is_some() => None,
        line => line?,
    };
    let (demo, real) = match (&interrupted, &ghost) {
        (Some((_, ride)), _) => (ride.header.demo, !ride.header.simulated),
        // Back to wherever the earlier ride was.
        (None, Some(file)) => {
            let earlier =
                rides::read_finished(&state.rides_dir(), file).map_err(|e| e.to_string())?;
            (earlier.header.demo, real && !earlier.header.demo)
        }
        (None, None) => (false, real),
    };
    let map_dir = match demo {
        true => state.area_dir(),
        false => state.map_dir_for(route.as_deref(), line.as_ref()),
    };
    let (mut area, coverage, start) = if demo {
        let start = Start {
            segment: 0,
            dir: Dir::Forward,
            at_m: 5.0,
        };
        (demo_area()?, None, Some(start))
    } else {
        let setup = state
            .store
            .setup()
            .map_err(|e| e.to_string())?
            .ok_or("set your home first")?;
        config.rider.mass_kg = setup.mass_kg;
        let (mut area, coverage) = loader::load(&map_dir).map_err(|e| e.to_string())?;
        let start = home_on(&mut area, &coverage, &setup.home)?;
        (area, Some(coverage), start)
    };
    let lay = |line: Line| {
        // There are no heights for the village.
        let mut ground = match &coverage {
            None => None,
            Some(on) => Some(MapGround::open(&state.data_dir.join("areas"), on)?),
        };
        line.lay(
            &area,
            ground.as_mut().map(|g| g as &mut dyn ElevationSource),
        )
    };
    let laid = match line.map(lay) {
        Some(Err(_)) if interrupted.is_some() => None,
        Some(Err(_)) if route.is_some() => {
            return Err(
                "that route is off your map: open it from Import or Open a Route to fetch its map"
                    .into(),
            );
        }
        laid => laid.transpose()?,
    };
    if let Some(laid) = &laid {
        area = laid.area.clone();
    }
    let (start, follow) = match (&interrupted, &laid) {
        (Some((_, ride)), laid) => {
            let start = rejoin(&area, &ride.samples)?;
            let follow = laid.as_ref().map(|l| {
                let leg = (start.segment, start.dir);
                let gone_m = ride.route_m.unwrap_or(0.0);
                Route::resume(&l.path, &area.graph, leg, start.at_m, gone_m)
            });
            (start, follow)
        }
        // A route starts where its file does, or where the rider left off.
        (None, Some(l)) => {
            let long = l.path.length_m(&area.graph);
            let gone_m = start_m.unwrap_or(0.0).clamp(0.0, long);
            let (start, route) = Route::from(&l.path, &area.graph, gone_m);
            (start, Some(route))
        }
        (None, None) => (start.ok_or("your home is not on the saved map")?, None),
    };
    let mass_kg = config.rider.mass_kg;
    let rider = config.rider;
    let feel_pct = config.feel.slider_pct;
    let (bike, info) = if real {
        let mut trainer = FtmsTrainer::new(BtleLink::default());
        let info = trainer.connect().await.map_err(|e| e.to_string())?;
        if let Some(range) = trainer.incline_pct() {
            config.trainer_range_pct = range;
        }
        (Bike::Real(Box::new(trainer)), info)
    } else {
        let mut sim = SimBike::new(seed);
        let info = sim.connect().await.map_err(|e| e.to_string())?;
        sim.set_direct_power(180.0);
        (Bike::Sim(Box::new(sim)), info)
    };
    let log = match &interrupted {
        Some((path, _)) => RideLog::resume(path).map(|(log, _)| log),
        None => RideLog::create(
            &state.rides_dir(),
            &Header {
                started_unix_ms: unix_ms(),
                simulated: info.simulated,
                demo,
                trainer: info.name.clone(),
                mass_kg,
                feel_pct,
                route,
                from_home,
                ghost,
                max_heart_bpm,
                ftp_w,
            },
        ),
    };
    let log = match log {
        Ok(log) => log,
        Err(e) => {
            let _ = let_go(bike).await;
            return Err(e.to_string());
        }
    };
    let mut engine = Engine::new(config, area.clone(), start);
    if let Some(route) = follow {
        engine.set_route(route);
    }
    let (route, ghost) = laid.map_or((None, None), |l| (Some((l.line, l.preview)), l.ghost));
    let last = interrupted.and_then(|(_, ride)| ride.samples.last().copied());
    let elapsed_s = last.map_or(0.0, |last| {
        engine.carry_on_from(last.distance_m);
        last.elapsed_s
    });
    let (_, best) = stretches(&state.rides_dir(), info.simulated, demo);
    let races = Races::new(best, &area.graph);
    let session = Session {
        engine,
        heart: Heart::start(heart, info.simulated),
        max_heart_bpm,
        bike,
        recorder: Recorder::start(log),
        next_record_s: elapsed_s.floor() + 1.0,
        power_w: 0.0,
        auto_paused: false,
        lost: None,
        channel,
        area,
        route,
        ghost,
        races,
        friends: Friends::new(&friends, rider),
        coverage,
        map_dir,
        map_version: 0,
        growing: None,
        grow_after: Instant::now(),
        direct_w: 180.0,
        time_scale_idx: 0,
        coasting: false,
        sprint_until_s: 0.0,
        elapsed_s,
        controlled: false,
        last_want: None,
        tel: Telemetry::default(),
        hold: None,
        hills: 1.0,
        retry_control_s: 0.0,
    };
    state.messages.lock().unwrap().clear();
    state.strap_events.lock().unwrap().clear();
    *state.session.lock().await = Some(session);
    state.backup.give_way();
    Ok(info)
}

/// Debug panel fault buttons and gradient override (§4.4, §5).
#[tauri::command]
async fn ride_command(cmd: RideCmd, state: State<'_, AppState>) -> Result<(), String> {
    let mut guard = state.session.lock().await;
    let Some(s) = guard.as_mut() else {
        return Err("not connected".into());
    };
    // Simulator keys and faults mean nothing to a real trainer.
    if let Bike::Sim(sim) = &mut s.bike {
        match &cmd {
            RideCmd::PowerDelta { watts } => {
                s.direct_w = (s.direct_w + watts).clamp(0.0, 1000.0);
                sim.set_direct_power(s.direct_w);
            }
            RideCmd::Preset { index } => {
                s.direct_w = PRESETS_W.get(*index as usize).copied().unwrap_or(180.0);
                sim.set_direct_power(s.direct_w);
            }
            RideCmd::Stop => {
                s.direct_w = 0.0;
                sim.set_direct_power(0.0);
            }
            RideCmd::Coast { held } => {
                if *held && !s.coasting {
                    s.coasting = true;
                    sim.set_direct_power(0.0);
                } else if !*held && s.coasting {
                    s.coasting = false;
                    sim.set_direct_power(s.direct_w);
                }
            }
            RideCmd::Sprint => {
                s.sprint_until_s = sim.elapsed_s() + SPRINT_S;
                sim.set_direct_power(SPRINT_W);
            }
            RideCmd::Gear { delta } => sim.shift_gear(*delta),
            RideCmd::CadenceDelta { rpm } => {
                let target = (sim.cadence_rpm() + f64::from(*rpm)).clamp(40.0, 130.0);
                sim.set_cadence(target);
            }
            RideCmd::ModeToggle => {
                let mode = match sim.mode() {
                    SimulationMode::DirectPower => SimulationMode::RiderModel,
                    SimulationMode::RiderModel => SimulationMode::DirectPower,
                };
                sim.set_mode(mode);
            }
            RideCmd::TimeScaleStep { step } => {
                let idx = (s.time_scale_idx as i64 + i64::from(*step)).clamp(0, 4) as usize;
                s.time_scale_idx = idx;
            }
            RideCmd::Fault { name } => {
                let fault =
                    Fault::from_name(name).ok_or_else(|| format!("unknown fault {name}"))?;
                sim.apply_fault(fault);
            }
            _ => {}
        }
    }
    match cmd {
        RideCmd::Brake { held } => {
            s.engine.press(RideAction::Brake(held));
        }
        RideCmd::SelectExit { index } => {
            s.engine.press(RideAction::SelectExit(index as i32));
        }
        RideCmd::UTurn => {
            s.engine.press(RideAction::UTurn);
        }
        RideCmd::PauseToggle => {
            let action = if s.engine.debug().paused {
                RideAction::Resume
            } else {
                RideAction::Pause
            };
            s.engine.press(action);
        }
        RideCmd::Camera => {
            s.engine.press(RideAction::Camera);
        }
        RideCmd::CoolDown { on } => {
            // Nobody winds down against a power.
            if on && s.hold.is_some() {
                s.hold_power(None);
            }
            s.engine.press(RideAction::CoolDown(on));
        }
        RideCmd::HoldPower { watts } => s.hold_power(watts),
        RideCmd::GoHome { quiet } => {
            s.engine.set_quiet_home(quiet);
            let going = s.engine.way_home().1.is_some();
            s.engine.press(RideAction::GoHome);
            if !going && s.engine.way_home().1.is_none() {
                return Err("no road on this map leads home from here".into());
            }
        }
        RideCmd::Override { pct } => s.engine.set_gradient_override(pct),
        // Handled above, for the simulator only.
        _ => {}
    };
    Ok(())
}

fn unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// Disconnect, leaving a real trainer flat (§3 Spike A pass criterion).
async fn let_go(bike: Bike) -> Result<(), String> {
    match bike {
        Bike::Sim(mut sim) => sim.disconnect().await,
        Bike::Real(mut trainer) => trainer.disconnect().await,
    }
    .map_err(|e| e.to_string())
}

/// Mark the ride complete. A ride that never moved is not kept.
fn save_ride(recorder: Recorder) -> Result<Option<Summary>, ride_record::RecordError> {
    let path = recorder.finish()?;
    let summary = Summary::read(&path)?;
    if summary.distance_m.unwrap_or(0.0) < MIN_RIDE_M {
        std::fs::remove_file(&path)?;
        return Ok(None);
    }
    Ok(Some(summary))
}

/// End the ride, if there is one: let go of the trainer, then save. The
/// trainer is released even if saving fails, and the other way round.
async fn end_session(state: &AppState) -> Result<Option<Summary>, String> {
    let Some(session) = state.session.lock().await.take() else {
        return Ok(None);
    };
    if let Some(task) = &session.growing {
        task.abort();
    }
    let released = let_go(session.bike).await;
    if let Heart::Strap(monitor) = session.heart {
        monitor.stop().await;
    }
    let saved = save_ride(session.recorder).map_err(|e| format!("the ride was not saved: {e}"))?;
    released.map(|()| saved)
}

/// Finish the ride. Returns its figures.
#[tauri::command]
async fn disconnect(state: State<'_, AppState>) -> Result<Option<Summary>, String> {
    let ended = end_session(&state).await;
    state.backup.soon();
    ended
}

/// The graph as WGS84 GeoJSON for the map (BNG stays internal, §1).
fn geojson_of(area: &AreaPack) -> serde_json::Value {
    let graph = &area.graph;
    let lines: Vec<_> = (0..graph.segment_count() as u32)
        .filter_map(|id| graph.segment(id))
        .map(|seg| {
            let coords: Vec<[f64; 2]> = seg.points.iter().map(|&p| lonlat(p)).collect();
            serde_json::json!({
                "type": "Feature",
                "properties": {
                    "id": seg.id,
                    "name": seg.tags.name.as_deref().unwrap_or("unnamed"),
                    "class": seg.tags.highway.as_deref().unwrap_or("road"),
                    "rough": !Surface::of(&seg.tags).is_paved(),
                },
                "geometry": { "type": "LineString", "coordinates": coords },
            })
        })
        .collect();
    serde_json::json!({ "type": "FeatureCollection", "features": lines })
}

/// What the ride screen draws: the roads, and the route planned over them.
#[derive(Serialize)]
struct RideMap {
    roads: serde_json::Value,
    route: Option<routes::RoutePreview>,
}

#[tauri::command]
async fn ride_map(state: State<'_, AppState>) -> Result<RideMap, String> {
    let guard = state.session.lock().await;
    let s = guard.as_ref().ok_or("not connected")?;
    Ok(RideMap {
        roads: geojson_of(&s.area),
        route: s.route.as_ref().map(|r| r.1.clone()),
    })
}

/// The way home as planned; `None` unless being taken there.
#[tauri::command]
async fn home_line(state: State<'_, AppState>) -> Result<Option<routes::RoutePreview>, String> {
    let guard = state.session.lock().await;
    let s = guard.as_ref().ok_or("not connected")?;
    Ok(s.engine
        .way_home()
        .1
        .map(|way| routes::preview(&s.area, way)))
}

/// The way being followed, for the scenery: home if being taken there, else the
/// route. Points as in [`routes::RoutePreview::path`].
#[tauri::command]
async fn scene_way(state: State<'_, AppState>) -> Result<Vec<[f64; 4]>, String> {
    let guard = state.session.lock().await;
    let s = guard.as_ref().ok_or("not connected")?;
    Ok(match (s.engine.way_home().1, &s.route) {
        (Some(way), _) => routes::preview(&s.area, way).path,
        (None, Some((_, route))) => route.path.clone(),
        (None, None) => Vec::new(),
    })
}

/// A climb or a sprint there is to race on this ride, to mark on the maps and
/// the road.
#[derive(Serialize)]
struct StretchMark {
    name: String,
    kind: stretch::Kind,
    /// `[lon, lat]`.
    line: Vec<[f64; 2]>,
    /// Its start and its finish.
    ends: Vec<EndMark>,
}

#[derive(Serialize)]
struct EndMark {
    /// East, north and height, metres.
    at: [f64; 3],
    /// The way it is ridden, radians anticlockwise from east.
    heading: f64,
    /// The road's class, for how wide it is.
    cls: Option<String>,
}

#[tauri::command]
async fn ride_stretches(state: State<'_, AppState>) -> Result<Vec<StretchMark>, String> {
    let guard = state.session.lock().await;
    let s = guard.as_ref().ok_or("not connected")?;
    let end = |(at, heading): ([f64; 2], f64)| {
        let (id, dir, at_m) = s.area.graph.locate(at, heading, stretch::OFF_M)?;
        Some(EndMark {
            at: [at[0], at[1], s.area.elev_at(id, at_m)?],
            heading: s.area.graph.segment(id)?.heading_at(at_m)
                + if dir == Dir::Forward {
                    0.0
                } else {
                    std::f64::consts::PI
                },
            cls: s.area.graph.segment(id)?.tags.highway.clone(),
        })
    };
    let marks = s.races.all().map(|(name, stretch)| StretchMark {
        name: name.to_string(),
        kind: stretch.kind,
        line: stretch.line().iter().map(|&p| lonlat(p)).collect(),
        ends: stretch.ends().into_iter().filter_map(end).collect(),
    });
    Ok(marks.collect())
}

/// Where the 3D map's terrain tiles live, and the zoom they cover (§8 Stage
/// B). The UI points MapLibre's `raster-dem` source at the directory.
#[derive(Serialize)]
struct DemInfo {
    tiles_dir: String,
    max_zoom: u8,
    tiles: usize,
}

/// The whole road network's bounding box, in BNG metres.
fn area_bbox(pack: &AreaPack) -> Option<Bbox> {
    let mut out: Option<Bbox> = None;
    for id in 0..pack.graph.segment_count() as u32 {
        let Some(seg) = pack.graph.segment(id) else {
            continue;
        };
        for &[e, n] in &seg.points {
            out = Some(match out {
                None => Bbox::new(e, n, e, n),
                Some(b) => b.union(&Bbox::new(e, n, e, n)),
            });
        }
    }
    out
}

/// Render the terrain for the pitched map (§8 Stage B) from the cached DTM.
/// Rendered once per area and reused offline afterwards.
#[tauri::command]
async fn dem_tiles(state: State<'_, AppState>) -> Result<DemInfo, String> {
    let (pack, _) = state.current_area().await?;
    let map_dir = state.map_dir().await;
    let bbox = area_bbox(&pack).ok_or("no area loaded")?;
    let cache = AreaCache::open(state.data_dir.join("areas")).map_err(|e| e.to_string())?;
    let max_zoom = ride_data::dem::MAX_ZOOM;
    let key = format!(
        "{:.0}_{:.0}_{:.0}_{:.0}_z{max_zoom}_r{}",
        bbox.min_e,
        bbox.min_n,
        bbox.max_e,
        bbox.max_n,
        ride_data::dem::REVISION
    );
    let dir = state.data_dir.join("dem").join(&key);
    std::fs::write(map_dir.join(DEM_KEY), &key).map_err(|e| e.to_string())?;
    let done = dir.join("_done");
    if !done.exists() {
        let out = dir.clone();
        let rendered = tauri::async_runtime::spawn_blocking(move || {
            let set = ride_data::dem::render(&cache, &bbox, max_zoom, &pack)
                .map_err(|e| e.to_string())?;
            for t in &set.tiles {
                let p = out
                    .join(t.zoom.to_string())
                    .join(t.x.to_string())
                    .join(format!("{}.png", t.y));
                std::fs::create_dir_all(p.parent().ok_or("no parent directory")?)
                    .map_err(|e| e.to_string())?;
                std::fs::write(p, &t.png).map_err(|e| e.to_string())?;
            }
            std::fs::write(out.join("_done"), set.tiles.len().to_string())
                .map_err(|e| e.to_string())?;
            Ok::<usize, String>(set.tiles.len())
        })
        .await
        .map_err(|e| e.to_string())??;
        return Ok(DemInfo {
            tiles_dir: dir.to_string_lossy().into_owned(),
            max_zoom,
            tiles: rendered,
        });
    }
    drop_old_ground(&state, &key);
    let tiles = std::fs::read_to_string(&done)
        .map_err(|e| e.to_string())?
        .trim()
        .parse()
        .unwrap_or(0);
    Ok(DemInfo {
        tiles_dir: dir.to_string_lossy().into_owned(),
        max_zoom,
        tiles,
    })
}

/// Delete the 3D ground drawn for maps since outgrown or gone: all but `key`
/// and what home's map and the routes' own maps use.
fn drop_old_ground(state: &AppState, key: &str) {
    let dir = state.routes_dir();
    let mut maps: Vec<_> = state
        .route_maps()
        .iter()
        .map(|(name, _)| routes::map_dir(&dir, name))
        .collect();
    if state.has_area() {
        // Drawn before this was noted down: which it is comes out at the next
        // ride from home.
        if !state.area_dir().join(DEM_KEY).exists() {
            return;
        }
        maps.push(state.area_dir());
    }
    let used: Vec<_> = maps
        .iter()
        .filter_map(|m| std::fs::read_to_string(m.join(DEM_KEY)).ok())
        .collect();
    for old in std::fs::read_dir(state.data_dir.join("dem"))
        .into_iter()
        .flatten()
        .flatten()
    {
        let name = old.file_name();
        if name != key && !used.iter().any(|u| name == u.as_str()) {
            let _ = std::fs::remove_dir_all(old.path());
        }
    }
}

/// Debug panel teleport: click a road on the map (§4.4).
#[tauri::command]
async fn teleport_at(lon: f64, lat: f64, state: State<'_, AppState>) -> Result<(), String> {
    let (easting, northing) = wgs84_to_bng(lat, lon).map_err(|e| e.to_string())?;
    let mut guard = state.session.lock().await;
    let Some(s) = guard.as_mut() else {
        return Err("not connected".into());
    };
    let (segment, at_m) = s
        .engine
        .nearest([easting, northing])
        .ok_or("no road near click")?;
    s.engine.press(RideAction::Teleport { segment, at_m });
    Ok(())
}

/// Where the screen asks to skip to; a click on the map comes in degrees.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum SkipWish {
    Click { lon: f64, lat: f64 },
    To(SkipTo),
}

/// Skip ahead along the route: the metres left of it before and after.
#[tauri::command]
async fn skip_ahead(to: SkipWish, state: State<'_, AppState>) -> Result<(f64, f64), String> {
    let to = match to {
        SkipWish::To(to) => to,
        SkipWish::Click { lon, lat } => {
            let (e, n) = wgs84_to_bng(lat, lon).map_err(|e| e.to_string())?;
            SkipTo::Near { position: [e, n] }
        }
    };
    let mut guard = state.session.lock().await;
    let s = guard.as_mut().ok_or("not connected")?;
    if s.ghost.is_some() {
        return Err("skipping ahead would spoil the race".into());
    }
    let (from_m, to_m) = s.engine.skip(to).ok_or(match to {
        SkipTo::Near { .. } => "click on the part of the route still to come",
        _ => "there is no more of the route to skip",
    })?;
    s.recorder.note(Note {
        elapsed_s: s.elapsed_s,
        text: format!("route: skipped from {from_m:.0} m to {to_m:.0} m"),
    });
    let left = s.engine.route_status().map_or(0.0, |r| r.remaining_m);
    Ok((left + to_m - from_m, left))
}

/// Debug panel: what the heart rate strap did, newest last.
#[tauri::command]
fn strap_events(state: State<'_, AppState>) -> Vec<(f64, String)> {
    state.strap_events.lock().unwrap().iter().cloned().collect()
}

/// Debug panel: the message ring, newest last (§4.4).
#[tauri::command]
fn messages(state: State<'_, AppState>) -> Vec<MsgLog> {
    state.messages.lock().unwrap().iter().cloned().collect()
}

pub fn run() {
    #[cfg(target_os = "linux")]
    gpu::use_best_card();
    let context = tauri::generate_context!();
    // Both bases: on Windows the webview's storage is apart from the app data.
    for base in [dirs::data_dir(), dirs::data_local_dir()]
        .into_iter()
        .flatten()
    {
        migrate::adopt_old_dir(&base, &context.config().identifier);
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            // `TRUNDLE_DATA` moves settings and downloads elsewhere.
            let (data_dir, export_dir) = match std::env::var_os("TRUNDLE_DATA") {
                Some(dir) => (PathBuf::from(&dir), PathBuf::from(dir).join("exports")),
                None => (
                    migrate::data_dir(app.path().app_data_dir()?),
                    app.path().download_dir()?,
                ),
            };
            // The map loads its terrain straight from disk: that folder only.
            app.asset_protocol_scope()
                .allow_directory(data_dir.join("dem"), true)?;
            let state = AppState::new(data_dir, export_dir)?;
            tauri::async_runtime::spawn(run_loop(state.clone()));
            let updating = state.clone();
            tauri::async_runtime::spawn(async move {
                // Offline with something missing: the old map still works.
                if let Err(e) = update_saved_map(&updating).await {
                    eprintln!("map not updated: {e}");
                }
                if let Err(e) = tidy_downloads(&updating).await {
                    eprintln!("old downloads not tidied: {e}");
                }
            });
            tauri::async_runtime::spawn(backup::keep_up(state.clone()));
            app.manage(state);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            app_info,
            search_place,
            area_blocks,
            saved_areas,
            delete_area,
            delete_england,
            open_area,
            full_screen,
            quit,
            prepare_area,
            snap_road,
            home_now,
            save_setup,
            save_mass,
            save_feel,
            kept_choices,
            keep_choices,
            save_unfinished,
            list_rides,
            delete_simulated_rides,
            ride_detail,
            ride_ground,
            history::import_look,
            history::import_rides,
            history::import_stop,
            fitness::fitness,
            list_stretches,
            list_ridden,
            add_route,
            save_route,
            make_routes,
            plan_map,
            plan_away,
            plan_landmarks,
            plan_ground,
            list_routes,
            rename_route,
            open_komoot,
            next_download,
            stop_downloads,
            open_route,
            left_off,
            delete_route,
            fetch_route_map,
            export_ride,
            show_export,
            open_strava,
            connect,
            disconnect,
            ride_command,
            ride_map,
            home_line,
            dem_tiles,
            map_overlays,
            scene_open,
            scene_square,
            scene_hills,
            scene_way,
            ride_stretches,
            teleport_at,
            skip_ahead,
            messages,
            strap_events,
            backup::backup_status,
            backup::backup_sign_in,
            backup::backup_now,
            backup::backup_restore,
            backup::backup_cancel,
            backup::backup_off,
            backup::backup_choose
        ])
        .build(context)
        .expect("error while building tauri application")
        .run(|app, event| {
            // Closing the window must not leave the trainer holding a hill.
            if let tauri::RunEvent::Exit = event {
                let state = app.state::<AppState>().inner().clone();
                let _ = tauri::async_runtime::block_on(end_session(&state));
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn home_is_near_the_closest_town_or_village() {
        let dir = tempfile::tempdir().unwrap();
        let cache = AreaCache::open(dir.path()).unwrap();
        let (e, n) = (321_000.0, 501_000.0);
        assert_eq!(nearest_town(dir.path(), e, n), None);
        let place = |name: &str, kind: &str, east: f64| {
            let (lat, lon) = bng_to_wgs84(e + east, n).unwrap();
            Landmark {
                name: name.into(),
                kind: kind.into(),
                at: [lon, lat],
            }
        };
        let all = [
            place("Tea Pot", "cafe", 10.0),
            place("Ashby", "town", 2000.0),
            place("Colby", "village", 900.0),
        ];
        cache.put_landmarks(TileId::from_bng(e, n), &all).unwrap();
        assert_eq!(nearest_town(dir.path(), e, n).as_deref(), Some("Colby"));
    }

    fn sample(area: &AreaPack, segment: u32, at_m: f64) -> Sample {
        Sample {
            elapsed_s: 60.0,
            position: area.graph.segment(segment).unwrap().point_at(at_m).0,
            at_m,
            elevation_m: 50.0,
            distance_m: 400.0,
            speed_mps: 5.0,
            power_w: 180.0,
            cadence_rpm: 85.0,
            grade_sent_pct: 0.0,
            segment,
            forward: false,
            connected: true,
            heart_rate_bpm: None,
        }
    }

    #[tokio::test]
    async fn a_made_up_heart_never_goes_with_a_real_trainer() {
        assert!(matches!(Heart::start(HeartChoice::Sim, false), Heart::Off));
        assert!(matches!(
            Heart::start(HeartChoice::Sim, true),
            Heart::Sim(_)
        ));
        assert!(matches!(Heart::start(HeartChoice::Off, true), Heart::Off));
    }

    #[test]
    fn an_interrupted_ride_carries_on_from_the_same_place() {
        let area = demo_area().unwrap();
        let last = sample(&area, 1, 60.0);
        let start = rejoin(&area, &[last]).unwrap();
        let mut engine = Engine::new(RideConfig::default(), area, start);
        engine.carry_on_from(last.distance_m);
        let snap = engine.step(0.05, 180.0, RideAction::Camera);
        let [e, n] = last.position;
        assert!((snap.position[0] - e).hypot(snap.position[1] - n) < 1.0);
        assert!(snap.distance >= 400.0 && snap.distance < 401.0);
        assert_eq!(engine.place().dir, Dir::Reverse);
    }

    #[test]
    fn a_rebuilt_map_rejoins_the_nearest_road_or_says_no() {
        let area = demo_area().unwrap();
        // Segment numbers mean something else now, but the road is still there.
        let mut last = sample(&area, 1, 60.0);
        last.segment = 9_999;
        let start = rejoin(&area, &[last]).unwrap();
        let there = area.graph.segment(start.segment).unwrap();
        let p = there.point_at(start.at_m).0;
        assert!((p[0] - last.position[0]).hypot(p[1] - last.position[1]) < 1.0);

        // Still going the way it was going.
        let mut before = last;
        before.position = there.point_at(start.at_m + 8.0).0;
        for (samples, dir) in [
            ([before, last], Dir::Reverse),
            ([last, before], Dir::Forward),
        ] {
            assert_eq!(rejoin(&area, &samples).unwrap().dir, dir);
        }

        last.position[0] += 50_000.0;
        assert!(rejoin(&area, &[last]).is_err());
    }

    fn gpx_of(points: &[[f64; 2]]) -> String {
        let points: String = points
            .iter()
            .map(|&p| lonlat(p))
            .map(|[lon, lat]| format!("<trkpt lat=\"{lat}\" lon=\"{lon}\"/>"))
            .collect();
        format!("<gpx><trk><trkseg>{points}</trkseg></trk></gpx>")
    }

    #[test]
    fn a_route_off_the_map_is_offered_its_own_and_then_rides_on_it() {
        let tmp = tempfile::tempdir().unwrap();
        let state = AppState::new(tmp.path().into(), tmp.path().join("out")).unwrap();
        let area = demo_area().unwrap();
        let near = area.graph.segment(0).unwrap().points.clone();
        let far: Vec<_> = near.iter().map(|&[e, n]| [e, n + 40_000.0]).collect();
        let home = Coverage::along(&near, 5000.0);
        loader::save(&state.area_dir(), &area, &home).unwrap();

        let on = look_at(&state, "Near".into(), "Near".into(), &near).unwrap();
        assert!(on.preview.is_some() && on.map.is_none());
        let off = look_at(&state, "Far".into(), "Far".into(), &far).unwrap();
        let needs = off.map.unwrap();
        assert!(off.preview.is_none() && needs.total > 0 && needs.missing == needs.total);

        // With a map of its own it is ridden there, and home's is as it was.
        // (The village stands in for the far place.)
        let routes_dir = state.routes_dir();
        let name = routes::save(&routes_dir, "Far.gpx", &gpx_of(&near)).unwrap();
        assert_eq!(state.map_dir_for(Some(&name), None), state.area_dir());
        let own = routes::map_dir(&routes_dir, &name);
        let strip = Coverage::along(&far, loader::STRIP_M);
        loader::save(&own, &area, &strip).unwrap();
        assert_eq!(state.map_dir_for(Some(&name), None), own);
        assert_eq!(state.map_dir_for(None, None), state.area_dir());
        assert_eq!(state.route_maps(), [(name.clone(), strip)]);
        assert_eq!(routes::saved(&routes_dir), std::slice::from_ref(&name));
        let opened = look_at(&state, name.clone(), "Far".into(), &near).unwrap();
        assert!(opened.preview.is_some() && opened.map.is_none());

        // A race goes where the earlier ride went.
        let race = |points: &Vec<[f64; 2]>| Line {
            points: points.clone(),
            times: Some(vec![0.0; points.len()]),
            from_home: false,
        };
        assert_eq!(state.map_dir_for(None, Some(&race(&far))), own);
        assert_eq!(
            state.map_dir_for(None, Some(&race(&near))),
            state.area_dir()
        );

        // So does the map behind its summary, if there is one.
        assert_eq!(state.map_under(&near), Some(state.area_dir()));
        assert_eq!(state.map_under(&far), Some(own.clone()));
        let abroad: Vec<_> = near.iter().map(|&[e, n]| [e, n + 90_000.0]).collect();
        assert_eq!(state.map_under(&abroad), None);
        assert_eq!(state.map_under(&[]), None);

        // Another route saved under its name does not take over its map.
        std::fs::remove_file(routes_dir.join("Far.gpx")).unwrap();
        routes::save(&routes_dir, "Far.gpx", &gpx_of(&far)).unwrap();
        assert!(!own.exists());
    }

    #[test]
    fn a_route_is_carried_on_with_from_where_the_last_ride_of_it_stopped() {
        let tmp = tempfile::tempdir().unwrap();
        let state = AppState::new(tmp.path().into(), tmp.path().join("out")).unwrap();
        let area = demo_area().unwrap();
        // Along one road after another, as the village has only short ones.
        let (mut at, mut track, mut used) = (0, Vec::new(), Vec::new());
        while used.len() < 5 {
            let ways = area.graph.outgoing_at(at);
            let way = ways.iter().find(|w| !used.contains(&w.0)).unwrap();
            let road = area.graph.segment(way.0).unwrap();
            let mut points = road.points.clone();
            (at, _) = match way.1 {
                Dir::Forward => (road.to, ()),
                Dir::Reverse => (road.from, points.reverse()),
            };
            track.extend(points);
            used.push(way.0);
        }
        loader::save(&state.area_dir(), &area, &Coverage::along(&track, 5000.0)).unwrap();
        let name = routes::save(&state.routes_dir(), "Tour.gpx", &gpx_of(&track)).unwrap();
        let opened = look_at(&state, name.clone(), "Tour".into(), &track).unwrap();
        let total = opened.preview.unwrap().distance_m;
        assert!(total > 450.0, "{total}");
        let ride = |day: i64, simulated, gone_m: Option<f64>| {
            let header = Header {
                started_unix_ms: day,
                simulated,
                demo: false,
                trainer: "test".into(),
                mass_kg: 90.0,
                feel_pct: 50.0,
                route: Some(name.clone()),
                from_home: false,
                ghost: None,
                max_heart_bpm: None,
                ftp_w: None,
            };
            let mut log = RideLog::create(&state.rides_dir(), &header).unwrap();
            log.append(&sample(&area, used[0], 50.0)).unwrap();
            if let Some(gone_m) = gone_m {
                log.route_m(gone_m).unwrap();
            }
            log.finish().unwrap();
        };
        let left = |simulated| left_off_on(&state, &name, simulated).unwrap();
        assert!(left(false).is_none());
        ride(1, false, Some(205.0));
        ride(2, false, Some(240.0));
        // Tried out on the simulated bike since: that is another story.
        ride(3, true, Some(220.0));
        let found = left(false).unwrap();
        assert_eq!((found.gone_m, found.started_unix_ms), (240.0, 2));
        assert!((found.left_m - (total - 240.0)).abs() < 5.0, "{found:?}");
        assert_eq!(left(true).unwrap().gone_m, 220.0);
        // Ridden to the end, it starts afresh.
        ride(4, false, Some(total));
        assert!(left(false).is_none());
        ride(5, false, None);
        assert!(left(false).is_none());
        assert!(left_off_on(&state, "Another", false).unwrap().is_none());
    }

    /// Heights kept for one route must not put another near it on home's map.
    #[test]
    fn heights_kept_from_elsewhere_do_not_put_a_route_on_the_map() {
        struct Flat;
        impl ElevationSource for Flat {
            fn sample(&mut self, _: f64, _: f64) -> Option<f64> {
                Some(50.0)
            }
        }
        let area = demo_area().unwrap();
        let near = area.graph.segment(0).unwrap().points.clone();
        let coverage = Coverage::along(&near, loader::STRIP_M);
        let far: Vec<_> = near.iter().map(|&[e, n]| [e, n + 40_000.0]).collect();
        let fit = |line: &[[f64; 2]]| {
            let mut ground = MapGround {
                kept: Flat,
                coverage: &coverage,
            };
            routes::fit(&mut area.clone(), line, Some(&mut ground)).map(|f| f.1.matched_pct)
        };
        assert!(fit(&near).unwrap() > 99.0);
        assert!(fit(&far).is_err());
    }

    #[test]
    fn roads_ridden_are_from_real_rides_if_there_are_any() {
        let dir = tempfile::tempdir().unwrap();
        let area = demo_area().unwrap();
        let none = roads_ridden_in(dir.path(), &area);
        assert_eq!((none.rides, none.pretend, none.ridden_m), (0, false, 0.0));
        let road = area.graph.segment(0).unwrap();
        let ride = |at: i64, simulated, demo, seconds: u32| {
            let header = Header {
                started_unix_ms: at,
                simulated,
                demo,
                trainer: "test".into(),
                mass_kg: 90.0,
                feel_pct: 50.0,
                route: None,
                from_home: false,
                ghost: None,
                max_heart_bpm: None,
                ftp_w: None,
            };
            let mut log = RideLog::create(dir.path(), &header).unwrap();
            for i in 1..=seconds {
                let gone = 5.0 * f64::from(i);
                log.append(&Sample {
                    elapsed_s: f64::from(i),
                    position: road.point_at(gone).0,
                    at_m: gone,
                    elevation_m: 0.0,
                    distance_m: gone,
                    speed_mps: 5.0,
                    power_w: 100.0,
                    cadence_rpm: 80.0,
                    grade_sent_pct: 0.0,
                    segment: 0,
                    forward: true,
                    connected: true,
                    heart_rate_bpm: None,
                })
                .unwrap();
            }
            log.finish().unwrap();
        };
        ride(1, false, true, 8);
        assert_eq!(roads_ridden_in(dir.path(), &area).rides, 0);
        ride(2, true, false, 8);
        let pretend = roads_ridden_in(dir.path(), &area);
        assert!(pretend.pretend && pretend.ridden_m > 30.0);
        assert!(pretend.ridden_m < pretend.roads_m);
        ride(3, false, false, 5);
        let real = roads_ridden_in(dir.path(), &area);
        assert!((real.rides, real.pretend) == (1, false));
        assert!(real.ridden_m < pretend.ridden_m && real.on.len() == 1);
    }

    #[test]
    fn the_3d_ground_of_every_map_in_use_is_kept() {
        let tmp = tempfile::tempdir().unwrap();
        let state = AppState::new(tmp.path().into(), tmp.path().join("out")).unwrap();
        let area = demo_area().unwrap();
        let near = area.graph.segment(0).unwrap().points.clone();
        let coverage = Coverage::along(&near, loader::STRIP_M);
        loader::save(&state.area_dir(), &area, &coverage).unwrap();
        let name = routes::save(&state.routes_dir(), "A.gpx", &gpx_of(&near)).unwrap();
        let own = routes::map_dir(&state.routes_dir(), &name);
        loader::save(&own, &area, &coverage).unwrap();
        for key in ["home", "route", "old"] {
            std::fs::create_dir_all(tmp.path().join("dem").join(key)).unwrap();
        }
        let left = || ["home", "route", "old"].map(|key| tmp.path().join("dem").join(key).exists());
        // Which is home's is not known yet, so nothing goes.
        std::fs::write(own.join(DEM_KEY), "route").unwrap();
        drop_old_ground(&state, "route");
        assert_eq!(left(), [true; 3]);
        std::fs::write(state.area_dir().join(DEM_KEY), "home").unwrap();
        drop_old_ground(&state, "home");
        assert_eq!(left(), [true, true, false]);
    }

    #[test]
    fn home_is_only_put_on_a_map_it_is_on() {
        let mut area = demo_area().unwrap();
        area.home = None;
        let [e, n] = area.graph.segment(0).unwrap().points[0];
        let coverage = Coverage::around(e, n, loader::STRIP_M);
        let home = |[lon, lat]: [f64; 2]| HomeChoice {
            lat,
            lon,
            bearing_deg: 0.0,
        };
        let far = home(lonlat([e, n + 40_000.0]));
        assert!(home_on(&mut area, &coverage, &far).unwrap().is_none());
        assert!(area.home.is_none());
        let near = home(lonlat([e, n]));
        assert!(home_on(&mut area, &coverage, &near).unwrap().is_some());
        assert!(area.home.is_some());
    }

    #[test]
    fn exports_a_ride_and_refuses_to_trim_a_short_one() {
        let dir = tempfile::tempdir().unwrap();
        let header = Header {
            started_unix_ms: 1_700_000_000_000,
            simulated: true,
            demo: true,
            trainer: "sim".into(),
            mass_kg: 85.0,
            feel_pct: 50.0,
            route: None,
            from_home: false,
            ghost: None,
            max_heart_bpm: None,
            ftp_w: None,
        };
        let recorder = Recorder::start(RideLog::create(dir.path(), &header).unwrap());
        recorder.push(sample(&demo_area().unwrap(), 1, 60.0));
        let saved = save_ride(recorder).unwrap().unwrap();
        let ride = rides::read_finished(dir.path(), &saved.file).unwrap();
        let whole = fit_file(&ride, &ride.samples, "Loop").unwrap();
        assert_eq!(&whole[8..12], b".FIT");
        let kept = fit::trimmed(&ride.samples, TRIM_M);
        assert!(
            fit_file(&ride, kept, "Loop")
                .unwrap_err()
                .contains("too short")
        );
    }

    #[test]
    fn roads_are_named_by_where_the_ride_went() {
        let area = demo_area().unwrap();
        let named = |id: u32| area.graph.segment(id).and_then(|s| s.tags.name.clone());
        let id = (0..).find(|&id| named(id).is_some()).unwrap();
        let long = area.graph.segment(id).unwrap().length_m();
        let ride: Vec<Sample> = (0..=20)
            .map(|i| Sample {
                position: area
                    .graph
                    .segment(id)
                    .unwrap()
                    .point_at(long * f64::from(i) / 20.0)
                    .0,
                distance_m: long * f64::from(i) / 20.0,
                // As it was numbered on some older map.
                segment: 9999,
                ..sample(&area, id, 0.0)
            })
            .collect();
        let road = naming::by_roads(roads_ridden(&area, &ride)).unwrap();
        assert!(road.contains(&named(id).unwrap()), "{road}");
    }

    #[test]
    fn a_ride_that_never_moved_is_not_kept() {
        let dir = tempfile::tempdir().unwrap();
        let header = Header {
            started_unix_ms: 1,
            simulated: true,
            demo: true,
            trainer: "sim".into(),
            mass_kg: 85.0,
            feel_pct: 50.0,
            route: None,
            from_home: false,
            ghost: None,
            max_heart_bpm: None,
            ftp_w: None,
        };
        let still = Recorder::start(RideLog::create(dir.path(), &header).unwrap());
        assert_eq!(save_ride(still).unwrap(), None);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);

        let moved = Recorder::start(RideLog::create(dir.path(), &header).unwrap());
        moved.push(sample(&demo_area().unwrap(), 1, 60.0));
        assert_eq!(save_ride(moved).unwrap().unwrap().distance_m, Some(400.0));
    }

    #[test]
    fn skip_wishes_match_the_ui() {
        let wish = |json| serde_json::from_str::<SkipWish>(json).unwrap();
        assert!(matches!(
            wish(r#"{"kind":"junction"}"#),
            SkipWish::To(SkipTo::Junction)
        ));
        assert!(matches!(
            wish(r#"{"kind":"metres","m":1000}"#),
            SkipWish::To(SkipTo::Metres { m: 1000.0 })
        ));
        assert!(matches!(
            wish(r#"{"lon":-1.0,"lat":51.0}"#),
            SkipWish::Click { .. }
        ));
    }

    /// Every payload the UI sends (ui/src/lib/types.ts) must deserialize.
    /// serde's camelCase rename silently diverged from the UI for `UTurn`
    /// ("uTurn" vs "uturn") and broke the U-turn button.
    #[test]
    fn ride_cmd_wire_names_match_the_ui() {
        for json in [
            r#"{"kind":"powerDelta","watts":10}"#,
            r#"{"kind":"preset","index":1}"#,
            r#"{"kind":"stop"}"#,
            r#"{"kind":"coast","held":false}"#,
            r#"{"kind":"sprint"}"#,
            r#"{"kind":"gear","delta":1}"#,
            r#"{"kind":"cadenceDelta","rpm":5}"#,
            r#"{"kind":"modeToggle"}"#,
            r#"{"kind":"timeScaleStep","step":1}"#,
            r#"{"kind":"brake","held":true}"#,
            r#"{"kind":"selectExit","index":0}"#,
            r#"{"kind":"uturn"}"#,
            r#"{"kind":"pauseToggle"}"#,
            r#"{"kind":"camera"}"#,
            r#"{"kind":"goHome"}"#,
            r#"{"kind":"coolDown","on":true}"#,
            r#"{"kind":"holdPower","watts":180}"#,
            r#"{"kind":"holdPower","watts":null}"#,
            r#"{"kind":"fault","name":"x"}"#,
            r#"{"kind":"override","pct":null}"#,
        ] {
            assert!(
                serde_json::from_str::<RideCmd>(json).is_ok(),
                "bad wire name: {json}"
            );
        }
    }
}
