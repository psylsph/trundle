//! `nav` — junction lookahead, exit ranking, selection lock, dead ends,
//! U-turns and roundabout logic (implementation-plan §4.1, build plan §8
//! "Free ride").
//!
//! Pure: geometry and tags in, decisions out. The engine owns the state
//! machine; this module owns what the decisions are.

use serde::Serialize;

use crate::graph::{Dir, Graph, NodeId, SegmentId};

/// Exits are shown from 150 m before the junction (build plan §8).
pub const LOOKAHEAD_M: f64 = 150.0;

/// The selection locks 10 m before the junction: after that, `←`/`→` are
/// ignored (build plan §8).
pub const LOCK_M: f64 = 10.0;

/// One way out of a junction node.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Exit {
    pub segment: SegmentId,
    /// Travel direction on that segment.
    pub dir: Dir,
    pub name: Option<String>,
    /// Deviation from the incoming heading, degrees in `[-180, 180]`,
    /// counter-clockwise positive.
    pub dev_deg: f64,
    /// True for turning back along the segment just ridden.
    pub uturn: bool,
}

/// Two junctions this close along a road ride as one: a staggered crossroads.
pub const OFFSET_M: f64 = 40.0;

/// Ranked exits at the node reached by `(segment, dir)` from `at_m` along the
/// segment's point order.
///
/// Ranking is the build plan §8 default: same road name first, then the
/// straightest line; the U-turn ranks last unless it is the only way out (a
/// dead end), where the engine turns round automatically.
pub fn exits(graph: &Graph, segment: SegmentId, dir: Dir, _at_m: f64) -> Vec<Exit> {
    let Some(seg) = graph.segment(segment) else {
        return Vec::new();
    };
    let node = match dir {
        Dir::Forward => seg.to,
        Dir::Reverse => seg.from,
    };
    // Heading of travel at the node.
    let h = match dir {
        Dir::Forward => seg.heading_at(seg.length_m()),
        Dir::Reverse => seg.heading_at(0.0) + std::f64::consts::PI,
    };
    let incoming_name = seg.tags.name.clone();
    let mut out: Vec<Exit> = Vec::new();
    for (id, d) in graph.outgoing_at(node) {
        let Some(es) = graph.segment(id) else {
            continue;
        };
        let uturn = id == segment && d == dir.flipped();
        if id == segment && d == dir {
            continue; // the way we came, forward: not a choice
        }
        let out_h = match d {
            Dir::Forward => es.heading_at(0.0),
            Dir::Reverse => es.heading_at(es.length_m()) + std::f64::consts::PI,
        };
        let dev = wrap_deg((out_h - h).to_degrees());
        out.push(Exit {
            segment: id,
            dir: d,
            name: es.tags.name.clone(),
            dev_deg: dev,
            uturn,
        });
    }
    // Rank (build plan §8): the U-turn never comes first; then the same road
    // name; then the straightest line.
    let same_name = |e: &Exit| match (&e.name, &incoming_name) {
        (Some(x), Some(y)) => x == y,
        _ => false,
    };
    let key = |e: &Exit| (e.uturn, !same_name(e), e.dev_deg.abs());
    out.sort_by(|a, b| {
        let (ua, na, da) = key(a);
        let (ub, nb, db) = key(b);
        ua.cmp(&ub).then(na.cmp(&nb)).then(da.total_cmp(&db))
    });
    out
}

/// One thing the rider can pick at a junction: the turn to take there, and,
/// across a staggered crossroads, the turn to take at the second junction.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub hop: Exit,
    pub then: Option<Exit>,
}

impl Choice {
    /// Where the choice ends up, as the rider is offered it.
    pub fn exit(&self) -> Exit {
        self.then.clone().unwrap_or_else(|| self.hop.clone())
    }
}

