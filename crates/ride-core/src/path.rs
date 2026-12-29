//! `path` — the cheapest way along the roads from one place to another.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

use crate::gpx::Leg;
use crate::graph::{Dir, Graph, SegmentId};
use crate::nav;

/// Setting off along `leg` from `at_m`, at a cost before the first metre.
#[derive(Clone, Copy, Debug)]
pub struct From {
    pub leg: Leg,
    pub at_m: f64,
    pub cost: f64,
}

/// Hundredths, so that costs can be ordered.
fn whole(cost: f64) -> u64 {
    (cost * 100.0).round() as u64
}

/// The cheapest way from any of `starts` to `goal`, a road and a place along
/// it. A metre costs what `per_metre` says of its road, never less than
/// nothing. One-way roads are respected and nobody turns round, except at a
/// dead end, for `turn`. The first leg is the start's, the last the goal's.
pub fn cheapest(
    graph: &Graph,
    starts: &[From],
    goal: (SegmentId, f64),
    turn: f64,
    per_metre: impl Fn(SegmentId) -> f64,
) -> Option<Vec<Leg>> {
    let left = |leg: Leg, at_m: f64| nav::distance_to_node(graph, leg.0, leg.1, at_m);
    // Cost to the end of each leg, and the leg before it.
    let mut open = BinaryHeap::new();
    let mut best: HashMap<Leg, (u64, Option<Leg>)> = HashMap::new();
    // Arriving: total, the leg before the last, and the last.
    let mut arrived: Option<(u64, Option<Leg>, Leg)> = None;
    let arrive = |arrived: &mut Option<(u64, Option<Leg>, Leg)>, total, before, leg| {
        if arrived.is_none_or(|a| total < a.0) {
            *arrived = Some((total, before, leg));
        }
    };
    for from in starts {
        let (leg, each) = (from.leg, per_metre(from.leg.0));
        let to_end = left(leg, from.at_m);
        let to_goal = to_end - left(leg, goal.1);
        if leg.0 == goal.0 && to_goal >= 0.0 {
            arrive(&mut arrived, whole(from.cost + to_goal * each), None, leg);
        }
        let end = whole(from.cost + to_end * each);
        if best.get(&leg).is_none_or(|b| end < b.0) {
            best.insert(leg, (end, None));
            open.push(Reverse((end, leg.0, leg.1 == Dir::Reverse)));
        }
    }
    while let Some(Reverse((cost, segment, reverse))) = open.pop() {
        if arrived.is_some_and(|a| a.0 <= cost) {
            break;
        }
        let dir = if reverse { Dir::Reverse } else { Dir::Forward };
        let leg = (segment, dir);
        if best[&leg].0 < cost {
            continue;
        }
        let exits = nav::exits(graph, segment, dir, 0.0);
        let dead_end = exits.iter().all(|e| e.uturn);
        let cost = cost + if dead_end { whole(turn) } else { 0 };
        for e in exits.iter().filter(|e| dead_end || !e.uturn) {
            let next = (e.segment, e.dir);
            let length = graph.segment(e.segment)?.length_m();
            let each = per_metre(e.segment);
            if e.segment == goal.0 {
                let total = cost + whole((length - left(next, goal.1)) * each);
                arrive(&mut arrived, total, Some(leg), next);
            }
            let end = cost + whole(length * each);
            if best.get(&next).is_none_or(|b| end < b.0) {
                best.insert(next, (end, Some(leg)));
                open.push(Reverse((end, next.0, next.1 == Dir::Reverse)));
            }
        }
    }

    let (_, mut before, last) = arrived?;
    let mut legs = vec![last];
    while let Some(leg) = before {
        legs.push(leg);
        before = best[&leg].1;
    }
    legs.reverse();
    Some(legs)
}
