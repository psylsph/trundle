//! `company` — who else is on the road: riding friends who keep you company,
//! and the ghost of an earlier ride. Pure and deterministic, like the engine;
//! the engine does not know either of them exists.

use serde::{Deserialize, Serialize};

use crate::config::RiderParams;
use crate::engine::{Engine, Snapshot};
use crate::gpx::{Matched, Route};
use crate::graph::Graph;
use crate::pace;
use crate::physics;
use crate::surface::Surface;

/// One other rider, as the screens draw them.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Companion {
    pub name: String,
    pub ghost: bool,
    /// BNG metres.
    pub position: [f64; 2],
    /// Radians, CCW from east.
    pub heading: f64,
    /// Metres ahead of the rider; behind is negative.
    pub ahead_m: f64,
    /// Ghosts: seconds the rider is ahead; behind is negative.
    pub lead_s: Option<f64>,
    /// Ghosts: the rider has finished, and `lead_s` is the result.
    pub finished: bool,
    /// Riding in a close group on the road, each in their own place.
    pub close: bool,
    /// What they are saying just now.
    pub says: Option<String>,
}

/// A friend further off than this eases up, or digs in, to stay together: on
/// the road, and off it, where everyone picks their own way.
const CLOSE_M: [f64; 2] = [5.0, 20.0];
/// By this far they are doing so for all they are worth.
const FAR_M: [f64; 2] = [40.0, 80.0];
/// This far off is worth a remark.
const APART_M: [f64; 2] = [30.0, 80.0];
/// They never fall further behind than this.
const TETHER_M: f64 = 150.0;
/// Where each of a group matching the rider's pace rides: metres ahead. Most are
/// in front, where they can be seen; no two are close enough to touch.
const PLACES_M: [f64; 5] = [7.0, 10.5, -4.0, 14.0, -7.5];
/// On the road they ride two abreast, wheel to wheel. The screens put the first
/// and fourth in the rider's own line, and the others beside it.
const ROAD_PLACES_M: [f64; 5] = [4.0, 4.3, -3.0, 7.0, 7.3];
/// Slower than this the rider is standing still, m/s, and so does everyone else:
/// those behind come up first, to this far back.
const STANDING: f64 = 0.5;
const STOPS_BEHIND_M: f64 = 3.0;
/// They drift this far about it, each in their own time, so they look alive.
const DRIFT_M: [f64; 2] = [0.2, 0.8];
const DRIFT_S: f64 = 23.0;
/// How hard they close a gap (m/s for each metre), at most how much quicker or
/// slower than the rider, and how sharply they can change speed (m/s²).
const CLOSING: f64 = 0.25;
const CLOSING_MAX: f64 = 2.5;
const SURGE: f64 = 1.5;
/// Brakes are quicker than legs, m/s².
const BRAKES: f64 = 4.0;
/// The most wind one rider keeps off another right behind them, how soon that
/// fades with the gap (metres), and where it ends.
const DRAFT: f64 = 0.35;
const DRAFT_FADES_M: f64 = 6.0;
const DRAFT_ENDS_M: f64 = 20.0;
const BIKE_M: f64 = 1.75;
/// What each further rider in front adds, and the most a group can do.
const DRAFT_MORE: f64 = 0.25;
const DRAFT_MOST: f64 = 0.4;
/// How long a remark stays up, and the least time between two.
const SAY_S: f64 = 6.0;
const QUIET_S: f64 = 25.0;
/// A climb is worth a remark from this gradient, and over below the second.
const CLIMB_PCT: f64 = 4.0;
const CREST_PCT: f64 = 1.0;

/// Who can be asked along.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Pace {
    Easy,
    Steady,
    Brisk,
    /// The rider's own, whatever that is.
    Match,
}

/// What prompts a friend to speak.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cue {
    Start,
    Climb,
    Crest,
    Junction,
    Dropped,
    Waiting,
    Distance,
}