/// The choices on arriving by `(segment, dir)`, in the order of [`exits`].
/// A way out that reaches another junction within [`OFFSET_M`] is replaced by
/// that junction's ways out, so every direction of an offset crossroads is
/// offered before the first turn. The default stays what it was.
pub fn choices(graph: &Graph, segment: SegmentId, dir: Dir) -> Vec<Choice> {
    let mut out = Vec::new();
    for hop in exits(graph, segment, dir, 0.0) {
        let beyond = beyond(graph, segment, dir, &hop);
        if beyond.is_empty() {
            out.push(Choice { hop, then: None });
        } else {
            out.extend(beyond.into_iter().map(|then| Choice {
                hop: hop.clone(),
                then: Some(then),
            }));
        }
    }
    out
}

/// The ways out of a junction just past `hop`, with `dev_deg` measured from
/// the approach. Empty when there is none to fold in.
fn beyond(graph: &Graph, segment: SegmentId, dir: Dir, hop: &Exit) -> Vec<Exit> {
    let roundabout = |id| graph.segment(id).is_some_and(|s| s.tags.roundabout);
    if hop.uturn || roundabout(hop.segment) {
        return Vec::new();
    }
    let (Some(approach), Some(link)) = (graph.segment(segment), graph.segment(hop.segment)) else {
        return Vec::new();
    };
    let start = match hop.dir {
        Dir::Forward => 0.0,
        Dir::Reverse => link.length_m(),
    };
    let Some(next) = next_decision(graph, hop.segment, hop.dir, start, OFFSET_M) else {
        return Vec::new();
    };
    // A short loop back to here, or a roundabout, stays its own decision.
    if next.segment == segment || roundabout_exits(graph, next.segment, next.dir).is_some() {
        return Vec::new();
    }
    let heading_in = match dir {
        Dir::Forward => approach.heading_at(approach.length_m()),
        Dir::Reverse => approach.heading_at(0.0) + std::f64::consts::PI,
    };
    exits(graph, next.segment, next.dir, 0.0)
        .into_iter()
        .filter(|e| !e.uturn)
        .filter_map(|e| {
            let s = graph.segment(e.segment)?;
            let out_h = match e.dir {
                Dir::Forward => s.heading_at(0.0),
                Dir::Reverse => s.heading_at(s.length_m()) + std::f64::consts::PI,
            };
            Some(Exit {
                dev_deg: wrap_deg((out_h - heading_in).to_degrees()),
                ..e
            })
        })
        .collect()
}

/// The next place the rider has a choice to make (or must turn round).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Decision {
    /// The segment and direction that arrive at the decision node. Differs
    /// from the current one when pass-through nodes lie in between.
    pub segment: SegmentId,
    pub dir: Dir,
    /// Metres from the current position to the node.
    pub distance_m: f64,
}

/// True when arriving on `(segment, dir)` offers a choice, or no way onward.
/// Nodes with exactly one way on (OSM splits ways for tag changes) are not.
pub fn is_decision(ranked: &[Exit]) -> bool {
    ranked.iter().filter(|e| !e.uturn).count() != 1
}

/// Walk forward through pass-through nodes to the next decision within
/// `horizon_m`.
pub fn next_decision(
    graph: &Graph,
    segment: SegmentId,
    dir: Dir,
    at_m: f64,
    horizon_m: f64,
) -> Option<Decision> {
    let mut d = Decision {
        segment,
        dir,
        distance_m: distance_to_node(graph, segment, dir, at_m),
    };
    // The hop cap guards against a ring of zero-length segments.
    for _ in 0..256 {
        if d.distance_m > horizon_m {
            return None;
        }
        let ranked = exits(graph, d.segment, d.dir, 0.0);
        // Entering a roundabout is a choice even with one road onto the ring.
        if is_decision(&ranked) || roundabout_exits(graph, d.segment, d.dir).is_some() {
            return Some(d);
        }
        let on = ranked.iter().find(|e| !e.uturn)?;
        d.segment = on.segment;
        d.dir = on.dir;
        d.distance_m += graph.segment(on.segment)?.length_m();
    }
    None
}

