//! `engine` — the 20 Hz fixed step (§4.1). Pure: state in, state out, no IO,
//! no clock, no Tauri. The Tauri layer and the CLI drive it the same way;
//! time scaling (`,`.` keys, §4.2) happens at the caller, which hands the
//! engine a scaled `dt`.
//!
//! The engine owns the ride state machine: position along the graph, speed
//! from [`crate::physics`], junction approach and exit selection from
//! [`crate::nav`], and the gradient-feel pipeline from [`crate::config`].

use serde::{Deserialize, Serialize};

use crate::area::AreaPack;
use crate::config::FeelSettings;
use crate::gpx::{Matched, Route, RouteStatus};
use crate::graph::{Dir, NodeId, SegmentId};
use crate::home;
use crate::nav::{self, Exit, LOCK_M, LOOKAHEAD_M};
use crate::pace;
use crate::physics;
use crate::surface::Surface;

/// `gradient_ahead` looks this far ahead, metres (§4.1 Snapshot).
pub const GRADIENT_AHEAD_M: f64 = 20.0;

/// One way out of a junction, as the UI sees it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct JunctionView {
    pub node: NodeId,
    /// Ranked exits (build plan §8: U-turn last, same name, then straightest).
    pub exits: Vec<Exit>,
    /// Index into `exits` of the rider's choice, or `None` for the default.
    pub chosen: Option<usize>,
    /// True once inside `LOCK_M` of the node: `←`/`→` are ignored.
    pub locked: bool,
    pub distance_m: f64,
    /// Entering a roundabout: `exits` are its exits in the order passed.
    pub roundabout: bool,
    /// Index taken if the rider does nothing.
    pub default_exit: usize,
    /// No way on: the only option is to turn round.
    pub dead_end: bool,
}

/// Trainer state as the UI shows it. `ride-trainer`'s `Trainer` implementations
/// map onto this; the engine only carries the last value it asked for.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TrainerStatus {
    pub connected: bool,
    pub simulated: bool,
    /// Last gradient (%) sent to the trainer.
    pub resistance_pct: f64,
}

impl Default for TrainerStatus {
    fn default() -> Self {
        Self {
            connected: true,
            simulated: true,
            resistance_pct: 0.0,
        }
    }
}

/// What the rider (or a test script) asks the engine to do.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub enum RideAction {
    /// `←`/`→` at a junction: index into the ranked exits.
    SelectExit(i32),
    UTurn,
    GoHome,
    /// Start winding down after a route, or go back to the hills.
    CoolDown(bool),
    Pause,
    Resume,
    Brake(bool),
    /// Camera cycle; a UI concern, the engine keeps no camera state.
    Camera,
    /// Debug only (§4.1).
    Teleport {
        segment: SegmentId,
        at_m: f64,
    },
}

/// Engine settings that are not rider physics or feel (§4.1).
#[derive(Clone, Debug)]
pub struct RideConfig {
    pub rider: crate::config::RiderParams,
    pub feel: FeelSettings,
    /// Trainer gradient range to clamp to, (%). Defaults to the KICKR CORE's
    /// assumed range; override from Supported Inclination Range (§4) when the
    /// machine exposes it.
    pub trainer_range_pct: (f64, f64),
}

impl Default for RideConfig {
    fn default() -> Self {
        Self {
            rider: crate::config::RiderParams::default(),
            feel: FeelSettings::default(),
            trainer_range_pct: (-10.0, 10.0),
        }
    }
}

/// Where to skip to along the route.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SkipTo {
    /// Just past the next junction.
    Junction,
    Metres {
        m: f64,
    },
    /// The part of the route nearest to here, BNG metres.
    Near {
        position: [f64; 2],
    },
}

/// Skipping stops short of the end by this much, so there is an end to ride.
const LAST_M: f64 = 30.0;
/// A place further than this from the route ahead is not on it.
const PICK_M: f64 = 150.0;

/// Where the ride starts.
#[derive(Clone, Copy, Debug)]
pub struct Start {
    pub segment: SegmentId,
    pub dir: Dir,
    pub at_m: f64,
}

/// Somewhere on the road ahead.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlaceAhead {
    pub position: [f64; 2],
    /// Radians, CCW from east, along travel direction.
    pub heading: f64,
    /// Signed along travel direction, %.
    pub grade_pct: f64,
    pub surface: Surface,
}

/// One of the roads that path is along.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct WayAhead {
    /// How many steps along the path it begins.
    pub from: usize,
    pub id: SegmentId,
    #[serde(rename = "cls")]
    pub class: Option<String>,
    pub one_way: bool,
}

/// One frame for the UI (§4.1).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Snapshot {
    pub position: [f64; 2],
    /// Radians, CCW from east, along travel direction.
    pub heading: f64,
    pub speed: f64,
    /// W delivered this step.
    pub power: f64,
    pub cadence: f64,
    /// True gradient over the next ~20 m (§4.1).
    pub gradient_ahead: f64,
    pub distance: f64,
    /// What the road is made of here.
    pub surface: Surface,
    /// The share of the wind other riders are keeping off, 0 to 1.
    pub shelter: f64,
    pub junction: Option<JunctionView>,
    pub trainer: TrainerStatus,
    /// Only on a GPX ride.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub route: Option<RouteStatus>,
    /// Only while being taken home.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub home: Option<RouteStatus>,
    /// Seconds of the cool-down left; 0 once it is over.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cooldown_left_s: Option<f64>,
}

/// How long a cool-down lasts, and how long the hills take to fade out of it.
const COOLDOWN_S: f64 = 300.0;
const EASE_S: f64 = 60.0;

/// The gradient-feel pipeline (§4): rate limit, clamp to the machine's range,
/// and send only when enough time has passed and the change is big enough.
#[derive(Clone, Debug, Default)]
pub struct FeelPipeline {
    current: f64,
    last_sent: f64,
    since_send: f64,
}

impl FeelPipeline {
    pub fn new() -> Self {
        Self::default()
    }

    /// Advance one step toward `target_pct`. Returns the value to send when
    /// the send rules allow, else `None`.
    pub fn step(
        &mut self,
        target_pct: f64,
        dt: f64,
        s: &FeelSettings,
        range: (f64, f64),
    ) -> Option<f64> {
        let dt = dt.max(0.0);
        let max_delta = s.rate_pp_per_s * dt;
        self.current += (target_pct - self.current).clamp(-max_delta, max_delta);
        self.current = self.current.clamp(range.0, range.1);
        self.since_send += dt;
        let interval = if s.send_hz > 0.0 {
            1.0 / s.send_hz
        } else {
            0.0
        };
        if self.since_send >= interval && (self.current - self.last_sent).abs() > s.epsilon_pct {
            self.since_send = 0.0;
            self.last_sent = self.current;
            Some(self.current)
        } else {
            None
        }
    }

    pub fn current(&self) -> f64 {
        self.current
    }
}

/// The ride state machine.
#[derive(Clone, Debug)]
pub struct Engine {
    cfg: RideConfig,
    area: AreaPack,
    seg: SegmentId,
    dir: Dir,
    /// Distance along the segment's point order, metres.
    at_m: f64,
    v: f64,
    distance: f64,
    power: f64,
    cadence: f64,
    paused: bool,
    braking: bool,
    /// Braking by itself, for a bend or loose ground.
    slowing: bool,
    /// The share of the wind that others keep off.
    shelter: f64,
    chosen: Option<usize>,
    /// Road to leave the current roundabout by, fixed on entry.
    ring_exit: Option<(SegmentId, Dir)>,
    /// The second turn of a staggered crossroads, taken at the next junction.
    then: Option<(SegmentId, Dir)>,
    route: Option<Route>,
    /// The way home while being taken there; it comes before `route`.
    home: Option<(Matched, Route)>,
    /// Goes up each time the way home changes.
    home_version: u32,
    /// Whether it keeps to quiet roads.
    quiet_home: bool,
    /// Where home is on a map that does not say: where the ride began.
    began: (SegmentId, f64),
    /// Seconds into the cool-down.
    cooling: Option<f64>,
    /// The share of the hills that reaches the trainer: none while it holds a
    /// power instead.
    hills: f64,
    feel: FeelPipeline,
    trainer: TrainerStatus,
    /// Exponential moving average of elevation, seconds-scale; the debug
    /// panel's "smoothed elevation" (§4.4) and a future feel input.
    elev_ema_m: f64,
    /// Debug override (§4.4): fixes the gradient regardless of terrain.
    override_grade_pct: Option<f64>,
}

/// Read-only engine internals for the debug panel (§4.4). Pulled on demand
/// (F1), not part of the 20 Hz snapshot.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct DebugInfo {
    /// Elevation from the area pack at the current position, metres.
    pub elev_m: f64,
    /// Smoothed (EMA) elevation, metres.
    pub elev_smooth_m: f64,
    /// True gradient from the DTM-cleaned profile, %.
    pub true_grade_pct: f64,
    /// True gradient after the feel scale (§7), %.
    pub scaled_grade_pct: f64,
    /// What the feel pipeline is currently holding, %.
    pub sent_grade_pct: f64,
    pub forces: physics::ForceBreakdown,
    pub segment: SegmentId,
    pub at_m: f64,
    pub paused: bool,
    /// By the rider, or by itself for a bend or loose ground.
    pub braking: bool,
    /// Set from the debug panel's gradient override, if any.
    pub override_grade_pct: Option<f64>,
}