impl Pace {
    /// The name of the friend in place `i`; each has their own.
    pub fn name(self, i: usize) -> &'static str {
        match self {
            Pace::Easy => "Robin",
            Pace::Steady => "Alex",
            Pace::Brisk => "Jo",
            Pace::Match => ["Robin", "Alex", "Jo", "Sam", "Kit"][i % PLACES_M.len()],
        }
    }

    /// The watts they hold, unless they go by the rider's pace.
    pub fn power_w(self) -> Option<f64> {
        match self {
            Pace::Easy => Some(120.0),
            Pace::Steady => Some(170.0),
            Pace::Brisk => Some(220.0),
            Pace::Match => None,
        }
    }

    /// Where the friend in place `i` lines up: metres ahead.
    fn lines_up_m(self, i: usize) -> f64 {
        match self {
            Pace::Match => ROAD_PLACES_M[i % PLACES_M.len()],
            _ => 4.0 + 3.0 * i as f64,
        }
    }

    fn lines(self, cue: Cue) -> &'static [&'static str] {
        use Cue::*;
        use Pace::*;
        match (self, cue) {
            (Easy, Start) => &["No rush today. Let's enjoy it."],
            (Steady, Start) => &["Ready when you are. Nice and even."],
            (Brisk, Start) => &["Right, let's get the legs going."],
            (Easy, Climb) => &[
                "Here's a hill. Little gear, no heroics.",
                "Up we go, gently.",
            ],
            (Steady, Climb) => &[
                "Climb coming. Settle in and hold it.",
                "Steady up this one.",
            ],
            (Brisk, Climb) => &["Hill! See you at the top.", "Come on, up and over."],
            (Easy, Crest) => &[
                "That's the top. Well ridden.",
                "Lovely. Get your breath back.",
            ],
            (Steady, Crest) => &["Over the top. Keep it rolling.", "Good climb, that."],
            (Brisk, Crest) => &["Top! Don't stop now.", "Over it. Big gear."],
            (Easy, Junction) => &["Which way? I'm easy.", "You pick, I'll follow."],
            (Steady, Junction) => &["Junction coming up. Your call.", "Which way do you fancy?"],
            (Brisk, Junction) => &["Quick, which way?", "Your turn to choose."],
            (Easy, Dropped) => &["Go on, I'll catch you up!", "You're flying. Wait for me!"],
            (Steady, Dropped) => &["You've got a gap. I'm coming.", "Ease up a touch?"],
            (Brisk, Dropped) => &["Oh, it's like that, is it?", "Hang on, I'm chasing!"],
            (Easy, Waiting) => &["I'll sit up for you.", "Take your time."],
            (Steady, Waiting) => &["Easing off. Come across to me.", "No hurry, I'll wait."],
            (Brisk, Waiting) => &["Come on, slowcoach!", "I'll soft-pedal till you're on."],
            (Easy, Distance) => &[
                "That's another five. How are the legs?",
                "Time for a drink.",
            ],
            (Steady, Distance) => &["Five more done. Good pace.", "Remember to drink."],
            (Brisk, Distance) => &["Five more in the bag!", "Drink, then we go again."],
            (Match, Start) => &["You set the pace. We're with you."],
            (Match, Climb) => &[
                "Hill coming. We'll climb at your pace.",
                "Up we go, all together.",
                "Your speed up this one. Nobody gets dropped.",
            ],
            (Match, Crest) => &[
                "That's the top. All still here?",
                "Nice climb, everyone.",
                "Over the top together.",
            ],
            (Match, Junction) => &[
                "Which way? We'll follow.",
                "Junction coming up. You choose.",
                "Left, right? You lead.",
            ],
            (Match, Dropped) => &["Coming back to you!", "Wait for us!"],
            (Match, Waiting) => &["We'll wait for you.", "Easing up. Come on across."],
            (Match, Distance) => &[
                "Five more done. This is a good group.",
                "Everyone remember to drink.",
                "Another five. Legs all right?",
            ],
        }
    }
}

#[derive(Clone, Debug)]
struct Friend {
    pace: Pace,
    v: f64,
    ahead_m: f64,
    /// Remarks made, to work through the lines in turn.
    said: usize,
}

impl Friend {
    /// Watts just now: their own pace, bent to stay with the rider.
    fn effort_w(&self, power_w: f64, off_road: usize) -> f64 {
        let (close, far) = (CLOSE_M[off_road], FAR_M[off_road]);
        let apart = ((self.ahead_m.abs() - close) / (far - close)).clamp(0.0, 1.0);
        let effort = if self.ahead_m > 0.0 {
            1.0 - 0.8 * apart
        } else {
            1.0 + 0.6 * apart
        };
        power_w * effort
    }
}

