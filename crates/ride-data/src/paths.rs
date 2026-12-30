//! Paths along a GPX file's own line, for where the map has no road
//! (PLAN.md §8). They last as long as the ride: the saved map never has them.

use ride_core::area::{AreaPack, SegmentProfile};
use ride_core::gpx::{NEAR_M, resample};
use ride_core::graph::{Graph, NodeId, Segment, SegmentId, SegmentTags};

use crate::graphbuild::{self, ElevationSource};

/// Shorter spells off the roads are GPS wander, in samples of the track.
const LEAST: usize = 5;
/// Join at a junction rather than make a new one this close to it.
const JUNCTION_M: f64 = 5.0;
/// The climb to the road's own height at each end is spread over this much.
const EASE_M: f64 = 30.0;

/// A path goes on along the track until a road is this close, or else to where
/// it comes closest within `REACH` samples. Leaving the track any sooner cuts a
/// corner, through whatever stands there.
const CLOSE_M: f64 = 10.0;
const REACH: usize = 8;

const NAME: &str = "Your Route's Own Path";

/// Whether a road is one of these.
pub fn is_path(road: &Segment) -> bool {
    road.tags.name.as_deref() == Some(NAME)
}

/// Add a path for every part of `track` with no road near it, joined to the
/// roads at each end. Parts without heights are left out: they are off the
/// map, and the roads there are only not downloaded yet.
pub fn add(
    area: &mut AreaPack,
    track: &[[f64; 2]],
    ground: &mut dyn ElevationSource,
) -> Vec<SegmentId> {
    if track.len() < 2 {
        return Vec::new();
    }
    let points = resample(track);
    let mut added = Vec::new();
    let mut i = 0;
    // Where the last path ended: the next does not go back past it.
    let mut done = 0;
    while i < points.len() {
        let off = |p: &[f64; 2]| area.graph.within(*p, NEAR_M).is_empty();
        let run = points[i..].iter().take_while(|p| off(p)).count();
        if run >= LEAST
            && points[i..i + run]
                .iter()
                .all(|p| ground.sample(p[0], p[1]).is_some())
        {
            // Where the track was last near a road, and where it is again.
            let end = i + run;
            let before = meeting(area, &points, (done..i).rev());
            let after = meeting(area, &points, end..points.len());
            let from = before.map_or(i, |k| k + 1);
            let to = after.unwrap_or(end);
            let ends = [before, after].map(|k| k.map(|k| points[k]));
            added.extend(path(area, ends[0], &points[from..to], ends[1], ground));
            done = to;
        }
        i += run.max(1);
    }
    added
}

/// Which of these samples, the nearest to the path first, it joins a road at.
fn meeting(
    area: &AreaPack,
    points: &[[f64; 2]],
    samples: impl Iterator<Item = usize>,
) -> Option<usize> {
    let mut best: Option<(usize, f64)> = None;
    for k in samples.take(REACH) {
        // Off the roads again: that is another path's.
        let off = area.graph.nearest(points[k]).map(|(_, _, m)| m);
        let Some(off) = off.filter(|&m| m <= NEAR_M) else {
            break;
        };
        if best.is_none_or(|(_, m)| off < m) {
            best = Some((k, off));
        }
        if off <= CLOSE_M {
            break;
        }
    }
    best.map(|(k, _)| k)
}

fn path(
    area: &mut AreaPack,
    before: Option<[f64; 2]>,
    off: &[[f64; 2]],
    after: Option<[f64; 2]>,
    ground: &mut dyn ElevationSource,
) -> Option<SegmentId> {
    let mut line = off.to_vec();
    let from = match before {
        Some(p) => {
            let node = join(area, p)?;
            line.insert(0, area.graph.node(node)?.pos);
            node
        }
        None => area.graph.add_node(off[0]),
    };
    let to = match after {
        Some(p) => {
            let node = join(area, p)?;
            line.push(area.graph.node(node)?.pos);
            node
        }
        None => area.graph.add_node(off[off.len() - 1]),
    };
    let road = Segment {
        id: area.graph.segment_count() as SegmentId,
        from,
        to,
        points: graphbuild::resample(&line, graphbuild::RESAMPLE_M),
        tags: SegmentTags {
            name: Some(NAME.into()),
            highway: Some("track".into()),
            // Nobody knows: a good track is a fair guess.
            surface: Some("compacted".into()),
            ..SegmentTags::default()
        },
    };
    let ends = [
        before.and_then(|_| height_at(area, from)),
        after.and_then(|_| height_at(area, to)),
    ];
    let profile = profile(&road, ends, ground);
    Some(area.add_road(road, profile))
}

/// The junction on the road nearest `p`, made if there is none.
fn join(area: &mut AreaPack, p: [f64; 2]) -> Option<NodeId> {
    let (id, at_m, _) = area.graph.nearest(p)?;
    let road = area.graph.segment(id)?;
    if at_m < JUNCTION_M {
        Some(road.from)
    } else if road.length_m() - at_m < JUNCTION_M {
        Some(road.to)
    } else {
        area.split(id, at_m)
    }
}

/// The height of the roads meeting at a junction.
fn height_at(area: &AreaPack, node: NodeId) -> Option<f64> {
    let &(id, _) = area.graph.outgoing_at(node).first()?;
    let elev = &area.profile(id)?.elev_m;
    let starts = area.graph.segment(id)?.from == node;
    if starts { elev.first() } else { elev.last() }.copied()
}

