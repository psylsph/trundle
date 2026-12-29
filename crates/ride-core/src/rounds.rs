//! `rounds` — routes made up for the rider: out from home and back again by
//! other roads, about as far as asked.
//!
//! Each try lays a circle through home on the map, heads for three places on
//! it in turn, and changes the circle's size until the length is right.

use std::collections::HashSet;
use std::f64::consts::{PI, TAU};

use crate::gpx::Matched;
use crate::graph::{Dir, Graph, SegmentId};
use crate::path::{From, cheapest};

/// Ways to set off from home that are tried.
const HEADINGS: usize = 24;
/// Different rounds offered at most.
const OFFERED: usize = 6;
/// Roads wander: a round is about this much longer than its circle.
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
/// Rounds that share this much of their roads are the same round.
const SAME: f64 = 0.6;

/// One suggestion.
#[derive(Clone, Debug)]
pub struct Round {
    pub way: Matched,
    pub length_m: f64,
    /// Which way it lies from home, radians counter-clockwise from east.
    pub heading: f64,
}

/// A metre of this road, in metres of quiet lane.
fn dislike(highway: Option<&str>) -> f64 {
    match highway.map(|h| h.trim_end_matches("_link")) {
        Some("trunk") => 4.0,
        Some("primary") => 2.5,
        Some("secondary") => 1.4,
        Some("tertiary" | "unclassified") => 1.0,
        Some("residential" | "living_street") | None => 1.3,
        Some("cycleway") => 1.5,
        _ => 3.0,
    }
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

/// Rounds of about `metres` from `at_m` along `home` and back to it, best
/// first and each by mostly different roads. Fewer, or none, where the map
/// does not reach far enough.
pub fn rounds(graph: &Graph, home: SegmentId, at_m: f64, metres: f64) -> Vec<Round> {
    let Some(first) = graph.segment(home) else {
        return Vec::new();
    };
    let finder = Finder {
        graph,
        home,
        at_m,
        start: first.point_at(at_m).0,
        through: through_roads(graph),
    };
    let mut found: Vec<(f64, Round)> = (0..HEADINGS)
        .filter_map(|i| finder.sized(i as f64 * TAU / HEADINGS as f64, metres))
        .collect();
    found.sort_by(|a, b| a.0.total_cmp(&b.0));

    let mut offered: Vec<(HashSet<SegmentId>, Round)> = Vec::new();
    for (_, round) in found {
        let roads: HashSet<_> = round.way.legs.iter().map(|l| l.0).collect();
        let length = |ids: &mut dyn Iterator<Item = &SegmentId>| -> f64 {
            ids.filter_map(|&id| graph.segment(id))
                .map(|s| s.length_m())
                .sum()
        };
        let all = length(&mut roads.iter());
        let new = offered
            .iter()
            .all(|(other, _)| length(&mut roads.intersection(other)) < SAME * all);
        if new && offered.len() < OFFERED {
            offered.push((roads, round));
        }
    }
    offered.into_iter().map(|(_, round)| round).collect()
}

struct Finder<'a> {
    graph: &'a Graph,
    home: SegmentId,
    at_m: f64,
    start: [f64; 2],
    through: Vec<bool>,
}

