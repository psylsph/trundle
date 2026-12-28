//! The hand-built village fixture (implementation-plan §11 Task 4).
//!
//! A small closed loop with every navigation feature the build plan §8 needs,
//! in one place: a named hill, a roundabout, a dead-end stub, a one-way
//! segment and a bridge over a crossing road. Built here rather than fetched,
//! so scripted rides are deterministic and offline (CI rule).
//!
//! Coordinates are plain local metres on a 200 m grid; the graph stores BNG
//! but nothing in the fixture needs real OSGB values.

use ride_core::area::{AreaPack, Home, SegmentProfile};
use ride_core::graph::{Graph, NodeId, Segment, SegmentId, SegmentTags};

/// Base point of the village (easting, northing) in fake BNG.
const E0: f64 = 400_000.0;
const N0: f64 = 370_000.0;

fn p(e: f64, n: f64) -> [f64; 2] {
    [E0 + e, N0 + n]
}

/// Node ids, in insertion order.
pub const N_HOME: NodeId = 0;
pub const N_MID: NodeId = 1;
pub const N_ROUNDABOUT: NodeId = 2;
pub const N_EAST: NodeId = 3;
pub const N_SOUTH: NodeId = 4;
pub const N_NORTH: NodeId = 5;
pub const N_DEADEND: NodeId = 6;
pub const N_TOE: NodeId = 7;

/// Segment ids, in insertion order.
pub const S_HOME_MID: SegmentId = 0;
pub const S_MID_ROUNDABOUT: SegmentId = 1;
pub const S_ROUNDABOUT_EAST: SegmentId = 2;
pub const S_EAST_TOE: SegmentId = 3;
pub const S_TOE_NORTH: SegmentId = 4;
pub const S_NORTH_ROUNDABOUT: SegmentId = 5;
pub const S_ROUNDABOUT_SOUTH: SegmentId = 6;
pub const S_MID_DEADEND: SegmentId = 7;

