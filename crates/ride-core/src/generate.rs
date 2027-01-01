//! `generate` — routes made up for the rider: a distance, how hilly, and
//! either round and back home or one way (build plan §14, "generate route").
//!
//! A loop lays a circle through home on the map, heads for three places on it
//! in turn, and changes the circle's size until the length is right. One way
//! heads for a single place. Places the rider picked are passed in their order,
//! with a circle laid between two of them to make up the distance; one way
//! then ends at the last. Many are tried, and the best kept. The same map,
//! wish and seed always give the same routes; another seed gives others.

use std::collections::{BTreeMap, HashSet};
use std::f64::consts::{PI, TAU};

use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use serde::Deserialize;

use crate::area::AreaPack;
use crate::gpx::Matched;
use crate::graph::{Dir, Graph, SegmentId, SegmentTags};
use crate::path::{From, cheapest};
use crate::ridden::Ridden;
use crate::surface::Surface;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Terrain {
    Flat,
    Rolling,
    Hilly,
}

impl Terrain {
    /// How far off the climbing is, 0 when it is right; `climb` in metres per
    /// kilometre. As flat, or as hilly, as can be is never wrong.
    fn off(self, climb: f64) -> f64 {
        match self {
            Terrain::Flat => (climb - 5.0).max(0.0) / 5.0,
            Terrain::Rolling => ((climb - 11.0).abs() - 2.0).max(0.0) / 5.0,
            Terrain::Hilly => (20.0 - climb).max(0.0) / 5.0,
        }
    }