impl Engine {
    /// `start.segment` must exist in `area.graph`.
    pub fn new(cfg: RideConfig, area: AreaPack, start: Start) -> Self {
        assert!(
            area.graph.segment(start.segment).is_some(),
            "start segment {} not in area",
            start.segment
        );
        let elev_ema_m = area.elev_at(start.segment, start.at_m).unwrap_or(0.0);
        Self {
            cfg,
            area,
            seg: start.segment,
            dir: start.dir,
            at_m: start.at_m,
            v: 0.0,
            distance: 0.0,
            power: 0.0,
            cadence: 0.0,
            paused: false,
            braking: false,
            slowing: false,
            shelter: 0.0,
            chosen: None,
            ring_exit: None,
            then: None,
            route: None,
            home: None,
            home_version: 0,
            quiet_home: false,
            began: (start.segment, start.at_m),
            cooling: None,
            hills: 1.0,
            feel: FeelPipeline::new(),
            trainer: TrainerStatus::default(),
            elev_ema_m,
            override_grade_pct: None,
        }
    }

    /// Where the rider is, in a form a later ride can start from.
    pub fn place(&self) -> Start {
        Start {
            segment: self.seg,
            dir: self.dir,
            at_m: self.at_m,
        }
    }

    /// Position (BNG metres) and heading (radians).
    pub fn pose(&self) -> ([f64; 2], f64) {
        let snap = self.snapshot(None);
        (snap.position, snap.heading)
    }

    pub fn route_status(&self) -> Option<RouteStatus> {
        let route = self.route.as_ref()?;
        Some(route.status(&self.area.graph, self.at_m))
    }

    /// Move the rider ahead along the route, or back onto it: the metres of
    /// route before and after. The distance ridden stays as it was.
    pub fn skip(&mut self, to: SkipTo) -> Option<(f64, f64)> {
        let graph = &self.area.graph;
        let route = self.route.as_ref()?;
        let now = route.status(graph, self.at_m);
        let total = now.gone_m + now.remaining_m;
        let ring = |leg: (SegmentId, Dir)| graph.segment(leg.0).is_some_and(|s| s.tags.roundabout);
        let mut to_m = match to {
            SkipTo::Metres { m } => now.gone_m + m,
            SkipTo::Junction => route
                .ends_from(now.gone_m)
                .find(|&((segment, dir), end)| {
                    end > now.gone_m + 1.0
                        && (nav::is_decision(&nav::exits(graph, segment, dir, 0.0))
                            || nav::roundabout_exits(graph, segment, dir).is_some())
                })
                .map_or(total, |(_, end)| end + 5.0),
            SkipTo::Near { position: [x, y] } => {
                // In steps of 10 m; where the route passes twice, the first.
                let steps = (now.gone_m / 10.0).ceil() as u32..=(total / 10.0) as u32;
                let (off, m) = steps
                    .map(|i| {
                        let m = f64::from(i) * 10.0;
                        let ((segment, _), at_m) = route.place(graph, m);
                        let p = graph.segment(segment).map(|s| s.point_at(at_m).0);
                        let off = p.map_or(f64::INFINITY, |p| (p[0] - x).hypot(p[1] - y));
                        ((off / 10.0).floor(), m)
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0))?;
                if off * 10.0 > PICK_M {
                    return None;
                }
                m
            }
        };
        // Which way off a roundabout is settled on entering it: go past.
        for (leg, end) in route.ends_from(to_m) {
            if !ring(leg) {
                break;
            }
            to_m = end + 5.0;
        }
        let to_m = to_m.min(total - LAST_M);
        // Off the route, going back to where it was left is worth something.
        if now.done || (now.on_route && to_m <= now.gone_m) {
            return None;
        }
        let ((segment, dir), at_m) = route.place(graph, to_m);
        self.seg = segment;
        self.dir = dir;
        self.at_m = at_m;
        self.chosen = None;
        self.ring_exit = None;
        self.then = None;
        self.elev_ema_m = self.area.elev_at(segment, at_m).unwrap_or(self.elev_ema_m);
        if let Some(route) = &mut self.route {
            route.jump(to_m);
        }
        if self.home.is_some() {
            self.set_home(None);
        }
        Some((now.gone_m, to_m))
    }

    /// Carry on counting distance from an earlier, interrupted ride.
    pub fn carry_on_from(&mut self, distance_m: f64) {
        self.distance = distance_m;
    }

    /// Apply an action outside `step` (the shell drains a key queue each
    /// tick and may hold several actions at once).
    pub fn press(&mut self, action: RideAction) {
        self.apply(action);
    }

    /// Nearest point on the graph to `pos` (BNG metres), for map-click
    /// teleport (§4.4).
    pub fn nearest(&self, pos: [f64; 2]) -> Option<(SegmentId, f64)> {
        self.area.graph.nearest(pos).map(|(seg, at, _)| (seg, at))
    }

    /// The Gradient Feel slider, percent; the trainer eases over to it.
    pub fn set_feel(&mut self, slider_pct: f64) {
        self.cfg.feel.slider_pct = slider_pct;
    }

    /// Debug panel gradient override (§4.4); `None` clears it.
    pub fn set_gradient_override(&mut self, pct: Option<f64>) {
        self.override_grade_pct = pct;
    }

    /// Debug-panel view of engine internals (§4.4).
    pub fn debug(&self) -> DebugInfo {
        let grade_pct = self.area.grade_pct_along(self.seg, self.dir, self.at_m);
        let brake_n = if self.braking {
            self.cfg.rider.brake_force_n
        } else {
            0.0
        };
        DebugInfo {
            elev_m: self.area.elev_at(self.seg, self.at_m).unwrap_or(0.0),
            elev_smooth_m: self.elev_ema_m,
            true_grade_pct: grade_pct,
            scaled_grade_pct: grade_pct * self.cfg.feel.scale(),
            sent_grade_pct: self.trainer.resistance_pct,
            override_grade_pct: self.override_grade_pct,
            forces: physics::forces(
                &self.rider(),
                self.v,
                grade_pct / 100.0,
                self.power,
                brake_n,
            ),
            segment: self.seg,
            at_m: self.at_m,
            paused: self.paused,
            braking: self.braking || self.slowing,
        }
    }

    /// A GPX route: preselects each turn; choosing another exit overrides it
    /// (build plan §8).
    pub fn set_route(&mut self, route: Route) {
        self.route = Some(route);
    }

    /// Carry on over a rebuilt map from `at`, the same place on it. Turns
    /// picked and not yet taken are lost: wait until [`Self::mid_turn`] is
    /// false.
    pub fn change_area(&mut self, area: AreaPack, at: Start, route: Option<Route>) {
        self.area = area;
        self.seg = at.segment;
        self.dir = at.dir;
        self.at_m = at.at_m;
        self.route = route;
        // The old plan is in the old map's roads.
        let going = self.home.as_ref().map(|(_, r)| r.done());
        if going == Some(true) || (going == Some(false) && !self.plan_home(false)) {
            self.set_home(None);
        }
        self.chosen = None;
        self.ring_exit = None;
        self.then = None;
    }

    /// The rider has picked a turn, or is part-way through one.
    pub fn mid_turn(&self) -> bool {
        self.chosen.is_some() || self.ring_exit.is_some() || self.then.is_some()
    }

    /// One fixed step. `dt` is already time-scaled by the caller (§4.2).
    pub fn step(&mut self, dt: f64, power_w: f64, action: RideAction) -> Snapshot {
        self.apply(action);
        let junction = self.junction_view();
        if self.paused {
            self.power = 0.0;
            return self.snapshot(junction);
        }
        self.power = power_w;
        self.integrate(dt, power_w);
        self.turn_back_with_route();
        self.arrive_if_needed();
        self.follow();
        self.replan_home();
        self.cooling = self.cooling.map(|s| s + dt);
        self.update_feel(dt);
        self.update_cadence();
        self.snapshot(junction)
    }

    fn follow(&mut self) {
        let home = self.home.iter_mut().map(|(_, route)| route);
        for route in self.route.iter_mut().chain(home) {
            route.follow(&self.area.graph, (self.seg, self.dir), self.at_m);
        }
    }

    /// What picks the turns: the way home, if asked for, else the GPX route.
    fn guide(&self) -> Option<&Route> {
        self.home.as_ref().map(|(_, r)| r).or(self.route.as_ref())
    }

    fn set_home(&mut self, way: Option<Matched>) {
        self.home = way.map(|m| {
            let route = Route::new(&m, &self.area.graph);
            (m, route)
        });
        self.home_version += 1;
    }

    /// False, and nothing changes, when no road leads there.
    fn plan_home(&mut self, may_turn: bool) -> bool {
        let (segment, at_m) = match &self.area.home {
            Some(h) => (h.segment, h.at_m),
            None => self.began,
        };
        let way = home::way_home(
            &self.area.graph,
            self.place(),
            (segment, at_m),
            may_turn,
            self.quiet_home,
        );
        let found = way.is_some();
        if found {
            self.set_home(way);
        }
        found
    }

    /// The rider went another way: find the way home from there, without
    /// undoing what they chose by turning them straight round.
    fn replan_home(&mut self) {
        let lost = self.home.as_ref().is_some_and(|(_, r)| {
            let s = r.status(&self.area.graph, self.at_m);
            !s.on_route && !s.done
        });
        if lost && !self.plan_home(false) && !self.plan_home(true) {
            self.set_home(None);
        }
    }

    /// Whether to be taken home by quiet roads, though it is further, from the
    /// next time a way is looked for.
    pub fn set_quiet_home(&mut self, quiet: bool) {
        self.quiet_home = quiet;
    }

    /// How much of the hills the trainer gets, 0 to 1. The road is as steep as ever.
    pub fn set_hills(&mut self, share: f64) {
        self.hills = share;
    }

    /// The way home as planned, and a number that changes when it does.
    pub fn way_home(&self) -> (u32, Option<&Matched>) {
        (self.home_version, self.home.as_ref().map(|(m, _)| m))
    }