/// Friends riding along. They go wherever the rider goes, so all each needs is
/// how far ahead they are; the ground under them comes from the engine.
#[derive(Clone, Debug)]
pub struct Friends {
    friends: Vec<Friend>,
    rider: RiderParams,
    /// Where the rider has been: distance, position, heading.
    trail: Vec<(f64, [f64; 2], f64)>,
    /// Who is speaking, the words, and seconds left of them.
    saying: Option<(usize, &'static str, f64)>,
    quiet_s: f64,
    /// Whose turn it is to speak.
    turn: usize,
    climbing: bool,
    at_junction: bool,
    /// Distance of the next remark about distance.
    next_mark_m: f64,
    started: bool,
    on_road: bool,
    /// Seconds ridden, for the drift within a group.
    ridden_s: f64,
}

/// Metres between points kept of where the rider has been.
const TRAIL_STEP_M: f64 = 2.0;
/// The ride's distance is remarked on this often.
const MARK_M: f64 = 5000.0;

impl Friends {
    /// `rider` is the rider's own weight and drag, so equal watts are equal
    /// speed.
    pub fn new(paces: &[Pace], rider: RiderParams) -> Self {
        let friends = paces.iter().enumerate().map(|(i, &pace)| Friend {
            pace,
            v: 0.0,
            // Lined up, not in a heap.
            ahead_m: pace.lines_up_m(i),
            // A group shares its lines, so each starts at a different one.
            said: i,
        });
        Self {
            friends: friends.collect(),
            rider,
            trail: Vec::new(),
            saying: None,
            quiet_s: 0.0,
            turn: 0,
            climbing: false,
            at_junction: false,
            next_mark_m: MARK_M,
            started: false,
            on_road: true,
            ridden_s: 0.0,
        }
    }

    /// Move everyone on by `dt`, after the engine has moved the rider to
    /// `snap`. Not called while the ride is paused: they wait too.
    pub fn step(&mut self, dt: f64, engine: &Engine, snap: &Snapshot) {
        self.remember(snap);
        self.ridden_s += dt;
        let off_road = usize::from(!snap.surface.is_paved());
        self.on_road = off_road == 0;
        for i in 0..self.friends.len() {
            let Some(power_w) = self.friends[i].pace.power_w() else {
                self.keep_place(i, dt, snap.speed, off_road);
                continue;
            };
            let ahead_m = self.friends[i].ahead_m;
            let (grade_pct, surface) = match engine.place_ahead(ahead_m.max(0.0)) {
                Some(there) => (there.grade_pct, there.surface),
                None => (0.0, Surface::Paved),
            };
            let f = &mut self.friends[i];
            // Never off without the rider.
            let to_come = -f.ahead_m - STOPS_BEHIND_M - 2.0 * i as f64;
            if snap.speed < STANDING && to_come <= f.v * f.v / (2.0 * BRAKES) {
                f.v = (f.v - BRAKES * dt).max(0.0);
                f.ahead_m += (f.v - snap.speed) * dt;
                continue;
            }
            let was = f.v;
            let free = physics::step(
                &self.rider.on(surface),
                f.v,
                dt,
                grade_pct / 100.0,
                f.effort_w(power_w, off_road),
                0.0,
            );
            // Behind, they brake where the rider does, near enough.
            let safe = engine.safe_speed(ahead_m.max(0.0), free);
            f.v = pace::brake(f.v, free, safe, surface, dt);
            // Far enough in front, they sit up until the rider is with them; at
            // the end of the tether behind, they go at the rider's speed.
            if f.ahead_m >= FAR_M[off_road] && f.v > snap.speed {
                f.v = (was - BRAKES * dt).max(snap.speed).min(f.v);
            } else if f.ahead_m <= -TETHER_M && f.v < snap.speed {
                f.v = snap.speed;
            }
            f.ahead_m += (f.v - snap.speed) * dt;
        }
        self.talk(dt, snap);
    }

