//! `stretch` — climbs and sprints picked out of earlier rides, and the rider's
//! best time on each to race. Pure: rides in, stretches and times out.
//!
//! ("Segment" is a piece of road in the graph, so these are stretches.)
//!
//! The first ride over a stretch settles where it starts and ends, so times
//! can be compared. Places are metres on the grid, never numbers of roads,
//! which change whenever a map is built again.

use serde::Serialize;

use crate::company::Companion;
use crate::graph::Graph;

/// Between the points of a stretch's line, metres.
const STEP_M: f64 = 10.0;
/// The least that is a climb: how long, how high, how steep.
const CLIMB_M: f64 = 300.0;
const CLIMB_GAIN_M: f64 = 15.0;
const CLIMB_GRADE: f64 = 0.03;
/// A climb has gone on as long as it keeps up with a slope of this, give or
/// take so many metres of height: a dip or a level stretch does not end it.
const KEEP_GRADE: f64 = 0.02;
const DIP_M: f64 = 6.0;
/// A sprint is this many steps long, on the flat and near enough straight.
const SPRINT_STEPS: usize = 30;
const SPRINT_RISE_M: f64 = 3.0;
const STRAIGHT: f64 = 0.985;
/// Shorter rides are not looked through for a sprint.
const RIDE_M: f64 = 3000.0;
/// Further from the line than this is on another road.
pub const OFF_M: f64 = 15.0;
/// Going back over ground, or ridden and covered differing, by more than this
/// is turning round, skipping ahead or a way of their own.
const ASTRAY_M: f64 = 30.0;
/// The start is announced from this far off.
pub const NOTICE_M: f64 = 200.0;
/// The result stays up this long, seconds.
const RESULT_S: f64 = 12.0;

/// Where a rider was, and when.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub t_s: f64,
    /// Distance ridden.
    pub gone_m: f64,
    /// BNG metres.
    pub at: [f64; 2],
    pub elev_m: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Climb,
    Sprint,
}

/// A climb or a sprint, one way along the road.
#[derive(Clone, Debug, PartialEq)]
pub struct Stretch {
    pub kind: Kind,
    /// A point every [`STEP_M`].
    line: Vec<[f64; 2]>,
    pub gain_m: f64,
}

/// One time along a stretch: seconds from its start at each point of its line.
#[derive(Clone, Debug, PartialEq)]
pub struct Effort(Vec<f64>);

impl Effort {
    pub fn time_s(&self) -> f64 {
        self.0.last().copied().unwrap_or(0.0)
    }

    fn time_at(&self, at_m: f64) -> f64 {
        let (i, share) = split(at_m, self.0.len());
        self.0[i] + (self.0[i + 1] - self.0[i]) * share
    }

    fn at_m(&self, t_s: f64) -> f64 {
        let i = self.0.partition_point(|&t| t <= t_s);
        if i == 0 {
            return 0.0;
        }
        let Some(next) = self.0.get(i) else {
            return (self.0.len() - 1) as f64 * STEP_M;
        };
        let from = self.0[i - 1];
        ((i - 1) as f64 + (t_s - from) / (next - from).max(1e-6)) * STEP_M
    }
}

/// The step that `at_m` is in, and how far through it; there are `points`.
fn split(at_m: f64, points: usize) -> (usize, f64) {
    let last = points.saturating_sub(2);
    let i = ((at_m / STEP_M).max(0.0) as usize).min(last);
    (i, (at_m / STEP_M - i as f64).clamp(0.0, 1.0))
}

fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    (b[0] - a[0]).hypot(b[1] - a[1])
}

fn mix(a: f64, b: f64, share: f64) -> f64 {
    a + (b - a) * share
}

fn between(a: &Point, b: &Point, share: f64) -> Point {
    Point {
        t_s: mix(a.t_s, b.t_s, share),
        gone_m: mix(a.gone_m, b.gone_m, share),
        at: [mix(a.at[0], b.at[0], share), mix(a.at[1], b.at[1], share)],
        elev_m: mix(a.elev_m, b.elev_m, share),
    }
}

/// How far along the line `a`–`b` a place is, as a share, and how far off it.
fn beside(a: [f64; 2], b: [f64; 2], p: [f64; 2]) -> (f64, f64) {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let square = (dx * dx + dy * dy).max(1e-9);
    let share = ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / square;
    let off = ((p[0] - a[0]) * dy - (p[1] - a[1]) * dx).abs() / square.sqrt();
    (share, off)
}

