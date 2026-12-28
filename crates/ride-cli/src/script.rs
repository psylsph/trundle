//! Scripted rides (implementation-plan §11 Task 4, build plan §5).
//!
//! A script is TOML: an area pack, a seed, a start, a list of steps keyed by
//! time / distance / junction, and an `expect` block. The runner drives the
//! [`Engine`] and the [`SimBike`] identically to how the Tauri layer will, so
//! a green script means the whole loop works headless. Same seed ⇒ identical
//! traces (§10).

use std::fmt::Write as _;

use serde::Deserialize;

use ride_core::area::AreaPack;
use ride_core::engine::{Engine, RideAction, RideConfig, Snapshot, Start};
use ride_core::graph::Dir;
use ride_core::nav::Exit;
use ride_trainer::Trainer;
use ride_trainer::ftms::{ControlCommand, SimParams};
use ride_trainer::sim::{Fault, SimBike};

#[derive(Debug, Deserialize)]
pub struct Script {
    /// Seed for the simulator's noise (§5: fixed seed ⇒ identical traces).
    pub seed: u64,
    /// Path to an [`AreaPack`] bincode file.
    pub area: String,
    /// Fixed engine step, seconds.
    #[serde(default = "default_dt")]
    pub dt_s: f64,
    /// Power before the first `power` step.
    #[serde(default = "default_power")]
    pub default_power_w: f64,
    #[serde(default)]
    pub start: StartSpec,
    #[serde(default)]
    pub steps: Vec<Step>,
    #[serde(default)]
    pub expect: Option<Expect>,
    /// Wall-clock simulation length cap, seconds.
    #[serde(default = "default_max_s")]
    pub max_s: f64,
}

fn default_dt() -> f64 {
    0.05
}
fn default_power() -> f64 {
    180.0
}
fn default_max_s() -> f64 {
    1800.0
}
fn default_home() -> bool {
    true
}