    /// One of a group: the rider's speed, bent to hold their place in it. Going
    /// by speed, not watts, keeps the group whole on any hill at any effort.
    fn keep_place(&mut self, i: usize, dt: f64, speed: f64, off_road: usize) {
        let f = &mut self.friends[i];
        let swing = (self.ridden_s / DRIFT_S + i as f64 * 0.37) * std::f64::consts::TAU;
        let place = [ROAD_PLACES_M, PLACES_M][off_road][i % PLACES_M.len()]
            + DRIFT_M[off_road] * swing.sin();
        let closing = ((place - f.ahead_m) * CLOSING).clamp(-CLOSING_MAX, CLOSING_MAX);
        // Nobody creeps about while the rider stands still.
        let want = if speed < STANDING {
            0.0
        } else {
            (speed + closing).max(0.0)
        };
        f.v += (want - f.v).clamp(-BRAKES * dt, SURGE * dt);
        f.ahead_m += (f.v - speed) * dt;
    }

    /// The share of the wind that those just in front keep off the rider.
    pub fn shelter(&self) -> f64 {
        let each = self.friends.iter().map(|f| f.ahead_m - BIKE_M);
        let near = each.filter(|gap| (-0.5..DRAFT_ENDS_M).contains(gap));
        let shares = near.map(|gap| DRAFT * (-gap.max(0.0) / DRAFT_FADES_M).exp());
        let (best, all) = shares.fold((0.0f64, 0.0), |(best, all), s| (best.max(s), all + s));
        (best + DRAFT_MORE * (all - best)).min(DRAFT_MOST)
    }

    fn remember(&mut self, snap: &Snapshot) {
        let last = self.trail.last().copied();
        // Turned round, or put down elsewhere: everyone is alongside again.
        let broken = last.is_some_and(|(d, p, h)| {
            let moved = (snap.position[0] - p[0]).hypot(snap.position[1] - p[1]);
            (snap.heading - h).cos() < -0.9 || moved > (snap.distance - d).abs() + 25.0
        });
        if broken {
            self.trail.clear();
            for (i, f) in self.friends.iter_mut().enumerate() {
                f.ahead_m = f.pace.lines_up_m(i);
                f.v = snap.speed;
            }
        }
        if broken || last.is_none_or(|(d, ..)| snap.distance - d >= TRAIL_STEP_M) {
            self.trail
                .push((snap.distance, snap.position, snap.heading));
            let keep = ((TETHER_M + 20.0) / TRAIL_STEP_M) as usize;
            if self.trail.len() > 2 * keep {
                self.trail.drain(..self.trail.len() - keep);
            }
        }
    }

    fn talk(&mut self, dt: f64, snap: &Snapshot) {
        if let Some((_, _, left)) = &mut self.saying {
            *left -= dt;
            if *left <= 0.0 {
                self.saying = None;
            }
        }
        self.quiet_s -= dt;

        let was_climbing = self.climbing;
        self.climbing = snap.gradient_ahead > if was_climbing { CREST_PCT } else { CLIMB_PCT };
        let was_at_junction = self.at_junction;
        self.at_junction = snap
            .junction
            .as_ref()
            .is_some_and(|j| !j.dead_end && j.chosen.is_none());
        let mark = snap.distance >= self.next_mark_m;
        if mark {
            self.next_mark_m = (snap.distance / MARK_M).floor() * MARK_M + MARK_M;
        }
        let apart = APART_M[usize::from(!self.on_road)];
        let far = |sign: f64| self.friends.iter().position(|f| f.ahead_m * sign > apart);

        // The most useful remark wins; the rest go unsaid.
        let cue = if !self.started && snap.speed > 1.0 {
            self.started = true;
            Some((None, Cue::Start))
        } else if self.at_junction && !was_at_junction {
            Some((None, Cue::Junction))
        } else if self.climbing && !was_climbing {
            Some((None, Cue::Climb))
        } else if was_climbing && !self.climbing {
            Some((None, Cue::Crest))
        } else if mark {
            Some((None, Cue::Distance))
        } else if let Some(i) = far(-1.0) {
            Some((Some(i), Cue::Dropped))
        } else {
            far(1.0).map(|i| (Some(i), Cue::Waiting))
        };
        let Some((who, cue)) = cue.filter(|_| self.quiet_s <= 0.0) else {
            return;
        };
        let who = who.unwrap_or(self.turn % self.friends.len().max(1));
        let Some(f) = self.friends.get_mut(who) else {
            return;
        };
        let lines = f.pace.lines(cue);
        self.saying = Some((who, lines[f.said % lines.len()], SAY_S));
        f.said += 1;
        self.turn += 1;
        self.quiet_s = QUIET_S;
    }