    /// How much longer than a level one a road of this mean gradient seems.
    fn stretch(self, grade_pct: f64) -> f64 {
        match self {
            Terrain::Flat => 1.0 + 0.4 * grade_pct,
            Terrain::Rolling => 1.0,
            Terrain::Hilly => 1.0 / (1.0 + 0.2 * grade_pct),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Shape {
    Loop,
    OneWay,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Wish {
    pub metres: f64,
    pub terrain: Terrain,
    pub shape: Shape,
    /// Seek out tracks and bridleways; else keep to tarmac.
    #[serde(default)]
    pub off_road: bool,
    /// Keep off main roads, even where that is much further.
    #[serde(default)]
    pub quiet: bool,
    /// Take in roads not ridden before, which the caller has to find.
    #[serde(default)]
    pub fill: bool,
    pub seed: u64,
}

/// Ways to set off from home that are tried.
const HEADINGS: usize = 24;
/// Different routes offered at most.
const OFFERED: usize = 6;
/// Roads wander: a way is about this much longer than its line on the map.
const WANDER: f64 = 1.3;
/// Near enough to the length asked for to stop looking, and to be offered.
const CLOSE: f64 = 0.04;
const OFFER: f64 = 0.15;
/// How far from the circle to look for a road, at least.
const NEAR_M: f64 = 600.0;
/// How much longer a way may be to save turning round in a dead end.
const TURN_M: f64 = 2000.0;
/// How much longer a road ridden already may as well be.
const AGAIN: f64 = 4.0;
/// How much a route all of roads ridden before is worse than one all of new.
const NEW: f64 = 4.0;
/// Starting away from home counts for this much against a route.
const ELSEWHERE: f64 = 0.3;
/// Places to start from that are tried besides home.
const STARTS: usize = 3;
/// Share of the roads in a place that must be new for it to be one of them.
const PATCH: f64 = 0.7;
/// Routes that share this much of their roads are the same route.
const SAME: f64 = 0.6;
/// Places picked force much of a route, so more may be shared.
const SAME_VIA: f64 = 0.85;

/// How much worse than the best is not worth offering.
const WORSE: f64 = 0.6;

/// One suggestion.
#[derive(Clone, Debug)]
pub struct Generated {
    pub way: Matched,
    pub length_m: f64,
    pub climbing_m: f64,
    /// Metres of road never ridden before, if that was asked for.
    pub new_m: Option<f64>,
    /// Which way it lies from its start, radians counter-clockwise from east.
    pub heading: f64,
}

/// How much longer a lane may as well be when looking for tracks.
const TARMAC: f64 = 2.5;

/// A metre of this road, in metres of the best there is: quiet lane, or track
/// when off road.
fn dislike(tags: &SegmentTags, wish: &Wish) -> f64 {
    let traffic = if wish.quiet { wary } else { busyness };
    match (Surface::of(tags).is_paved(), wish.off_road) {
        (false, true) => 1.0,
        (false, false) if wish.quiet => wary(tags),
        (false, false) => 3.0,
        (true, true) => TARMAC * traffic(tags),
        (true, false) => traffic(tags),
    }
}

/// The kind of road, slip roads counted with what they lead to.
fn class(tags: &SegmentTags) -> Option<&str> {
    let class = tags.highway.as_deref();
    class.map(|h| h.trim_end_matches("_link"))
}

fn busyness(tags: &SegmentTags) -> f64 {
    match class(tags) {
        Some("trunk") => 4.0,
        Some("primary") => 2.5,
        Some("secondary") => 1.4,
        Some("tertiary" | "unclassified") => 1.0,
        Some("residential" | "living_street") | None => 1.3,
        Some("cycleway") => 1.5,
        _ => 3.0,
    }
}

/// How much further is worth riding on quiet lanes to miss this road.
pub(crate) fn wary(tags: &SegmentTags) -> f64 {
    if !Surface::of(tags).is_paved() {
        return 6.0;
    }
    match class(tags) {
        Some("trunk") => 9.0,
        Some("primary") => 6.0,
        Some("secondary") => 3.5,
        Some("tertiary") => 1.5,
        Some("unclassified" | "cycleway") => 1.0,
        Some("residential" | "living_street") | None => 1.2,
        _ => 3.0,
    }
}

/// How much of each road has been ridden, 0 to 1.
fn done(graph: &Graph, been: &Ridden) -> Vec<f64> {
    (0..graph.segment_count() as SegmentId)
        .map(|id| {
            let ridden: f64 = been
                .on
                .get(&id)
                .into_iter()
                .flatten()
                .map(|(a, b)| b - a)
                .sum();
            let length = graph.segment(id).map_or(1.0, |s| s.length_m());
            (ridden / length.max(1.0)).min(1.0)
        })
        .collect()
}

/// Roads that lead somewhere: what is left when dead ends, and the roads that
/// lead only to them, are taken away.
fn through_roads(graph: &Graph) -> Vec<bool> {
    let ends = |id: usize| {
        let s = graph.segment(id as SegmentId);
        s.map(|s| [s.from as usize, s.to as usize])
    };
    let mut at = vec![Vec::new(); graph.node_count()];
    for id in 0..graph.segment_count() {
        for node in ends(id).into_iter().flatten() {
            at[node].push(id);
        }
    }
    let mut kept = vec![true; graph.segment_count()];
    let mut degree: Vec<usize> = at.iter().map(Vec::len).collect();
    let mut tips: Vec<usize> = (0..at.len()).filter(|&n| degree[n] == 1).collect();
    while let Some(tip) = tips.pop() {
        let Some(&road) = at[tip].iter().find(|&&id| kept[id]) else {
            continue;
        };
        kept[road] = false;
        for node in ends(road).into_iter().flatten() {
            degree[node] -= 1;
            if degree[node] == 1 {
                tips.push(node);
            }
        }
    }
    kept
}

/// Mean gradient of each road, up or down, percent.
fn steepness(area: &AreaPack) -> Vec<f64> {
    (0..area.graph.segment_count() as SegmentId)
        .map(|id| {
            let heights = area.profile(id).map_or(&[][..], |p| &p.elev_m);
            let length = area.graph.segment(id).map_or(1.0, |s| s.length_m());
            let moved: f64 = heights.windows(2).map(|w| (w[1] - w[0]).abs()).sum();
            100.0 * moved / length.max(1.0)
        })
        .collect()
}

/// Routes from `at_m` along `home` that suit `wish`, best first and each by
/// mostly different roads. All pass through `via`, roads and places along them,
/// in that order; if that alone is as long as asked, or longer, it is the only
/// one. Fewer, or none, where the map does not reach far
/// enough. The map may not have the hills, or the flat, that was asked for:
/// these are the nearest it has. Given where the rider has `been`, they take in as
/// much road that is new as they can, and unless places were picked may start
/// elsewhere, nearer to it.
pub fn generate(
    area: &AreaPack,
    home: SegmentId,
    at_m: f64,
    wish: Wish,
    via: &[(SegmentId, f64)],
    been: Option<&Ridden>,
) -> Vec<Generated> {
    let map = Map {
        area,
        graph: &area.graph,
        through: through_roads(&area.graph),
        steep: steepness(area),
        done: been.map(|b| done(&area.graph, b)),
    };
    let Some(from_home) = Finder::new(&map, (home, at_m), wish, via) else {
        return Vec::new();
    };
    let mut rng = StdRng::seed_from_u64(wish.seed);
    let mut found = match from_home.search(HEADINGS, &mut rng) {
        Search::Only(route) => return vec![route],
        Search::Found(found) => found,
    };
    // On the turbo a ride can begin anywhere, so go to where the new roads are.
    if been.is_some() && via.is_empty() {
        for start in map.patches(from_home.start, &wish, &mut rng) {
            let there = Finder::new(&map, start, wish, via);
            if let Some(Search::Found(more)) = there.map(|f| f.search(HEADINGS / 3, &mut rng)) {
                found.extend(
                    more.into_iter()
                        .map(|(bad, route)| (bad + ELSEWHERE, route)),
                );
            }
        }
    }
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    map.pick(found, if via.is_empty() { SAME } else { SAME_VIA })
}

/// The map, and what is worked out from it once.
struct Map<'a> {
    area: &'a AreaPack,
    graph: &'a Graph,
    through: Vec<bool>,
    steep: Vec<f64>,
    /// How much of each road has been ridden, when looking for new ones.
    done: Option<Vec<f64>>,
}

impl Map<'_> {
    fn done(&self, id: SegmentId) -> f64 {
        self.done.as_ref().map_or(0.0, |d| d[id as usize])
    }

    /// Places to start from among roads mostly not ridden yet: some of the nearest
    /// to home, which the seed picks from.
    fn patches(&self, home: [f64; 2], wish: &Wish, rng: &mut StdRng) -> Vec<(SegmentId, f64)> {
        let size = (wish.metres / (TAU * WANDER)).max(NEAR_M);
        // Metres of road and of new road in each square, and a new road in it.
        type Patch = (f64, f64, Option<(f64, SegmentId, f64)>);
        let mut patches: BTreeMap<(i64, i64), Patch> = BTreeMap::new();
        for id in 0..self.graph.segment_count() as SegmentId {
            let Some(road) = self.graph.segment(id) else {
                continue;
            };
            if !self.through[id as usize] || dislike(&road.tags, wish) >= 2.0 {
                continue;
            }
            let (length, half) = (road.length_m(), road.length_m() / 2.0);
            let at = road.point_at(half).0;
            let cell = at.map(|v| (v / size).floor());
            let off = [0, 1].map(|k| at[k] - (cell[k] + 0.5) * size);
            let middling = off[0].hypot(off[1]);
            let patch = patches.entry((cell[0] as i64, cell[1] as i64)).or_default();
            patch.0 += length;
            patch.1 += length * (1.0 - self.done(id));
            if self.done(id) < 0.1 && patch.2.is_none_or(|b| middling < b.0) {
                patch.2 = Some((middling, id, half));
            }
        }
        let mut near: Vec<_> = patches
            .into_values()
            .filter(|(all, new, _)| *new > size && *new > PATCH * all)
            .filter_map(|(.., start)| {
                let (_, id, at_m) = start?;
                let [e, n] = self.graph.segment(id)?.point_at(at_m).0;
                Some(((e - home[0]).hypot(n - home[1]), id, at_m))
            })
            .collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        near.truncate(2 * STARTS);
        while near.len() > STARTS {
            near.remove(rng.random_range(0..near.len()));
        }
        near.into_iter().map(|(_, id, at_m)| (id, at_m)).collect()
    }

    /// The best few of `found`, in order, that are mostly different roads.
    fn pick(&self, found: Vec<(f64, Generated)>, same: f64) -> Vec<Generated> {
        let length = |ids: &mut dyn Iterator<Item = &SegmentId>| -> f64 {
            ids.filter_map(|&id| self.graph.segment(id))
                .map(|s| s.length_m())
                .sum()
        };
        let mut offered: Vec<(HashSet<SegmentId>, Generated)> = Vec::new();
        let best = found.first().map_or(0.0, |f| f.0);
        for (badness, route) in found {
            if badness > best + WORSE {
                break;
            }
            let roads: HashSet<_> = route.way.legs.iter().map(|l| l.0).collect();
            // Added up in the order ridden: a set's own order is not repeatable.
            let mut ids: Vec<_> = roads.iter().copied().collect();
            ids.sort_unstable();
            let all = length(&mut ids.iter());
            let new = offered.iter().all(|(other, _)| {
                length(&mut ids.iter().filter(|id| other.contains(id))) < same * all
            });
            if new && offered.len() < OFFERED {
                offered.push((roads, route));
            }
        }
        offered.into_iter().map(|(_, route)| route).collect()
    }
}

enum Search {
    /// The places picked leave no choice.
    Only(Generated),
    /// Each with how bad it is.
    Found(Vec<(f64, Generated)>),
}

struct Finder<'a> {
    map: &'a Map<'a>,
    graph: &'a Graph,
    home: SegmentId,
    at_m: f64,
    start: [f64; 2],
    wish: Wish,
    /// Where it has to go, in order: the places picked, and home for a loop.
    stops: Vec<(SegmentId, f64)>,
}

impl<'a> Finder<'a> {
    fn new(
        map: &'a Map<'a>,
        (home, at_m): (SegmentId, f64),
        wish: Wish,
        via: &[(SegmentId, f64)],
    ) -> Option<Self> {
        let mut stops = via.to_vec();
        if wish.shape == Shape::Loop {
            stops.push((home, at_m));
        }
        Some(Self {
            map,
            graph: map.graph,
            home,
            at_m,
            start: map.graph.segment(home)?.point_at(at_m).0,
            wish,
            stops,
        })
    }