/// The rider was put down elsewhere between these two.
fn skipped(a: &Point, b: &Point) -> bool {
    b.gone_m < a.gone_m || dist(a.at, b.at) > b.gone_m - a.gone_m + 25.0
}

impl Stretch {
    pub fn length_m(&self) -> f64 {
        (self.line.len() - 1) as f64 * STEP_M
    }

    pub fn start(&self) -> [f64; 2] {
        self.line[0]
    }

    /// A point every [`STEP_M`] metres, start and end included.
    pub fn line(&self) -> &[[f64; 2]] {
        &self.line
    }

    /// Where it starts and ends, and the way the road runs there, radians.
    pub fn ends(&self) -> [([f64; 2], f64); 2] {
        [0.0, self.length_m()].map(|at_m| self.place(at_m))
    }

    fn of(kind: Kind, points: &[Point]) -> Self {
        Self {
            kind,
            line: points.iter().map(|p| p.at).collect(),
            gain_m: points[points.len() - 1].elev_m - points[0].elev_m,
        }
    }

    fn place(&self, at_m: f64) -> ([f64; 2], f64) {
        let (i, share) = split(at_m, self.line.len());
        let (a, b) = (self.line[i], self.line[i + 1]);
        (
            [mix(a[0], b[0], share), mix(a[1], b[1], share)],
            (b[1] - a[1]).atan2(b[0] - a[0]),
        )
    }

    /// Whether part of `other`, more than `share`, lies along this the same way.
    fn covers(&self, other: &Stretch, share: f64) -> bool {
        let along = other.line.windows(2).filter(|o| {
            self.line.windows(2).any(|s| {
                let same_way = (s[1][0] - s[0][0]) * (o[1][0] - o[0][0])
                    + (s[1][1] - s[0][1]) * (o[1][1] - o[0][1]);
                dist(s[0], o[0]) < OFF_M && same_way > 0.0
            })
        });
        along.count() as f64 > share * (other.line.len() - 1) as f64
    }

    /// The moment of crossing the start, the right way.
    fn started(&self, from: &Point, to: &Point) -> Option<Point> {
        let (start, next) = (self.line[0], self.line[1]);
        // Nearly every start is nowhere near.
        if (start[0] - to.at[0]).abs() > 60.0 || (start[1] - to.at[1]).abs() > 60.0 {
            return None;
        }
        let (a, _) = beside(start, next, from.at);
        let (b, _) = beside(start, next, to.at);
        if a > 0.0 || b <= 0.0 || skipped(from, to) {
            return None;
        }
        let at = between(from, to, -a / (b - a));
        (dist(at.at, start) <= OFF_M).then_some(at)
    }

    /// Every time a ride went the whole way along this.
    pub fn efforts(&self, ride: &[Point]) -> Vec<Effort> {
        let mut found = Vec::new();
        let mut run: Option<Run> = None;
        for w in ride.windows(2) {
            // Crossing the start again is a new attempt.
            if let Some(start) = self.started(&w[0], &w[1]) {
                run = Some(Run::new(start));
            }
            match run.as_mut().map(|r| r.go(self, &w[1])) {
                Some(Went::Finished(effort)) => {
                    found.push(effort);
                    run = None;
                }
                Some(Went::Astray) => run = None,
                Some(Went::On) | None => {}
            }
        }
        found
    }

    /// The name of the road that most of it is on.
    pub fn road(&self, graph: &Graph) -> Option<String> {
        let mut tally: Vec<(&str, usize)> = Vec::new();
        for &p in self.line.iter().step_by(3) {
            let near = graph.within(p, OFF_M);
            let nearest = near.iter().min_by(|a, b| a.2.total_cmp(&b.2));
            let name = nearest
                .and_then(|n| graph.segment(n.0))
                .and_then(|s| s.tags.name.as_deref());
            let Some(name) = name else { continue };
            match tally.iter_mut().find(|t| t.0 == name) {
                Some(t) => t.1 += 1,
                None => tally.push((name, 1)),
            }
        }
        let most = tally.iter().rev().max_by_key(|t| t.1)?;
        Some(most.0.to_string())
    }
}

/// On the way along a stretch.
#[derive(Clone, Debug)]
struct Run {
    last: Point,
    start: Point,
    at_m: f64,
    times: Vec<f64>,
}

