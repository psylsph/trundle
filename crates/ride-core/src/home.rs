//! `home` — the shortest way back by road (build plan §8, "take me home").

use crate::area::Home;
use crate::engine::Start;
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
            way_home(graph, here, route.legs[0].0, route.start_at_m, false)
        })
        .min_by(|a, b| a.length_m(graph).total_cmp(&b.length_m(graph)))
}

/// The shortest way from `here` to `home_at` along `home`, as a route to
/// follow. Nobody turns round in the road, except at a dead end and, if
/// `may_turn`, once at the very start.
pub fn way_home(
    graph: &Graph,
    here: Start,
    home: SegmentId,
    home_at: f64,
    may_turn: bool,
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
    let mut legs = cheapest(graph, &starts, (home, home_at), TURN_M, |_| 1.0)?;
    let mut turns = Vec::new();
    if legs[0] != start {
        legs.insert(0, start);
        turns.push((0, here.at_m));
    }
    Some(Matched {
        legs,
        start_at_m: here.at_m,
        end_at_m: home_at,
        turns,
        matched: 1.0,
    })
}
