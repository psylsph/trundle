//! `home` — the shortest way back by road (build plan §8, "take me home").

use crate::area::Home;
use crate::engine::Start;
use crate::generate::wary;
use crate::gpx::Matched;
use crate::graph::{Dir, Graph, SegmentId};
use crate::path::{From, cheapest};

/// Turning round is worth it only to save this much. The same goes for a dead
/// end, or every side road's stub would be a free place to turn.
const TURN_M: f64 = 250.0;

/// The shortest way from home to the start of `route`, setting off either way.
pub fn way_to_start(graph: &Graph, home: &Home, route: &Matched) -> Option<Matched> {
    let one_way = graph.segment(home.segment)?.tags.one_way;
    [Dir::Forward, Dir::Reverse]
        .into_iter()
        .filter(|&dir| dir == Dir::Forward || !one_way)
        .filter_map(|dir| {
            let here = Start {
                segment: home.segment,
                dir,
                at_m: home.at_m,
            };
            way_home(
                graph,
                here,
                (route.legs[0].0, route.start_at_m),
                false,
                false,
            )
        })
        .min_by(|a, b| a.length_m(graph).total_cmp(&b.length_m(graph)))
}

/// The shortest way from `here` to `home`, a road and a place along it, as a
/// route to follow; `quiet`: by quiet roads, though it is further. Nobody turns round in the road, except at a dead end and, if
/// `may_turn`, once at the very start.
pub fn way_home(
    graph: &Graph,
    here: Start,
    home: (SegmentId, f64),
    may_turn: bool,
    quiet: bool,
) -> Option<Matched> {
    let first = graph.segment(here.segment)?;
    let start = (here.segment, here.dir);
    let mut starts = vec![From {
        leg: start,
        at_m: here.at_m,
        cost: 0.0,
    }];
    if may_turn && !(first.tags.one_way && here.dir == Dir::Forward) {
        starts.push(From {
            leg: (here.segment, here.dir.flipped()),
            at_m: here.at_m,
            cost: TURN_M,
        });
    }
    let per_metre = |id| match graph.segment(id) {
        Some(road) if quiet => wary(&road.tags),
        _ => 1.0,
    };
    let mut legs = cheapest(graph, &starts, home, TURN_M, per_metre)?;
    let mut turns = Vec::new();
    if legs[0] != start {
        legs.insert(0, start);
        turns.push((0, here.at_m));
    }
    Some(Matched {
        legs,
        start_at_m: here.at_m,
        end_at_m: home.1,
        turns,
        matched: 1.0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::{Segment, SegmentTags};

    #[test]
    fn the_quiet_way_home_goes_round_the_main_road() {
        let mut g = Graph::new();
        let at = [
            [0.0, 0.0],
            [100.0, 0.0],
            [100.0, 500.0],
            [1100.0, 500.0],
            [1100.0, 0.0],
            [1200.0, 0.0],
        ];
        let n = at.map(|p| g.add_node(p));
        // Straight on by the A road, or round by the lanes, twice as far.
        let roads = [
            (0, 1, "unclassified"),
            (1, 4, "primary"),
            (1, 2, "unclassified"),
            (2, 3, "unclassified"),
            (3, 4, "unclassified"),
            (4, 5, "unclassified"),
        ];
        for (id, (from, to, class)) in (0..).zip(roads) {
            g.add_segment(Segment {
                id,
                from: n[from],
                to: n[to],
                points: vec![at[from], at[to]],
                tags: SegmentTags {
                    highway: Some(class.into()),
                    ..SegmentTags::default()
                },
            });
        }
        g.finish();
        let here = Start {
            segment: 0,
            dir: Dir::Forward,
            at_m: 50.0,
        };
        let by = |quiet| {
            let way = way_home(&g, here, (5, 50.0), false, quiet).unwrap();
            way.legs.iter().map(|l| l.0).collect::<Vec<_>>()
        };
        assert_eq!(by(false), [0, 1, 5]);
        assert_eq!(by(true), [0, 2, 3, 4, 5]);
    }
}