    pub fn companions(&self, engine: &Engine) -> Vec<Companion> {
        // Before anyone has moved, the ride so far is where the rider stands.
        let (position, heading) = engine.pose();
        let stood = (0.0, position, heading);
        let first = self.trail.first().copied().unwrap_or(stood);
        let here = self.trail.last().copied().unwrap_or(stood);
        let all = self.friends.iter().enumerate().filter_map(|(i, f)| {
            let (position, heading) = if f.ahead_m >= 0.0 {
                let there = engine.place_ahead(f.ahead_m)?;
                (there.position, there.heading)
            } else {
                let at = here.0 + f.ahead_m;
                let i = self.trail.partition_point(|t| t.0 < at);
                let b = self.trail.get(i).copied().unwrap_or(here);
                if i == 0 {
                    // Further back than the ride goes: straight back from its start.
                    let (from, p, h) = first;
                    let back = from - at;
                    ([p[0] - back * h.cos(), p[1] - back * h.sin()], h)
                } else {
                    let a = self.trail[i - 1];
                    let t = ((at - a.0) / (b.0 - a.0).max(0.01)).clamp(0.0, 1.0);
                    let mix = |k: usize| a.1[k] + (b.1[k] - a.1[k]) * t;
                    ([mix(0), mix(1)], b.2)
                }
            };
            let says = self.saying.filter(|s| s.0 == i).map(|s| s.1.to_string());
            Some(Companion {
                name: f.pace.name(i).into(),
                ghost: false,
                position,
                heading,
                ahead_m: f.ahead_m,
                lead_s: None,
                finished: false,
                close: f.pace == Pace::Match && self.on_road,
                says,
            })
        });
        all.collect()
    }
}

/// An earlier ride, raced along its own route.
#[derive(Clone, Debug)]
pub struct Ghost {
    /// Ride time, metres of the route ridden, and position; time and distance
    /// never go down.
    points: Vec<(f64, f64, [f64; 2])>,
    /// The lead when the rider finished, which is the result.
    result_s: Option<f64>,
}

impl Ghost {
    /// `ride` is the earlier ride, a time and a position each second, and
    /// `route` that ride fitted to this graph. Measuring both riders along the
    /// same line makes the gap mean something.
    pub fn new(graph: &Graph, route: &Matched, ride: &[(f64, [f64; 2])]) -> Option<Self> {
        let mut follow = Route::new(route, graph);
        let (mut points, mut gone, mut from) = (Vec::new(), 0.0f64, ride.first()?.1);
        let mut heading = ride
            .iter()
            .find(|(_, p)| (p[0] - from[0]).hypot(p[1] - from[1]) > 2.0)
            .map(|(_, p)| (p[1] - from[1]).atan2(p[0] - from[0]))?;
        for &(t, p) in ride {
            let (dx, dy) = (p[0] - from[0], p[1] - from[1]);
            if dx.hypot(dy) > 1.0 {
                heading = dy.atan2(dx);
                from = p;
            }
            if let Some((segment, dir, at_m)) = graph.locate(p, heading, 5.0) {
                follow.follow(graph, (segment, dir), at_m);
                let status = follow.status(graph, at_m);
                if status.on_route {
                    gone = gone.max(status.gone_m);
                }
            }
            points.push((t, gone, p));
        }
        Some(Self {
            points,
            result_s: None,
        })
    }