/// The exits of the roundabout entered from `(segment, dir)`, in the order the
/// rider passes them going round (the ring is one-way, so clockwise in the
/// UK). `None` when this is not a roundabout entry. `dev_deg` is measured
/// against the approach heading, so the UI arrows show where each road leads.
/// Ranked by nothing: index 0 is the first exit reached.
pub fn roundabout_exits(graph: &Graph, segment: SegmentId, dir: Dir) -> Option<Vec<Exit>> {
    let approach = graph.segment(segment)?;
    if approach.tags.roundabout {
        return None;
    }
    let mut ring = exits(graph, segment, dir, 0.0)
        .into_iter()
        .find(|e| !e.uturn && graph.segment(e.segment).is_some_and(|s| s.tags.roundabout))?;
    let heading_in = match dir {
        Dir::Forward => approach.heading_at(approach.length_m()),
        Dir::Reverse => approach.heading_at(0.0) + std::f64::consts::PI,
    };
    let mut out: Vec<Exit> = Vec::new();
    let mut seen = Vec::new();
    while !seen.contains(&ring.segment) && seen.len() < 256 {
        seen.push(ring.segment);
        let mut on_ring = None;
        for e in exits(graph, ring.segment, ring.dir, 0.0) {
            let s = graph.segment(e.segment)?;
            if s.tags.roundabout {
                if !e.uturn {
                    on_ring = Some(e);
                }
                continue;
            }
            let out_h = match e.dir {
                Dir::Forward => s.heading_at(0.0),
                Dir::Reverse => s.heading_at(s.length_m()) + std::f64::consts::PI,
            };
            out.push(Exit {
                dev_deg: wrap_deg((out_h - heading_in).to_degrees()),
                uturn: e.segment == segment,
                ..e
            });
        }
        match on_ring {
            Some(next) => ring = next,
            None => break,
        }
    }
    (!out.is_empty()).then_some(out)
}

/// The default roundabout exit: same road name, else straightest; going back
/// the way we came only if nothing else leaves the ring.
pub fn roundabout_default(graph: &Graph, segment: SegmentId, ring_exits: &[Exit]) -> usize {
    let name = graph.segment(segment).and_then(|s| s.tags.name.clone());
    let key = |e: &Exit| (e.uturn, name.is_none() || e.name != name, e.dev_deg.abs());
    (0..ring_exits.len())
        .min_by(|&a, &b| {
            let (ua, na, da) = key(&ring_exits[a]);
            let (ub, nb, db) = key(&ring_exits[b]);
            ua.cmp(&ub).then(na.cmp(&nb)).then(da.total_cmp(&db))
        })
        .unwrap_or(0)
}

/// True when any segment touching `node` is tagged as a roundabout: the UI
/// draws ring arrows and the rider picks an exit, then travels clockwise
/// (the ring's one-way direction carries the circulation).
pub fn is_roundabout_node(graph: &Graph, node: NodeId) -> bool {
    graph
        .outgoing_at(node)
        .iter()
        .any(|(id, _)| graph.segment(*id).is_some_and(|s| s.tags.roundabout))
}

/// Distance from the current position to the node being approached, metres.
pub fn distance_to_node(graph: &Graph, segment: SegmentId, dir: Dir, at_m: f64) -> f64 {
    let Some(seg) = graph.segment(segment) else {
        return f64::INFINITY;
    };
    let len = seg.length_m();
    match dir {
        Dir::Forward => (len - at_m).max(0.0),
        Dir::Reverse => at_m.max(0.0),
    }
}

/// The selection is locked once inside `LOCK_M` of the node.
pub fn is_locked(distance_m: f64) -> bool {
    distance_m <= LOCK_M
}

/// Wrap degrees into `[-180, 180]`.
fn wrap_deg(d: f64) -> f64 {
    let mut d = d.rem_euclid(360.0);
    if d > 180.0 {
        d -= 360.0;
    }
    d
}

/// A chosen path for "take me home" or a GPX route: which segment to be on
/// and which ranked exit to preselect at its end node. Routing search lands
/// with take-me-home (implementation-plan §7.4); the engine only applies
/// preselections.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RouteStep {
    pub segment: SegmentId,
    /// The exit segment to take at the end of `segment`.
    pub exit_segment: SegmentId,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Route {
    pub steps: Vec<RouteStep>,
}