/// A missing `[start]` table still means "start at home".
impl Default for StartSpec {
    fn default() -> Self {
        StartSpec {
            home: true,
            segment: None,
            at_m: None,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct StartSpec {
    /// Start at the area's home anchor (default).
    #[serde(default = "default_home")]
    pub home: bool,
    /// Otherwise: segment id and metres along it.
    #[serde(default)]
    pub segment: Option<u32>,
    #[serde(default)]
    pub at_m: Option<f64>,
}

#[derive(Debug, Deserialize)]
pub struct Step {
    /// `"12s"`, `"2km"`, `"500m"` or `"junction:2"`.
    pub at: String,
    /// Set the simulator's direct power, watts.
    #[serde(default)]
    pub power: Option<f64>,
    /// `"left"` or `"right"` at the named junction.
    #[serde(default)]
    pub turn: Option<String>,
    /// A [`Fault`] name (§5), e.g. `"disconnect"`.
    #[serde(default)]
    pub fault: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct Expect {
    #[serde(default)]
    pub distance_m: Option<Range>,
}

#[derive(Debug, Deserialize)]
pub struct Range {
    #[serde(default)]
    pub min: Option<f64>,
    #[serde(default)]
    pub max: Option<f64>,
}

enum At {
    Time(f64),
    Distance(f64),
    Junction(u32),
}

fn parse_at(s: &str) -> Result<At, String> {
    if let Some(node) = s.strip_prefix("junction:") {
        return node
            .trim()
            .parse::<u32>()
            .map(At::Junction)
            .map_err(|_| format!("bad junction id in \"{s}\""));
    }
    for (unit, scale) in [("km", 1000.0), ("m", 1.0)] {
        if let Some(num) = s.strip_suffix(unit) {
            let value: f64 = num
                .trim()
                .parse()
                .map_err(|_| format!("bad number in \"{s}\""))?;
            return Ok(At::Distance(value * scale));
        }
    }
    if let Some(num) = s.strip_suffix('s') {
        let value: f64 = num
            .trim()
            .parse()
            .map_err(|_| format!("bad number in \"{s}\""))?;
        return Ok(At::Time(value));
    }
    Err(format!("unknown unit in \"{s}\""))
}

/// One row of the `--json` trace, once per simulated second.
#[derive(Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TracePoint {
    pub t_s: f64,
    pub distance_m: f64,
    pub speed_kmh: f64,
    pub power_w: f64,
    pub junction: Option<u32>,
    pub chosen: Option<usize>,
}

#[derive(Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Summary {
    pub seed: u64,
    pub elapsed_s: f64,
    pub distance_m: f64,
    pub steps_fired: Vec<String>,
    pub trace: Vec<TracePoint>,
}

/// Run one script to completion; `Err` on a bad script or a failed `expect`.
///
/// `base` is the directory of the script file: relative `area` paths resolve
/// against it, so scripts and fixtures move together.
pub async fn run(script: &Script, base: &std::path::Path) -> Result<Summary, String> {
    let area_path = base.join(&script.area);
    let area = AreaPack::load(&area_path)
        .map_err(|e| format!("load area {}: {e}", area_path.display()))?;
    let start = match (script.start.home, script.start.segment) {
        (true, _) => {
            let home = area
                .home
                .as_ref()
                .ok_or("script starts at home but the area has no home")?;
            Start {
                segment: home.segment,
                dir: Dir::Forward,
                at_m: home.at_m,
            }
        }
        (false, Some(segment)) => Start {
            segment,
            dir: Dir::Forward,
            at_m: script.start.at_m.unwrap_or(0.0),
        },
        (false, None) => return Err("start needs home = true or a segment".to_string()),
    };

    let mut engine = Engine::new(RideConfig::default(), area, start);
    let mut sim = SimBike::new(script.seed);
    sim.set_direct_power(script.default_power_w);
    sim.connect().await.map_err(|e| e.to_string())?;
    sim.control_response(&ControlCommand::RequestControl.encode().unwrap())
        .map_err(|e| e.to_string())?;
    sim.control_response(&ControlCommand::Start.encode().unwrap())
        .map_err(|e| e.to_string())?;

    let dt = script.dt_s;
    let mut fired = vec![false; script.steps.len()];
    let mut steps_fired: Vec<String> = Vec::new();
    let mut trace: Vec<TracePoint> = Vec::new();
    let mut last: Option<Snapshot> = None;
    let mut last_junction: Option<u32> = None;
    let mut t = 0.0;
    let trace_every = (1.0 / dt).round() as usize;

    while t < script.max_s {
        // Camera is the engine's only no-op action; it stands in for "no
        // input this tick".
        let mut action = RideAction::Camera;
        if let Some(snap) = &last {
            let cur_junction = snap.junction.as_ref().map(|j| j.node);
            // Junction steps fire once per approach: only on the tick the
            // view switches to a new node, so two steps keyed to the same
            // junction hit two different visits, not the same one twice.
            let entering = cur_junction.is_some() && cur_junction != last_junction;
            for (i, step) in script.steps.iter().enumerate() {
                if fired[i] {
                    continue;
                }
                let hit = match parse_at(&step.at).map_err(|e| format!("step {i}: {e}"))? {
                    At::Time(s) => t >= s,
                    At::Distance(m) => snap.distance >= m,
                    At::Junction(node) => entering && cur_junction == Some(node),
                };
                if !hit {
                    continue;
                }
                fired[i] = true;
                steps_fired.push(format!("{}s: {}", t, step.at));
                if let Some(w) = step.power {
                    sim.set_direct_power(w);
                }
                if let Some(f) = &step.fault {
                    let fault =
                        Fault::from_name(f).ok_or(format!("step {i}: unknown fault {f}"))?;
                    sim.apply_fault(fault);
                }
                if let Some(turn) = &step.turn {
                    let exits = snap
                        .junction
                        .as_ref()
                        .ok_or(format!("step {i}: turn at {} but no junction", step.at))?
                        .exits
                        .clone();
                    let idx = pick_turn(&exits, turn)?;
                    action = RideAction::SelectExit(idx as i32);
                }
            }
            last_junction = cur_junction;
        }

        let power = sim.latest().power_w;
        let snap = engine.step(dt, power, action);
        // The engine's feel pipeline decides the gradient; push it to the sim
        // exactly as the Tauri layer will push it to the radio.
        let cmd = ControlCommand::SetSimulation(SimParams {
            wind_mps: 0.0,
            grade_pct: snap.trainer.resistance_pct,
            crr: 0.005,
            cw_kg_per_m: 0.39,
        })
        .encode()
        .map_err(|e| e.to_string())?;
        sim.control_response(&cmd).map_err(|e| e.to_string())?;
        sim.tick(dt);
        let _ = sim.poll_responses();

        let tick = (t / dt).round() as usize;
        if tick.is_multiple_of(trace_every) {
            trace.push(TracePoint {
                t_s: t,
                distance_m: snap.distance,
                speed_kmh: snap.speed * 3.6,
                power_w: snap.power,
                junction: snap.junction.as_ref().map(|j| j.node),
                chosen: snap.junction.as_ref().and_then(|j| j.chosen),
            });
        }
        last = Some(snap);
        t += dt;
    }

    let final_snap = last.ok_or("ran zero steps")?;
    if let Some(expect) = &script.expect
        && let Some(range) = &expect.distance_m
    {
        if let Some(min) = range.min
            && final_snap.distance < min
        {
            return Err(format!(
                "expect: distance {} m below min {min} m",
                final_snap.distance
            ));
        }
        if let Some(max) = range.max
            && final_snap.distance > max
        {
            return Err(format!(
                "expect: distance {} m above max {max} m",
                final_snap.distance
            ));
        }
    }

    Ok(Summary {
        seed: script.seed,
        elapsed_s: t,
        distance_m: final_snap.distance,
        steps_fired,
        trace,
    })
}

/// Left / right from the ranked exits: CCW-positive deviation means left is
/// the largest deviation, right the smallest. U-turns are never a turn.
fn pick_turn(exits: &[Exit], turn: &str) -> Result<usize, String> {
    let mut best: Option<(f64, usize)> = None;
    for (i, e) in exits.iter().enumerate() {
        if e.uturn {
            continue;
        }
        let take = match turn.trim().to_ascii_lowercase().as_str() {
            "left" => best.is_none_or(|(b, _)| e.dev_deg > b),
            "right" => best.is_none_or(|(b, _)| e.dev_deg < b),
            other => return Err(format!("unknown turn \"{other}\"")),
        };
        if take {
            best = Some((e.dev_deg, i));
        }
    }
    best.map(|(_, i)| i)
        .ok_or_else(|| format!("no non-U-turn exit for turn \"{turn}\""))
}

/// Human-readable one-liner for the non-JSON path.
pub fn summary_line(s: &Summary) -> String {
    let mut out = format!(
        "seed {} — {:.1} s, {:.0} m, {} steps fired",
        s.seed,
        s.elapsed_s,
        s.distance_m,
        s.steps_fired.len()
    );
    for step in &s.steps_fired {
        let _ = write!(out, "\n  {step}");
    }
    out
}