    /// The ghost at ride time `t`, against a rider `gone_m` along the route.
    /// `done` is true once the rider has finished it.
    pub fn at(&mut self, t: f64, gone_m: f64, done: bool) -> Option<Companion> {
        let i = self.points.partition_point(|p| p.0 < t);
        let b = self.points.get(i).or(self.points.last())?;
        let a = self.points.get(i.wrapping_sub(1)).unwrap_or(b);
        let share = ((t - a.0) / (b.0 - a.0).max(0.01)).clamp(0.0, 1.0);
        let mix = |x: f64, y: f64| x + (y - x) * share;
        let position = [mix(a.2[0], b.2[0]), mix(a.2[1], b.2[1])];
        // Which way they are going: over the next few seconds, or as they
        // arrived.
        let far = |p: &&(f64, f64, [f64; 2])| (p.2[0] - a.2[0]).hypot(p.2[1] - a.2[1]) > 1.0;
        let (before, after) = self.points.split_at(i.min(self.points.len()));
        let (from, to) = match after.iter().find(far) {
            Some(next) => (a.2, next.2),
            None => (before.iter().rev().find(far).map_or(a.2, |p| p.2), a.2),
        };
        let lead = self.time_at(gone_m) - t;
        if done && self.result_s.is_none() {
            self.result_s = Some(lead);
        }
        Some(Companion {
            name: "Ghost".into(),
            ghost: true,
            position,
            heading: (to[1] - from[1]).atan2(to[0] - from[0]),
            ahead_m: mix(a.1, b.1) - gone_m,
            lead_s: Some(self.result_s.unwrap_or(lead)),
            finished: done,
            close: false,
            says: None,
        })
    }

    /// The rider has reached the end, so the result will not change.
    pub fn finished(&self) -> bool {
        self.result_s.is_some()
    }

