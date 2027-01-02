//! GPX routes: read the points, fit them to the road graph, and follow them.

use quick_xml::Reader;
use quick_xml::events::Event;

use crate::area::AreaPack;
use crate::engine::Start;
use crate::graph::{Dir, Graph, SegmentId};
use crate::nav;

/// A road travelled one way.
pub type Leg = (SegmentId, Dir);

/// Track and route points as `[lat, lon]`, in file order. Heights are ignored.
pub fn parse(xml: &str) -> Result<Vec<[f64; 2]>, String> {
    let mut reader = Reader::from_str(xml);
    let mut out = Vec::new();
    loop {
        match reader.read_event().map_err(|_| "that is not a GPX file")? {
            Event::Start(e) | Event::Empty(e)
                if matches!(e.local_name().as_ref(), b"trkpt" | b"rtept") =>
            {
                let number = |key: &str| -> Option<f64> {
                    let a = e.try_get_attribute(key).ok()??;
                    std::str::from_utf8(&a.value).ok()?.trim().parse().ok()
                };
                match (number("lat"), number("lon")) {
                    (Some(lat), Some(lon)) => out.push([lat, lon]),
                    _ => return Err("a GPX point has no position".into()),
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if out.len() < 2 {
        return Err("that file has no track or route".into());
    }
    Ok(out)
}

/// What the file calls its route: the first name given to the file, a track or
/// a route, not to a place along it or its author.
pub fn name(xml: &str) -> Option<String> {
    let mut reader = Reader::from_str(xml);
    let mut within: Vec<Vec<u8>> = Vec::new();
    loop {
        match reader.read_event().ok()? {
            Event::Start(e) => {
                let named = matches!(
                    within.last().map(Vec::as_slice),
                    Some(b"metadata" | b"trk" | b"rte")
                );
                if named && e.local_name().as_ref() == b"name" {
                    let text = reader.read_text(e.name()).ok()?;
                    let text = text.trim();
                    let plain = text
                        .strip_prefix("<![CDATA[")
                        .and_then(|t| t.strip_suffix("]]>"));
                    let name = match plain {
                        Some(plain) => plain.trim().to_string(),
                        None => quick_xml::escape::unescape(text).ok()?.into_owned(),
                    };
                    if !name.is_empty() {
                        return Some(name);
                    }
                } else {
                    within.push(e.local_name().as_ref().to_vec());
                }
            }
            Event::End(_) => {
                within.pop();
            }
            Event::Eof => return None,
            _ => {}
        }
    }
}

const SAMPLE_M: f64 = 15.0;
/// A track this close to a road is on it.
pub const NEAR_M: f64 = 30.0;
const TURN_COST: f64 = 4.0;

/// A track fitted to the roads.
#[derive(Clone, Debug, PartialEq)]
pub struct Matched {
    pub legs: Vec<Leg>,
    /// Where on the first leg the route starts, along its point order.
    pub start_at_m: f64,
    /// Where on the last leg it ends.
    pub end_at_m: f64,
    /// Legs that stop part-way and turn back: index, and where along the
    /// segment's point order. The next leg is the same road the other way.
    pub turns: Vec<(usize, f64)>,
    /// Share of the track that lies on a road we could follow, 0..=1.
    pub matched: f64,
}

#[derive(Clone)]
struct State {
    leg: Leg,
    at_m: f64,
    cost: f64,
    /// Index of the state before, in the layer before.
    back: usize,
    /// Legs entered getting here from there.
    path: Vec<Leg>,
}

fn length(graph: &Graph, leg: Leg) -> f64 {
    graph.segment(leg.0).map_or(0.0, |s| s.length_m())
}

/// Metres travelled along `leg` at point-order position `at_m`.
fn along(graph: &Graph, leg: Leg, at_m: f64) -> f64 {
    match leg.1 {
        Dir::Forward => at_m,
        Dir::Reverse => length(graph, leg) - at_m,
    }
}

/// Shortest drive from one place on a leg to another, up to `limit` metres:
/// the distance and the legs entered.
fn drive(graph: &Graph, from: (Leg, f64), to: (Leg, f64), limit: f64) -> Option<(f64, Vec<Leg>)> {
    let (a, b) = (along(graph, from.0, from.1), along(graph, to.0, to.1));
    // A little backwards is GPS wander, not a lap of the block.
    if from.0 == to.0 && b >= a - 10.0 {
        return Some(((b - a).max(0.0), Vec::new()));
    }
    // Turning round part-way along a road, as at the far end of an out-and-back.
    if from.0.0 == to.0.0 && from.0.1 != to.0.1 {
        return Some(((to.1 - from.1).abs(), vec![to.0]));
    }
    let mut open = vec![(length(graph, from.0) - a, from.0, Vec::<Leg>::new())];
    let mut done: Vec<Leg> = Vec::new();
    while let Some(i) = (0..open.len()).min_by(|&i, &j| open[i].0.total_cmp(&open[j].0)) {
        let (d, leg, path) = open.swap_remove(i);
        if d + b > limit {
            return None;
        }
        for e in nav::exits(graph, leg.0, leg.1, 0.0) {
            let next = (e.segment, e.dir);
            let mut path = path.clone();
            path.push(next);
            if next == to.0 {
                return Some((d + b, path));
            }
            if !done.contains(&next) {
                done.push(next);
                open.push((d + length(graph, next), next, path));
            }
        }
    }
    None
}

/// Points every `SAMPLE_M` along the track.
pub fn resample(track: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let mut out = vec![track[0]];
    let mut since = 0.0;
    for w in track.windows(2) {
        let d = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
        let mut at = SAMPLE_M - since;
        while at <= d {
            let t = at / d;
            out.push([
                w[0][0] + (w[1][0] - w[0][0]) * t,
                w[0][1] + (w[1][1] - w[0][1]) * t,
            ]);
            at += SAMPLE_M;
        }
        since = (since + d) % SAMPLE_M;
    }
    out.push(track[track.len() - 1]);
    out
}

/// Fit a track (BNG metres) to the roads: of the roads near each point, pick
/// the chain that can be driven with the least detour.
pub fn match_track(graph: &Graph, track: &[[f64; 2]]) -> Result<Matched, String> {
    if track.len() < 2 {
        return Err("that route is too short".into());
    }
    let samples = resample(track);
    let mut layers: Vec<Vec<State>> = Vec::new();
    let mut last_point = samples[0];
    let mut missed = 0usize;
    for &p in &samples {
        let mut layer = Vec::new();
        for (segment, at_m, off) in graph.within(p, NEAR_M) {
            for dir in [Dir::Forward, Dir::Reverse] {
                let one_way = graph.segment(segment).is_some_and(|s| s.tags.one_way);
                if one_way && dir == Dir::Reverse {
                    continue;
                }
                let leg = (segment, dir);
                let mut state = State {
                    leg,
                    at_m,
                    cost: off / 8.0,
                    back: 0,
                    path: Vec::new(),
                };
                let Some(before) = layers.last() else {
                    layer.push(state);
                    continue;
                };
                let straight = (p[0] - last_point[0]).hypot(p[1] - last_point[1]);
                let best = before
                    .iter()
                    .enumerate()
                    .filter_map(|(i, s)| {
                        let (d, path) =
                            drive(graph, (s.leg, s.at_m), (leg, at_m), straight * 2.0 + 150.0)?;
                        // Only turn round in the road if nothing else fits.
                        let turn = s.leg.0 == leg.0 && s.leg.1 != leg.1;
                        let penalty = if turn { TURN_COST } else { 0.0 };
                        Some((s.cost + (d - straight).abs() / 10.0 + penalty, i, path))
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0));
                if let Some((cost, back, path)) = best {
                    state.cost += cost;
                    state.back = back;
                    state.path = path;
                    layer.push(state);
                }
            }
        }
        if layer.is_empty() {
            missed += 1;
        } else {
            layers.push(layer);
            last_point = p;
        }
    }
    let matched = 1.0 - missed as f64 / samples.len() as f64;
    let Some(end) = layers.last() else {
        return Err("none of that route is on your map".into());
    };
    let mut i = (0..end.len())
        .min_by(|&a, &b| end[a].cost.total_cmp(&end[b].cost))
        .unwrap_or(0);
    let end_at_m = end[i].at_m;
    let mut chain = Vec::new();
    for layer in layers.iter().rev() {
        chain.push(&layer[i]);
        i = layer[i].back;
    }
    chain.reverse();
    let mut legs = vec![chain[0].leg];
    legs.extend(chain.iter().skip(1).flat_map(|s| s.path.iter().copied()));
    Ok(Matched {
        turns: turns(&chain),
        legs,
        start_at_m: chain[0].at_m,
        end_at_m,
        matched,
    })
}

/// Where the chain turns round in the road.
fn turns(chain: &[&State]) -> Vec<(usize, f64)> {
    let mut out = Vec::new();
    let mut leg = 0;
    for w in chain.windows(2) {
        let (a, b) = (w[0], w[1]);
        if a.leg.0 == b.leg.0 && a.leg.1 != b.leg.1 && b.path.len() == 1 {
            // The change of direction falls between two samples: the turn is
            // at whichever is further along.
            let turn = match a.leg.1 {
                Dir::Forward => a.at_m.max(b.at_m),
                Dir::Reverse => a.at_m.min(b.at_m),
            };
            out.push((leg, turn));
        }
        leg += b.path.len();
    }
    out
}

impl Matched {
    /// The part of leg `i` the route uses, in metres along its travel.
    pub fn span(&self, graph: &Graph, i: usize) -> (f64, f64) {
        let leg = self.legs[i];
        let turn = |i| self.turns.iter().find(|t| t.0 == i).map(|t| t.1);
        let from = match i.checked_sub(1).and_then(turn) {
            Some(at_m) => along(graph, leg, at_m),
            None if i == 0 => along(graph, leg, self.start_at_m),
            None => 0.0,
        };
        let to = match turn(i) {
            Some(at_m) => along(graph, leg, at_m),
            None if i + 1 == self.legs.len() => along(graph, leg, self.end_at_m),
            None => length(graph, leg),
        };
        (from, to.max(from))
    }

    /// This way and then `next`, which starts where this ends: on the same
    /// road, though perhaps facing the other way.
    pub fn then(mut self, next: &Self) -> Self {
        let last = self.legs.len() - 1;
        let skip = if self.legs[last] == next.legs[0] {
            1
        } else {
            self.turns.push((last, next.start_at_m));
            0
        };
        let before = self.legs.len() - skip;
        self.legs.extend(&next.legs[skip..]);
        self.turns
            .extend(next.turns.iter().map(|&(i, at_m)| (i + before, at_m)));
        self.end_at_m = next.end_at_m;
        self.matched = next.matched;
        self
    }

    /// Metres from end to end.
    pub fn length_m(&self, graph: &Graph) -> f64 {
        (0..self.legs.len())
            .map(|i| self.span(graph, i))
            .map(|(from, to)| to - from)
            .sum()
    }

    /// Every rise along the way added up, metres.
    pub fn climbing(&self, area: &AreaPack) -> f64 {
        let (mut up, mut last) = (0.0, None::<f64>);
        for (i, &(id, dir)) in self.legs.iter().enumerate() {
            let (Some(road), Some(profile)) = (area.graph.segment(id), area.profile(id)) else {
                continue;
            };
            let (from, to) = self.span(&area.graph, i);
            let length = road.length_m();
            let [a, b] = match dir {
                Dir::Forward => [from, to],
                Dir::Reverse => [length - to, length - from],
            };
            let mut heights: Vec<f64> = area.elev_at(id, a).into_iter().collect();
            let mut at = 0.0;
            for (k, w) in road.points.windows(2).enumerate() {
                at += (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
                if at > a && at < b {
                    heights.extend(profile.elev_m.get(k + 1));
                }
            }
            heights.extend(area.elev_at(id, b));
            if dir == Dir::Reverse {
                heights.reverse();
            }
            for h in heights {
                up += last.map_or(0.0, |l| (h - l).max(0.0));
                last = Some(h);
            }
        }
        up
    }
}

/// How far ahead along the route to look for the road just entered.
const LOOK: usize = 8;

/// Turning off with less than this left counts as having ridden the route: it
/// ends just past a junction, and the rider went another way home.
const NEARLY_M: f64 = 30.0;

/// Progress along a matched route.
#[derive(Clone, Debug)]
pub struct Route {
    path: Matched,
    /// The part of each leg used, along its travel, and the metres of route
    /// before it.
    spans: Vec<(f64, f64, f64)>,
    total_m: f64,
    at: usize,
    on: bool,
    done: bool,
}

impl Route {
    pub fn new(m: &Matched, graph: &Graph) -> Self {
        let mut total_m = 0.0;
        let spans = (0..m.legs.len())
            .map(|i| {
                let (from, to) = m.span(graph, i);
                let before = total_m;
                total_m += to - from;
                (from, to, before)
            })
            .collect();
        Self {
            path: m.clone(),
            spans,
            total_m,
            at: 0,
            on: true,
            done: false,
        }
    }

    /// Start the route part-way, `gone_m` along it, and say where that is.
    pub fn from(m: &Matched, graph: &Graph, gone_m: f64) -> (Start, Self) {
        let mut route = Self::new(m, graph);
        route.at = route.leg_at(gone_m);
        let ((segment, dir), at_m) = route.place(graph, gone_m);
        (Start { segment, dir, at_m }, route)
    }

    /// Pick the route up part-way, on `leg` with `gone_m` of it already ridden:
    /// after a crash, or on a map rebuilt under a ride in progress. A road the
    /// route uses twice is taken as the pass nearest that distance.
    pub fn resume(m: &Matched, graph: &Graph, leg: Leg, at_m: f64, gone_m: f64) -> Self {
        let mut route = Self::new(m, graph);
        let here = along(graph, leg, at_m);
        let apart = |i: usize| (route.gone_on(i, here) - gone_m).abs();
        let on = (0..m.legs.len())
            .filter(|&i| m.legs[i] == leg)
            .min_by(|&a, &b| apart(a).total_cmp(&apart(b)));
        route.on = on.is_some();
        route.at = on.unwrap_or_else(|| {
            let started = route.spans.partition_point(|s| s.2 <= gone_m);
            started.saturating_sub(1)
        });
        route.done = gone_m >= route.total_m - 1.0;
        route
    }

    /// Metres of route ridden by a rider `here` along the travel of leg `i`.
    fn gone_on(&self, i: usize, here: f64) -> f64 {
        let (from, to, before) = self.spans[i];
        before + here.clamp(from, to) - from
    }

    /// The leg `gone_m` along the route, and where on it in point order.
    pub fn place(&self, graph: &Graph, gone_m: f64) -> (Leg, f64) {
        let i = self.leg_at(gone_m);
        let (from, to, before) = self.spans[i];
        let leg = self.path.legs[i];
        // Its own inverse, so travel turns back into point order.
        let at_m = along(graph, leg, (from + gone_m - before).clamp(from, to));
        (leg, at_m)
    }

    fn leg_at(&self, gone_m: f64) -> usize {
        self.spans
            .partition_point(|s| s.2 <= gone_m)
            .saturating_sub(1)
    }

    /// Carry on from `gone_m`, on the route again if it had been left.
    pub fn jump(&mut self, gone_m: f64) {
        self.at = self.leg_at(gone_m);
        self.on = true;
        self.done = false;
    }

    /// Each leg from the one at `gone_m` on, and the metres of route at its end.
    pub fn ends_from(&self, gone_m: f64) -> impl Iterator<Item = (Leg, f64)> + '_ {
        (self.leg_at(gone_m)..self.spans.len()).map(|i| {
            let (from, to, before) = self.spans[i];
            (self.path.legs[i], before + to - from)
        })
    }

    /// The rider is now on `leg`, `at_m` along its point order.
    pub fn follow(&mut self, graph: &Graph, leg: Leg, at_m: f64) {
        if self.done {
            return;
        }
        let legs = &self.path.legs;
        let ahead = |reach| {
            let i = legs[self.at..].iter().take(reach).position(|&l| l == leg)?;
            Some(self.at + i)
        };
        let found = if self.on {
            ahead(LOOK)
        } else {
            // Off the route, any part will do to rejoin: ahead for choice, or
            // else the last of what is behind.
            ahead(legs.len()).or_else(|| legs[..self.at].iter().rposition(|&l| l == leg))
        };
        match found {
            Some(i) => {
                self.at = i;
                self.done =
                    i + 1 == legs.len() && along(graph, leg, at_m) >= self.spans[i].1 - 10.0;
            }
            None if self.on => {
                let (from, to, before) = self.spans[self.at];
                self.done = self.total_m - (before + to - from) < NEARLY_M;
            }
            None => {}
        }
        self.on = found.is_some();
    }

    /// True once the rider on `leg` has reached the point where the route
    /// turns back.
    pub fn turns_here(&self, graph: &Graph, leg: Leg, at_m: f64) -> bool {
        self.on
            && !self.done
            && self.path.legs[self.at] == leg
            && self.path.turns.iter().any(|&(i, turn)| {
                i == self.at && along(graph, leg, at_m) >= along(graph, leg, turn)
            })
    }

    /// Where the route turns back on `leg`, looking no nearer than its
    /// `from`th: which that is, and how far along the road.
    pub fn turn_on(&self, leg: Leg, from: usize) -> Option<(usize, f64)> {
        if self.done || !self.on {
            return None;
        }
        let from = from.max(self.at);
        let i = from + self.path.legs.get(from..)?.iter().position(|&l| l == leg)?;
        self.path.turns.iter().find(|t| t.0 == i).copied()
    }

    /// Index of `arriving` ahead, unless the route turns back before its end.
    fn ahead_of(&self, arriving: Leg) -> Option<usize> {
        let i = self.at
            + self.path.legs[self.at..]
                .iter()
                .position(|&l| l == arriving)?;
        (!self.path.turns.iter().any(|t| t.0 == i)).then_some(i)
    }

    /// Which of `ways` (the turn, and any second turn of a staggered
    /// crossroads) the route takes after arriving by `arriving`.
    pub fn pick(&self, arriving: Leg, ways: &[(Leg, Option<Leg>)]) -> Option<usize> {
        if self.done || !self.on {
            return None;
        }
        let i = self.ahead_of(arriving)?;
        let ahead = &self.path.legs[i + 1..self.path.legs.len().min(i + 1 + LOOK)];
        let next = *ahead.first()?;
        ways.iter()
            .position(|&(hop, then)| hop == next && then.is_some_and(|t| ahead.contains(&t)))
            .or_else(|| {
                ways.iter()
                    .position(|&(hop, then)| hop == next && then.is_none())
            })
    }

    /// The first of a roundabout's exits that the route goes on to use.
    pub fn ring_pick(&self, arriving: Leg, exits: &[Leg]) -> Option<usize> {
        if self.done || !self.on {
            return None;
        }
        let i = self.ahead_of(arriving)?;
        self.path.legs[i + 1..]
            .iter()
            .take(40)
            .find_map(|l| exits.iter().position(|e| e == l))
    }

    pub fn done(&self) -> bool {
        self.done
    }

    pub fn status(&self, graph: &Graph, at_m: f64) -> RouteStatus {
        let gone_m = if self.done {
            self.total_m
        } else if self.on {
            self.gone_on(self.at, along(graph, self.path.legs[self.at], at_m))
        } else {
            // Off the route, count from the start of the leg last on.
            self.spans[self.at].2
        };
        RouteStatus {
            on_route: self.on,
            done: self.done,
            remaining_m: self.total_m - gone_m,
            gone_m,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
pub struct RouteStatus {
    pub on_route: bool,
    pub done: bool,
    pub remaining_m: f64,
    /// Metres of the route behind the rider.
    pub gone_m: f64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::{Segment, SegmentTags};

    /// A crossroads at (100, 0): 0 west arm, 1 east, 2 north.
    fn cross() -> Graph {
        let mut g = Graph::new();
        let at = [[0.0, 0.0], [100.0, 0.0], [200.0, 0.0], [100.0, 100.0]];
        for p in at {
            g.add_node(p);
        }
        for (id, (from, to)) in [(0, 1), (1, 2), (1, 3)].into_iter().enumerate() {
            g.add_segment(Segment {
                id: id as SegmentId,
                from,
                to,
                points: vec![at[from as usize], at[to as usize]],
                tags: SegmentTags::default(),
            });
        }
        g.finish();
        g
    }

    #[test]
    fn a_file_says_what_its_route_is_called() {
        let file = r#"<gpx><metadata><author><name>Someone</name></author></metadata>
            <wpt lat="1" lon="1"><name>A Pub</name></wpt>
            <trk><name> Tom &amp; Jerry’s Loop </name><trkseg/></trk></gpx>"#;
        assert_eq!(name(file).as_deref(), Some("Tom & Jerry’s Loop"));
        let file = "<gpx><rte><name><![CDATA[Up & Down]]></name></rte></gpx>";
        assert_eq!(name(file).as_deref(), Some("Up & Down"));
        assert_eq!(name("<gpx><trk><name></name></trk></gpx>"), None);
    }

    #[test]
    fn reads_track_and_route_points() {
        let gpx = r#"<gpx><trk><trkseg><trkpt lat="1.5" lon="-2"><ele>9</ele></trkpt>
            <trkpt lat="1.6" lon="-2.1"/></trkseg></trk></gpx>"#;
        assert_eq!(parse(gpx).unwrap(), [[1.5, -2.0], [1.6, -2.1]]);
        assert!(parse("<gpx/>").is_err());
        assert_eq!(parse("a & b").unwrap_err(), "that is not a GPX file");
    }

    #[test]
    fn a_turning_track_is_matched_and_followed() {
        let g = cross();
        let m = match_track(&g, &[[10.0, 3.0], [98.0, 2.0], [103.0, 60.0]]).unwrap();
        assert_eq!(m.legs, [(0, Dir::Forward), (2, Dir::Forward)]);
        assert!((m.start_at_m - 10.0).abs() < 1.0);
        assert_eq!(m.matched, 1.0);

        let mut route = Route::new(&m, &g);
        let ways = [((1, Dir::Forward), None), ((2, Dir::Forward), None)];
        assert_eq!(route.pick((0, Dir::Forward), &ways), Some(1));
        assert!((route.status(&g, 10.0).remaining_m - 150.0).abs() < 2.0);
        route.follow(&g, (1, Dir::Forward), 0.0);
        assert!(!route.status(&g, 0.0).on_route);
        route.follow(&g, (2, Dir::Forward), 61.0);
        assert!(route.status(&g, 61.0).done);
    }

    #[test]
    fn a_route_is_picked_up_where_it_was_left() {
        let g = cross();
        // East along the first road, back again, then up the side road.
        let track = [
            [10.0, 0.0],
            [70.0, 0.0],
            [10.0, 0.0],
            [98.0, 0.0],
            [100.0, 60.0],
        ];
        let m = match_track(&g, &track).unwrap();
        let west = (0, Dir::Forward);
        assert_eq!(m.legs, [west, (0, Dir::Reverse), west, (2, Dir::Forward)]);
        let total = Route::new(&m, &g).status(&g, 10.0).remaining_m;

        // The same road twice: the distance ridden says which time this is.
        for gone in [20.0, 60.0 + 60.0 + 20.0] {
            let s = Route::resume(&m, &g, west, 30.0, gone).status(&g, 30.0);
            assert!(s.on_route && !s.done);
            assert!((s.gone_m - gone).abs() < 1.0, "{gone}: {s:?}");
            assert!((s.gone_m + s.remaining_m - total).abs() < 0.01);
        }
        // Down a side road, it waits to be rejoined.
        let mut off = Route::resume(&m, &g, (1, Dir::Forward), 5.0, 130.0);
        assert!(!off.status(&g, 5.0).on_route);
        off.follow(&g, (2, Dir::Forward), 10.0);
        assert!(off.status(&g, 10.0).on_route);
        // One already ridden to the end stays done.
        let done = Route::resume(&m, &g, (1, Dir::Forward), 5.0, total);
        assert!(done.status(&g, 5.0).done);
    }

    #[test]
    fn a_route_can_be_started_part_way() {
        let g = cross();
        let track = [
            [10.0, 0.0],
            [70.0, 0.0],
            [10.0, 0.0],
            [98.0, 0.0],
            [100.0, 60.0],
        ];
        let m = match_track(&g, &track).unwrap();
        let total = m.length_m(&g);
        // Out, back and out again: one road, three times.
        for (gone, dir, at_m) in [
            (20.0, Dir::Forward, 30.0),
            (80.0, Dir::Reverse, 50.0),
            (140.0, Dir::Forward, 30.0),
        ] {
            let (start, route) = Route::from(&m, &g, gone);
            assert_eq!((start.segment, start.dir), (0, dir));
            assert!((start.at_m - at_m).abs() < 1.0, "{gone}: {start:?}");
            let s = route.status(&g, start.at_m);
            assert!(s.on_route && !s.done);
            assert!((s.gone_m - gone).abs() < 0.01, "{gone}: {s:?}");
            assert!((s.remaining_m - (total - gone)).abs() < 0.01);
        }
        let (start, _) = Route::from(&m, &g, 0.0);
        assert!((start.at_m - m.start_at_m).abs() < 0.01);
    }

    #[test]
    fn an_out_and_back_turns_round_in_the_road() {
        let track = [[10.0, 0.0], [70.0, 0.0], [15.0, 0.0]];
        let m = match_track(&cross(), &track).unwrap();
        assert_eq!(m.legs, [(0, Dir::Forward), (0, Dir::Reverse)]);
        assert_eq!(m.matched, 1.0);
        assert_eq!(m.turns, [(0, 70.0)]);
        let g = cross();
        let route = Route::new(&m, &g);
        assert!((route.status(&g, 10.0).remaining_m - 115.0).abs() < 1.0);
        assert!(!route.turns_here(&g, (0, Dir::Forward), 60.0));
        assert!(route.turns_here(&g, (0, Dir::Forward), 71.0));
    }

    #[test]
    fn a_rider_off_the_route_can_rejoin_any_part_of_it() {
        let g = cross();
        let path = Matched {
            legs: vec![
                (0, Dir::Forward),
                (2, Dir::Forward),
                (2, Dir::Reverse),
                (1, Dir::Forward),
            ],
            start_at_m: 0.0,
            end_at_m: 100.0,
            turns: Vec::new(),
            matched: 1.0,
        };
        let mut route = Route::new(&path, &g);
        route.follow(&g, (2, Dir::Forward), 50.0);
        // Back down the first road, the wrong way.
        route.follow(&g, (0, Dir::Reverse), 50.0);
        assert!(!route.status(&g, 50.0).on_route);
        // Round again and along it the right way: earlier, but on the route.
        route.follow(&g, (0, Dir::Forward), 50.0);
        let s = route.status(&g, 50.0);
        assert!(s.on_route && (s.gone_m - 50.0).abs() < 0.01, "{s:?}");
        // Skipping a piece is fine too.
        route.follow(&g, (0, Dir::Reverse), 50.0);
        route.follow(&g, (1, Dir::Forward), 10.0);
        assert!((route.status(&g, 10.0).gone_m - 310.0).abs() < 0.01);
    }

    #[test]
    fn turning_off_at_the_last_junction_finishes_the_route() {
        let g = cross();
        for (end_at_m, done) in [(20.0, true), (90.0, false)] {
            let path = Matched {
                legs: vec![(0, Dir::Forward), (2, Dir::Forward)],
                start_at_m: 0.0,
                end_at_m,
                turns: Vec::new(),
                matched: 1.0,
            };
            let mut route = Route::new(&path, &g);
            route.follow(&g, (1, Dir::Forward), 5.0);
            let s = route.status(&g, 5.0);
            assert_eq!((s.done, s.on_route), (done, false));
            assert_eq!(s.remaining_m == 0.0, done);
        }
    }

    #[test]
    fn a_track_nowhere_near_is_refused() {
        assert!(match_track(&cross(), &[[5000.0, 0.0], [5100.0, 0.0]]).is_err());
    }
}