    /// Look for routes going out in so many directions.
    fn search(&self, headings: usize, rng: &mut StdRng) -> Search {
        let metres = self.wish.metres;
        // Places were picked if there is more to pass than home.
        let direct = if self.stops.len() == usize::from(self.wish.shape == Shape::Loop) {
            None
        } else {
            let Some(direct) = self.ride(&self.stops, self.furthest()) else {
                return Search::Found(Vec::new());
            };
            if direct.1.length_m > metres * (1.0 - CLOSE) {
                return Search::Only(direct.1);
            }
            Some(direct)
        };
        let least = direct.as_ref().map_or(0.0, |d| d.1.length_m);
        let gaps = self.stops.len().max(1);
        let turn = rng.random::<f64>();
        let mut found: Vec<(f64, Generated)> = (0..headings)
            .filter_map(|i| {
                // Every try is a little out of true, so that no two seeds agree.
                let nudge = [(); 3].map(|()| rng.random_range(-0.35..0.35));
                let heading = (i as f64 + turn) * TAU / headings as f64;
                self.sized(i % gaps, heading, nudge, least)
            })
            .collect();
        found.extend(direct.filter(|d| d.1.length_m > metres * (1.0 - OFFER)));
        Search::Found(found)
    }

    fn place(&self, (id, at_m): (SegmentId, f64)) -> [f64; 2] {
        let road = self.graph.segment(id);
        road.map_or(self.start, |s| s.point_at(at_m).0)
    }