/// Heights as for any road, meeting the roads it joins.
fn profile(
    road: &Segment,
    ends: [Option<f64>; 2],
    ground: &mut dyn ElevationSource,
) -> SegmentProfile {
    let mut alone = Graph::new();
    alone.add_node(road.points[0]);
    alone.add_node(road.points[road.points.len() - 1]);
    alone.add_segment(Segment {
        id: 0,
        from: 0,
        to: 1,
        ..road.clone()
    });
    alone.finish();
    let mut elev = graphbuild::attach_elevation(&alone, ground)
        .swap_remove(0)
        .elev_m;
    let (first, last) = (elev[0], elev[elev.len() - 1]);
    let [up, down] = [
        ends[0].map_or(0.0, |h| h - first),
        ends[1].map_or(0.0, |h| h - last),
    ];
    let total = road.length_m();
    let ease = EASE_M.min(total).max(1.0);
    let mut at = 0.0;
    for (i, h) in elev.iter_mut().enumerate() {
        if i > 0 {
            let [a, b] = [road.points[i - 1], road.points[i]];
            at += (b[0] - a[0]).hypot(b[1] - a[1]);
        }
        *h += up * (1.0 - at / ease).max(0.0) + down * (1.0 - (total - at) / ease).max(0.0);
    }
    SegmentProfile {
        grade_pct: graphbuild::grade_profile(road, &elev),
        elev_m: elev,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ride_core::area::Home;
    use ride_core::gpx::match_track;

    /// Ground rising one in twenty to the north, known only south of 5 km.
    struct Slope;
    impl ElevationSource for Slope {
        fn sample(&mut self, _: f64, n: f64) -> Option<f64> {
            (n < 5000.0).then_some(n / 20.0)
        }
    }

    /// Two roads running east, 600 m apart, and home on the lower one.
    fn area() -> AreaPack {
        let mut g = Graph::new();
        let mut profiles = Vec::new();
        for (id, n) in [(0, 0.0), (1, 600.0)] {
            let points: Vec<_> = (0..=20).map(|i| [f64::from(i) * 50.0, n]).collect();
            let (from, to) = (g.add_node(points[0]), g.add_node(points[20]));
            profiles.push(SegmentProfile {
                elev_m: vec![n / 20.0; 21],
                grade_pct: vec![0.0; 21],
            });
            g.add_segment(Segment {
                id,
                from,
                to,
                points,
                tags: SegmentTags::default(),
            });
        }
        g.finish();
        let home = Home {
            position: [820.0, 0.0],
            segment: 0,
            at_m: 820.0,
        };
        AreaPack::new(g, profiles, Some(home)).unwrap()
    }

    #[test]
    fn a_track_across_a_field_becomes_a_path_between_the_roads() {
        let mut area = area();
        let track = [[100.0, 0.0], [510.0, 0.0], [510.0, 600.0], [900.0, 600.0]];
        let before = match_track(&area.graph, &track);
        assert!(before.is_err() || before.unwrap().matched < 0.9);

        let added = add(&mut area, &track, &mut Slope);
        assert_eq!(added.len(), 1);
        let m = match_track(&area.graph, &track).unwrap();
        assert!(m.matched > 0.999, "{}", m.matched);
        assert_eq!(m.legs.len(), 3);
        assert_eq!(m.legs[1].0, added[0]);
        // It leaves and reaches the roads at their own heights.
        let elev = &area.profile(added[0]).unwrap().elev_m;
        assert!(elev[0].abs() < 1e-6 && (elev[elev.len() - 1] - 30.0).abs() < 1e-6);
        assert!(area.graph.segment_count() == area.profiles.len());
        // Home is where it was, though its road is now in two.
        let home = area.home.as_ref().unwrap();
        let road = area.graph.segment(home.segment).unwrap();
        let [e, n] = road.point_at(home.at_m).0;
        assert!((e - 820.0).hypot(n) < 1e-6 && home.segment != 0);
        // The same way again needs no second path.
        assert!(add(&mut area, &track, &mut Slope).is_empty());
    }

    #[test]
    fn nothing_is_made_up_off_the_map_or_for_a_little_wander() {
        let mut area = area();
        let away = [[500.0, 600.0], [500.0, 9000.0]];
        assert!(add(&mut area, &away, &mut Slope).is_empty());
        let wander = [[100.0, 0.0], [130.0, 40.0], [160.0, 0.0]];
        assert!(add(&mut area, &wander, &mut Slope).is_empty());
        assert_eq!(area.graph.segment_count(), 2);
    }

    #[test]
    fn a_path_keeps_to_the_track_until_it_meets_the_road() {
        let mut area = area();
        // It leaves the road at a slant, so it is near it for a while yet.
        let track = [[300.0, 0.0], [500.0, 0.0], [600.0, 100.0], [600.0, 300.0]];
        let added = add(&mut area, &track, &mut Slope);
        assert_eq!(added.len(), 1);
        for p in &area.graph.segment(added[0]).unwrap().points {
            let slant = (p[0] - p[1] - 500.0).abs() / 2f64.sqrt();
            let off = slant.min((p[0] - 600.0).abs());
            assert!(off < 8.0, "{p:?} is {off:.0} m off the track");
        }
    }

    #[test]
    fn a_route_can_start_and_end_in_a_field() {
        let mut area = area();
        let track = [[500.0, -300.0], [500.0, 0.0], [500.0, 300.0]];
        assert_eq!(add(&mut area, &track, &mut Slope).len(), 2);
        let m = match_track(&area.graph, &track).unwrap();
        assert!(m.matched > 0.999 && m.legs.len() >= 2);
    }
}
