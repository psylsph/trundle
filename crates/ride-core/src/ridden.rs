//! `ridden` — which roads past rides have been along.
//!
//! Rides are fitted by where they went, not by road number: the map may have
//! been rebuilt since, or the ride may have been on another.

use std::collections::BTreeMap;

use crate::graph::{Graph, Segment, SegmentId};

/// How far from a road's line a ride on it may be, metres.
const NEAR_M: f64 = 8.0;
/// Points closer than this say nothing about which way the rider faced.
const STILL_M: f64 = 1.0;
/// Bits of side road shorter than this are only a junction gone through.
const STUB_M: f64 = 15.0;

/// What has been ridden, each stretch once however often it was.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ridden {
    /// Along each road, in its own direction: from and to, metres.
    pub on: BTreeMap<SegmentId, Vec<(f64, f64)>>,
    /// Lines ridden where the map has no road.
    pub off: Vec<Vec<[f64; 2]>>,
}

impl Ridden {
    pub fn length_m(&self) -> f64 {
        self.on.values().flatten().map(|(a, b)| b - a).sum()
    }

    /// The stretches of road, as lines.
    pub fn lines(&self, graph: &Graph) -> Vec<Vec<[f64; 2]>> {
        let of = |(&id, spans): (&SegmentId, &Vec<(f64, f64)>)| {
            let road = graph.segment(id)?;
            Some(spans.iter().map(|&s| cut(road, s)).collect::<Vec<_>>())
        };
        self.on.iter().filter_map(of).flatten().collect()
    }
}

/// The part of a road's line between two places along it.
fn cut(road: &Segment, (from, to): (f64, f64)) -> Vec<[f64; 2]> {
    let mut line = vec![road.point_at(from).0];
    let mut at = 0.0;
    for w in road.points.windows(2) {
        at += apart(w[0], w[1]);
        if at > from && at < to {
            line.push(w[1]);
        }
    }
    line.push(road.point_at(to).0);
    line
}

fn apart(a: [f64; 2], b: [f64; 2]) -> f64 {
    (b[0] - a[0]).hypot(b[1] - a[1])
}

/// Fit `tracks`, points a second or so apart, to the roads.
pub fn ridden(graph: &Graph, tracks: &[Vec<[f64; 2]>]) -> Ridden {
    let mut out = Ridden::default();
    for track in tracks {
        let mut track = track.clone();
        track.dedup_by(|b, a| apart(*a, *b) < STILL_M);
        let place = |i: usize| {
            let (a, b) = (
                track[i.saturating_sub(1)],
                track[(i + 1).min(track.len() - 1)],
            );
            let heading = (b[1] - a[1]).atan2(b[0] - a[0]);
            let found = graph.locate(track[i], heading, NEAR_M);
            found.map(|(id, _, at)| (id, at))
        };
        let places: Vec<_> = (0..track.len()).map(place).collect();
        for (i, w) in places.windows(2).enumerate() {
            if let [Some(a), Some(b)] = *w {
                let moved = apart(track[i], track[i + 1]);
                for (id, from, to) in between(graph, a, b, 2.0 * moved + 2.0 * NEAR_M) {
                    let span = (from.min(to), from.max(to));
                    out.on.entry(id).or_default().push(span);
                }
            }
        }
        // Off the map, from the last place on it to the first back on it.
        let mut i = 0;
        while i < places.len() {
            let len = places[i..].iter().take_while(|p| p.is_none()).count();
            if len > 1 {
                let end = (i + len + 1).min(track.len());
                out.off.push(track[i.saturating_sub(1)..end].to_vec());
            }
            i += len.max(1);
        }
    }
    for (&id, spans) in &mut out.on {
        spans.sort_by(|a, b| a.0.total_cmp(&b.0));
        spans.dedup_by(|b, a| {
            let joined = b.0 <= a.1 + STILL_M;
            if joined {
                a.1 = a.1.max(b.1);
            }
            joined
        });
        let least = graph.segment(id).map_or(0.0, |s| s.length_m() - STILL_M);
        spans.retain(|(a, b)| b - a >= STUB_M.min(least));
    }
    out.on.retain(|_, spans| !spans.is_empty());
    out
}

type Place = (SegmentId, f64);
/// A stretch along a road, in the direction ridden.
type Along = (SegmentId, f64, f64);