    /// Which way the furthest stop lies.
    fn furthest(&self) -> f64 {
        let [e, n] = self.start;
        let off = self.stops.iter().map(|&stop| {
            let p = self.place(stop);
            [p[0] - e, p[1] - n]
        });
        off.max_by(|a, b| a[0].hypot(a[1]).total_cmp(&b[0].hypot(b[1])))
            .map_or(0.0, |[x, y]| y.atan2(x))
    }

    /// The best route going out towards `heading` before stop number `gap`, and
    /// how bad it is. `least` is its length with no going out at all.
    fn sized(
        &self,
        gap: usize,
        heading: f64,
        nudge: [f64; 3],
        least: f64,
    ) -> Option<(f64, Generated)> {
        let metres = self.wish.metres;
        // The circle's radius, or how far off the end is.
        let mut size = if self.stops.is_empty() {
            metres / WANDER
        } else {
            (metres - least) / (TAU * WANDER)
        };
        let mut best: Option<(f64, Generated)> = None;
        for _ in 0..5 {
            let Some((badness, route)) = self.route(gap, heading, size, nudge) else {
                // Off the map, or no way through: try nearer home.
                size *= 0.8;
                continue;
            };
            let route_m = route.length_m;
            let off = route_m / metres;
            if (off - 1.0).abs() < OFFER && best.as_ref().is_none_or(|b| badness < b.0) {
                best = Some((badness, route));
            }
            if (off - 1.0).abs() < CLOSE {
                break;
            }
            size /= ((route_m - least) / (metres - least)).clamp(0.5, 2.0);
        }
        best
    }