impl Finder<'_> {
    /// The best round lying towards `heading`, and how bad it is.
    fn sized(&self, heading: f64, metres: f64) -> Option<(f64, Round)> {
        let mut radius = metres / (TAU * WANDER);
        let mut best: Option<(f64, Round)> = None;
        for _ in 0..5 {
            let Some((badness, round)) = self.round(heading, radius, metres) else {
                // Off the map, or no way through: try nearer home.
                radius *= 0.8;
                continue;
            };
            let off = round.length_m / metres;
            if (off - 1.0).abs() < OFFER && best.as_ref().is_none_or(|b| badness < b.0) {
                best = Some((badness, round));
            }
            if (off - 1.0).abs() < CLOSE {
                break;
            }
            radius /= off.clamp(0.5, 2.0);
        }
        best
    }

    /// A round by way of three places on a circle of `radius` through home.
    fn round(&self, heading: f64, radius: f64, metres: f64) -> Option<(f64, Round)> {
        let [e, n] = self.start;
        let centre = [e + radius * heading.cos(), n + radius * heading.sin()];
        let mut goals = Vec::new();
        for quarter in 1..4 {
            let a = heading + PI + f64::from(quarter) * PI / 2.0;
            let place = [centre[0] + radius * a.cos(), centre[1] + radius * a.sin()];
            goals.push(self.road_near(place, (radius * 0.4).max(NEAR_M))?);
        }
        goals.push((self.home, self.at_m));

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
        for goal in goals {
            let part = cheapest(self.graph, &starts, goal, TURN_M, |id| {
                let road = self.graph.segment(id);
                let each = dislike(road.and_then(|s| s.tags.highway.as_deref()));
                each * if used.contains(&id) { AGAIN } else { 1.0 }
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
            end_at_m: self.at_m,
            turns: Vec::new(),
            matched: 1.0,
        };

        // Having to turn round in a dead end spoils a round.
        let turned = way.legs.windows(2).filter(|w| w[0].0 == w[1].0).count();
        let (mut length, mut again, mut busy) = (0.0, 0.0, 0.0);
        let mut seen = HashSet::new();
        for (i, leg) in way.legs.iter().enumerate() {
            let (from, to) = way.span(self.graph, i);
            let road = to - from;
            length += road;
            if !seen.insert(leg.0) {
                again += road;
            }
            let highway = self.graph.segment(leg.0)?.tags.highway.as_deref();
            busy += road * (dislike(highway) - 1.0);
        }
        if length <= 0.0 {
            return None;
        }
        let badness = (length / metres - 1.0).abs()
            + 1.5 * again / length
            + 0.3 * busy / length
            + 0.2 * turned as f64;
        let round = Round {
            way,
            length_m: length,
            heading,
        };
        Some((badness, round))
    }

    /// The middle of the nearest pleasant road that goes somewhere.
    fn road_near(&self, place: [f64; 2], within_m: f64) -> Option<(SegmentId, f64)> {
        self.graph
            .within(place, within_m)
            .into_iter()
            .filter(|&(id, ..)| {
                let road = self.graph.segment(id);
                self.through[id as usize]
                    && road.is_some_and(|s| dislike(s.tags.highway.as_deref()) < 2.0)
            })
            .min_by(|a, b| a.2.total_cmp(&b.2).then(a.0.cmp(&b.0)))
            .map(|(id, at, _)| (id, at))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::{Segment, SegmentTags};

    const BLOCK: f64 = 400.0;

    /// A town of square blocks, `n` each way, with home up a 200 m close off
    /// its middle. Every eighth street is a trunk road.
    fn town(n: usize) -> (Graph, SegmentId) {
        let mut g = Graph::new();
        let road = |g: &mut Graph, a: u32, b: u32, highway: &str| {
            let points = vec![g.node(a).unwrap().pos, g.node(b).unwrap().pos];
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
        (g, home)
    }

    #[test]
    fn rounds_are_the_length_asked_and_come_home_by_other_roads() {
        let (g, home) = town(41);
        for metres in [5_000.0, 15_000.0, 30_000.0] {
            let found = rounds(&g, home, 100.0, metres);
            assert!(found.len() > 2, "{metres}: {}", found.len());
            for r in &found {
                assert!((r.length_m / metres - 1.0).abs() < OFFER, "{}", r.length_m);
                let (first, last) = (r.way.legs[0], *r.way.legs.last().unwrap());
                assert_eq!((first.0, last.0), (home, home));
                // Each road joins the next.
                for w in r.way.legs.windows(2) {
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
                // Only the close has to be ridden twice.
                let mut seen = HashSet::new();
                let twice: Vec<_> = r
                    .way
                    .legs
                    .iter()
                    .filter(|l| l.0 != home && !seen.insert(l.0))
                    .collect();
                assert!(twice.len() <= 2, "{metres}: {twice:?}");
                let trunk =
                    r.way.legs.iter().filter(|l| {
                        g.segment(l.0).unwrap().tags.highway.as_deref() == Some("trunk")
                    });
                assert!(trunk.count() * 5 < r.way.legs.len());
            }
        }
    }

    #[test]
    fn a_map_too_small_offers_nothing() {
        let (g, home) = town(9);
        assert!(!rounds(&g, home, 100.0, 5_000.0).is_empty());
        assert!(rounds(&g, home, 100.0, 60_000.0).is_empty());
    }

    #[test]
    fn dead_ends_are_not_through_roads() {
        let (g, home) = town(5);
        let through = through_roads(&g);
        assert!(!through[home as usize]);
        assert_eq!(through.iter().filter(|t| !**t).count(), 1);
    }
}