    fn apply(&mut self, action: RideAction) {
        match action {
            RideAction::Pause => self.paused = true,
            RideAction::Resume => self.paused = false,
            RideAction::Brake(b) => self.braking = b,
            RideAction::Camera => {}
            RideAction::GoHome => {
                // The same key calls it off, or rides on once home.
                if self.home.is_some() {
                    self.set_home(None);
                } else {
                    self.plan_home(true);
                }
            }
            // Asked for twice, it does not start again.
            RideAction::CoolDown(on) => self.cooling = on.then(|| self.cooling.unwrap_or(0.0)),
            RideAction::SelectExit(i) => {
                if let Some(view) = self.junction_view()
                    && !view.locked
                    && i >= 0
                    && (i as usize) < view.exits.len()
                {
                    self.chosen = Some(i as usize);
                    self.then = None;
                }
            }
            RideAction::UTurn => {
                if self.distance_to_node() > LOCK_M {
                    // U-turn in place, mid-road.
                    self.dir = self.dir.flipped();
                    self.chosen = None;
                    self.ring_exit = None;
                    self.then = None;
                } else if let Some(view) = self.junction_view()
                    && let Some(idx) = view.exits.iter().position(|e| e.uturn)
                {
                    self.chosen = Some(idx);
                }
            }
            RideAction::Teleport { segment, at_m } => {
                if let Some(seg) = self.area.graph.segment(segment) {
                    self.seg = segment;
                    self.at_m = at_m.clamp(0.0, seg.length_m());
                    self.chosen = None;
                    self.ring_exit = None;
                    self.then = None;
                }
            }
        }
    }

    fn integrate(&mut self, dt: f64, power_w: f64) {
        let grade_pct = self
            .override_grade_pct
            .unwrap_or_else(|| self.area.grade_pct_along(self.seg, self.dir, self.at_m));
        let brake_n = if self.braking {
            self.cfg.rider.brake_force_n
        } else {
            0.0
        };
        let free = physics::step(
            &self.rider(),
            self.v,
            dt,
            grade_pct / 100.0,
            power_w,
            brake_n,
        );
        let safe = self.safe_speed(0.0, free);
        self.slowing = free > safe;
        self.v = pace::brake(self.v, free, safe, self.surface_of(self.seg), dt);
        let d = self.v * dt;
        match self.dir {
            Dir::Forward => self.at_m += d,
            Dir::Reverse => self.at_m -= d,
        }
        self.distance += d;
        if let Some(elev) = self.area.elev_at(self.seg, self.at_m) {
            // ~2 s time constant: smooths LiDAR strip seams for display.
            let alpha = 1.0 - (-dt / 2.0).exp();
            self.elev_ema_m += (elev - self.elev_ema_m) * alpha;
        }
    }

    /// Crossing nodes: take the chosen exit at a decision, the only way on
    /// elsewhere. At a dead end the default is the U-turn, so dead ends turn
    /// round on their own (build plan §8). Loops so a long step (20× time
    /// scale) can cross several short segments without losing distance.
    fn arrive_if_needed(&mut self) {
        for _ in 0..64 {
            let Some(seg) = self.area.graph.segment(self.seg) else {
                return;
            };
            let len = seg.length_m();
            let on_ring = seg.tags.roundabout;
            let (reached, overshoot) = match self.dir {
                Dir::Forward => (self.at_m >= len, self.at_m - len),
                Dir::Reverse => (self.at_m <= 0.0, -self.at_m),
            };
            if !reached {
                return;
            }
            let ranked = nav::exits(&self.area.graph, self.seg, self.dir, self.at_m);
            if ranked.is_empty() {
                // A one-way road that stops (usually at the edge of the map):
                // turn round rather than strand the rider.
                self.dir = self.dir.flipped();
                self.at_m = self.at_m.clamp(0.0, len);
                self.chosen = None;
                return;
            }
            let (segment, dir) = if on_ring {
                let (next, exit) = self.ring_step(&ranked, self.ring_exit);
                self.ring_exit = exit;
                next
            } else if let Some(ring) = nav::roundabout_exits(&self.area.graph, self.seg, self.dir) {
                let chosen = self.chosen.take();
                let (next, exit) = self.ring_enter((self.seg, self.dir), &ranked, &ring, chosen);
                self.ring_exit = Some(exit);
                next
            } else if nav::is_decision(&ranked) {
                self.turn()
            } else {
                // Pass-through: any pending choice is for a node further on.
                (ranked[0].segment, ranked[0].dir)
            };
            self.seg = segment;
            self.dir = dir;
            let new_len = self
                .area
                .graph
                .segment(segment)
                .map(|s| s.length_m())
                .unwrap_or(0.0);
            self.at_m = match dir {
                Dir::Forward => overshoot,
                Dir::Reverse => new_len - overshoot,
            };
            self.follow();
        }
        let len = self
            .area
            .graph
            .segment(self.seg)
            .map(|s| s.length_m())
            .unwrap_or(0.0);
        self.at_m = self.at_m.clamp(0.0, len);
    }

    /// Leave a junction: by the rider's choice, else the second turn of a
    /// staggered crossroads, else the default.
    fn turn(&mut self) -> (SegmentId, Dir) {
        let choices = nav::choices(&self.area.graph, self.seg, self.dir);
        let then = self.then.take();
        let idx = self
            .chosen
            .take()
            .or_else(|| self.preselected((self.seg, self.dir), &choices, then))
            .unwrap_or(0)
            .min(choices.len() - 1);
        let choice = &choices[idx];
        self.then = choice.then.as_ref().map(|e| (e.segment, e.dir));
        (choice.hop.segment, choice.hop.dir)
    }

    /// Entering a roundabout: the first ring segment, and the exit to take.
    fn ring_enter(
        &self,
        arriving: (SegmentId, Dir),
        ranked: &[Exit],
        ring: &[Exit],
        chosen: Option<usize>,
    ) -> ((SegmentId, Dir), (SegmentId, Dir)) {
        let idx = chosen
            .or_else(|| self.route_ring(arriving, ring))
            .unwrap_or_else(|| nav::roundabout_default(&self.area.graph, arriving.0, ring))
            .min(ring.len() - 1);
        let first = ranked
            .iter()
            .find(|e| {
                !e.uturn
                    && self
                        .area
                        .graph
                        .segment(e.segment)
                        .is_some_and(|s| s.tags.roundabout)
            })
            .unwrap_or(&ranked[0]);
        (
            (first.segment, first.dir),
            (ring[idx].segment, ring[idx].dir),
        )
    }

    /// At a ring node: leave by the fixed exit if it is here, else carry on.
    /// Where to, and the exit still to come.
    fn ring_step(
        &self,
        ranked: &[Exit],
        exit: Option<(SegmentId, Dir)>,
    ) -> ((SegmentId, Dir), Option<(SegmentId, Dir)>) {
        if let Some(found) = ranked.iter().find(|e| Some((e.segment, e.dir)) == exit) {
            return ((found.segment, found.dir), None);
        }
        let is_ring = |e: &&Exit| {
            self.area
                .graph
                .segment(e.segment)
                .is_some_and(|s| s.tags.roundabout)
        };
        // Started or teleported onto the ring: take the first way off.
        let next = if exit.is_none() {
            ranked.iter().find(|e| !e.uturn && !is_ring(e))
        } else {
            None
        };
        let next = next
            .or_else(|| ranked.iter().find(|e| !e.uturn && is_ring(e)))
            .unwrap_or(&ranked[0]);
        ((next.segment, next.dir), exit)
    }

    /// Elevation ahead along the path the rider will take if nothing changes:
    /// `[distance_m, elevation_m]` every `step_m` out to `horizon_m`.
    pub fn profile_ahead(&self, horizon_m: f64, step_m: f64) -> Vec<[f64; 2]> {
        self.path_ahead(horizon_m, step_m.max(1.0))
            .into_iter()
            .map_while(|(d, at)| Some([d, self.area.elev_at(at.segment, at.at_m)?]))
            .collect()
    }

    /// Where that path runs, and its height: a place every `step_m`, the
    /// rider's own first.
    pub fn road_ahead(&self, horizon_m: f64, step_m: f64) -> Vec<[f64; 3]> {
        self.path_ahead(horizon_m, step_m)
            .into_iter()
            .map_while(|(_, at)| {
                let [e, n] = self.area.graph.segment(at.segment)?.point_at(at.at_m).0;
                Some([e, n, self.area.elev_at(at.segment, at.at_m)?])
            })
            .collect()
    }

    /// The roads those places are on.
    pub fn ways_ahead(&self, horizon_m: f64, step_m: f64) -> Vec<WayAhead> {
        let mut out: Vec<WayAhead> = Vec::new();
        for (from, (_, at)) in self.path_ahead(horizon_m, step_m).iter().enumerate() {
            if out.last().is_some_and(|way| way.id == at.segment) {
                continue;
            }
            let Some(road) = self.area.graph.segment(at.segment) else {
                break;
            };
            out.push(WayAhead {
                from,
                id: at.segment,
                class: road.tags.highway.clone(),
                one_way: road.tags.one_way,
            });
        }
        out
    }

    /// The road `ahead_m` along that same path.
    pub fn place_ahead(&self, ahead_m: f64) -> Option<PlaceAhead> {
        let (_, at) = self.path_ahead(ahead_m, ahead_m.max(0.01)).pop()?;
        let (position, h) = self.area.graph.segment(at.segment)?.point_at(at.at_m);
        Some(PlaceAhead {
            position,
            heading: match at.dir {
                Dir::Forward => h,
                Dir::Reverse => h + std::f64::consts::PI,
            },
            grade_pct: self.area.grade_pct_along(at.segment, at.dir, at.at_m),
            surface: self.surface_of(at.segment),
        })
    }