    /// When the ghost passed `gone_m`.
    fn time_at(&self, gone_m: f64) -> f64 {
        let i = self.points.partition_point(|p| p.1 < gone_m);
        let Some(b) = self.points.get(i).or(self.points.last()) else {
            return 0.0;
        };
        let a = self.points.get(i.wrapping_sub(1)).unwrap_or(b);
        let share = ((gone_m - a.1) / (b.1 - a.1).max(0.01)).clamp(0.0, 1.0);
        a.0 + (b.0 - a.0) * share
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::area::{AreaPack, SegmentProfile};
    use crate::engine::{RideAction, RideConfig, Start};
    use crate::gpx::match_track;
    use crate::graph::{Dir, Segment, SegmentTags};

    /// One straight road east, level and then climbing at 6 %.
    fn road(length: f64) -> AreaPack {
        let n = (length / 100.0) as usize;
        let points: Vec<[f64; 2]> = (0..=n).map(|i| [100.0 * i as f64, 0.0]).collect();
        let half = length / 2.0;
        let mut g = Graph::new();
        g.add_node(points[0]);
        g.add_node(points[n]);
        let profile = SegmentProfile {
            elev_m: points
                .iter()
                .map(|p| (p[0] - half).max(0.0) * 0.06)
                .collect(),
            grade_pct: points
                .iter()
                .map(|p| if p[0] < half { 0.0 } else { 6.0 })
                .collect(),
        };
        g.add_segment(Segment {
            id: 0,
            from: 0,
            to: 1,
            points,
            tags: SegmentTags::default(),
        });
        g.finish();
        AreaPack::new(g, vec![profile], None).unwrap()
    }

    fn engine(area: AreaPack) -> Engine {
        let start = Start {
            segment: 0,
            dir: Dir::Forward,
            at_m: 20.0,
        };
        Engine::new(RideConfig::default(), area, start)
    }

    /// Ride `seconds` at `power_w` with friends; every remark, and the end.
    fn ride(paces: &[Pace], power_w: f64, seconds: u32) -> (Friends, Engine, Vec<String>) {
        let mut engine = engine(road(20_000.0));
        let mut friends = Friends::new(paces, RiderParams::default());
        let mut heard: Vec<String> = Vec::new();
        for _ in 0..seconds * 20 {
            let snap = engine.step(0.05, power_w, RideAction::Camera);
            friends.step(0.05, &engine, &snap);
            for c in friends.companions(&engine) {
                if let Some(says) = c.says
                    && heard.last() != Some(&says)
                {
                    heard.push(says);
                }
            }
        }
        (friends, engine, heard)
    }

    #[test]
    fn friends_stay_within_sight_whoever_is_stronger() {
        for power_w in [60.0, 170.0, 400.0] {
            let (friends, engine, heard) = ride(&[Pace::Easy, Pace::Brisk], power_w, 900);
            let all = friends.companions(&engine);
            assert_eq!(all.len(), 2);
            for c in all {
                assert!(
                    c.ahead_m <= FAR_M[0] + 5.0 && c.ahead_m >= -TETHER_M - 1.0,
                    "{power_w} W: {c:?}"
                );
                let x = engine.pose().0[0];
                assert!(
                    (c.position[0] - x - c.ahead_m).abs() < 3.0,
                    "{c:?}, rider {x}"
                );
            }
            assert!(heard.len() > 1, "{heard:?}");
        }
    }

    #[test]
    fn everyone_waits_until_you_pedal_and_when_you_stop() {
        let all = [Pace::Easy, Pace::Steady, Pace::Brisk, Pace::Match];
        let mut engine = engine(road(20_000.0));
        let mut friends = Friends::new(&all, RiderParams::default());
        let places = |f: &Friends| f.friends.iter().map(|f| f.ahead_m).collect::<Vec<_>>();
        let lined_up = places(&friends);
        let mut go = |friends: &mut Friends, power_w: f64, seconds: u32| {
            for _ in 0..seconds * 20 {
                let snap = engine.step(0.05, power_w, RideAction::Camera);
                friends.step(0.05, &engine, &snap);
            }
        };
        go(&mut friends, 0.0, 60);
        assert_eq!(places(&friends), lined_up);
        assert!(friends.saying.is_none());

        // Rolling to a stop, nobody rides off, or on once the rider stands.
        go(&mut friends, 170.0, 60);
        assert!(friends.friends.iter().all(|f| f.v > 3.0));
        go(&mut friends, 0.0, 400);
        let stood = places(&friends);
        assert!(friends.friends.iter().all(|f| f.v == 0.0), "{friends:?}");
        assert!(stood.iter().all(|m| *m < FAR_M[0] + 10.0), "{stood:?}");
        go(&mut friends, 0.0, 60);
        assert_eq!(places(&friends), stood);

        // Those left behind come up to the rider, and stop there.
        friends.friends[0].ahead_m = -60.0;
        go(&mut friends, 0.0, 60);
        let back = friends.friends[0].ahead_m;
        assert!((-5.0..-1.0).contains(&back), "{back}");
    }

    #[test]
    fn a_friend_at_the_same_pace_rides_alongside() {
        let (friends, engine, _) = ride(&[Pace::Steady], 170.0, 600);
        let c = &friends.companions(&engine)[0];
        assert!(c.ahead_m.abs() < 2.0 * CLOSE_M[0], "{c:?}");
    }

    #[test]
    fn a_group_matches_whatever_pace_you_ride() {
        // The road climbs from 1.5 km.
        let mut engine = engine(road(3000.0));
        let mut group = Friends::new(&[Pace::Match; 5], RiderParams::default());
        let mut spoke = std::collections::BTreeSet::new();
        let mut check = |group: &Friends, engine: &Engine, within: f64| {
            let all = group.companions(engine);
            assert_eq!(all.len(), 5);
            let x = engine.pose().0[0];
            for (c, place) in all.iter().zip(ROAD_PLACES_M) {
                assert!((c.ahead_m - place).abs() < within, "{place}: {c:?}");
                // Drawn where they say they are, from before the start.
                assert!((c.position[0] - x - c.ahead_m).abs() < 3.0, "{c:?}, {x}");
                if c.says.is_some() {
                    spoke.insert(c.name.clone());
                }
            }
            let names: std::collections::BTreeSet<_> = all.iter().map(|c| &c.name).collect();
            assert_eq!(names.len(), 5, "a name each");
        };
        check(&group, &engine, 0.1);
        // Gentle, hard, a sprint, stopped, then gently up the hill.
        for (power_w, seconds) in [
            (90.0, 60),
            (280.0, 60),
            (700.0, 10),
            (0.0, 120),
            (150.0, 90),
        ] {
            for _ in 0..20 * seconds {
                let snap = engine.step(0.05, power_w, RideAction::Camera);
                group.step(0.05, &engine, &snap);
                check(&group, &engine, 12.0);
            }
            if power_w > 0.0 && power_w < 700.0 {
                check(&group, &engine, 2.5);
            }
        }
        assert!(spoke.len() > 1, "{spoke:?}");
    }

    #[test]
    fn those_in_front_keep_the_wind_off() {
        let (alone, ..) = ride(&[], 200.0, 60);
        assert_eq!(alone.shelter(), 0.0);
        let (one, with_one, _) = ride(&[Pace::Match], 200.0, 60);
        let (five, ..) = ride(&[Pace::Match; 5], 200.0, 60);
        assert!((0.2..0.3).contains(&one.shelter()), "{}", one.shelter());
        assert!(five.shelter() > one.shelter() && five.shelter() <= DRAFT_MOST);

        // The same watts go further out of the wind.
        let mut engine = engine(road(20_000.0));
        engine.set_shelter(one.shelter());
        for _ in 0..60 * 20 {
            engine.step(0.05, 200.0, RideAction::Camera);
        }
        assert!(engine.pose().0[0] > with_one.pose().0[0] + 10.0);
    }

    #[test]
    fn friends_talk_about_the_road_but_not_all_the_time() {
        let (_, _, heard) = ride(&[Pace::Steady], 170.0, 1800);
        assert_eq!(heard[0], Pace::Steady.lines(Cue::Start)[0]);
        let climb = Pace::Steady.lines(Cue::Climb);
        assert!(
            heard.iter().any(|h| climb.contains(&h.as_str())),
            "{heard:?}"
        );
        assert!(heard.len() < 1800 / QUIET_S as usize, "{}", heard.len());
    }

    #[test]
    fn turning_round_brings_everyone_with_you() {
        let mut engine = engine(road(20_000.0));
        let mut friends = Friends::new(&[Pace::Brisk], RiderParams::default());
        for i in 0..20 * 600 {
            let turn = i == 20 * 500;
            let action = if turn {
                RideAction::UTurn
            } else {
                RideAction::Camera
            };
            let snap = engine.step(0.05, 100.0, action);
            friends.step(0.05, &engine, &snap);
        }
        let c = &friends.companions(&engine)[0];
        let ([x, _], heading) = engine.pose();
        assert!(heading.cos() < -0.9 && c.heading.cos() < -0.9);
        // Ahead of someone going west is further west.
        assert!(
            (x - c.position[0] - c.ahead_m).abs() < 3.0,
            "{c:?}, rider {x}"
        );
    }

    /// The same road at `power_w`: time and position each second.
    fn log(area: &AreaPack, power_w: f64, seconds: u32) -> Vec<(f64, [f64; 2])> {
        let mut engine = engine(area.clone());
        (1..=seconds * 20)
            .map(|i| (i, engine.step(0.05, power_w, RideAction::Camera).position))
            .filter(|(i, _)| i % 20 == 0)
            .map(|(i, p)| (f64::from(i) / 20.0, p))
            .collect()
    }

    #[test]
    fn a_ghost_leads_by_what_it_was_quicker() {
        let area = road(6000.0);
        let old = log(&area, 200.0, 500);
        let track: Vec<_> = old.iter().map(|s| s.1).collect();
        let route = match_track(&area.graph, &track).unwrap();
        let mut ghost = Ghost::new(&area.graph, &route, &old).unwrap();

        // Racing yourself is a dead heat.
        for &(t, p) in old.iter().step_by(50) {
            let gone = p[0] - route.start_at_m;
            let g = ghost.at(t, gone, false).unwrap();
            assert!(
                g.lead_s.unwrap().abs() < 0.5 && g.ahead_m.abs() < 3.0,
                "{t}: {g:?}"
            );
        }
        // Where it was ten seconds before, you are ten seconds behind.
        let (t, p) = old[300];
        let gone = p[0] - route.start_at_m;
        let g = ghost.at(t + 10.0, gone, false).unwrap();
        assert!(
            (g.lead_s.unwrap() + 10.0).abs() < 0.5 && g.ahead_m > 10.0,
            "{g:?}"
        );
        assert!(g.heading.abs() < 0.1);

        // Home and waiting, still facing the way it came in.
        let end = old.last().unwrap();
        let g = ghost.at(end.0 + 60.0, gone, false).unwrap();
        assert!(g.heading.abs() < 0.1 && g.position == end.1);

        // Once over the line the result stands.
        let far = end.1[0] - route.start_at_m;
        let won = ghost.at(end.0 - 20.0, far, true).unwrap().lead_s.unwrap();
        assert!((won - 20.0).abs() < 3.0, "{won}");
        assert_eq!(
            ghost.at(end.0 + 500.0, far, true).unwrap().lead_s,
            Some(won)
        );
    }
}