impl Route {
    /// Given the current segment and the ranked exits at its end node, return
    /// the index of the preselected exit, or `None` to keep the default.
    pub fn preselect(&self, segment: SegmentId, ranked: &[Exit]) -> Option<usize> {
        let step = self.steps.iter().find(|s| s.segment == segment)?;
        ranked
            .iter()
            .position(|e| e.segment == step.exit_segment && !e.uturn)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::{Graph, Segment, SegmentTags};

    fn seg(
        id: SegmentId,
        from: NodeId,
        to: NodeId,
        pts: Vec<[f64; 2]>,
        tags: SegmentTags,
    ) -> Segment {
        Segment {
            id,
            from,
            to,
            points: pts,
            tags,
        }
    }

    fn named(name: &str) -> SegmentTags {
        SegmentTags {
            name: Some(name.into()),
            ..Default::default()
        }
    }

    /// T-junction: stem west→east, then a same-name continuation north, a
    /// cross street east and a dead-end stub west.
    fn t_graph() -> Graph {
        let mut g = Graph::new();
        let a = g.add_node([0.0, 0.0]);
        let b = g.add_node([100.0, 0.0]);
        let n = g.add_node([100.0, 100.0]);
        let e = g.add_node([200.0, 0.0]);
        let w = g.add_node([150.0, -50.0]);
        g.add_segment(seg(
            0,
            a,
            b,
            vec![[0.0, 0.0], [100.0, 0.0]],
            named("Hall Lane"),
        ));
        g.add_segment(seg(
            1,
            b,
            n,
            vec![[100.0, 0.0], [100.0, 100.0]],
            named("Hall Lane"),
        ));
        g.add_segment(seg(
            2,
            b,
            e,
            vec![[100.0, 0.0], [200.0, 0.0]],
            named("Cross Rd"),
        ));
        g.add_segment(seg(
            3,
            b,
            w,
            vec![[100.0, 0.0], [150.0, -50.0]],
            named("Close"),
        ));
        g.finish();
        g
    }

    #[test]
    fn ranking_puts_same_name_first_then_straightest() {
        let g = t_graph();
        let ex = exits(&g, 0, Dir::Forward, 90.0);
        // Coming eastbound on Hall Lane: the same-name continuation north is
        // the default even though Cross Rd is straighter; then straightest;
        // then the rest; U-turn last.
        assert_eq!(ex[0].segment, 1, "same name first: {:?}", ex);
        assert_eq!(ex[1].segment, 2, "then straightest");
        assert_eq!(ex[1].dev_deg.abs(), 0.0);
        assert_eq!(ex[2].segment, 3);
        assert!(ex[3].uturn, "U-turn ranks last: {:?}", ex);
        assert_eq!(ex[3].segment, 0);
    }

    #[test]
    fn without_a_same_name_exit_the_straightest_comes_first() {
        // Drop the name from the north continuation: nothing matches Hall
        // Lane, so the straight east exit wins.
        let mut g = t_graph();
        g.segment_mut(1).unwrap().tags = SegmentTags::default();
        let ex = exits(&g, 0, Dir::Forward, 90.0);
        assert_eq!(ex[0].segment, 2, "straightest first: {:?}", ex);
        assert_eq!(ex[1].segment, 3, "then the next-straightest");
        assert_eq!(ex[2].segment, 1, "unnamed continuation before the U-turn");
        assert!(ex[3].uturn);
    }

    #[test]
    fn dead_end_offers_only_the_uturn() {
        let mut g = Graph::new();
        let a = g.add_node([0.0, 0.0]);
        let b = g.add_node([100.0, 0.0]);
        g.add_segment(seg(
            0,
            a,
            b,
            vec![[0.0, 0.0], [100.0, 0.0]],
            named("Blind Alley"),
        ));
        g.finish();
        let ex = exits(&g, 0, Dir::Forward, 99.0);
        assert_eq!(ex.len(), 1);
        assert!(ex[0].uturn);
        assert_eq!(ex[0].segment, 0);
        assert!(ex[0].dev_deg.abs() > 179.0);
    }

    #[test]
    fn one_way_is_respected() {
        let mut g = Graph::new();
        let a = g.add_node([0.0, 0.0]);
        let b = g.add_node([100.0, 0.0]);
        let c = g.add_node([200.0, 0.0]);
        // a→b one-way eastbound; b→c two-way.
        g.add_segment(seg(0, a, b, vec![[0.0, 0.0], [100.0, 0.0]], {
            let mut t = named("One Way");
            t.one_way = true;
            t
        }));
        g.add_segment(seg(
            1,
            b,
            c,
            vec![[100.0, 0.0], [200.0, 0.0]],
            named("Next"),
        ));
        g.finish();
        // Riding seg0 forward to b: seg1 leaves forwards. The one-way we
        // arrived on offers no U-turn; the engine's dead-end rule is the only
        // override for that case.
        let ex = exits(&g, 0, Dir::Forward, 99.0);
        assert_eq!(ex.len(), 1);
        assert_eq!(ex[0].segment, 1);
        assert!(!ex[0].uturn);
    }

    #[test]
    fn roundabout_node_detected_and_clockwise_ring_followed() {
        let mut g = Graph::new();
        let n = g.add_node([0.0, 100.0]);
        let e = g.add_node([100.0, 0.0]);
        let s = g.add_node([0.0, -100.0]);
        let w = g.add_node([-100.0, 0.0]);
        let entry = g.add_node([-300.0, -100.0]);
        let ring = |id, from, to, a, b| {
            seg(
                id,
                from,
                to,
                vec![a, b],
                SegmentTags {
                    roundabout: true,
                    one_way: true,
                    ..Default::default()
                },
            )
        };
        // Clockwise in BNG (x east, y north): N→E→S→W→N.
        g.add_segment(ring(0, n, e, [0.0, 100.0], [100.0, 0.0]));
        g.add_segment(ring(1, e, s, [100.0, 0.0], [0.0, -100.0]));
        g.add_segment(ring(2, s, w, [0.0, -100.0], [-100.0, 0.0]));
        g.add_segment(ring(3, w, n, [-100.0, 0.0], [0.0, 100.0]));
        g.add_segment(seg(
            4,
            entry,
            s,
            vec![[-300.0, -100.0], [0.0, -100.0]],
            named("Approach"),
        ));
        g.finish();
        assert!(is_roundabout_node(&g, s));
        // Arriving at S heading east: the ring leaves westbound (seg 2,
        // clockwise), the U-turn goes back east.
        let ex = exits(&g, 4, Dir::Forward, 290.0);
        assert_eq!(ex[0].segment, 2);
        assert_eq!(ex[0].dir, Dir::Forward);
        assert!(ex[1].uturn);
    }

    #[test]
    fn lock_threshold_and_distance_to_node() {
        assert!(!is_locked(10.5));
        assert!(is_locked(10.0));
        assert!(is_locked(0.0));
        let mut g = Graph::new();
        let a = g.add_node([0.0, 0.0]);
        let b = g.add_node([100.0, 0.0]);
        g.add_segment(seg(0, a, b, vec![[0.0, 0.0], [100.0, 0.0]], named("x")));
        g.finish();
        assert!((distance_to_node(&g, 0, Dir::Forward, 95.0) - 5.0).abs() < 1e-9);
        assert!((distance_to_node(&g, 0, Dir::Reverse, 95.0) - 95.0).abs() < 1e-9);
    }

    #[test]
    fn route_preselects_by_exit_segment() {
        let g = t_graph();
        let ex = exits(&g, 0, Dir::Forward, 90.0);
        let route = Route {
            steps: vec![RouteStep {
                segment: 0,
                exit_segment: 1,
            }],
        };
        // seg1 (the same-name continuation) ranks first.
        assert_eq!(route.preselect(0, &ex), Some(0));
        let other = Route {
            steps: vec![RouteStep {
                segment: 9,
                exit_segment: 1,
            }],
        };
        assert_eq!(other.preselect(0, &ex), None);
    }
}