    /// The fastest to be going `ahead_m` along that path, for the bends and the
    /// ground from there on. `v_mps` is the speed to slow down from.
    pub fn safe_speed(&self, ahead_m: f64, v_mps: f64) -> f64 {
        let graph = &self.area.graph;
        let mut ways = self.path_ahead(ahead_m + pace::look_m(v_mps), pace::STEP_M);
        ways.drain(..((ahead_m / pace::STEP_M) as usize).min(ways.len()));
        let road: Vec<_> = ways
            .iter()
            .filter_map(|(ahead_m, at)| {
                Some(pace::Point {
                    ahead_m: *ahead_m,
                    at: graph.segment(at.segment)?.point_at(at.at_m).0,
                    surface: self.surface_of(at.segment),
                })
            })
            .collect();
        let (Some((_, from)), [first, second, ..]) = (ways.first(), &road[..]) else {
            return f64::INFINITY;
        };
        // Back along the same road, and straight on back from its end.
        let mut step = [0, 1].map(|k| first.at[k] - second.at[k]);
        let mut last = first.at;
        let behind = std::array::from_fn(|i| {
            let back = pace::STEP_M * (i + 1) as f64;
            let at_m = match from.dir {
                Dir::Forward => from.at_m - back,
                Dir::Reverse => from.at_m + back,
            };
            let on = graph.segment(from.segment);
            let next = match on.filter(|s| (0.0..=s.length_m()).contains(&at_m)) {
                Some(road) => road.point_at(at_m).0,
                None => [0, 1].map(|k| last[k] + step[k]),
            };
            step = [0, 1].map(|k| next[k] - last[k]);
            last = next;
            next
        });
        pace::safe_speed(&behind, &road)
    }

    /// Others keep this share of the wind off the rider, until told otherwise.
    pub fn set_shelter(&mut self, share: f64) {
        self.shelter = share.clamp(0.0, 1.0);
    }

    /// The rider, on this ground and in this company.
    fn rider(&self) -> physics::RiderParams {
        let mut rider = self.cfg.rider.on(self.surface_of(self.seg));
        rider.cda_m2 *= 1.0 - self.shelter;
        rider
    }

    fn surface_of(&self, segment: SegmentId) -> Surface {
        let road = self.area.graph.segment(segment);
        road.map_or(Surface::Paved, |s| Surface::of(&s.tags))
    }

    /// Points every `step_m` along the path the rider will take if nothing
    /// changes, out to `horizon_m`.
    fn path_ahead(&self, horizon_m: f64, step_m: f64) -> Vec<(f64, Start)> {
        let mut out = Vec::new();
        let (mut seg, mut dir, mut at) = (self.seg, self.dir, self.at_m);
        let mut chosen = self.chosen;
        let mut then = self.then;
        let mut ring_exit = self.ring_exit;
        // The leg of the route to look for its next turning back from.
        let mut leg = 0;
        let mut d = 0.0;
        while d <= horizon_m {
            out.push((
                d,
                Start {
                    segment: seg,
                    dir,
                    at_m: at,
                },
            ));
            d += step_m;
            let mut move_m = step_m;
            for _ in 0..64 {
                let left = nav::distance_to_node(&self.area.graph, seg, dir, at);
                if let Some((i, turn)) = self.guide().and_then(|r| r.turn_on((seg, dir), leg)) {
                    let to = match dir {
                        Dir::Forward => turn - at,
                        Dir::Reverse => at - turn,
                    };
                    if (0.0..=left).contains(&to) && move_m > to {
                        move_m -= to;
                        (at, dir, leg) = (turn, dir.flipped(), i + 1);
                        (chosen, then) = (None, None);
                        continue;
                    }
                }
                if move_m <= left {
                    break;
                }
                move_m -= left;
                let ranked = nav::exits(&self.area.graph, seg, dir, at);
                if ranked.is_empty() {
                    return out;
                }
                let on_ring = self.area.graph.segment(seg);
                let on_ring = on_ring.is_some_and(|s| s.tags.roundabout);
                (seg, dir) = if on_ring {
                    let (next, exit) = self.ring_step(&ranked, ring_exit);
                    ring_exit = exit;
                    next
                } else if let Some(ring) = nav::roundabout_exits(&self.area.graph, seg, dir) {
                    let (next, exit) = self.ring_enter((seg, dir), &ranked, &ring, chosen.take());
                    ring_exit = Some(exit);
                    next
                } else if nav::is_decision(&ranked) {
                    let choices = nav::choices(&self.area.graph, seg, dir);
                    let pending = then.take();
                    let idx = chosen
                        .take()
                        .or_else(|| self.preselected((seg, dir), &choices, pending))
                        .unwrap_or(0)
                        .min(choices.len() - 1);
                    then = choices[idx].then.as_ref().map(|e| (e.segment, e.dir));
                    (choices[idx].hop.segment, choices[idx].hop.dir)
                } else {
                    (ranked[0].segment, ranked[0].dir)
                };
                at = match dir {
                    Dir::Forward => 0.0,
                    Dir::Reverse => self
                        .area
                        .graph
                        .segment(seg)
                        .map(|s| s.length_m())
                        .unwrap_or(0.0),
                };
            }
            match dir {
                Dir::Forward => at += move_m,
                Dir::Reverse => at -= move_m,
            }
        }
        out
    }

    fn update_feel(&mut self, dt: f64) {
        let look = self.v * self.cfg.feel.lookahead_s;
        let true_pct = match self.override_grade_pct {
            Some(pct) => pct,
            None => self
                .area
                .gradient_ahead(self.seg, self.dir, self.at_m, look),
        };
        // A cool-down is flat, whatever the road does.
        let hills = self
            .cooling
            .map_or(1.0, |s| (1.0 - s / EASE_S).clamp(0.0, 1.0));
        let target = true_pct * self.cfg.feel.scale() * hills * self.hills;
        if let Some(sent) = self
            .feel
            .step(target, dt, &self.cfg.feel, self.cfg.trainer_range_pct)
        {
            self.trainer.resistance_pct = sent;
        }
    }

    /// Placeholder crank cadence: linear in wheel speed until the simulator's
    /// rider model (§4.2) feeds real cadence.
    fn update_cadence(&mut self) {
        self.cadence = if self.v < 0.3 {
            0.0
        } else {
            (self.v * 10.8).min(130.0)
        };
    }

    /// Where an out-and-back route turns round in the road, so does the rider.
    fn turn_back_with_route(&mut self) {
        let turns = self
            .guide()
            .is_some_and(|r| r.turns_here(&self.area.graph, (self.seg, self.dir), self.at_m));
        if turns {
            // One long step can pass the turn and the end of the road at once.
            let len = self.area.graph.segment(self.seg).map(|s| s.length_m());
            self.at_m = self.at_m.clamp(0.0, len.unwrap_or(0.0));
            self.dir = self.dir.flipped();
            self.chosen = None;
            self.ring_exit = None;
            self.then = None;
        }
    }

    /// The choice made before the rider makes one: the second turn `then` of a
    /// staggered crossroads, or else the route's. Where the way on from `then`
    /// is part of the choice too, the route still picks among those.
    fn preselected(
        &self,
        arriving: (SegmentId, Dir),
        choices: &[nav::Choice],
        then: Option<(SegmentId, Dir)>,
    ) -> Option<usize> {
        let routed = self.route_choice(arriving, choices);
        let by_then = |c: &nav::Choice| then == Some((c.hop.segment, c.hop.dir));
        routed
            .filter(|&i| by_then(&choices[i]))
            .or_else(|| choices.iter().position(by_then))
            .or(routed)
    }

    fn route_choice(&self, arriving: (SegmentId, Dir), choices: &[nav::Choice]) -> Option<usize> {
        let ways: Vec<_> = choices
            .iter()
            .map(|c| {
                let then = c.then.as_ref().map(|e| (e.segment, e.dir));
                ((c.hop.segment, c.hop.dir), then)
            })
            .collect();
        self.guide()?.pick(arriving, &ways)
    }

    fn route_ring(&self, arriving: (SegmentId, Dir), ring: &[Exit]) -> Option<usize> {
        let exits: Vec<_> = ring.iter().map(|e| (e.segment, e.dir)).collect();
        self.guide()?.ring_pick(arriving, &exits)
    }

    fn distance_to_node(&self) -> f64 {
        nav::distance_to_node(&self.area.graph, self.seg, self.dir, self.at_m)
    }

    fn decision(&self) -> Option<nav::Decision> {
        // On a roundabout the exit is already fixed: nothing to choose.
        if self.area.graph.segment(self.seg)?.tags.roundabout {
            return None;
        }
        let next =
            nav::next_decision(&self.area.graph, self.seg, self.dir, self.at_m, LOOKAHEAD_M)?;
        // Nor beyond where the route turns back in the road.
        let turning = self.turn_ahead(next.distance_m);
        (!turning).then_some(next)
    }

    /// Whether the route turns back in the road before the next choice,
    /// `within_m` ahead.
    fn turn_ahead(&self, within_m: f64) -> bool {
        let Some(route) = self.guide() else {
            return false;
        };
        let graph = &self.area.graph;
        let (mut seg, mut dir) = (self.seg, self.dir);
        let mut gone = nav::distance_to_node(graph, seg, dir, self.at_m);
        for _ in 0..256 {
            if route.turn_on((seg, dir), 0).is_some() {
                return true;
            }
            if gone >= within_m {
                return false;
            }
            let ranked = nav::exits(graph, seg, dir, 0.0);
            let Some(on) = ranked.iter().find(|e| !e.uturn) else {
                return false;
            };
            (seg, dir) = (on.segment, on.dir);
            gone += graph.segment(seg).map_or(0.0, |s| s.length_m());
        }
        false
    }

