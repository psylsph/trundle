//! `ride-desktop` — the Tauri shell (build plan §4.4, §5).
//!
//! The only crate that knows Tauri exists (§2): everything here translates
//! between the window and the pure crates. One task steps the engine at
//! 20 Hz; the UI subscribes with a `tauri::ipc::Channel` and sends keys as
//! [`RideCmd`] messages.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::State;
use tauri::ipc::Channel;
use tokio::sync::{Mutex as AsyncMutex, mpsc};

use ride_core::area::AreaPack;
use ride_core::engine::{DebugInfo, Engine, RideAction, RideConfig, Snapshot, Start};
use ride_core::graph::Dir;
use ride_data::coords::{bng_to_wgs84, wgs84_to_bng};
use ride_trainer::ftms::{
    BikeData, ControlCommand, SimParams, decode_bike_data, decode_control_response,
};
use ride_trainer::sim::{Fault, SimBike, SimulationMode};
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

/// One frame pushed to the UI at 20 Hz.
#[derive(Clone, Serialize)]
pub struct Frame {
    pub snap: Snapshot,
    /// Rider position in WGS84 [lon, lat] for the map; BNG stays internal.
    pub position_wgs84: [f64; 2],
    pub debug: DebugInfo,
    pub tel: ride_trainer::sim::Telemetry,
    pub simulated: bool,
    pub time_scale: f64,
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
    /// `U`.
    UTurn,
    /// `P`: pause or resume.
    PauseToggle,
    /// `C`.
    Camera,
    /// `H`.
    GoHome,
    /// Debug panel fault buttons (§5).
    Fault { name: String },
    /// Debug panel gradient override (§4.4); `None` clears it.
    Override { pct: Option<f64> },
}

struct Session {
    engine: Engine,
    sim: SimBike,
    channel: Option<Channel<Frame>>,
    action_tx: mpsc::Sender<RideAction>,
    /// Desired direct power while the sim is in DirectPower mode (§5).
    direct_w: f64,
    time_scale_idx: usize,
    coasting: bool,
    sprint_until_s: f64,
}

/// Shared shell state; cheap to clone (all `Arc`s), so the ride loop and the
/// commands share one instance. Nothing awaits inside a lock.
#[derive(Clone)]
pub struct AppState {
    /// Async: commands and the loop both await this lock; nothing awaits
    /// inside a std-mutex critical section.
    session: Arc<AsyncMutex<Option<Session>>>,
    action_rx: Arc<Mutex<Option<mpsc::Receiver<RideAction>>>>,
    messages: Arc<Mutex<VecDeque<MsgLog>>>,
    info: Arc<Mutex<Option<TrainerInfo>>>,
    /// The area the running session navigates, so the map and the engine
    /// can never disagree.
    area: Arc<Mutex<Option<AreaPack>>>,
}