enum Went {
    On,
    Astray,
    Finished(Effort),
}

impl Run {
    fn new(start: Point) -> Self {
        Self {
            last: start,
            start,
            at_m: 0.0,
            times: vec![0.0],
        }
    }

    fn go(&mut self, stretch: &Stretch, to: &Point) -> Went {
        let line = &stretch.line;
        let pieces = line.len() - 1;
        let moved = dist(self.last.at, to.at);
        // Only near where they were, for roads that pass close by themselves.
        let lo = ((self.at_m - ASTRAY_M) / STEP_M).max(0.0) as usize;
        let hi = (((self.at_m + moved + ASTRAY_M) / STEP_M) as usize + 1).min(pieces);
        let nearest = (lo.min(hi - 1)..hi)
            .map(|i| {
                let (share, off) = beside(line[i], line[i + 1], to.at);
                // Past the last point is past the end.
                let most = if i + 1 == pieces { f64::INFINITY } else { 1.0 };
                let kept = share.clamp(0.0, most);
                let off = off.hypot((share - kept) * STEP_M);
                ((i as f64 + kept) * STEP_M, off)
            })
            .min_by(|a, b| a.1.total_cmp(&b.1));
        let Some((at_m, off)) = nearest else {
            return Went::Astray;
        };
        let ridden = to.gone_m - self.start.gone_m;
        // Lines cut corners, so a long stretch is allowed more.
        let slack = ASTRAY_M + at_m * 0.05;
        if off > OFF_M || (ridden - at_m).abs() > slack || at_m < self.at_m - ASTRAY_M {
            return Went::Astray;
        }
        while self.times.len() <= pieces && self.times.len() as f64 * STEP_M <= at_m {
            let mark = self.times.len() as f64 * STEP_M;
            let share = ((mark - self.at_m) / (at_m - self.at_m).max(1e-9)).clamp(0.0, 1.0);
            let t = mix(self.last.t_s, to.t_s, share) - self.start.t_s;
            self.times.push(t);
        }
        self.at_m = self.at_m.max(at_m);
        self.last = *to;
        if self.times.len() > pieces {
            return Went::Finished(Effort(std::mem::take(&mut self.times)));
        }
        Went::On
    }
}

/// The ride with a point every [`STEP_M`], in pieces wherever it skipped.
fn evenly(ride: &[Point]) -> Vec<Vec<Point>> {
    let mut all = Vec::new();
    let mut piece: Vec<Point> = ride.first().copied().into_iter().collect();
    for w in ride.windows(2) {
        if skipped(&w[0], &w[1]) {
            all.push(std::mem::replace(&mut piece, vec![w[1]]));
            continue;
        }
        while let Some(last) = piece.last() {
            let next = last.gone_m + STEP_M;
            if next > w[1].gone_m {
                break;
            }
            let share = (next - w[0].gone_m) / (w[1].gone_m - w[0].gone_m).max(1e-9);
            let mut p = between(&w[0], &w[1], share.clamp(0.0, 1.0));
            // Exactly, or rounding could add up.
            p.gone_m = next;
            piece.push(p);
        }
    }
    all.push(piece);
    all
}

fn climbs(piece: &[Point]) -> Vec<Stretch> {
    // Height gained over a steady slope: up while climbing, down otherwise.
    let score = |i: usize| piece[i].elev_m - i as f64 * STEP_M * KEEP_GRADE;
    let mut found = Vec::new();
    let (mut low, mut high) = (0, 0);
    let mut close = |low: usize, high: usize| {
        let long = (high - low) as f64 * STEP_M;
        let gain = piece[high].elev_m - piece[low].elev_m;
        if long >= CLIMB_M && gain >= CLIMB_GAIN_M && gain >= long * CLIMB_GRADE {
            found.push(Stretch::of(Kind::Climb, &piece[low..=high]));
        }
    };
    for i in 1..piece.len() {
        if score(i) > score(high) {
            high = i;
        } else if score(i) < score(low) || score(high) - score(i) > DIP_M {
            close(low, high);
            (low, high) = (i, i);
        }
    }
    if !piece.is_empty() {
        close(low, high);
    }
    found
}