    fn junction_view(&self) -> Option<JunctionView> {
        let next = self.decision()?;
        let seg = self.area.graph.segment(next.segment)?;
        let node = match next.dir {
            Dir::Forward => seg.to,
            Dir::Reverse => seg.from,
        };
        let ranked = nav::exits(&self.area.graph, next.segment, next.dir, 0.0);
        let dead_end = ranked.iter().all(|e| e.uturn);
        let arriving = (next.segment, next.dir);
        let preselected;
        let (exits, roundabout, default_exit) =
            match nav::roundabout_exits(&self.area.graph, next.segment, next.dir) {
                Some(ring) => {
                    let def = nav::roundabout_default(&self.area.graph, next.segment, &ring);
                    preselected = self.route_ring(arriving, &ring);
                    (ring, true, def)
                }
                None => {
                    let choices = nav::choices(&self.area.graph, next.segment, next.dir);
                    // Part-way over a staggered crossroads, the turn already picked.
                    preselected = self.preselected(arriving, &choices, self.then);
                    (choices.iter().map(nav::Choice::exit).collect(), false, 0)
                }
            };
        Some(JunctionView {
            node,
            exits,
            chosen: self.chosen.or(preselected),
            locked: nav::is_locked(next.distance_m),
            distance_m: next.distance_m,
            roundabout,
            default_exit,
            dead_end,
        })
    }

