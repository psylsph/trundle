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
use crate::graph::{Dir, NodeId, SegmentId};
use crate::nav::{self, Exit, LOCK_M, LOOKAHEAD_M, Route};
use crate::physics;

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

/// Where the ride starts.
#[derive(Clone, Copy, Debug)]
pub struct Start {
    pub segment: SegmentId,
    pub dir: Dir,
    pub at_m: f64,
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
    pub junction: Option<JunctionView>,
    pub trainer: TrainerStatus,
}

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
    chosen: Option<usize>,
    route: Option<Route>,
    #[allow(dead_code)] // "take me home" routing lands with Stage 4 (§7.4)
    want_home: bool,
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
            chosen: None,
            route: None,
            want_home: false,
            feel: FeelPipeline::new(),
            trainer: TrainerStatus::default(),
            elev_ema_m,
            override_grade_pct: None,
        }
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
                &self.cfg.rider,
                self.v,
                grade_pct / 100.0,
                self.power,
                brake_n,
            ),
            segment: self.seg,
            at_m: self.at_m,
            paused: self.paused,
            braking: self.braking,
        }
    }

    /// A precomputed route ("take me home", a GPX ride): preselects each
    /// turn; choosing another exit overrides it (build plan §8).
    pub fn set_route(&mut self, route: Route) {
        self.route = Some(route);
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
        self.apply_route_preselect();
        self.integrate(dt, power_w);
        self.arrive_if_needed();
        self.update_feel(dt);
        self.update_cadence();
        self.snapshot(junction)
    }

    fn apply(&mut self, action: RideAction) {
        match action {
            RideAction::Pause => self.paused = true,
            RideAction::Resume => self.paused = false,
            RideAction::Brake(b) => self.braking = b,
            RideAction::Camera => {}
            RideAction::GoHome => self.want_home = true,
            RideAction::SelectExit(i) => {
                if let Some(view) = self.junction_view()
                    && !view.locked
                    && i >= 0
                    && (i as usize) < view.exits.len()
                {
                    self.chosen = Some(i as usize);
                }
            }
            RideAction::UTurn => {
                if self.distance_to_node() <= LOCK_M
                    && let Some(view) = self.junction_view()
                    && let Some(idx) = view.exits.iter().position(|e| e.uturn)
                {
                    self.chosen = Some(idx);
                } else if self.distance_to_node() > LOCK_M {
                    // U-turn in place, mid-road.
                    self.dir = self.dir.flipped();
                }
            }
            RideAction::Teleport { segment, at_m } => {
                if let Some(seg) = self.area.graph.segment(segment) {
                    self.seg = segment;
                    self.at_m = at_m.clamp(0.0, seg.length_m());
                    self.chosen = None;
                }
            }
        }
    }

    fn apply_route_preselect(&mut self) {
        if !self.want_home || self.chosen.is_some() {
            return;
        }
        let Some(route) = self.route.clone() else {
            return;
        };
        let Some(view) = self.junction_view() else {
            return;
        };
        if view.locked {
            return;
        }
        if let Some(idx) = route.preselect(self.seg, &view.exits) {
            self.chosen = Some(idx);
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
        self.v = physics::step(
            &self.cfg.rider,
            self.v,
            dt,
            grade_pct / 100.0,
            power_w,
            brake_n,
        );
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

    /// Crossing a node: take the chosen exit, or the default continuation —
    /// which at a dead end is the U-turn, so dead ends turn round on their
    /// own (build plan §8).
    fn arrive_if_needed(&mut self) {
        let Some(seg) = self.area.graph.segment(self.seg) else {
            return;
        };
        let len = seg.length_m();
        let (reached, overshoot) = match self.dir {
            Dir::Forward => (self.at_m >= len, self.at_m - len),
            Dir::Reverse => (self.at_m <= 0.0, -self.at_m),
        };
        if !reached {
            return;
        }
        let ranked = nav::exits(&self.area.graph, self.seg, self.dir, self.at_m);
        if ranked.is_empty() {
            // Isolated segment: hold at the node.
            self.at_m = len.min(self.at_m.max(0.0));
            return;
        }
        let idx = self.chosen.unwrap_or(0).min(ranked.len() - 1);
        let exit = &ranked[idx];
        self.seg = exit.segment;
        self.dir = exit.dir;
        self.chosen = None;
        let new_len = self
            .area
            .graph
            .segment(exit.segment)
            .map(|s| s.length_m())
            .unwrap_or(0.0);
        self.at_m = match exit.dir {
            Dir::Forward => overshoot.min(new_len),
            Dir::Reverse => (new_len - overshoot).max(0.0),
        };
    }

    fn update_feel(&mut self, dt: f64) {
        let look = self.v * self.cfg.feel.lookahead_s;
        let true_pct = match self.override_grade_pct {
            Some(pct) => pct,
            None => self
                .area
                .gradient_ahead(self.seg, self.dir, self.at_m, look),
        };
        let target = true_pct * self.cfg.feel.scale();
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

    fn distance_to_node(&self) -> f64 {
        nav::distance_to_node(&self.area.graph, self.seg, self.dir, self.at_m)
    }

    fn junction_view(&self) -> Option<JunctionView> {
        let d = self.distance_to_node();
        if d > LOOKAHEAD_M {
            return None;
        }
        let seg = self.area.graph.segment(self.seg)?;
        let node = match self.dir {
            Dir::Forward => seg.to,
            Dir::Reverse => seg.from,
        };
        let exits = nav::exits(&self.area.graph, self.seg, self.dir, self.at_m);
        Some(JunctionView {
            node,
            exits,
            chosen: self.chosen,
            locked: nav::is_locked(d),
            distance_m: d,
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
            junction,
            trainer: self.trainer.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
        let mut e = engine(flat(), 0, 0.0);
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

    #[test]
    fn route_preselects_turns_for_take_me_home() {
        let mut e = engine(t_area(), 0, 50.0);
        e.set_route(Route {
            steps: vec![crate::nav::RouteStep {
                segment: 0,
                exit_segment: 3,
            }],
        });
        e.step(0.05, 100.0, RideAction::GoHome);
        for _ in 0..400 {
            e.step(0.05, 100.0, RideAction::Camera);
        }
        assert_eq!(e.seg, 3, "route preselected Close");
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
        // Slider 100 % doubles the target (§4).
        let s2 = FeelSettings {
            slider_pct: 100.0,
            ..Default::default()
        };
        assert!((s2.scale() - 2.0).abs() < 1e-12);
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
        // Slider at 50 % means scale 1.0 (§7), so scaled equals true.
        assert_eq!(d.scaled_grade_pct, d.true_grade_pct);
        assert!((-10.0..=10.0).contains(&d.sent_grade_pct));
        assert!(d.forces.net().is_finite());
        assert!(d.at_m >= 0.0);
    }
}