/// The fastest straight, flat bit of a ride.
fn sprint(pieces: &[Vec<Point>]) -> Option<Stretch> {
    let all = pieces.iter().flat_map(|p| p.windows(SPRINT_STEPS + 1));
    all.filter(|w| {
        let heights = w.iter().map(|p| p.elev_m);
        let high = heights.clone().fold(f64::NEG_INFINITY, f64::max);
        let low = heights.fold(f64::INFINITY, f64::min);
        let long = SPRINT_STEPS as f64 * STEP_M;
        high - low <= SPRINT_RISE_M && dist(w[0].at, w[SPRINT_STEPS].at) >= long * STRAIGHT
    })
    .min_by(|a, b| {
        let took = |w: &[Point]| w[SPRINT_STEPS].t_s - w[0].t_s;
        took(a).total_cmp(&took(b))
    })
    .map(|w| Stretch::of(Kind::Sprint, w))
}

/// A stretch, and every time along it.
#[derive(Clone, Debug)]
pub struct Known {
    pub stretch: Stretch,
    /// Which ride, by its place in the list given, and how it went.
    pub efforts: Vec<(usize, Effort)>,
}

impl Known {
    pub fn best(&self) -> Option<&(usize, Effort)> {
        self.efforts
            .iter()
            .min_by(|a, b| a.1.time_s().total_cmp(&b.1.time_s()))
    }
}

/// The climbs and sprints in `rides`, oldest first.
pub fn known(rides: &[Vec<Point>]) -> Vec<Known> {
    let mut found: Vec<Stretch> = Vec::new();
    for ride in rides {
        let pieces = evenly(ride);
        for climb in pieces.iter().flat_map(|p| climbs(p)) {
            let mut same = found.iter().filter(|f| f.kind == Kind::Climb);
            if !same.any(|f| f.covers(&climb, 0.3) || climb.covers(f, 0.3)) {
                found.push(climb);
            }
        }
        if ride.last().is_none_or(|p| p.gone_m < RIDE_M) {
            continue;
        }
        if let Some(sprint) = sprint(&pieces) {
            let mut same = found.iter().filter(|f| f.kind == Kind::Sprint);
            if !same.any(|f| f.covers(&sprint, 0.0)) {
                found.push(sprint);
            }
        }
    }
    let timed = found.into_iter().map(|stretch| {
        let efforts = rides
            .iter()
            .enumerate()
            .flat_map(|(i, ride)| stretch.efforts(ride).into_iter().map(move |e| (i, e)))
            .collect();
        Known { stretch, efforts }
    });
    timed.filter(|k| !k.efforts.is_empty()).collect()
}

/// What to call each: after its road, with a number where a road has several.
pub fn names(all: &[Known], graph: &Graph) -> Vec<String> {
    let mut used: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let name = |k: &Known| {
        let kind = match k.stretch.kind {
            Kind::Climb => "Climb",
            Kind::Sprint => "Sprint",
        };
        let road = k.stretch.road(graph);
        let name = format!("{} {kind}", road.as_deref().unwrap_or("Unnamed"));
        let n = used.entry(name.clone()).or_default();
        *n += 1;
        if *n > 1 { format!("{name} {n}") } else { name }
    };
    all.iter().map(name).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    Ahead,
    On,
    Done,
}

/// What the ride screen shows of a stretch.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct View {
    pub name: String,
    pub kind: Kind,
    pub phase: Phase,
    pub length_m: f64,
    pub gain_m: f64,
    /// To the start when ahead, else to the end.
    pub left_m: f64,
    /// So far, or the result.
    pub time_s: f64,
    /// The time to beat.
    pub best_s: f64,
    /// Seconds the rider is ahead of it; behind is negative.
    pub lead_s: f64,
}

#[derive(Clone, Debug)]
struct Course {
    name: String,
    stretch: Stretch,
    best: Effort,
}

/// The stretches there are to race on a ride.
#[derive(Clone, Debug, Default)]
pub struct Races {
    courses: Vec<Course>,
    last: Option<Point>,
    run: Option<(usize, Run)>,
    /// The last result, and when to take it down.
    result: Option<(View, f64)>,
}

impl Races {
    /// The best time on each stretch that starts on a road of `graph`.
    pub fn new(all: Vec<Known>, graph: &Graph) -> Self {
        let names = names(&all, graph);
        let courses = std::iter::zip(all, names)
            .filter(|(k, _)| !graph.within(k.stretch.start(), OFF_M).is_empty())
            .filter_map(|(k, name)| {
                let best = k.best()?.1.clone();
                Some(Course {
                    name,
                    stretch: k.stretch,
                    best,
                })
            });
        Self {
            courses: courses.collect(),
            ..Self::default()
        }
    }