    fn snapshot(&self, junction: Option<JunctionView>) -> Snapshot {
        let seg = self.area.graph.segment(self.seg);
        let (position, h0) = match seg {
            Some(s) => s.point_at(self.at_m),
            None => ([0.0, 0.0], 0.0),
        };
        let heading = match self.dir {
            Dir::Forward => h0,
            Dir::Reverse => h0 + std::f64::consts::PI,
        };
        let gradient_ahead =
            self.area
                .gradient_ahead(self.seg, self.dir, self.at_m, GRADIENT_AHEAD_M);
        Snapshot {
            position,
            heading,
            speed: self.v,
            power: self.power,
            cadence: self.cadence,
            gradient_ahead,
            distance: self.distance,
            surface: self.surface_of(self.seg),
            shelter: self.shelter,
            junction,
            trainer: self.trainer.clone(),
            route: self.route_status(),
            cooldown_left_s: self.cooling.map(|s| (COOLDOWN_S - s).max(0.0)),
            home: self
                .home
                .as_ref()
                .map(|(_, r)| r.status(&self.area.graph, self.at_m)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gpx::Matched;
    use crate::graph::{Segment, SegmentTags};

    /// Build an area: `nodes` in order, then segments `(from, to, points,
    /// tags)`; segment id is its index. Elevations come from `elev`.
    fn area(
        nodes: Vec<[f64; 2]>,
        segs: Vec<(u32, u32, Vec<[f64; 2]>, SegmentTags)>,
        elev: impl Fn([f64; 2]) -> f64,
    ) -> AreaPack {
        let mut g = crate::graph::Graph::new();
        for p in nodes {
            g.add_node(p);
        }
        let mut profiles = Vec::new();
        for (i, (from, to, pts, tags)) in segs.into_iter().enumerate() {
            g.add_segment(Segment {
                id: i as SegmentId,
                from,
                to,
                points: pts.clone(),
                tags,
            });
            let elev_m: Vec<f64> = pts.iter().map(|&p| elev(p)).collect();
            let mut grade_pct = Vec::new();
            for w in pts.windows(2) {
                let d = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
                grade_pct.push(if d > 0.0 {
                    (elev(w[1]) - elev(w[0])) / d * 100.0
                } else {
                    0.0
                });
            }
            if let Some(&last) = grade_pct.last() {
                grade_pct.push(last);
            }
            profiles.push(crate::area::SegmentProfile { elev_m, grade_pct });
        }
        g.finish();
        AreaPack::new(g, profiles, None).unwrap()
    }

    fn named(name: &str) -> SegmentTags {
        SegmentTags {
            name: Some(name.into()),
            ..Default::default()
        }
    }

    fn flat() -> AreaPack {
        area(
            vec![[0.0, 0.0], [1000.0, 0.0]],
            vec![(0, 1, vec![[0.0, 0.0], [1000.0, 0.0]], named("Flat Rd"))],
            |_| 0.0,
        )
    }

    fn t_area() -> AreaPack {
        // a→b stem, then Hall Lane north, Cross Rd east, Close south-east.
        area(
            vec![
                [0.0, 0.0],
                [100.0, 0.0],
                [100.0, 100.0],
                [200.0, 0.0],
                [150.0, -50.0],
            ],
            vec![
                (0, 1, vec![[0.0, 0.0], [100.0, 0.0]], named("Hall Lane")),
                (1, 2, vec![[100.0, 0.0], [100.0, 100.0]], named("Hall Lane")),
                (1, 3, vec![[100.0, 0.0], [200.0, 0.0]], named("Cross Rd")),
                (1, 4, vec![[100.0, 0.0], [150.0, -50.0]], named("Close")),
            ],
            |_| 0.0,
        )
    }

    fn hill_area() -> AreaPack {
        area(
            vec![[0.0, 0.0], [100.0, 0.0]],
            vec![(0, 1, vec![[0.0, 0.0], [100.0, 0.0]], named("Hill"))],
            |p| p[0] * 0.10,
        )
        // note: points stay flat in plane; elevation comes from `elev`
    }

    fn engine(a: AreaPack, seg: SegmentId, at_m: f64) -> Engine {
        Engine::new(
            RideConfig::default(),
            a,
            Start {
                segment: seg,
                dir: Dir::Forward,
                at_m,
            },
        )
    }

    #[test]
    fn flat_200w_converges_to_the_table_speed() {
        // Long enough never to slow for its end.
        let ends = [[0.0, 0.0], [9000.0, 0.0]];
        let road = vec![(0, 1, ends.to_vec(), named("Long Rd"))];
        let mut e = engine(area(ends.to_vec(), road, |_| 0.0), 0, 0.0);
        for _ in 0..12_000 {
            e.step(0.05, 200.0, RideAction::Camera);
        }
        let kmh = e.v * 3.6;
        assert!((kmh - 33.3).abs() < 0.5, "got {kmh}");
    }

    #[test]
    fn uphill_zero_power_stops_and_holds() {
        let mut e = engine(hill_area(), 0, 0.0);
        for _ in 0..2_000 {
            e.step(0.05, 0.0, RideAction::Camera);
        }
        assert_eq!(e.v, 0.0, "never rolls backwards");
    }

    fn stub_area() -> AreaPack {
        area(
            vec![[0.0, 0.0], [100.0, 0.0]],
            vec![(0, 1, vec![[0.0, 0.0], [100.0, 0.0]], named("Blind Alley"))],
            |_| 0.0,
        )
    }

    #[test]
    fn dead_end_turns_round_automatically() {
        let mut e = engine(stub_area(), 0, 90.0);
        let mut turned = false;
        for _ in 0..400 {
            e.step(0.05, 100.0, RideAction::Camera);
            if e.dir == Dir::Reverse {
                turned = true;
                break;
            }
        }
        assert!(turned, "dead end auto U-turn");
        for _ in 0..200 {
            e.step(0.05, 100.0, RideAction::Camera);
        }
        assert!(e.at_m < 90.0, "riding back out: {}", e.at_m);
    }

    #[test]
    fn no_input_takes_the_same_name_continuation() {
        let mut e = engine(t_area(), 0, 90.0);
        for _ in 0..200 {
            e.step(0.05, 100.0, RideAction::Camera);
        }
        assert_eq!(e.seg, 1, "Hall Lane continues north");
    }

    #[test]
    fn select_exit_diverts_and_locks_within_ten_metres() {
        let mut e = engine(t_area(), 0, 50.0);
        // Ranked exits at b: [1 Hall Lane, 2 Cross Rd, 3 Close, 0 U-turn].
        let snap = e.step(0.05, 100.0, RideAction::SelectExit(1));
        assert_eq!(snap.junction.unwrap().chosen, Some(1));
        for _ in 0..400 {
            e.step(0.05, 100.0, RideAction::Camera);
        }
        assert_eq!(e.seg, 2, "took Cross Rd");
        // Locked within 10 m: selection ignored.
        e.seg = 2;
        e.at_m = 95.0;
        e.step(0.05, 100.0, RideAction::SelectExit(0));
        assert_eq!(e.chosen, None, "locked: selection ignored");
        // Unlocked again further out. The stub's only exit is the U-turn.
        e.at_m = 50.0;
        e.step(0.05, 100.0, RideAction::SelectExit(0));
        assert_eq!(e.chosen, Some(0));
    }

    #[test]
    fn slows_for_a_turn_by_itself_and_not_for_the_road_straight_on() {
        // Into the north turn at 100 m, or out of a straight road.
        let at_corner = |a: AreaPack| {
            let mut e = engine(a, 0, 0.0);
            e.v = 12.0;
            let mut braked = false;
            while e.at_m < 97.0 && e.seg == 0 {
                e.step(0.05, 200.0, RideAction::Camera);
                braked |= e.debug().braking;
            }
            (e.v * 3.6, braked)
        };
        let (turning, braked) = at_corner(t_area());
        assert!(braked && (14.0..24.0).contains(&turning), "{turning}");
        let (straight, braked) = at_corner(flat());
        assert!(!braked && straight > 38.0, "{straight}");
    }

    #[test]
    fn a_track_is_not_ridden_down_like_a_road() {
        let hill = |surface: &str| {
            let tags = SegmentTags {
                surface: Some(surface.into()),
                ..Default::default()
            };
            let ends = [[0.0, 0.0], [3000.0, 0.0]];
            let down = |p: [f64; 2]| -0.1 * p[0];
            let mut e = engine(
                area(ends.to_vec(), vec![(0, 1, ends.to_vec(), tags)], down),
                0,
                0.0,
            );
            for _ in 0..60 * 20 {
                e.step(0.05, 140.0, RideAction::Camera);
            }
            (e.v * 3.6).round()
        };
        assert_eq!(hill("asphalt"), 70.0);
        assert_eq!(hill("gravel"), 38.0);
    }

    #[test]
    fn pause_freezes_and_resume_continues() {
        let mut e = engine(flat(), 0, 0.0);
        for _ in 0..100 {
            e.step(0.05, 200.0, RideAction::Camera);
        }
        e.step(0.05, 200.0, RideAction::Pause);
        let at = e.at_m;
        for _ in 0..100 {
            let s = e.step(0.05, 200.0, RideAction::Camera);
            assert_eq!(s.power, 0.0);
        }
        assert_eq!(e.at_m, at);
        e.step(0.05, 200.0, RideAction::Resume);
        for _ in 0..100 {
            e.step(0.05, 200.0, RideAction::Camera);
        }
        assert!(e.at_m > at);
    }

    #[test]
    fn brake_slows_the_rider() {
        let mut e = engine(flat(), 0, 0.0);
        for _ in 0..2_000 {
            e.step(0.05, 200.0, RideAction::Camera);
        }
        let free = e.v;
        e.step(0.05, 200.0, RideAction::Brake(true));
        for _ in 0..1_000 {
            e.step(0.05, 200.0, RideAction::Camera);
        }
        assert!(e.v < free, "brake holds back speed");
    }

    #[test]
    fn teleport_moves_the_rider() {
        let mut e = engine(t_area(), 0, 0.0);
        e.step(
            0.05,
            100.0,
            RideAction::Teleport {
                segment: 2,
                at_m: 10.0,
            },
        );
        assert_eq!(e.seg, 2);
        assert!(e.at_m >= 10.0 && e.at_m < 11.0, "teleported then rode on");
    }

    /// One long road, all of it at 5 %.
    fn slope_area() -> AreaPack {
        area(
            vec![[0.0, 0.0], [9000.0, 0.0]],
            vec![(0, 1, vec![[0.0, 0.0], [9000.0, 0.0]], named("Hill"))],
            |p| p[0] * 0.05,
        )
    }

    /// A route over whole `legs`, bar the first and last 50 m.
    fn follow(area: &AreaPack, legs: Vec<(SegmentId, Dir)>) -> Route {
        let end = area.graph.segment(legs[legs.len() - 1].0).unwrap();
        let path = Matched {
            legs,
            start_at_m: 50.0,
            end_at_m: end.length_m() - 50.0,
            matched: 1.0,
            turns: Vec::new(),
        };
        Route::new(&path, &area.graph)
    }

    #[test]
    fn a_route_that_turns_back_in_the_road_never_mentions_its_end() {
        let area = slope_area();
        let mut path = Matched {
            legs: vec![(0, Dir::Forward), (0, Dir::Reverse)],
            start_at_m: 50.0,
            end_at_m: 50.0,
            matched: 1.0,
            turns: vec![(0, 8950.0)],
        };
        let mut e = engine(area.clone(), 0, 8850.0);
        assert!(e.junction_view().unwrap().dead_end);
        e.set_route(Route::new(&path, &area.graph));
        e.step(0.05, 200.0, RideAction::Camera);
        assert!(e.junction_view().is_none());
        // The road ahead comes back too: up to 8,950 m and down again.
        let last = e.road_ahead(150.0, 10.0).pop().unwrap();
        assert!((last[0] - 8900.0).abs() < 2.0, "{last:?}");
        while e.dir == Dir::Forward {
            assert!(e.step(0.05, 200.0, RideAction::Camera).junction.is_none());
        }
        assert!(e.at_m < 8952.0);

        // Without the turn, the end of the road is still announced.
        path.turns.clear();
        let mut e = engine(area.clone(), 0, 8850.0);
        e.set_route(Route::new(&path, &area.graph));
        let snap = e.step(0.05, 200.0, RideAction::Camera);
        assert!(snap.junction.unwrap().dead_end);
    }

    #[test]
    fn a_route_takes_its_exit_from_a_roundabout() {
        // Third exit, where straight over is the default.
        let ring_legs = [0, 1, 2, 3, 7].map(|s| (s, Dir::Forward)).to_vec();
        let mut e = engine(ring(), 0, 50.0);
        e.set_route(follow(&ring(), ring_legs));
        let snap = e.step(0.05, 200.0, RideAction::Camera);
        assert_eq!(snap.junction.unwrap().chosen, Some(2));
        while e.seg != 7 {
            assert!([0, 1, 2, 3].contains(&e.seg), "took road {}", e.seg);
            let snap = e.step(0.05, 200.0, RideAction::Camera);
            assert!(snap.route.unwrap().on_route);
        }
    }

    #[test]
    fn a_route_takes_both_turns_of_a_staggered_crossroads() {
        let area = staggered();
        let way = |from: u32, to: u32| {
            (0..area.graph.segment_count() as u32)
                .find_map(|id| {
                    let s = area.graph.segment(id)?;
                    if (s.from, s.to) == (from, to) {
                        return Some((id, Dir::Forward));
                    }
                    ((s.to, s.from) == (from, to)).then_some((id, Dir::Reverse))
                })
                .unwrap()
        };
        for legs in [
            vec![way(0, 1), way(1, 2), way(2, 5)],
            vec![way(0, 1), way(1, 2), way(2, 3)],
            vec![way(0, 1), way(1, 4)],
        ] {
            let mut e = engine(area.clone(), 0, 50.0);
            e.set_route(follow(&area, legs.clone()));
            let last = legs[legs.len() - 1];
            for _ in 0..4000 {
                let snap = e.step(0.05, 200.0, RideAction::Camera);
                assert!(snap.route.unwrap().on_route, "{legs:?}");
                if (e.seg, e.dir) == last {
                    break;
                }
            }
            assert_eq!((e.seg, e.dir), last);
        }
    }

    /// A straight road 0-1-2-3-4 of one name, with a side road at each of 1, 2
    /// and 3, which are 25 m apart.
    #[test]
    fn a_route_takes_any_turn_of_a_run_of_side_roads() {
        let main = |from, to, a, b| (from, to, vec![[a, 0.0], [b, 0.0]], named("Main"));
        let side = |from, to, x, name| (from, to, vec![[x, 0.0], [x, 200.0]], named(name));
        let area = area(
            vec![
                [0.0, 0.0],
                [200.0, 0.0],
                [225.0, 0.0],
                [250.0, 0.0],
                [450.0, 0.0],
                [200.0, 200.0],
                [225.0, 200.0],
                [250.0, 200.0],
            ],
            vec![
                main(0, 1, 0.0, 200.0),
                main(1, 2, 200.0, 225.0),
                main(2, 3, 225.0, 250.0),
                main(3, 4, 250.0, 450.0),
                side(1, 5, 200.0, "First"),
                side(2, 6, 225.0, "Second"),
                side(3, 7, 250.0, "Third"),
            ],
            |_| 0.0,
        );
        for (legs, there) in [
            (vec![0, 4], [200.0, 150.0]),
            (vec![0, 1, 5], [225.0, 125.0]),
            (vec![0, 1, 2, 6], [250.0, 100.0]),
            (vec![0, 1, 2, 3], [350.0, 0.0]),
        ] {
            let mut e = engine(area.clone(), 0, 50.0);
            let last = legs[legs.len() - 1];
            let way = legs.iter().map(|&s| (s, Dir::Forward)).collect();
            e.set_route(follow(&area, way));
            // Friends up the road take the same turns.
            let ahead = e.place_ahead(300.0).unwrap().position;
            let off = (ahead[0] - there[0]).hypot(ahead[1] - there[1]);
            assert!(off < 0.1, "{legs:?}: {ahead:?}");
            for _ in 0..4000 {
                let snap = e.step(0.05, 200.0, RideAction::Camera);
                assert!(snap.route.unwrap().on_route, "{legs:?}");
                if e.seg == last {
                    break;
                }
            }
            assert_eq!(e.seg, last);
        }
    }

    #[test]
    fn skipping_moves_along_the_route_and_no_distance_is_ridden() {
        let area = staggered();
        // Up Main to the first junction, over it, and down South Lane.
        let main = [0, 1, 4].map(|s| (s, Dir::Forward)).to_vec();
        let fresh = || {
            let mut e = engine(area.clone(), 0, 50.0);
            e.set_route(follow(&area, main.clone()));
            e.step(0.05, 200.0, RideAction::Camera);
            e
        };
        let gone = |e: &Engine| e.route_status().unwrap().gone_m;

        let mut e = fresh();
        let before = e.distance;
        let (from, to) = e.skip(SkipTo::Junction).unwrap();
        assert!(from < 1.0 && (to - 155.0).abs() < 0.1, "{from} {to}");
        assert_eq!((e.seg, e.distance), (1, before));
        assert!((gone(&e) - to).abs() < 0.1);
        e.skip(SkipTo::Junction).unwrap();
        assert_eq!(e.seg, 4);
        // No junction is left: to near the end, and then no further.
        e.skip(SkipTo::Junction).unwrap();
        assert!((e.route_status().unwrap().remaining_m - LAST_M).abs() < 0.1);
        assert!(e.skip(SkipTo::Metres { m: 500.0 }).is_none());

        let mut e = fresh();
        e.skip(SkipTo::Metres { m: 100.0 }).unwrap();
        assert!((gone(&e) - 100.0).abs() < 1.0);
        let near = |x, y| SkipTo::Near { position: [x, y] };
        assert!(e.skip(near(220.0, -80.0)).is_some());
        // Looked for in steps of 10 m.
        assert!((e.pose().0[1] + 80.0).abs() < 15.0);
        // Not back, and not to somewhere else.
        assert!(e.skip(near(3000.0, 3000.0)).is_none());

        // Having left the route, it leads back onto it, and it is followed.
        let mut e = fresh();
        e.press(RideAction::Teleport {
            segment: 3,
            at_m: 100.0,
        });
        e.step(0.05, 200.0, RideAction::Camera);
        assert!(!e.route_status().unwrap().on_route);
        e.skip(SkipTo::Junction).unwrap();
        while !e.route_status().unwrap().done {
            let snap = e.step(0.05, 200.0, RideAction::Camera);
            assert!(snap.route.unwrap().on_route);
        }
        assert_eq!(e.seg, 4);
    }

    #[test]
    fn skipping_never_stops_on_a_roundabout() {
        let legs = [0, 1, 2, 3, 7].map(|s| (s, Dir::Forward)).to_vec();
        let mut e = engine(ring(), 0, 50.0);
        e.set_route(follow(&ring(), legs));
        e.step(0.05, 200.0, RideAction::Camera);
        e.skip(SkipTo::Junction).unwrap();
        assert_eq!(e.seg, 7);
    }

    #[test]
    fn a_cool_down_fades_the_hills_out_and_counts_down() {
        let mut e = engine(slope_area(), 0, 50.0);
        let ride = |e: &mut Engine, seconds: u32, action| {
            e.press(action);
            (0..seconds * 20)
                .map(|_| e.step(0.05, 200.0, RideAction::Camera))
                .last()
                .unwrap()
        };
        let hill = ride(&mut e, 20, RideAction::Camera);
        assert!(hill.cooldown_left_s.is_none() && hill.trainer.resistance_pct > 2.0);

        let half = ride(&mut e, 30, RideAction::CoolDown(true));
        let felt = half.trainer.resistance_pct / hill.trainer.resistance_pct;
        assert!((0.35..0.65).contains(&felt), "{felt}");
        let flat = ride(&mut e, 60, RideAction::CoolDown(true));
        assert!(flat.trainer.resistance_pct.abs() < 0.3);
        // The screen still shows the road, and time does not start again.
        assert!(flat.gradient_ahead > 4.0);
        assert!((flat.cooldown_left_s.unwrap() - 210.0).abs() < 0.2);
        let over = ride(&mut e, 300, RideAction::Camera);
        assert_eq!(over.cooldown_left_s, Some(0.0));

        let back = ride(&mut e, 10, RideAction::CoolDown(false));
        assert!(back.cooldown_left_s.is_none() && back.trainer.resistance_pct > 2.0);
    }

    #[test]
    fn hills_kept_from_the_trainer_still_slow_the_ride() {
        let ride = |hills| {
            let mut e = engine(slope_area(), 0, 50.0);
            e.set_hills(hills);
            (0..400)
                .map(|_| e.step(0.05, 200.0, RideAction::Camera))
                .last()
                .unwrap()
        };
        let (felt, kept) = (ride(1.0), ride(0.0));
        assert!(felt.trainer.resistance_pct > 2.0);
        assert_eq!(kept.trainer.resistance_pct, 0.0);
        assert_eq!((kept.speed, kept.distance), (felt.speed, felt.distance));
    }

    #[test]
    fn a_route_takes_its_turns_and_the_rider_can_leave_it() {
        let route = follow(&t_area(), vec![(0, Dir::Forward), (3, Dir::Forward)]);
        let mut e = engine(t_area(), 0, 50.0);
        e.set_route(route.clone());
        for _ in 0..400 {
            e.step(0.05, 100.0, RideAction::Camera);
        }
        assert_eq!(e.seg, 3, "route preselected Close");

        let mut e = engine(t_area(), 0, 50.0);
        e.set_route(route);
        e.step(0.05, 100.0, RideAction::SelectExit(0));
        let mut snap = e.step(0.05, 100.0, RideAction::Camera);
        for _ in 0..400 {
            snap = e.step(0.05, 100.0, RideAction::Camera);
        }
        assert_ne!(e.seg, 3);
        assert!(!snap.route.unwrap().on_route);
    }

    #[test]
    fn uturn_mid_road_flips_direction() {
        let mut e = engine(t_area(), 0, 50.0);
        e.step(0.05, 100.0, RideAction::UTurn);
        assert_eq!(e.dir, Dir::Reverse);
        for _ in 0..100 {
            e.step(0.05, 100.0, RideAction::Camera);
        }
        assert!(e.at_m < 50.0);
    }

    #[test]
    fn feel_pipeline_rate_limits_clamps_and_epsilons() {
        let s = FeelSettings::default();
        let mut f = FeelPipeline::new();
        let mut sends = 0;
        // Target 10 % at 2 pp/s: after 2.2 s the current is ~2.2 pp. Sends
        // land every 0.5 s while the change exceeds epsilon (22 steps because
        // ten 0.05 sums are a hair under 0.5 in binary floating point).
        for _ in 0..22 {
            if f.step(10.0, 0.05, &s, (-10.0, 10.0)).is_some() {
                sends += 1;
            }
        }
        assert!(
            (f.current() - 2.2).abs() < 1e-6,
            "rate limited: {}",
            f.current()
        );
        assert_eq!(sends, 2, "sent twice in 2.2 s");
        // Clamp to the machine range.
        let mut g = FeelPipeline::new();
        for _ in 0..400 {
            g.step(50.0, 0.05, &s, (-10.0, 10.0));
        }
        assert_eq!(g.current(), 10.0);
        // Slider 100 % is the real hill (§4).
        let s2 = FeelSettings {
            slider_pct: 100.0,
            ..Default::default()
        };
        assert!((s2.scale() - 1.0).abs() < 1e-12);
    }

    #[test]
    fn deterministic_snapshots() {
        let run = || {
            let mut e = engine(t_area(), 0, 50.0);
            let mut out = Vec::new();
            for i in 0..600 {
                let action = match i {
                    100 => RideAction::SelectExit(2),
                    300 => RideAction::UTurn,
                    _ => RideAction::Camera,
                };
                out.push(e.step(0.05, 150.0, action));
            }
            out
        };
        assert_eq!(run(), run(), "same seed, same trace");
    }

    #[test]
    fn debug_panel_fields_are_sane() {
        let mut e = engine(hill_area(), 0, 5.0);
        for _ in 0..200 {
            e.step(0.05, 200.0, RideAction::Camera);
        }
        let d = e.debug();
        assert!(d.elev_m > 0.0, "the village hill has elevation");
        // After 10 s of riding the 2 s EMA is close to the raw elevation.
        assert!((d.elev_smooth_m - d.elev_m).abs() < 1.0);
        // The default slider sends half the real gradient (§4).
        assert_eq!(d.scaled_grade_pct, d.true_grade_pct * 0.5);
        assert!((-10.0..=10.0).contains(&d.sent_grade_pct));
        assert!(d.forces.net().is_finite());
        assert!(d.at_m >= 0.0);
    }

    fn ride_until(e: &mut Engine, mut done: impl FnMut(&Snapshot, &Engine) -> bool) -> Snapshot {
        for _ in 0..20_000 {
            let snap = e.step(0.05, 200.0, RideAction::Camera);
            if done(&snap, e) {
                return snap;
            }
        }
        panic!("never got there");
    }

    /// 40 m, a pass-through node, 40 m, then a fork.
    fn split_road() -> AreaPack {
        area(
            vec![
                [0.0, 0.0],
                [40.0, 0.0],
                [80.0, 0.0],
                [80.0, 90.0],
                [180.0, 0.0],
            ],
            vec![
                (0, 1, vec![[0.0, 0.0], [40.0, 0.0]], named("Long Rd")),
                (1, 2, vec![[40.0, 0.0], [80.0, 0.0]], named("Long Rd")),
                (2, 3, vec![[80.0, 0.0], [80.0, 90.0]], named("North")),
                (2, 4, vec![[80.0, 0.0], [180.0, 0.0]], named("Long Rd")),
            ],
            |_| 0.0,
        )
    }

    #[test]
    fn junction_is_seen_and_chosen_across_pass_through_nodes() {
        let mut e = engine(split_road(), 0, 5.0);
        let j = e.step(0.05, 0.0, RideAction::Camera).junction.unwrap();
        assert_eq!(j.node, 2);
        assert!((j.distance_m - 75.0).abs() < 1e-6);
        let north = j.exits.iter().position(|x| x.segment == 2).unwrap();
        e.press(RideAction::SelectExit(north as i32));
        ride_until(&mut e, |_, e| e.debug().segment >= 2);
        assert_eq!(e.debug().segment, 2);
    }

    #[test]
    fn long_time_steps_cross_several_nodes_without_losing_distance() {
        let mut e = engine(split_road(), 0, 0.0);
        e.v = 30.0;
        let snap = e.step(6.0, 200.0, RideAction::Camera);
        // 80 m of Long Rd, the rest on the continuation.
        assert_eq!(e.debug().segment, 3);
        assert!((e.debug().at_m - (snap.distance - 80.0)).abs() < 1e-6);
    }

    #[test]
    fn profile_ahead_follows_the_chosen_exit() {
        let mut e = engine(split_road(), 0, 0.0);
        let straight = e.profile_ahead(150.0, 10.0);
        let road = e.road_ahead(150.0, 10.0);
        let [x, y, h] = road[3];
        let there = e.place_ahead(30.0).unwrap().position;
        assert_eq!((road.len(), [x, y], h), (16, there, straight[3][1]));
        assert_eq!(straight.len(), 16);
        let j = e.step(0.05, 0.0, RideAction::Camera).junction.unwrap();
        let north = j.exits.iter().position(|x| x.segment == 2).unwrap();
        e.press(RideAction::SelectExit(north as i32));
        assert_eq!(e.profile_ahead(150.0, 10.0).len(), 16);
    }

    /// West arm into a four-arm one-way ring travelled clockwise.
    fn ring() -> AreaPack {
        let ring_tags = || SegmentTags {
            one_way: true,
            roundabout: true,
            ..Default::default()
        };
        let (w, n, ea, s) = ([-20.0, 0.0], [0.0, 20.0], [20.0, 0.0], [0.0, -20.0]);
        let arm = |a: [f64; 2], b: [f64; 2]| vec![a, b];
        area(
            vec![
                w,
                n,
                ea,
                s,
                [-220.0, 0.0],
                [0.0, 220.0],
                [220.0, 0.0],
                [0.0, -220.0],
            ],
            vec![
                (4, 0, arm([-220.0, 0.0], w), named("West Rd")),
                (0, 1, arm(w, n), ring_tags()),
                (1, 2, arm(n, ea), ring_tags()),
                (2, 3, arm(ea, s), ring_tags()),
                (3, 0, arm(s, w), ring_tags()),
                (1, 5, arm(n, [0.0, 220.0]), named("North Rd")),
                (2, 6, arm(ea, [220.0, 0.0]), named("East Rd")),
                (3, 7, arm(s, [0.0, -220.0]), named("South Rd")),
            ],
            |_| 0.0,
        )
    }

    #[test]
    fn roundabout_lists_exits_in_order_and_rides_to_the_chosen_one() {
        let mut e = engine(ring(), 0, 100.0);
        let j = e.step(0.05, 0.0, RideAction::Camera).junction.unwrap();
        assert!(j.roundabout);
        let names: Vec<_> = j.exits.iter().map(|x| x.name.clone().unwrap()).collect();
        assert_eq!(names, ["North Rd", "East Rd", "South Rd", "West Rd"]);
        assert_eq!(j.default_exit, 1, "straight over is the default");
        e.press(RideAction::SelectExit(2));
        ride_until(&mut e, |_, e| e.debug().segment >= 5);
        assert_eq!(e.debug().segment, 7);
    }

    #[test]
    fn the_roads_ahead_say_where_traffic_goes_one_way() {
        let e = engine(ring(), 0, 100.0);
        let ways = e.ways_ahead(300.0, 10.0);
        let found: Vec<_> = ways.iter().map(|w| (w.id, w.one_way)).collect();
        // Half way round, and straight on, as it will be ridden.
        assert_eq!(found, [(0, false), (1, true), (2, true), (6, false)]);
        assert_eq!((ways[0].from, ways[1].from), (0, 11));
        assert!(ways[3].from < e.road_ahead(300.0, 10.0).len());
        // By the exit chosen, before it and on it.
        let mut e = engine(ring(), 0, 100.0);
        e.step(0.05, 0.0, RideAction::Camera);
        e.press(RideAction::SelectExit(2));
        for on in [0, 1, 2, 3] {
            ride_until(&mut e, |_, e| e.debug().segment == on);
            assert_eq!(e.ways_ahead(300.0, 10.0).last().unwrap().id, 7);
        }
    }

    #[test]
    fn roundabout_default_goes_straight_over() {
        let mut e = engine(ring(), 0, 100.0);
        ride_until(&mut e, |_, e| e.debug().segment >= 5);
        assert_eq!(e.debug().segment, 6);
    }
    /// A staggered crossroads: a side road joins from the left, and 20 m on
    /// another leaves to the right.
    fn staggered() -> AreaPack {
        area(
            vec![
                [0.0, 0.0],
                [200.0, 0.0],
                [220.0, 0.0],
                [400.0, 0.0],
                [200.0, 150.0],
                [220.0, -150.0],
            ],
            vec![
                (0, 1, vec![[0.0, 0.0], [200.0, 0.0]], named("Main")),
                (1, 2, vec![[200.0, 0.0], [220.0, 0.0]], named("Main")),
                (2, 3, vec![[220.0, 0.0], [400.0, 0.0]], named("Main")),
                (
                    1,
                    4,
                    vec![[200.0, 0.0], [200.0, 150.0]],
                    named("North Lane"),
                ),
                (
                    2,
                    5,
                    vec![[220.0, 0.0], [220.0, -150.0]],
                    named("South Lane"),
                ),
            ],
            |_| 0.0,
        )
    }

    fn area_of_a_road_with_a_stub() -> AreaPack {
        area(
            vec![[0.0, 0.0], [200.0, 0.0], [200.0, 20.0], [600.0, 0.0]],
            vec![
                (0, 1, vec![[0.0, 0.0], [200.0, 0.0]], named("Main")),
                (1, 2, vec![[200.0, 0.0], [200.0, 20.0]], named("Drive")),
                (1, 3, vec![[200.0, 0.0], [600.0, 0.0]], named("Main")),
            ],
            |_| 0.0,
        )
    }

    fn names(view: &JunctionView) -> Vec<&str> {
        view.exits
            .iter()
            .map(|e| e.name.as_deref().unwrap_or(""))
            .collect()
    }

    #[test]
    fn offset_crossroads_offers_every_way_from_the_first_junction() {
        let area = staggered();
        let ch = nav::choices(&area.graph, 0, Dir::Forward);
        let shown: Vec<_> = ch.iter().map(|c| c.exit()).collect();
        let segs: Vec<_> = shown
            .iter()
            .filter(|e| !e.uturn)
            .map(|e| e.segment)
            .collect();
        assert_eq!(segs, vec![2, 4, 3], "straight, then right, then left");
        assert!(
            (shown[1].dev_deg + 90.0).abs() < 1.0,
            "right of the approach"
        );
    }

    #[test]
    fn picking_the_far_turn_takes_it() {
        for (want, seg) in [("South Lane", 4), ("North Lane", 3), ("Main", 2)] {
            let mut e = engine(staggered(), 0, 120.0);
            let view = e.step(0.05, 200.0, RideAction::Camera).junction.unwrap();
            let i = names(&view).iter().position(|&n| n == want).unwrap();
            e.press(RideAction::SelectExit(i as i32));
            for _ in 0..600 {
                e.step(0.05, 200.0, RideAction::Camera);
                if e.seg == seg {
                    break;
                }
            }
            assert_eq!(e.seg, seg, "{want}");
        }
    }

    /// Ride until home, or fail; the roads taken.
    fn ride_home(e: &mut Engine) -> Vec<(SegmentId, Dir)> {
        let mut taken = vec![(e.seg, e.dir)];
        for _ in 0..20_000 {
            let snap = e.step(0.05, 200.0, RideAction::Camera);
            if taken.last() != Some(&(e.seg, e.dir)) {
                taken.push((e.seg, e.dir));
            }
            let home = snap.home.expect("still going home");
            if home.done {
                assert_eq!(home.remaining_m, 0.0);
                return taken;
            }
        }
        panic!("never got home: {taken:?}");
    }

    #[test]
    fn take_me_home_goes_round_or_turns_back_whichever_is_shorter() {
        // Out along the main road, home behind: turn round and go back.
        let area = staggered();
        let mut e = Engine::new(
            RideConfig::default(),
            area.clone(),
            Start {
                segment: 0,
                dir: Dir::Forward,
                at_m: 50.0,
            },
        );
        for _ in 0..20 * 45 {
            e.step(0.05, 200.0, RideAction::Camera);
        }
        assert_ne!(e.seg, 0);
        e.press(RideAction::GoHome);
        let taken = ride_home(&mut e);
        assert_eq!(taken.last(), Some(&(0, Dir::Reverse)));
        assert!((e.at_m - 50.0).abs() < 15.0, "{}", e.at_m);

        // A stub is no better a place to turn than the road itself.
        let mut area = area_of_a_road_with_a_stub();
        area.home = Some(crate::area::Home {
            position: [50.0, 0.0],
            segment: 0,
            at_m: 50.0,
        });
        let mut e = engine(area, 0, 150.0);
        e.press(RideAction::GoHome);
        let taken = ride_home(&mut e);
        assert_eq!(taken, [(0, Dir::Forward), (0, Dir::Reverse)]);

        // A roundabout is quicker than turning in the road.
        let mut area = ring();
        area.home = Some(crate::area::Home {
            position: [0.0, 0.0],
            segment: 0,
            at_m: 100.0,
        });
        let mut e = engine(area, 0, 150.0);
        e.press(RideAction::GoHome);
        let taken = ride_home(&mut e);
        assert_eq!(
            taken,
            [0, 1, 2, 3, 4, 0]
                .map(|s| {
                    let last = s == 0;
                    (s, if last { Dir::Reverse } else { Dir::Forward })
                })
                .into_iter()
                .enumerate()
                .map(|(i, l)| if i == 0 { (0, Dir::Forward) } else { l })
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn choosing_another_way_home_is_respected() {
        let mut area = staggered();
        area.home = Some(crate::area::Home {
            position: [390.0, 0.0],
            segment: 2,
            at_m: 170.0,
        });
        let mut e = engine(area, 0, 50.0);
        e.press(RideAction::GoHome);
        let (planned, way) = e.way_home();
        assert_eq!(way.unwrap().legs.len(), 3);
        // Up North Lane instead: a dead end, so back again and home.
        let view = e.step(0.05, 200.0, RideAction::Camera).junction.unwrap();
        let north = names(&view)
            .iter()
            .position(|&n| n == "North Lane")
            .unwrap();
        e.press(RideAction::SelectExit(north as i32));
        let taken = ride_home(&mut e);
        assert!(taken.contains(&(3, Dir::Forward)) && taken.contains(&(3, Dir::Reverse)));
        assert_eq!(taken.last(), Some(&(2, Dir::Forward)));
        assert!(e.way_home().0 > planned);

        // A U-turn is not undone on the spot, and the key calls it all off.
        let mut e = engine(staggered(), 0, 50.0);
        e.step(0.05, 200.0, RideAction::Camera);
        e.press(RideAction::GoHome);
        e.press(RideAction::GoHome);
        let snap = e.step(0.05, 200.0, RideAction::Camera);
        assert!(snap.home.is_none() && snap.route.is_none());
    }
}