/// Build the village area pack.
pub fn build() -> AreaPack {
    let mut graph = Graph::new();
    let home = graph.add_node(p(0.0, 0.0));
    let mid = graph.add_node(p(200.0, 0.0));
    let roundabout = graph.add_node(p(400.0, 0.0));
    let east = graph.add_node(p(600.0, 0.0));
    let south = graph.add_node(p(400.0, -200.0));
    let north = graph.add_node(p(400.0, 200.0));
    let deadend = graph.add_node(p(200.0, 150.0));
    let toe = graph.add_node(p(600.0, 200.0));
    debug_assert_eq!(
        (home, mid, roundabout, east, south, north, deadend, toe),
        (
            N_HOME,
            N_MID,
            N_ROUNDABOUT,
            N_EAST,
            N_SOUTH,
            N_NORTH,
            N_DEADEND,
            N_TOE
        )
    );

    let seg =
        |id: SegmentId, from: NodeId, to: NodeId, points: Vec<[f64; 2]>, tags: SegmentTags| {
            Segment {
                id,
                from,
                to,
                points,
                tags,
            }
        };
    let residential = || SegmentTags {
        name: Some("Hill Lane".to_string()),
        highway: Some("residential".to_string()),
        ..SegmentTags::default()
    };

    graph.add_segment(seg(
        S_HOME_MID,
        home,
        mid,
        vec![p(0.0, 0.0), p(200.0, 0.0)],
        residential(),
    ));
    // The named hill: the climb out of home.
    graph.add_segment(seg(
        S_MID_ROUNDABOUT,
        mid,
        roundabout,
        vec![p(200.0, 0.0), p(400.0, 0.0)],
        residential(),
    ));
    graph.add_segment(seg(
        S_ROUNDABOUT_EAST,
        roundabout,
        east,
        vec![p(400.0, 0.0), p(600.0, 0.0)],
        SegmentTags {
            name: Some("Hill Lane".to_string()),
            highway: Some("residential".to_string()),
            ..SegmentTags::default()
        },
    ));
    graph.add_segment(seg(
        S_EAST_TOE,
        east,
        toe,
        vec![p(600.0, 0.0), p(600.0, 200.0)],
        SegmentTags {
            name: Some("Top Lane".to_string()),
            highway: Some("residential".to_string()),
            ..SegmentTags::default()
        },
    ));
    // One-way back down to the north arm of the roundabout.
    graph.add_segment(seg(
        S_TOE_NORTH,
        toe,
        north,
        vec![p(600.0, 200.0), p(400.0, 200.0)],
        SegmentTags {
            name: Some("Top Lane".to_string()),
            highway: Some("residential".to_string()),
            one_way: true,
            ..SegmentTags::default()
        },
    ));
    // Cross Road, on the bridge: layer +1 over Hill Lane at the roundabout.
    graph.add_segment(seg(
        S_NORTH_ROUNDABOUT,
        north,
        roundabout,
        vec![p(400.0, 200.0), p(400.0, 0.0)],
        SegmentTags {
            name: Some("Cross Road".to_string()),
            highway: Some("secondary".to_string()),
            bridge: true,
            layer: 1,
            ..SegmentTags::default()
        },
    ));
    graph.add_segment(seg(
        S_ROUNDABOUT_SOUTH,
        roundabout,
        south,
        vec![p(400.0, 0.0), p(400.0, -200.0)],
        SegmentTags {
            name: Some("Cross Road".to_string()),
            highway: Some("secondary".to_string()),
            bridge: true,
            layer: 1,
            ..SegmentTags::default()
        },
    ));
    // Dead-end stub off the hill.
    graph.add_segment(seg(
        S_MID_DEADEND,
        mid,
        deadend,
        vec![p(200.0, 0.0), p(200.0, 150.0)],
        SegmentTags {
            name: Some("Court".to_string()),
            highway: Some("residential".to_string()),
            ..SegmentTags::default()
        },
    ));
    graph.finish();

    // Elevations: flat valley, a 20 m named hill on the middle piece, a
    // gentle fall back, and the bridge deck a couple of metres above the
    // valley floor it crosses.
    let elev = [
        vec![50.0, 50.0], // S_HOME_MID
        vec![50.0, 70.0], // S_MID_ROUNDABOUT: the hill
        vec![70.0, 60.0], // S_ROUNDABOUT_EAST
        vec![60.0, 70.0], // S_EAST_TOE
        vec![70.0, 75.0], // S_TOE_NORTH
        vec![75.0, 70.0], // S_NORTH_ROUNDABOUT
        vec![70.0, 68.0], // S_ROUNDABOUT_SOUTH
        vec![50.0, 52.0], // S_MID_DEADEND
    ];
    let profiles: Vec<SegmentProfile> = (0..graph.segment_count())
        .map(|id| {
            let s = graph.segment(id as SegmentId).expect("contiguous ids");
            profile_from(s.points.as_slice(), &elev[id])
        })
        .collect();

    AreaPack::new(
        graph,
        profiles,
        Some(Home {
            position: p(0.0, 0.0),
            segment: S_HOME_MID,
            at_m: 0.0,
        }),
    )
    .expect("village profiles match segment count")
}

/// Elevation and per-piece grade from point positions and point elevations.
fn profile_from(points: &[[f64; 2]], elev: &[f64]) -> SegmentProfile {
    assert_eq!(points.len(), elev.len());
    let mut grade_pct = Vec::with_capacity(elev.len());
    for i in 0..points.len().saturating_sub(1) {
        let dx = points[i + 1][0] - points[i][0];
        let dy = points[i + 1][1] - points[i][1];
        let len = (dx * dx + dy * dy).sqrt();
        grade_pct.push(if len > 0.0 {
            (elev[i + 1] - elev[i]) / len * 100.0
        } else {
            0.0
        });
    }
    let last = grade_pct.last().copied().unwrap_or(0.0);
    grade_pct.resize(elev.len(), last);
    SegmentProfile {
        elev_m: elev.to_vec(),
        grade_pct,
    }
}