    /// What there is to race: its name and the stretch itself.
    pub fn all(&self) -> impl Iterator<Item = (&str, &Stretch)> {
        self.courses.iter().map(|c| (c.name.as_str(), &c.stretch))
    }

    /// Give up the one under way: it would not be a fair time.
    pub fn stop(&mut self) {
        (self.last, self.run, self.result) = (None, None, None);
    }

    /// The rider is at `now`, with `road` in front, a point every `step_m`.
    pub fn step(&mut self, now: Point, road: &[[f64; 3]], step_m: f64) -> Option<View> {
        let last = self.last.replace(now).unwrap_or(now);
        if self.run.is_none() {
            let crossed = |c: &Course| c.stretch.started(&last, &now);
            let mut all = self.courses.iter().enumerate();
            self.run = all.find_map(|(i, c)| Some((i, Run::new(crossed(c)?))));
        }
        if let Some((i, run)) = &mut self.run {
            let i = *i;
            let course = &mut self.courses[i];
            let went = run.go(&course.stretch, &now);
            let view = |phase, at_m: f64, time_s: f64, best: &Effort| View {
                name: course.name.clone(),
                kind: course.stretch.kind,
                phase,
                length_m: course.stretch.length_m(),
                gain_m: course.stretch.gain_m,
                left_m: course.stretch.length_m() - at_m,
                time_s,
                best_s: best.time_s(),
                lead_s: best.time_at(at_m) - time_s,
            };
            match went {
                Went::On => {
                    self.result = None;
                    let t = now.t_s - run.start.t_s;
                    return Some(view(Phase::On, run.at_m, t, &course.best));
                }
                Went::Finished(effort) => {
                    let long = course.stretch.length_m();
                    let result = view(Phase::Done, long, effort.time_s(), &course.best);
                    if effort.time_s() < course.best.time_s() {
                        course.best = effort;
                    }
                    self.result = Some((result, now.t_s + RESULT_S));
                    self.run = None;
                }
                Went::Astray => self.run = None,
            }
        }
        if let Some((view, until)) = &self.result
            && now.t_s < *until
        {
            return Some(view.clone());
        }
        self.result = None;
        self.ahead(road, step_m)
    }

    /// The next one to start along the road ahead.
    fn ahead(&self, road: &[[f64; 3]], step_m: f64) -> Option<View> {
        let near = road.windows(2).enumerate();
        let mut near = near.take_while(|(i, _)| *i as f64 * step_m <= NOTICE_M);
        near.find_map(|(i, w)| {
            let point = |p: [f64; 3], k: usize| Point {
                t_s: 0.0,
                gone_m: (i + k) as f64 * step_m,
                at: [p[0], p[1]],
                elev_m: p[2],
            };
            let (a, b) = (point(w[0], 0), point(w[1], 1));
            let (c, at) = self
                .courses
                .iter()
                .find_map(|c| Some((c, c.stretch.started(&a, &b)?)))?;
            Some(View {
                name: c.name.clone(),
                kind: c.stretch.kind,
                phase: Phase::Ahead,
                length_m: c.stretch.length_m(),
                gain_m: c.stretch.gain_m,
                left_m: at.gone_m,
                time_s: 0.0,
                best_s: c.best.time_s(),
                lead_s: 0.0,
            })
        })
    }