impl AppState {
    fn new() -> Self {
        Self {
            session: Arc::new(AsyncMutex::new(None)),
            action_rx: Arc::new(Mutex::new(None)),
            messages: Arc::new(Mutex::new(VecDeque::new())),
            info: Arc::new(Mutex::new(None)),
            area: Arc::new(Mutex::new(None)),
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

/// The village fixture ships with the repo; `LOCAL_RIDE_AREA` overrides it
/// until home-area handling lands (§11 task 7).
fn load_area() -> Result<AreaPack, String> {
    let path: PathBuf = match std::env::var_os("LOCAL_RIDE_AREA") {
        Some(p) => PathBuf::from(p),
        None => Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/village/pack.bin"),
    };
    let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    bincode::deserialize(&bytes).map_err(|e| e.to_string())
}

fn describe_command(bytes: &[u8]) -> String {
    match ControlCommand::decode(bytes) {
        Ok(ControlCommand::RequestControl) => "RequestControl".into(),
        Ok(ControlCommand::Reset) => "Reset".into(),
        Ok(ControlCommand::Start) => "Start".into(),
        Ok(ControlCommand::Pause) => "Pause".into(),
        Ok(ControlCommand::Stop) => "Stop".into(),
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
async fn run_loop(state: AppState, mut action_rx: mpsc::Receiver<RideAction>) {
    let mut ticker = tokio::time::interval(TICK);
    loop {
        ticker.tick().await;
        {
            let mut guard = state.session.lock().await;
            let Some(s) = guard.as_mut() else {
                continue;
            };
            while let Ok(a) = action_rx.try_recv() {
                s.engine.press(a);
            }
            let dt = 0.05 * TIME_SCALES[s.time_scale_idx];

            // Sprint expiry (S key: 5 s at 700 W — §5).
            if s.sprint_until_s > 0.0 && s.sim.elapsed_s() >= s.sprint_until_s {
                s.sprint_until_s = 0.0;
                s.direct_w = PRESETS_W[2];
                s.sim.set_direct_power(s.direct_w);
            }

            // Gradient out as FTMS bytes: the sim speaks the radio's codec,
            // so test mode exercises the real message path (§5).
            let sent = s.engine.debug().sent_grade_pct;
            let params = SimParams {
                grade_pct: sent,
                ..SimParams::default()
            };
            if let Ok(bytes) = ControlCommand::SetSimulation(params).encode() {
                state.log(s.sim.elapsed_s(), true, &bytes, describe_command(&bytes));
                match s.sim.control_response(&bytes) {
                    Ok(Some(resp)) => {
                        state.log(s.sim.elapsed_s(), false, &resp, describe_response(&resp));
                    }
                    Ok(None) => {}
                    Err(e) => {
                        state.log(s.sim.elapsed_s(), false, &[], format!("control error: {e}"))
                    }
                }
            }
            for resp in s.sim.poll_responses() {
                state.log(s.sim.elapsed_s(), false, &resp, describe_response(&resp));
            }
            if let Some(frame_bytes) = s.sim.tick(dt) {
                let decoded = match decode_bike_data(&frame_bytes) {
                    Ok(b) => describe_bike(&b),
                    Err(e) => format!("malformed: {e}"),
                };
                state.log(s.sim.elapsed_s(), false, &frame_bytes, decoded);
            }

            let mut tel = s.sim.latest();
            tel.connected = s.sim.connected();
            let snap = s.engine.step(dt, tel.power_w, RideAction::Camera);
            let position_wgs84 = bng_to_wgs84(snap.position[0], snap.position[1])
                .map(|(lon, lat)| [lon, lat])
                .unwrap_or([0.0, 0.0]);
            let frame = Frame {
                snap,
                position_wgs84,
                debug: s.engine.debug(),
                tel,
                simulated: true,
                time_scale: TIME_SCALES[s.time_scale_idx],
            };
            // `Channel::send` only queues onto the webview bridge.
            if let Some(ch) = &s.channel {
                let _ = ch.send(frame);
            }
        }
    }
}

/// Connect the simulated bike and start the ride loop. `seed` fixes the noise
/// stream so two runs are byte-identical (§5).
#[tauri::command]
async fn connect(
    seed: u64,
    channel: Channel<Frame>,
    state: State<'_, AppState>,
) -> Result<TrainerInfo, String> {
    let area = load_area()?;
    let mut sim = SimBike::new(seed);
    let info = sim.connect().await.map_err(|e| e.to_string())?;
    let engine_area = area.clone();
    let engine = Engine::new(
        RideConfig::default(),
        area,
        Start {
            segment: 0,
            dir: Dir::Forward,
            at_m: 5.0,
        },
    );
    sim.set_direct_power(180.0);
    let (action_tx, action_rx) = mpsc::channel::<RideAction>(64);
    let session = Session {
        engine,
        sim,
        channel: Some(channel),
        action_tx,
        direct_w: 180.0,
        time_scale_idx: 0,
        coasting: false,
        sprint_until_s: 0.0,
    };
    *state.session.lock().await = Some(session);
    *state.action_rx.lock().unwrap() = Some(action_rx);
    *state.info.lock().unwrap() = Some(info.clone());
    *state.area.lock().unwrap() = Some(engine_area);
    let st = state.inner().clone();
    let rx = state.action_rx.lock().unwrap().take().expect("just set");
    tauri::async_runtime::spawn(run_loop(st, rx));
    Ok(info)
}

/// Debug panel fault buttons and gradient override (§4.4, §5).
#[tauri::command]
async fn ride_command(cmd: RideCmd, state: State<'_, AppState>) -> Result<(), String> {
    let mut guard = state.session.lock().await;
    let Some(s) = guard.as_mut() else {
        return Err("not connected".into());
    };
    match cmd {
        RideCmd::PowerDelta { watts } => {
            s.direct_w = (s.direct_w + watts).clamp(0.0, 1000.0);
            s.sim.set_direct_power(s.direct_w);
        }
        RideCmd::Preset { index } => {
            s.direct_w = PRESETS_W.get(index as usize).copied().unwrap_or(180.0);
            s.sim.set_direct_power(s.direct_w);
        }
        RideCmd::Stop => {
            s.direct_w = 0.0;
            s.sim.set_direct_power(0.0);
        }
        RideCmd::Coast { held } => {
            if held && !s.coasting {
                s.coasting = true;
                s.sim.set_direct_power(0.0);
            } else if !held && s.coasting {
                s.coasting = false;
                s.sim.set_direct_power(s.direct_w);
            }
        }
        RideCmd::Sprint => {
            s.sprint_until_s = s.sim.elapsed_s() + SPRINT_S;
            s.sim.set_direct_power(SPRINT_W);
        }
        RideCmd::Gear { delta } => s.sim.shift_gear(delta),
        RideCmd::CadenceDelta { rpm } => {
            let target = (s.sim.cadence_rpm() + f64::from(rpm)).clamp(40.0, 130.0);
            s.sim.set_cadence(target);
        }
        RideCmd::ModeToggle => {
            let mode = match s.sim.mode() {
                SimulationMode::DirectPower => SimulationMode::RiderModel,
                SimulationMode::RiderModel => SimulationMode::DirectPower,
            };
            s.sim.set_mode(mode);
        }
        RideCmd::TimeScaleStep { step } => {
            let idx = (s.time_scale_idx as i64 + i64::from(step)).clamp(0, 4) as usize;
            s.time_scale_idx = idx;
        }
        RideCmd::Brake { held } => {
            let _ = s.action_tx.try_send(RideAction::Brake(held));
        }
        RideCmd::SelectExit { index } => {
            let _ = s.action_tx.try_send(RideAction::SelectExit(index as i32));
        }
        RideCmd::UTurn => {
            let _ = s.action_tx.try_send(RideAction::UTurn);
        }
        RideCmd::PauseToggle => {
            let action = if s.engine.debug().paused {
                RideAction::Resume
            } else {
                RideAction::Pause
            };
            let _ = s.action_tx.try_send(action);
        }
        RideCmd::Camera => {
            let _ = s.action_tx.try_send(RideAction::Camera);
        }
        RideCmd::GoHome => {
            let _ = s.action_tx.try_send(RideAction::GoHome);
        }
        RideCmd::Fault { name } => {
            let fault = Fault::from_name(&name).ok_or_else(|| format!("unknown fault {name}"))?;
            s.sim.apply_fault(fault);
        }
        RideCmd::Override { pct } => s.engine.set_gradient_override(pct),
    };
    Ok(())
}

/// Clean disconnect (§3 Spike A pass criterion).
#[tauri::command]
async fn disconnect(state: State<'_, AppState>) -> Result<(), String> {
    let mut guard = state.session.lock().await;
    if let Some(s) = guard.as_mut() {
        s.sim.disconnect().await.map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// The graph as WGS84 GeoJSON for the map (BNG stays internal, §1).
#[tauri::command]
fn graph_geojson(state: State<'_, AppState>) -> Result<serde_json::Value, String> {
    let area = state
        .area
        .lock()
        .unwrap()
        .clone()
        .unwrap_or_else(|| load_area().expect("village fixture present"));
    let graph = &area.graph;
    let mut lines = Vec::new();
    for id in 0..graph.segment_count() as u32 {
        let Some(seg) = graph.segment(id) else {
            continue;
        };
        let coords: Vec<[f64; 2]> = seg
            .points
            .iter()
            .map(|p| {
                let (lon, lat) = bng_to_wgs84(p[0], p[1]).unwrap_or((0.0, 0.0));
                [lon, lat]
            })
            .collect();
        lines.push(serde_json::json!({
            "type": "Feature",
            "properties": {
                "id": id,
                "name": seg.tags.name.clone().unwrap_or_else(|| "unnamed".into()),
            },
            "geometry": { "type": "LineString", "coordinates": coords },
        }));
    }
    Ok(serde_json::json!({
        "type": "FeatureCollection",
        "features": lines,
    }))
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
    s.action_tx
        .try_send(RideAction::Teleport { segment, at_m })
        .map_err(|e| e.to_string())
}

/// Debug panel: the message ring, newest last (§4.4).
#[tauri::command]
fn messages(state: State<'_, AppState>) -> Vec<MsgLog> {
    state.messages.lock().unwrap().iter().cloned().collect()
}

pub fn run() {
    tauri::Builder::default()
        .manage(AppState::new())
        .invoke_handler(tauri::generate_handler![
            connect,
            disconnect,
            ride_command,
            graph_geojson,
            teleport_at,
            messages
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