    fn route(
        &self,
        gap: usize,
        heading: f64,
        size: f64,
        nudge: [f64; 3],
    ) -> Option<(f64, Generated)> {
        let to = |[e, n]: [f64; 2], a: f64, d: f64| [e + d * a.cos(), n + d * a.sin()];
        let Some(&next) = self.stops.get(gap) else {
            let place = to(self.start, heading, size);
            let end = self.road_near(place, (size * 0.1).max(NEAR_M))?;
            return self.ride(&[end], heading);
        };
        // Round a circle that touches the middle of the gap.
        let before = gap.checked_sub(1).map(|i| self.stops[i]);
        let a = before.map_or(self.start, |stop| self.place(stop));
        let b = self.place(next);
        let middle = [0, 1].map(|k| (a[k] + b[k]) / 2.0);
        let centre = to(middle, heading, size);
        let mut out = Vec::new();
        for (quarter, nudge) in (1..4).zip(nudge) {
            let a = heading + PI + f64::from(quarter) * PI / 2.0 + nudge;
            let place = to(centre, a, size * (1.0 + nudge / 2.0));
            out.push(self.road_near(place, (size * 0.4).max(NEAR_M))?);
        }
        // Whichever way round begins on the side it comes from.
        if (a[0] - middle[0]) * heading.sin() < (a[1] - middle[1]) * heading.cos() {
            out.reverse();
        }
        let mut goals = self.stops.clone();
        goals.splice(gap..gap, out);
        let lies = if self.stops.len() == 1 && self.wish.shape == Shape::Loop {
            heading
        } else {
            self.furthest()
        };
        self.ride(&goals, lies)
    }

    /// The way through all of `goals`, and how bad it is.
    fn ride(&self, goals: &[(SegmentId, f64)], heading: f64) -> Option<(f64, Generated)> {
        let one_way = self.graph.segment(self.home)?.tags.one_way;
        let mut starts = vec![From {
            leg: (self.home, Dir::Forward),
            at_m: self.at_m,
            cost: 0.0,
        }];
        if !one_way {
            starts.push(From {
                leg: (self.home, Dir::Reverse),
                ..starts[0]
            });
        }
        let mut used = HashSet::new();
        let mut legs = Vec::new();
        for &goal in goals {
            let part = cheapest(self.graph, &starts, goal, TURN_M, |id| {
                let road = self.graph.segment(id);
                road.map_or(1.0, |s| dislike(&s.tags, &self.wish))
                    * self.wish.terrain.stretch(self.map.steep[id as usize])
                    * if used.contains(&id) {
                        AGAIN
                    } else {
                        1.0 + (AGAIN - 1.0) * self.map.done(id)
                    }
            })?;
            used.extend(part.iter().map(|l| l.0));
            // On from there without turning round.
            starts = vec![From {
                leg: *part.last()?,
                at_m: goal.1,
                cost: 0.0,
            }];
            // Each part begins on the road the last one ended on.
            legs.extend(&part[usize::from(!legs.is_empty())..]);
        }
        let way = Matched {
            legs,
            start_at_m: self.at_m,
            end_at_m: goals.last()?.1,
            turns: Vec::new(),
            matched: 1.0,
        };

        // Having to turn round in a dead end spoils a route.
        let turned = way.legs.windows(2).filter(|w| w[0].0 == w[1].0).count();
        let (mut length, mut again, mut busy, mut new) = (0.0, 0.0, 0.0, 0.0);
        let mut seen = HashSet::new();
        for (i, leg) in way.legs.iter().enumerate() {
            let (from, to) = way.span(self.graph, i);
            let road = to - from;
            length += road;
            if !seen.insert(leg.0) {
                again += road;
            } else {
                new += road * (1.0 - self.map.done(leg.0));
            }
            let tags = &self.graph.segment(leg.0)?.tags;
            busy += road * (dislike(tags, &self.wish) - 1.0);
        }
        if length <= 0.0 {
            return None;
        }
        let climbing_m = way.climbing(self.map.area);
        let climb = climbing_m / (length / 1000.0);
        let badness = (length / self.wish.metres - 1.0).abs()
            + 1.5 * again / length
            + if self.wish.off_road || self.wish.quiet {
                0.6
            } else {
                0.3
            } * busy
                / length
            + 0.2 * turned as f64
            + 0.5 * self.wish.terrain.off(climb)
            + self
                .map
                .done
                .as_ref()
                .map_or(0.0, |_| NEW * (1.0 - new / length));
        let route = Generated {
            way,
            length_m: length,
            climbing_m,
            new_m: self.map.done.is_some().then_some(new),
            heading,
        };
        Some((badness, route))
    }