    /// The rider's best, riding the one under way.
    pub fn rival(&self) -> Option<Companion> {
        let (i, run) = self.run.as_ref()?;
        let course = &self.courses[*i];
        let t = run.last.t_s - run.start.t_s;
        let at_m = course.best.at_m(t);
        let (position, heading) = course.stretch.place(at_m);
        Some(Companion {
            name: "Your Best".into(),
            ghost: true,
            position,
            heading,
            ahead_m: at_m - run.at_m,
            lead_s: Some(course.best.time_at(run.at_m) - t),
            finished: false,
            close: false,
            says: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::{Segment, SegmentTags};

    /// A road along y = 0: flat for 2 km, 500 m at 5 %, flat again to 5 km.
    fn height(x: f64) -> f64 {
        100.0 + (x - 2000.0).clamp(0.0, 500.0) * 0.05
    }

    /// A second apart, from `x0` to `x1`, at the speed for each place.
    fn ride(x0: f64, x1: f64, speed: impl Fn(f64) -> f64) -> Vec<Point> {
        let way = (x1 - x0).signum();
        let mut x = x0;
        let mut out = Vec::new();
        while (x1 - x) * way > 0.0 {
            out.push(Point {
                t_s: out.len() as f64,
                gone_m: (x - x0).abs(),
                at: [x, 0.0],
                elev_m: height(x),
            });
            x += speed(x) * way;
        }
        out
    }

    fn steady(v: f64) -> Vec<Point> {
        ride(0.0, 5000.0, move |_| v)
    }

    fn graph() -> Graph {
        let mut g = Graph::new();
        let (from, to) = (g.add_node([0.0, 0.0]), g.add_node([5000.0, 0.0]));
        g.add_segment(Segment {
            id: 0,
            from,
            to,
            points: (0..=1000).map(|i| [f64::from(i) * 5.0, 0.0]).collect(),
            tags: SegmentTags {
                name: Some("Mill Lane".into()),
                ..SegmentTags::default()
            },
        });
        g.finish();
        g
    }

    /// Ride `ride` in ticks against `races`; every view, and the rival with it.
    fn race(races: &mut Races, ride: &[Point]) -> Vec<(View, Option<Companion>)> {
        let mut seen = Vec::new();
        for w in ride.windows(2) {
            for k in 0..20 {
                let now = between(&w[0], &w[1], f64::from(k) / 20.0);
                let road: Vec<_> = (0..60)
                    .map(|i| [now.at[0] + f64::from(i) * 5.0, 0.0, 0.0])
                    .collect();
                if let Some(view) = races.step(now, &road, 5.0) {
                    seen.push((view, races.rival()));
                }
            }
        }
        seen
    }

    #[test]
    fn a_ride_has_its_climb_and_its_fastest_flat() {
        // Quickest between 3.5 and 4 km.
        let r = ride(0.0, 5000.0, |x| {
            if (3500.0..4000.0).contains(&x) {
                12.0
            } else {
                7.0
            }
        });
        let all = known(&[r]);
        assert_eq!(all.len(), 2);
        let climb = &all[0].stretch;
        assert_eq!(climb.kind, Kind::Climb);
        assert!((climb.start()[0] - 2000.0).abs() <= 10.0);
        assert!((climb.length_m() - 500.0).abs() <= 20.0);
        assert!((climb.gain_m - 25.0).abs() < 1.0);
        let sprint = &all[1].stretch;
        assert_eq!((sprint.kind, sprint.length_m()), (Kind::Sprint, 300.0));
        assert!((3490.0..3720.0).contains(&sprint.start()[0]));
        assert!((all[1].efforts[0].1.time_s() - 25.0).abs() < 0.5);
        assert_eq!(
            names(&all, &graph()),
            ["Mill Lane Climb", "Mill Lane Sprint"]
        );
    }

    #[test]
    fn later_rides_add_times_not_stretches_and_the_quickest_is_the_best() {
        let all = known(&[steady(5.0), steady(8.0), steady(6.0)]);
        let climbs: Vec<_> = all
            .iter()
            .filter(|k| k.stretch.kind == Kind::Climb)
            .collect();
        assert_eq!(climbs.len(), 1);
        assert_eq!(climbs[0].efforts.len(), 3);
        let (which, best) = climbs[0].best().unwrap();
        assert_eq!(*which, 1);
        let long = climbs[0].stretch.length_m();
        assert!((best.time_s() - long / 8.0).abs() < 0.3);
    }

    #[test]
    fn neither_going_down_nor_part_of_the_way_nor_skipping_counts() {
        let all = known(&[steady(6.0)]);
        let climb = &all[0].stretch;
        assert_eq!(climb.kind, Kind::Climb);
        assert!(climb.efforts(&ride(5000.0, 0.0, |_| 9.0)).is_empty());
        assert!(climb.efforts(&ride(2200.0, 5000.0, |_| 6.0)).is_empty());
        assert!(climb.efforts(&ride(0.0, 2300.0, |_| 6.0)).is_empty());
        // Put down 200 m further on, halfway up.
        let mut skip = steady(6.0);
        for p in skip.iter_mut().filter(|p| p.at[0] > 2200.0) {
            p.at[0] += 200.0;
        }
        assert!(climb.efforts(&skip).is_empty());
        // Going back for something and coming up again: once.
        let mut twice = ride(0.0, 2300.0, |_| 6.0);
        for more in [ride(2300.0, 1900.0, |_| 6.0), ride(1900.0, 5000.0, |_| 6.0)] {
            let last = *twice.last().unwrap();
            twice.extend(more.into_iter().skip(1).map(|p| Point {
                t_s: p.t_s + last.t_s,
                gone_m: p.gone_m + last.gone_m,
                ..p
            }));
        }
        let efforts = climb.efforts(&twice);
        assert_eq!(efforts.len(), 1);
        assert!((efforts[0].time_s() - climb.length_m() / 6.0).abs() < 0.5);
    }

    #[test]
    fn a_dip_does_not_end_a_climb_and_a_bump_is_not_one() {
        let line = |h: &dyn Fn(f64) -> f64| -> Vec<Point> {
            (0..=250)
                .map(|i| f64::from(i) * 10.0)
                .map(|x| Point {
                    t_s: x / 5.0,
                    gone_m: x,
                    at: [x, 0.0],
                    elev_m: h(x),
                })
                .collect()
        };
        // Up 20, down 2, up 20.
        let dip = |x: f64| {
            x.min(400.0) * 0.05 - (x - 400.0).clamp(0.0, 50.0) * 0.04
                + (x - 450.0).clamp(0.0, 400.0) * 0.05
        };
        let found = climbs(&evenly(&line(&dip))[0]);
        assert_eq!(found.len(), 1);
        assert!((found[0].gain_m - 38.0).abs() < 1.0);
        let bump = |x: f64| x.min(150.0) * 0.08;
        assert!(climbs(&evenly(&line(&bump))[0]).is_empty());
    }

    #[test]
    fn a_race_is_announced_run_against_the_best_and_then_becomes_it() {
        let g = graph();
        let climbs = |rides: &[Vec<Point>]| {
            let mut all = known(rides);
            all.retain(|k| k.stretch.kind == Kind::Climb);
            all
        };
        let mut races = Races::new(climbs(&[steady(5.0)]), &g);
        let seen = race(&mut races, &steady(8.0));
        let of = |p| seen.iter().filter(move |s| s.0.phase == p);
        let first = &of(Phase::Ahead).next().unwrap().0;
        assert_eq!(first.name, "Mill Lane Climb");
        assert!((first.left_m - 200.0).abs() < 10.0, "{}", first.left_m);
        // Quicker than the best, so ahead of it by more and more.
        let on: Vec<_> = of(Phase::On).collect();
        let halfway = &on[on.len() / 2];
        assert!(halfway.0.lead_s > 10.0);
        let rival = halfway.1.as_ref().unwrap();
        assert!(rival.ghost && rival.ahead_m < -50.0);
        assert!((rival.position[0] - 2000.0 - (halfway.0.time_s * 5.0)).abs() < 15.0);
        let done = &of(Phase::Done).next().unwrap().0;
        assert!((done.time_s - done.length_m / 8.0).abs() < 0.1);
        assert!((done.lead_s - (done.best_s - done.time_s)).abs() < 1e-6);
        assert!(of(Phase::Done).count() < 13 * 20, "taken down again");
        // Next time round, that is the one to beat.
        let again = race(&mut races, &steady(8.0));
        let done = again.iter().find(|s| s.0.phase == Phase::Done).unwrap();
        assert!(done.0.lead_s.abs() < 0.1);
    }

    #[test]
    fn a_race_off_this_map_is_left_out() {
        let far: Vec<_> = steady(6.0)
            .into_iter()
            .map(|p| Point {
                at: [p.at[0], 9000.0],
                ..p
            })
            .collect();
        assert!(Races::new(known(&[far]), &graph()).courses.is_empty());
    }

    #[test]
    fn a_stretch_knows_its_ends_and_the_way_it_is_ridden() {
        let races = Races::new(known(&[steady(5.0)]), &graph());
        let (name, climb) = races.all().find(|(_, s)| s.kind == Kind::Climb).unwrap();
        assert!(name.contains("Mill Lane"));
        let [(start, out), (finish, back)] = climb.ends();
        assert!((start[0] - 2000.0).abs() < 60.0 && (finish[0] - 2500.0).abs() < 60.0);
        assert!(out.abs() < 1e-9 && back.abs() < 1e-9);
        let line = climb.line();
        assert!((line[0][0] - start[0]).abs() < 1e-6);
        assert!((line[line.len() - 1][0] - finish[0]).abs() < 30.0);
    }
}