/// The stretches of road from one place to another a moment later: along one
/// road, or over a junction, or two with a short road between them. None if
/// that is longer than `most`.
fn between(graph: &Graph, a: Place, b: Place, most: f64) -> Vec<Along> {
    if a.0 == b.0 && (b.1 - a.1).abs() <= most {
        return vec![(a.0, a.1, b.1)];
    }
    let ends = |id| {
        let road: Option<&Segment> = graph.segment(id);
        road.map_or(Vec::new(), |s| vec![(s.from, 0.0), (s.to, s.length_m())])
    };
    let mut best: Option<(f64, Vec<Along>)> = None;
    let mut offer = |way: Vec<Along>| {
        let long = way.iter().map(|(_, from, to)| (to - from).abs()).sum();
        if long <= most && best.as_ref().is_none_or(|b| long < b.0) {
            best = Some((long, way));
        }
    };
    for (leave, out_at) in ends(a.0) {
        for (enter, in_at) in ends(b.0) {
            let (first, last) = ((a.0, a.1, out_at), (b.0, in_at, b.1));
            if leave == enter {
                offer(vec![first, last]);
                continue;
            }
            for (id, _) in graph.outgoing_at(leave) {
                let far = ends(id);
                let along = |n| far.iter().find(|e| e.0 == n).map(|e| e.1);
                if let (Some(from), Some(to)) = (along(leave), along(enter)) {
                    offer(vec![first, (id, from, to), last]);
                }
            }
        }
    }
    best.map_or(Vec::new(), |b| b.1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::SegmentTags;

    /// A 1 km road east through (500, 0), where another goes 500 m north.
    fn tee() -> Graph {
        let mut g = Graph::new();
        let ends = [[0.0, 0.0], [500.0, 0.0], [1000.0, 0.0], [500.0, 500.0]];
        let n = ends.map(|p| g.add_node(p));
        for (id, (from, to)) in (0..).zip([(0, 1), (1, 2), (1, 3)]) {
            g.add_segment(Segment {
                id,
                from: n[from],
                to: n[to],
                points: vec![ends[from], ends[to]],
                tags: SegmentTags::default(),
            });
        }
        g.finish();
        g
    }

    fn line(from: [f64; 2], to: [f64; 2]) -> Vec<[f64; 2]> {
        let steps = (apart(from, to) / 8.0).ceil();
        (0..=steps as usize)
            .map(|i| [0, 1].map(|k| from[k] + (to[k] - from[k]) * i as f64 / steps))
            .collect()
    }

    #[test]
    fn a_road_ridden_often_counts_once_and_only_as_far_as_it_was() {
        let g = tee();
        let there = line([100.0, 1.0], [700.0, 1.0]);
        let back = there.iter().rev().copied().collect();
        let r = ridden(&g, &[there, back]);
        assert!((r.length_m() - 600.0).abs() < 1.0, "{}", r.length_m());
        assert_eq!(r.on.keys().copied().collect::<Vec<_>>(), [0, 1]);
        assert_eq!(r.on[&0].len(), 1);
        assert!(r.off.is_empty());
        let lines = r.lines(&g);
        assert_eq!(lines.len(), 2);
        assert!((lines[0][0][0] - 100.0).abs() < 0.1);
        assert_eq!(lines[0].last(), Some(&[500.0, 0.0]));
    }

    #[test]
    fn a_turn_is_ridden_up_to_the_corner_on_both_roads() {
        let g = tee();
        let mut track = line([300.0, 0.0], [497.0, 0.0]);
        track.extend(line([500.0, 5.0], [500.0, 205.0]));
        let r = ridden(&g, &[track]);
        assert!((r.length_m() - 405.0).abs() < 2.0, "{}", r.length_m());
        assert_eq!(r.on.keys().copied().collect::<Vec<_>>(), [0, 2]);
    }

    #[test]
    fn off_the_map_the_line_itself_is_kept() {
        let g = tee();
        let r = ridden(&g, &[line([800.0, 0.0], [2000.0, 0.0])]);
        assert!((r.length_m() - 200.0).abs() < 10.0, "{}", r.length_m());
        assert_eq!(r.off.len(), 1);
        assert_eq!(r.off[0].last(), Some(&[2000.0, 0.0]));
        // Without a map at all, everything is.
        let r = ridden(&Graph::new(), &[line([0.0, 0.0], [100.0, 0.0])]);
        assert_eq!((r.length_m(), r.off.len()), (0.0, 1));
        assert_eq!(ridden(&g, &[vec![], vec![[0.0, 0.0]]]), Ridden::default());
    }
}