    /// The middle of the nearest pleasant road that goes somewhere: off road, a
    /// track if there is one.
    fn road_near(&self, place: [f64; 2], within_m: f64) -> Option<(SegmentId, f64)> {
        let near = self.graph.within(place, within_m);
        // One ridden already is as good as one at the edge of the search.
        let off = |&(id, _, m): &(SegmentId, f64, f64)| m + within_m * self.map.done(id);
        let nearest = |off_road| {
            let wish = Wish {
                off_road,
                ..self.wish
            };
            near.iter()
                .filter(|&&(id, ..)| {
                    let road = self.graph.segment(id);
                    self.map.through[id as usize]
                        && road.is_some_and(|s| dislike(&s.tags, &wish) < 2.0)
                })
                .min_by(|a, b| off(a).total_cmp(&off(b)).then(a.0.cmp(&b.0)))
                .map(|&(id, at, _)| (id, at))
        };
        let track = self.wish.off_road.then(|| nearest(true)).flatten();
        track.or_else(|| nearest(false))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::area::SegmentProfile;
    use crate::graph::{Segment, SegmentTags};

    const BLOCK: f64 = 400.0;

    /// A town of square blocks, `n` each way, with home up a 200 m close off
    /// its middle. Every eighth street is a trunk road. The north is hilly.
    fn town(n: usize) -> (AreaPack, SegmentId) {
        let mut g = Graph::new();
        let road = |g: &mut Graph, a: u32, b: u32, highway: &str| {
            let (p, q) = (g.node(a).unwrap().pos, g.node(b).unwrap().pos);
            let points = (0..=8)
                .map(|i| [0, 1].map(|k| p[k] + (q[k] - p[k]) * f64::from(i) / 8.0))
                .collect();
            g.add_segment(Segment {
                id: g.segment_count() as u32,
                from: a,
                to: b,
                points,
                tags: SegmentTags {
                    highway: Some(highway.into()),
                    ..SegmentTags::default()
                },
            })
        };
        let at = |x: usize, y: usize| (y * n + x) as u32;
        for y in 0..n {
            for x in 0..n {
                g.add_node([x as f64 * BLOCK, y as f64 * BLOCK]);
            }
        }
        for y in 0..n {
            for x in 0..n {
                let class = |i: usize| if i % 8 == 3 { "trunk" } else { "unclassified" };
                if x + 1 < n {
                    road(&mut g, at(x, y), at(x + 1, y), class(y));
                }
                if y + 1 < n {
                    road(&mut g, at(x, y), at(x, y + 1), class(x));
                }
            }
        }
        let mid = g.node(at(n / 2, n / 2)).unwrap().pos;
        let end = g.add_node([mid[0] + 140.0, mid[1] + 140.0]);
        let home = road(&mut g, at(n / 2, n / 2), end, "residential");
        g.finish();
        let middle = mid[1];
        let height = |[x, y]: [f64; 2]| {
            let up = ((y - middle) / 1_000.0).clamp(0.0, 1.0);
            // 20 m up and down again every 800 m.
            up * 20.0 * (1.0 - (TAU * (x + y) / 800.0).cos()) / 2.0
        };
        let profiles = (0..g.segment_count() as u32)
            .map(|id| {
                let points = &g.segment(id).unwrap().points;
                SegmentProfile {
                    elev_m: points.iter().map(|&p| height(p)).collect(),
                    grade_pct: vec![0.0; points.len()],
                }
            })
            .collect();
        (AreaPack::new(g, profiles, None).unwrap(), home)
    }

    fn wish(metres: f64) -> Wish {
        Wish {
            metres,
            terrain: Terrain::Rolling,
            shape: Shape::Loop,
            off_road: false,
            quiet: false,
            fill: false,
            seed: 1,
        }
    }

    fn assert_joined(g: &Graph, legs: &[(SegmentId, Dir)]) {
        for w in legs.windows(2) {
            let node = |(id, dir): (SegmentId, Dir), end: bool| {
                let s = g.segment(id).unwrap();
                if (dir == Dir::Forward) == end {
                    s.to
                } else {
                    s.from
                }
            };
            assert_eq!(node(w[0], true), node(w[1], false));
        }
    }

    #[test]
    fn loops_are_the_length_asked_and_come_home_by_other_roads() {
        let (area, home) = town(41);
        let g = &area.graph;
        for metres in [5_000.0, 15_000.0, 30_000.0] {
            let found = generate(&area, home, 100.0, wish(metres), &[], None);
            assert!(found.len() > 2, "{metres}: {}", found.len());
            for r in &found {
                assert!((r.length_m / metres - 1.0).abs() < OFFER, "{}", r.length_m);
                let (first, last) = (r.way.legs[0], *r.way.legs.last().unwrap());
                assert_eq!((first.0, last.0), (home, home));
                assert_joined(g, &r.way.legs);
                // Only the close, and now and then a street, is ridden twice.
                let mut seen = HashSet::new();
                let legs = r.way.legs.iter();
                let twice = legs.filter(|l| l.0 != home && !seen.insert(l.0)).count();
                assert!(twice * 10 <= r.way.legs.len(), "{metres}: {twice}");
                let trunk =
                    r.way.legs.iter().filter(|l| {
                        g.segment(l.0).unwrap().tags.highway.as_deref() == Some("trunk")
                    });
                assert!(trunk.count() * 4 < r.way.legs.len());
            }
        }
    }

    #[test]
    fn one_way_ends_somewhere_else() {
        let (area, home) = town(41);
        let one_way = Wish {
            shape: Shape::OneWay,
            ..wish(6_000.0)
        };
        let found = generate(&area, home, 100.0, one_way, &[], None);
        assert!(found.len() > 2);
        for r in found {
            assert!((r.length_m / 6_000.0 - 1.0).abs() < OFFER);
            assert_joined(&area.graph, &r.way.legs);
            let end = r.way.legs.last().unwrap().0;
            let end = area.graph.segment(end).unwrap().point_at(r.way.end_at_m).0;
            let start = area.graph.segment(home).unwrap().point_at(100.0).0;
            assert!((end[0] - start[0]).hypot(end[1] - start[1]) > 3_000.0);
        }
    }

    /// The road nearest `[x, y]` blocks, a quarter of the way along it.
    fn pin(area: &AreaPack, x: f64, y: f64) -> (SegmentId, f64) {
        let near = area.graph.nearest([(x + 0.25) * BLOCK, y * BLOCK]);
        near.map(|(id, at_m, _)| (id, at_m)).unwrap()
    }

    /// How far along `r` each pin is passed, looking on from the last one.
    fn passed(area: &AreaPack, r: &Generated, pins: &[(SegmentId, f64)]) -> Vec<f64> {
        let (mut done, mut found) = (0.0, Vec::new());
        for (i, &(id, dir)) in r.way.legs.iter().enumerate() {
            let (from, to) = r.way.span(&area.graph, i);
            let length = area.graph.segment(id).unwrap().length_m();
            while let Some(&(_, at)) = pins.get(found.len()).filter(|p| p.0 == id) {
                let along = if dir == Dir::Forward { at } else { length - at };
                if along < from - 1e-6 || along > to + 1e-6 {
                    break;
                }
                found.push(done + along - from);
            }
            done += to - from;
        }
        found
    }

    #[test]
    fn places_picked_are_passed_in_order_and_the_distance_kept() {
        let (area, home) = town(41);
        let pins = [
            pin(&area, 26.0, 22.0),
            pin(&area, 24.0, 28.0),
            pin(&area, 16.0, 24.0),
        ];
        for shape in [Shape::Loop, Shape::OneWay] {
            for count in 1..=pins.len() {
                let pins = &pins[..count];
                let wish = Wish {
                    shape,
                    ..wish(25_000.0)
                };
                let found = generate(&area, home, 100.0, wish, pins, None);
                assert!(found.len() > 1, "{shape:?} {count}: {}", found.len());
                for r in &found {
                    assert!((r.length_m / 25_000.0 - 1.0).abs() < OFFER);
                    assert_joined(&area.graph, &r.way.legs);
                    assert_eq!(passed(&area, r, pins).len(), count);
                    let end = (r.way.legs.last().unwrap().0, r.way.end_at_m);
                    let last = if shape == Shape::Loop {
                        (home, 100.0)
                    } else {
                        pins[count - 1]
                    };
                    assert_eq!(end, last);
                }
            }
        }
    }

    #[test]
    fn places_too_far_for_the_distance_are_still_passed() {
        let (area, home) = town(41);
        let pins = [pin(&area, 35.0, 35.0)];
        let found = generate(&area, home, 100.0, wish(5_000.0), &pins, None);
        assert_eq!(found.len(), 1);
        assert!(found[0].length_m > 20_000.0);
        assert_eq!(passed(&area, &found[0], &pins).len(), 1);
    }

    #[test]
    fn hilly_climbs_and_flat_does_not() {
        let (area, home) = town(41);
        let climb = |terrain| {
            let wish = Wish {
                terrain,
                ..wish(12_000.0)
            };
            let best = generate(&area, home, 100.0, wish, &[], None).swap_remove(0);
            best.climbing_m / (best.length_m / 1000.0)
        };
        let (flat, rolling, hilly) = (
            climb(Terrain::Flat),
            climb(Terrain::Rolling),
            climb(Terrain::Hilly),
        );
        assert!(flat < 5.0, "{flat}");
        assert!((8.0..=14.0).contains(&rolling), "{rolling}");
        assert!(hilly > 15.0, "{hilly}");
    }

    #[test]
    fn tracks_are_sought_off_road_and_avoided_on_it() {
        let (mut area, home) = town(41);
        // Every third street is a bridleway.
        for id in 0..area.graph.segment_count() as u32 {
            let s = area.graph.segment_mut(id).unwrap();
            let [e, n] = s.points[0];
            let level = s.points[1][1] == n;
            let street = (if level { n } else { e } / BLOCK).round() as usize;
            if id != home && street % 3 == 1 {
                s.tags.highway = Some("bridleway".into());
            }
        }
        let share = |area: &AreaPack, off_road| {
            let wish = Wish {
                off_road,
                ..wish(15_000.0)
            };
            let best = generate(area, home, 100.0, wish, &[], None).swap_remove(0);
            let rough = best.way.legs.iter().filter(|l| {
                let tags = &area.graph.segment(l.0).unwrap().tags;
                !Surface::of(tags).is_paved()
            });
            rough.count() as f64 / best.way.legs.len() as f64
        };
        let (off, on) = (share(&area, true), share(&area, false));
        assert!(off > 0.6, "{off}");
        assert!(on < 0.1, "{on}");
        // No tracks at all: roads, rather than nothing.
        assert_eq!(share(&town(41).0, true), 0.0);
    }

    #[test]
    fn quiet_roads_keep_off_the_main_ones() {
        let (mut area, home) = town(41);
        // Every other street is a B road, so that missing them takes some doing.
        for id in 0..area.graph.segment_count() as u32 {
            let s = area.graph.segment_mut(id).unwrap();
            let [e, n] = s.points[0];
            let level = s.points[1][1] == n;
            let street = (if level { n } else { e } / BLOCK).round() as usize;
            if id != home && street % 2 == 1 {
                s.tags.highway = Some("secondary".into());
            }
        }
        let share = |quiet| {
            let wish = Wish {
                quiet,
                ..wish(15_000.0)
            };
            let best = generate(&area, home, 100.0, wish, &[], None).swap_remove(0);
            assert!((best.length_m / 15_000.0 - 1.0).abs() < OFFER);
            let main = best.way.legs.iter().filter(|l| {
                let tags = &area.graph.segment(l.0).unwrap().tags;
                matches!(tags.highway.as_deref(), Some("trunk" | "secondary"))
            });
            main.count() as f64 / best.way.legs.len() as f64
        };
        let (usual, quiet) = (share(false), share(true));
        assert!(quiet < 0.1 && quiet < usual, "{quiet} {usual}");
    }

    #[test]
    fn filling_in_finds_new_roads_ride_after_ride() {
        let (area, home) = town(41);
        let g = &area.graph;
        // Ride the first route offered, ten times over.
        let covered = |fill: bool| {
            let mut been = Ridden::default();
            for seed in 1..=10 {
                let wish = Wish {
                    seed,
                    ..wish(12_000.0)
                };
                let found = generate(&area, home, 100.0, wish, &[], fill.then_some(&been));
                let best = &found[0];
                assert!((best.length_m / 12_000.0 - 1.0).abs() < OFFER);
                assert_joined(g, &best.way.legs);
                let before = been.length_m();
                for leg in &best.way.legs {
                    let whole = (0.0, g.segment(leg.0).unwrap().length_m());
                    been.on.insert(leg.0, vec![whole]);
                }
                let new = been.length_m() - before;
                match best.new_m {
                    // Setting off halfway along a road, its two halves count once.
                    Some(said) => assert!((said - new).abs() < 250.0, "{said} {new}"),
                    None => assert!(!fill),
                }
            }
            been.length_m()
        };
        let (usual, filling) = (covered(false), covered(true));
        assert!(
            filling > 110_000.0 && filling > 1.5 * usual,
            "{filling} {usual}"
        );
    }

    #[test]
    fn a_seed_gives_the_same_routes_and_another_seed_others() {
        let (area, home) = town(41);
        let legs = |seed| {
            let wish = Wish {
                seed,
                ..wish(12_000.0)
            };
            let found = generate(&area, home, 100.0, wish, &[], None);
            found.into_iter().map(|r| r.way.legs).collect::<Vec<_>>()
        };
        assert_eq!(legs(1), legs(1));
        assert_ne!(legs(1)[0], legs(2)[0]);
    }

    #[test]
    fn a_map_too_small_offers_nothing() {
        let (area, home) = town(9);
        assert!(!generate(&area, home, 100.0, wish(5_000.0), &[], None).is_empty());
        assert!(generate(&area, home, 100.0, wish(60_000.0), &[], None).is_empty());
    }

    #[test]
    fn dead_ends_are_not_through_roads() {
        let (area, home) = town(5);
        let through = through_roads(&area.graph);
        assert!(!through[home as usize]);
        assert_eq!(through.iter().filter(|t| !**t).count(), 1);
    }
}
