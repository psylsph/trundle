//! `graphbuild` — build the [`ride_core::graph::Graph`] from OSM road data and
//! attach elevation profiles (implementation-plan §5.3 graph build, §5.4
//! elevation and gradient).
//!
//! The pipeline, in order:
//!
//! 1. Filter ways through the [`RoadFilter`] and project WGS84 → BNG; all
//!    geometry below is metric (§1).
//! 2. Split ways wherever they meet another way or a node (§5.3 step 1):
//!    - endpoints within [`SNAP_M`] collapse onto one shared node;
//!    - a way is split where another way crosses it, **only when the two are
//!      at the same layer** — a bridge over a road never joins (§5.3 step 3);
//!    - a way is split where another way's *endpoint* lands on its middle
//!      (T-junctions and stub connections).
//! 3. Tags are carried through (§5.3 step 2): name, highway, surface, one-way,
//!    bridge, tunnel, layer, roundabout.
//! 4. `junction=roundabout` ways become a ring of one-way `roundabout`
//!    segments (§5.3 step 5); `nav::is_roundabout_node` recognises the ring and
//!    the rider travels clockwise.
//! 5. Every segment is resampled every [`RESAMPLE_M`] metres (§5.3 step 6).
//! 6. Elevation is attached by [`attach_elevation`] (§5.4) and gradients
//!    computed; `Graph::finish` builds the spatial index and
//!    [`AreaPack::new`] validates the result (§5.3 steps 7–8).
//!
//! Elevation sampling goes through the [`ElevationSource`] trait so the
//! pipeline is testable without a real DTM tile: [`crate::dtm::DtmGrid`]
//! implements it, and tests use a synthetic plane.

use std::collections::BTreeMap;

use ride_core::area::{AreaPack, Home, SegmentProfile};
use ride_core::graph::{Graph, Segment, SegmentTags};

use crate::coords;
use crate::source::{RoadFilter, RoadWay};

/// Endpoints closer than this are the same node (metres, §5.3 step 1).
pub const SNAP_M: f64 = 2.0;
/// Graph segments are resampled every this many metres (§5.3 step 6).
pub const RESAMPLE_M: f64 = 5.0;
/// Pieces shorter than this are dropped as numerical slivers (metres).
const MIN_SEGMENT_M: f64 = 1.0;

#[derive(Debug, thiserror::Error)]
pub enum GraphError {
    #[error("coordinate conversion failed: {0}")]
    Coord(#[from] coords::CoordError),
}

/// Anything that reports ground elevation at a BNG point, metres.
///
/// [`crate::dtm::DtmGrid`] implements it; tests use a synthetic plane so the
/// whole pipeline runs without a tile on disk.
pub trait ElevationSource {
    fn sample(&mut self, easting: f64, northing: f64) -> Option<f64>;
}

impl ElevationSource for crate::dtm::DtmGrid {
    fn sample(&mut self, easting: f64, northing: f64) -> Option<f64> {
        self.sample_bng(easting, northing).ok().flatten()
    }
}

/// A road way, projected to BNG and tagged for the build.
struct Way {
    /// Centre-line points, BNG `[easting, northing]`.
    pts: Vec<[f64; 2]>,
    tags: BTreeMap<String, String>,
    layer: i32,
    bridge: bool,
    tunnel: bool,
    /// Travels only one way along `pts` (`oneway=yes`/`true`/`1`).
    one_way: bool,
    /// `oneway=-1`/`reverse`: travels against `pts` order.
    reverse: bool,
    roundabout: bool,
    /// First and last point coincide (a closed ring, e.g. a roundabout).
    closed: bool,
}

fn tag_yes(tags: &BTreeMap<String, String>, key: &str) -> bool {
    matches!(
        tags.get(key).map(String::as_str),
        Some("yes") | Some("true") | Some("1")
    )
}

/// Direction a `oneway` tag implies: `Some(1)` forward, `Some(-1)` reversed,
/// `None` if two-way or absent. `oneway=-1`/`reverse` is one-way traffic in the
/// opposite direction, so it must reverse the geometry.
fn oneway_dir(tags: &BTreeMap<String, String>) -> Option<i32> {
    match tags.get("oneway").map(String::as_str) {
        Some("yes") | Some("true") | Some("1") => Some(1),
        Some("-1") | Some("reverse") => Some(-1),
        _ => None,
    }
}

/// Filter, project and tag the raw ways. Ways that fail to project (bad
/// coordinates) or filter out are dropped; a way with fewer than two usable
/// points is dropped.
fn project(roads: &[RoadWay], filter: &RoadFilter) -> Vec<Way> {
    let mut out = Vec::new();
    for way in roads {
        if !filter.keep(&way.tags) || way.geometry.len() < 2 {
            continue;
        }
        let mut pts = Vec::with_capacity(way.geometry.len());
        let mut ok = true;
        for &[lon, lat] in &way.geometry {
            match coords::wgs84_to_bng(lat, lon) {
                Ok((e, n)) => pts.push([e, n]),
                Err(_) => {
                    ok = false;
                    break;
                }
            }
        }
        if !ok || pts.len() < 2 {
            continue;
        }
        let closed = pts.len() >= 4 && dist(pts[0], *pts.last().unwrap()) < SNAP_M;
        let reverse = oneway_dir(&way.tags) == Some(-1);
        out.push(Way {
            pts,
            tags: way.tags.clone(),
            layer: way
                .tags
                .get("layer")
                .and_then(|s| s.parse().ok())
                .unwrap_or(0),
            bridge: tag_yes(&way.tags, "bridge"),
            tunnel: tag_yes(&way.tags, "tunnel"),
            one_way: oneway_dir(&way.tags).is_some()
                || way.tags.get("junction").map(String::as_str) == Some("roundabout"),
            reverse,
            roundabout: way.tags.get("junction").map(String::as_str) == Some("roundabout"),
            closed,
        });
    }
    out
}

fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    (b[0] - a[0]).hypot(b[1] - a[1])
}

/// Cumulative distance from the start of a polyline to each of its points.
fn cumulative(pts: &[[f64; 2]]) -> Vec<f64> {
    let mut cum = vec![0.0];
    for w in pts.windows(2) {
        cum.push(cum.last().copied().unwrap_or(0.0) + dist(w[0], w[1]));
    }
    cum
}

fn polyline_length(pts: &[[f64; 2]]) -> f64 {
    pts.windows(2).map(|w| dist(w[0], w[1])).sum()
}

/// Intersection of segments `a0→a1` and `b0→b1` as fractions `(t, u)` along
/// each, or `None` when parallel or meeting outside either segment.
fn seg_intersect(a0: [f64; 2], a1: [f64; 2], b0: [f64; 2], b1: [f64; 2]) -> Option<(f64, f64)> {
    let d1 = [a1[0] - a0[0], a1[1] - a0[1]];
    let d2 = [b1[0] - b0[0], b1[1] - b0[1]];
    let denom = d1[0] * d2[1] - d1[1] * d2[0];
    if denom.abs() < 1e-12 {
        return None;
    }
    let diff = [b0[0] - a0[0], b0[1] - a0[1]];
    let t = (diff[0] * d2[1] - diff[1] * d2[0]) / denom;
    let u = (diff[0] * d1[1] - diff[1] * d1[0]) / denom;
    if (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u) {
        Some((t, u))
    } else {
        None
    }
}

/// The closest point on a polyline to `p`, and its distance along the line.
fn project_onto(pts: &[[f64; 2]], cum: &[f64], p: [f64; 2]) -> ([f64; 2], f64) {
    let mut best: Option<([f64; 2], f64)> = None;
    for i in 0..pts.len() - 1 {
        let (a, b) = (pts[i], pts[i + 1]);
        let edge = dist(a, b);
        let (foot, along) = if edge == 0.0 {
            (a, 0.0)
        } else {
            let ux = (b[0] - a[0]) / edge;
            let uy = (b[1] - a[1]) / edge;
            let t = ((p[0] - a[0]) * ux + (p[1] - a[1]) * uy).clamp(0.0, edge);
            ([a[0] + ux * t, a[1] + uy * t], t)
        };
        let d = dist(foot, p);
        if best.is_none_or(|(_, bd)| d < bd) {
            best = Some((foot, cum[i] + along));
        }
    }
    best.unwrap_or((pts[0], 0.0))
}

/// The point at distance `d` along a polyline.
fn point_at_distance(pts: &[[f64; 2]], cum: &[f64], d: f64) -> [f64; 2] {
    for i in 0..pts.len() - 1 {
        if cum[i + 1] >= d - 1e-9 {
            let span = cum[i + 1] - cum[i];
            let t = if span > 0.0 {
                ((d - cum[i]) / span).clamp(0.0, 1.0)
            } else {
                0.0
            };
            return [
                pts[i][0] + (pts[i + 1][0] - pts[i][0]) * t,
                pts[i][1] + (pts[i + 1][1] - pts[i][1]) * t,
            ];
        }
    }
    *pts.last().unwrap()
}

/// The sub-polyline between distances `d0` and `d1` (`d0 < d1`).
fn slice_polyline(pts: &[[f64; 2]], cum: &[f64], d0: f64, d1: f64) -> Vec<[f64; 2]> {
    let mut out = vec![point_at_distance(pts, cum, d0)];
    for i in 0..pts.len() {
        if cum[i] > d0 + 1e-9 && cum[i] < d1 - 1e-9 {
            out.push(pts[i]);
        }
    }
    out.push(point_at_distance(pts, cum, d1));
    out
}

/// Resample a polyline so consecutive points are about `step` metres apart,
/// keeping the first and last point exactly (§5.3 step 6).
pub(crate) fn resample(pts: &[[f64; 2]], step: f64) -> Vec<[f64; 2]> {
    if pts.len() < 2 {
        return pts.to_vec();
    }
    let cum = cumulative(pts);
    let total = *cum.last().unwrap_or(&0.0);
    if total < step {
        return pts.to_vec();
    }
    let mut out = Vec::new();
    let mut d = 0.0;
    let mut seg = 0usize;
    while d <= total + 1e-9 {
        while seg + 2 < cum.len() && d > cum[seg + 1] + 1e-12 {
            seg += 1;
        }
        let span = cum[seg + 1] - cum[seg];
        let t = if span > 0.0 {
            ((d - cum[seg]) / span).clamp(0.0, 1.0)
        } else {
            0.0
        };
        out.push([
            pts[seg][0] + (pts[seg + 1][0] - pts[seg][0]) * t,
            pts[seg][1] + (pts[seg + 1][1] - pts[seg][1]) * t,
        ]);
        d += step;
    }
    if dist(*out.last().unwrap(), *pts.last().unwrap()) > 1e-6 {
        out.push(*pts.last().unwrap());
    }
    out
}

fn bbox(pts: &[[f64; 2]]) -> ([f64; 2], [f64; 2]) {
    let mut min = [f64::INFINITY, f64::INFINITY];
    let mut max = [f64::NEG_INFINITY, f64::NEG_INFINITY];
    for p in pts {
        min[0] = min[0].min(p[0]);
        min[1] = min[1].min(p[1]);
        max[0] = max[0].max(p[0]);
        max[1] = max[1].max(p[1]);
    }
    (min, max)
}

fn bbox_overlap(a: &[[f64; 2]], b: &[[f64; 2]]) -> bool {
    let (amin, amax) = bbox(a);
    let (bmin, bmax) = bbox(b);
    amin[0] <= bmax[0] && bmin[0] <= amax[0] && amin[1] <= bmax[1] && bmin[1] <= amax[1]
}

/// Every crossing between two ways: `(position, distance_along_a,
/// distance_along_b)`.
fn find_crossings(a: &Way, a_cum: &[f64], b: &Way, b_cum: &[f64]) -> Vec<([f64; 2], f64, f64)> {
    let mut out = Vec::new();
    for i in 0..a.pts.len() - 1 {
        for j in 0..b.pts.len() - 1 {
            if let Some((t, u)) = seg_intersect(a.pts[i], a.pts[i + 1], b.pts[j], b.pts[j + 1]) {
                let pos = [
                    a.pts[i][0] + t * (a.pts[i + 1][0] - a.pts[i][0]),
                    a.pts[i][1] + t * (a.pts[i + 1][1] - a.pts[i][1]),
                ];
                out.push((
                    pos,
                    a_cum[i] + t * (a_cum[i + 1] - a_cum[i]),
                    b_cum[j] + u * (b_cum[j + 1] - b_cum[j]),
                ));
            }
        }
    }
    out
}

/// Cluster positions closer than [`SNAP_M`] (transitively). Returns one cluster
/// root index per input position, using a spatial hash so this is not quadratic
/// in the number of positions.
fn cluster_positions(positions: &[[f64; 2]]) -> Vec<usize> {
    let mut uf = UnionFind::new(positions.len());
    let mut grid: BTreeMap<(i64, i64), Vec<usize>> = BTreeMap::new();
    for (idx, pos) in positions.iter().enumerate() {
        let cx = (pos[0] / SNAP_M).floor() as i64;
        let cy = (pos[1] / SNAP_M).floor() as i64;
        for dx in -1..=1 {
            for dy in -1..=1 {
                if let Some(others) = grid.get(&(cx + dx, cy + dy)) {
                    for &o in others {
                        if dist(positions[o], *pos) < SNAP_M {
                            uf.union(o, idx);
                        }
                    }
                }
            }
        }
        grid.entry((cx, cy)).or_default().push(idx);
    }
    (0..positions.len()).map(|i| uf.find(i)).collect()
}

/// Canonical position of each cluster: the mean of its members.
fn canonical_positions(positions: &[[f64; 2]], clusters: &[usize]) -> BTreeMap<usize, [f64; 2]> {
    let mut sums: BTreeMap<usize, ([f64; 2], usize)> = BTreeMap::new();
    for (idx, pos) in positions.iter().enumerate() {
        let root = clusters[idx];
        let e = sums.entry(root).or_insert((*pos, 1));
        e.0 = [
            e.0[0] + (pos[0] - e.0[0]) / e.1 as f64,
            e.0[1] + (pos[1] - e.0[1]) / e.1 as f64,
        ];
        e.1 += 1;
    }
    sums.into_iter()
        .map(|(root, (pos, _))| (root, pos))
        .collect()
}

/// What a track is made of, going by its grade where the map does not say.
fn surface(tags: &BTreeMap<String, String>) -> Option<String> {
    let graded = || {
        Some(match tags.get("tracktype")?.as_str() {
            "grade1" => "paved",
            "grade2" => "gravel",
            "grade3" => "unpaved",
            "grade4" | "grade5" => "ground",
            _ => return None,
        })
    };
    let said = tags.get("surface").map(String::as_str);
    said.or_else(graded).map(Into::into)
}

/// Segment tags carried from the parent way (§5.3 step 2).
fn segment_tags(w: &Way) -> SegmentTags {
    SegmentTags {
        name: w.tags.get("name").cloned(),
        highway: w.tags.get("highway").cloned(),
        surface: surface(&w.tags),
        one_way: w.one_way,
        bridge: w.bridge,
        tunnel: w.tunnel,
        layer: w.layer,
        roundabout: w.roundabout,
    }
}

/// Build the road graph from raw OSM ways. Pure: no IO, no clock.
pub fn build_graph(roads: &[RoadWay], filter: &RoadFilter) -> Result<Graph, GraphError> {
    let ways = project(roads, filter);
    if ways.is_empty() {
        return Ok(Graph::new());
    }
    let cum: Vec<Vec<f64>> = ways.iter().map(|w| cumulative(&w.pts)).collect();
    let total: Vec<f64> = cum.iter().map(|c| *c.last().unwrap_or(&0.0)).collect();

    // --- Split points: (position, way index, distance along that way) ------
    let mut splits: Vec<([f64; 2], usize, f64)> = Vec::new();

    // (a) Way endpoints. A closed ring's closure point is recorded at both its
    // start and its end so the loop closes back onto the same node.
    for (wi, w) in ways.iter().enumerate() {
        splits.push((w.pts[0], wi, 0.0));
        splits.push((*w.pts.last().unwrap(), wi, total[wi]));
    }

    // (b) Crossings between ways at the same layer (§5.3 step 3: different
    // layers never join, so a bridge passes over without splitting).
    for i in 0..ways.len() {
        for j in (i + 1)..ways.len() {
            if ways[i].layer != ways[j].layer || !bbox_overlap(&ways[i].pts, &ways[j].pts) {
                continue;
            }
            for (pos, da, db) in find_crossings(&ways[i], &cum[i], &ways[j], &cum[j]) {
                splits.push((pos, i, da));
                splits.push((pos, j, db));
            }
        }
    }

    // (c) Touches: another way's endpoint landing on this way's middle
    // (T-junctions, stubs). The bbox prefilter keeps this near-linear.
    let endpoints: Vec<[f64; 2]> = ways
        .iter()
        .flat_map(|w| [w.pts[0], *w.pts.last().unwrap()])
        .collect();
    let expanded: Vec<([f64; 2], [f64; 2])> = ways
        .iter()
        .map(|w| {
            let (min, max) = bbox(&w.pts);
            (
                [min[0] - SNAP_M, min[1] - SNAP_M],
                [max[0] + SNAP_M, max[1] + SNAP_M],
            )
        })
        .collect();
    for (wi, w) in ways.iter().enumerate() {
        let (wmin, wmax) = expanded[wi];
        for &ep in &endpoints {
            if ep[0] < wmin[0] || ep[0] > wmax[0] || ep[1] < wmin[1] || ep[1] > wmax[1] {
                continue;
            }
            // Skip this way's own endpoints; those are already split points.
            if dist(ep, w.pts[0]) < SNAP_M {
                continue;
            }
            if !w.closed && dist(ep, *w.pts.last().unwrap()) < SNAP_M {
                continue;
            }
            let (foot, d) = project_onto(&w.pts, &cum[wi], ep);
            if dist(foot, ep) < SNAP_M && d > SNAP_M && d < total[wi] - SNAP_M {
                splits.push((foot, wi, d));
            }
        }
    }

    // --- Cluster every split position into a node --------------------------
    let positions: Vec<[f64; 2]> = splits.iter().map(|(p, ..)| *p).collect();
    let clusters = cluster_positions(&positions);
    let node_pos = canonical_positions(&positions, &clusters);

    // --- Create nodes and segments -----------------------------------------
    let mut graph = Graph::new();
    let mut node_ids: BTreeMap<usize, u32> = BTreeMap::new();
    let mut seg_id: u32 = 0;
    for (wi, w) in ways.iter().enumerate() {
        // This way's split points as (cluster root, distance), sorted.
        let mut pieces: Vec<(usize, f64)> = splits
            .iter()
            .enumerate()
            .filter(|(_, s)| s.1 == wi)
            .map(|(si, s)| (clusters[si], s.2))
            .collect();
        pieces.sort_by(|a, b| a.1.total_cmp(&b.1));
        // Drop near-coincident split points (keep the earliest).
        let mut dedup: Vec<(usize, f64)> = Vec::new();
        for p in pieces {
            if let Some(&(_, last_d)) = dedup.last()
                && p.1 - last_d < SNAP_M
            {
                continue;
            }
            dedup.push(p);
        }
        // Emit one segment between consecutive split points.
        let mut start: Option<(u32, f64)> = None;
        for &(root, d) in &dedup {
            let node = match node_ids.get(&root) {
                Some(&id) => id,
                None => {
                    let id = graph.add_node(node_pos[&root]);
                    node_ids.insert(root, id);
                    id
                }
            };
            let Some((sn, sd)) = start else {
                start = Some((node, d));
                continue;
            };
            let sub = slice_polyline(&w.pts, &cum[wi], sd, d);
            if sub.len() >= 2 && polyline_length(&sub) >= MIN_SEGMENT_M {
                let mut points = resample(&sub, RESAMPLE_M);
                let (from, to) = if w.reverse {
                    points.reverse();
                    (node, sn)
                } else {
                    (sn, node)
                };
                graph.add_segment(Segment {
                    id: seg_id,
                    from,
                    to,
                    points,
                    tags: segment_tags(w),
                });
                seg_id += 1;
            }
            start = Some((node, d));
        }
    }

    let graph = simplify_short_segments(graph);
    Ok(graph)
}

// ---------------------------------------------------------------------------
// §5.3 step 4 — merge tiny segments into single decision points
// ---------------------------------------------------------------------------

/// Segments shorter than this, sitting at a degree-2 pass-through node, are
/// merged into their neighbour (§5.3 step 4), collapsing fragmented junctions
/// into one decision point.
const MERGE_M: f64 = 10.0;

/// Merge tiny segments into single decision points until none is left. `Graph`
/// has no removal, so each merge rebuilds it (segment count drops by one, so
/// this terminates). Only two-way, at-grade, name-compatible segments merge —
/// one-way connectors, roundabouts and bridges/tunnels are left untouched.
fn simplify_short_segments(graph: Graph) -> Graph {
    let mut graph = graph;
    loop {
        let mut degree = vec![0usize; graph.node_count()];
        for id in 0..graph.segment_count() {
            let s = graph.segment(id as u32).unwrap();
            degree[s.from as usize] += 1;
            degree[s.to as usize] += 1;
        }
        // The first tiny, mergeable segment sitting at a degree-2 node.
        let mut found: Option<(usize, usize, u32)> = None; // (s, t, node)
        'outer: for sid in 0..graph.segment_count() {
            let s = graph.segment(sid as u32).unwrap();
            if s.length_m() >= MERGE_M || !mergeable(s) {
                continue;
            }
            for &b in &[s.from, s.to] {
                if degree[b as usize] != 2 {
                    continue;
                }
                // The one other segment at b.
                let other = (0..graph.segment_count())
                    .filter(|&tid| tid != sid)
                    .find(|&tid| {
                        let t = graph.segment(tid as u32).unwrap();
                        t.from == b || t.to == b
                    });
                let Some(tid) = other else { continue };
                let t = graph.segment(tid as u32).unwrap();
                if mergeable(t) && name_compatible(s, t) && shared_endpoints(s, t) == 1 {
                    found = Some((sid, tid, b));
                    break 'outer;
                }
            }
        }
        let Some((sid, tid, b)) = found else { break };
        graph = apply_merge(&graph, sid, tid, b);
    }
    graph.finish();
    graph
}

/// A segment that may be merged away: two-way, at grade, not a roundabout, and
/// not a self-loop.
fn mergeable(seg: &Segment) -> bool {
    !seg.tags.one_way
        && !seg.tags.roundabout
        && !seg.tags.bridge
        && !seg.tags.tunnel
        && seg.tags.layer == 0
        && seg.from != seg.to
}

/// Two segments may merge only if their names do not contradict (both absent,
/// equal, or one absent).
fn name_compatible(a: &Segment, b: &Segment) -> bool {
    match (&a.tags.name, &b.tags.name) {
        (Some(x), Some(y)) => x == y,
        _ => true,
    }
}

/// How many endpoints `a` and `b` share: 1 to merge through, 0 (disjoint) or 2
/// (parallel) to leave alone.
fn shared_endpoints(a: &Segment, b: &Segment) -> usize {
    [
        a.from == b.from,
        a.from == b.to,
        a.to == b.from,
        a.to == b.to,
    ]
    .iter()
    .filter(|&&x| x)
    .count()
}

/// Merge segments `sid` and `tid`, which share node `b`, into one continuous
/// segment, rebuilding the graph. Node `b` becomes isolated but is kept, so
/// every other node id stays valid.
fn apply_merge(graph: &Graph, sid: usize, tid: usize, b: u32) -> Graph {
    let s = graph.segment(sid as u32).unwrap().clone();
    let t = graph.segment(tid as u32).unwrap().clone();
    // First half: s oriented to end at b. Second half: t oriented to start at b.
    let first: Vec<[f64; 2]> = if s.to == b {
        s.points.clone()
    } else {
        s.points.iter().rev().copied().collect()
    };
    let second: Vec<[f64; 2]> = if t.from == b {
        t.points.clone()
    } else {
        t.points.iter().rev().copied().collect()
    };
    let mut points = first;
    // Drop the duplicate point at b so the polyline stays continuous.
    let drop_dup = points
        .last()
        .zip(second.first())
        .map(|(a, b)| dist(*a, *b) < SNAP_M)
        .unwrap_or(false);
    points.extend_from_slice(if drop_dup { &second[1..] } else { &second });
    let points = resample(&points, RESAMPLE_M);
    let from = if s.to == b { s.from } else { s.to };
    let to = if t.from == b { t.to } else { t.from };
    // Keep the longer segment's tags; borrow the shorter one's name if needed.
    let (long, short) = if s.length_m() >= t.length_m() {
        (&s, &t)
    } else {
        (&t, &s)
    };
    let mut tags = long.tags.clone();
    if tags.name.is_none() {
        tags.name = short.tags.name.clone();
    }
    let mut out = Graph::new();
    for i in 0..graph.node_count() {
        out.add_node(graph.node(i as u32).unwrap().pos);
    }
    let mut new_id = 0;
    for id in 0..graph.segment_count() {
        if id == sid || id == tid {
            continue;
        }
        let mut seg = graph.segment(id as u32).unwrap().clone();
        seg.id = new_id;
        out.add_segment(seg);
        new_id += 1;
    }
    out.add_segment(Segment {
        id: new_id,
        from,
        to,
        points,
        tags,
    });
    out
}

// ---------------------------------------------------------------------------
// §5.4 Elevation and gradient
// ---------------------------------------------------------------------------

/// Lateral offset (metres) for the median elevation samples (§5.4 step 2).
const OFFSET_M: f64 = 1.5;
/// A single sample this far from *both* neighbours, while those neighbours
/// agree with each other, is an isolated spike and gets replaced (§5.4 step 4).
const SPIKE_M: f64 = 4.0;
/// Averaging window along the continuous road (§5.4 step 5).
const SMOOTH_M: f64 = 30.0;
/// Gradient is computed over this span (§5.4 step 7).
const GRADE_WINDOW_M: f64 = 20.0;
/// Grades steeper than this are implausible for a road: clamp and flag them
/// for inspection (§5.4 step 7).
const MAX_GRADE_PCT: f64 = 25.0;

/// Attach an elevation profile to every segment of `graph`, sampling ground
/// height through `source` (§5.4). Returns one [`SegmentProfile`] per segment,
/// indexed by segment id, ready for [`ride_core::area::AreaPack::new`].
///
/// The pipeline, in order: median-sample the centre ±[`OFFSET_M`]; interpolate
/// bridges and tunnels between their ends; drop isolated spikes; smooth along
/// each *continuous road* with a [`SMOOTH_M`] window (never per segment, or
/// junctions jump); equalise the heights of all roads meeting at a junction
/// node; then compute the gradient over [`GRADE_WINDOW_M`], clamping and flagging
/// anything above [`MAX_GRADE_PCT`].
pub fn attach_elevation(graph: &Graph, source: &mut dyn ElevationSource) -> Vec<SegmentProfile> {
    let n = graph.segment_count();

    // §5.4 steps 2–3: raw elevation at every point.
    let mut seg_elev: Vec<Vec<f64>> = Vec::with_capacity(n);
    for id in 0..n {
        let seg = segment(graph, id);
        seg_elev.push(sample_segment(seg, source));
    }
    fill_gaps(graph, &mut seg_elev);

    // §5.4 steps 4–5: spike removal + smoothing along each continuous road.
    for chain in build_chains(graph) {
        smooth_chain(graph, &mut seg_elev, &chain);
    }

    // §5.4 step 6: equalise heights where roads meet.
    equalise_junctions(graph, &mut seg_elev);

    // §5.4 step 7: gradient over ~20 m, clamp + flag implausible grades.
    (0..n)
        .map(|id| {
            let seg = segment(graph, id);
            SegmentProfile {
                elev_m: seg_elev[id].clone(),
                grade_pct: grade_profile(seg, &seg_elev[id]),
            }
        })
        .collect()
}

/// Everything that can fail while assembling a complete [`AreaPack`].
#[derive(Debug, thiserror::Error)]
pub enum AreaBuildError {
    #[error(transparent)]
    Graph(#[from] GraphError),
    #[error("graph has {0} segments but {1} profiles")]
    ProfileCountMismatch(usize, usize),
}

/// Assemble a complete [`AreaPack`]: build the road topology (§5.3), attach
/// elevation and gradient (§5.4), and anchor `home`.
///
/// This is the single entry point for area building — the first-run flow and
/// the background tile builder both call it, then [`AreaPack::save`]. It is
/// pure (no IO, no clock): roads and elevation are passed in, so tests run the
/// whole pipeline against fixtures and a synthetic [`ElevationSource`].
pub fn build_area(
    roads: &[RoadWay],
    filter: &RoadFilter,
    source: &mut dyn ElevationSource,
    home: Option<Home>,
) -> Result<AreaPack, AreaBuildError> {
    let graph = build_graph(roads, filter)?;
    let profiles = attach_elevation(&graph, source);
    if profiles.len() != graph.segment_count() {
        return Err(AreaBuildError::ProfileCountMismatch(
            graph.segment_count(),
            profiles.len(),
        ));
    }
    Ok(AreaPack {
        graph,
        profiles,
        home,
    })
}

fn segment(graph: &Graph, id: usize) -> &Segment {
    graph
        .segment(id as u32)
        .expect("build_graph assigns contiguous segment ids")
}

/// Median-sample ground elevation along one segment. Bridges and tunnels are
/// interpolated between their ends instead, because the DTM there is the ground
/// below/above rather than the road surface (§5.4 step 3).
fn sample_segment(seg: &Segment, source: &mut dyn ElevationSource) -> Vec<f64> {
    let pts = &seg.points;
    if pts.is_empty() {
        return Vec::new();
    }
    let last = pts.len() - 1;
    if seg.tags.bridge || seg.tags.tunnel {
        let e0 = sample_median(source, pts[0], dir_at(pts, 0), 0.0);
        let e1 = sample_median(source, pts[last], dir_at(pts, last), 0.0);
        let cum = cumulative(pts);
        let total = *cum.last().unwrap_or(&0.0);
        return pts
            .iter()
            .enumerate()
            .map(|(i, _)| {
                let t = if total > 1e-9 { cum[i] / total } else { 0.0 };
                e0 + (e1 - e0) * t
            })
            .collect();
    }
    pts.iter()
        .enumerate()
        .map(|(i, &p)| sample_median(source, p, dir_at(pts, i), OFFSET_M))
        .collect()
}

/// Unit direction of the polyline at point `i`, from its neighbours.
fn dir_at(pts: &[[f64; 2]], i: usize) -> [f64; 2] {
    let (a, b) = if i == 0 {
        (pts[0], pts[1.min(pts.len() - 1)])
    } else if i == pts.len() - 1 {
        (pts[pts.len() - 2], pts[i])
    } else {
        (pts[i - 1], pts[i + 1])
    };
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len = dx.hypot(dy);
    if len > 1e-9 {
        [dx / len, dy / len]
    } else {
        [1.0, 0.0]
    }
}

/// Median of the centre and the two points ±`offset` metres perpendicular to
/// `dir` (§5.4 step 2). `offset` of 0 samples the centre alone. Falls back to
/// whatever samples are available; `NaN` (a gap for [`fill_gaps`]) if none are.
fn sample_median(source: &mut dyn ElevationSource, p: [f64; 2], dir: [f64; 2], offset: f64) -> f64 {
    if offset < 1e-9 {
        return source.sample(p[0], p[1]).unwrap_or(f64::NAN);
    }
    let perp = [-dir[1], dir[0]];
    let mut samples = Vec::with_capacity(3);
    for k in [-offset, 0.0, offset] {
        if let Some(e) = source.sample(p[0] + perp[0] * k, p[1] + perp[1] * k) {
            samples.push(e);
        }
    }
    if samples.is_empty() {
        return f64::NAN;
    }
    samples.sort_by(|a, b| a.total_cmp(b));
    samples[samples.len() / 2]
}

/// Linear interpolation across `NaN` runs, flat past the first and last known
/// value. Returns false when nothing is known.
fn fill_line(elev: &mut [f64], cum: &[f64]) -> bool {
    let known: Vec<usize> = (0..elev.len()).filter(|&i| !elev[i].is_nan()).collect();
    let (Some(&first), Some(&last)) = (known.first(), known.last()) else {
        return false;
    };
    for i in 0..first {
        elev[i] = elev[first];
    }
    for i in last + 1..elev.len() {
        elev[i] = elev[last];
    }
    for w in known.windows(2) {
        let (a, b) = (w[0], w[1]);
        let span = cum[b] - cum[a];
        for i in a + 1..b {
            let t = if span > 0.0 {
                (cum[i] - cum[a]) / span
            } else {
                0.0
            };
            elev[i] = elev[a] + (elev[b] - elev[a]) * t;
        }
    }
    true
}

/// Fill missing elevation (no LIDAR coverage, or just past the downloaded
/// blocks) from the road itself, then from connected roads. A gap read as 0 m
/// would be a cliff. Road with no data anywhere nearby ends up flat.
fn fill_gaps(graph: &Graph, seg_elev: &mut [Vec<f64>]) {
    let mut unknown = Vec::new();
    let mut node_height: Vec<Option<f64>> = vec![None; graph.node_count()];
    for (id, elev) in seg_elev.iter_mut().enumerate() {
        let seg = segment(graph, id);
        if fill_line(elev, &cumulative(&seg.points)) {
            node_height[seg.from as usize] = elev.first().copied();
            node_height[seg.to as usize] = elev.last().copied();
        } else if !elev.is_empty() {
            unknown.push(id);
        }
    }
    while !unknown.is_empty() {
        let before = unknown.len();
        unknown.retain(|&id| {
            let seg = segment(graph, id);
            let (a, b) = (node_height[seg.from as usize], node_height[seg.to as usize]);
            let Some(a) = a.or(b) else {
                return true;
            };
            let b = b.unwrap_or(a);
            let elev = &mut seg_elev[id];
            let last = elev.len() - 1;
            elev[0] = a;
            elev[last] = b;
            fill_line(elev, &cumulative(&seg.points));
            node_height[seg.from as usize] = Some(a);
            node_height[seg.to as usize] = Some(b);
            false
        });
        if unknown.len() == before {
            for &id in &unknown {
                seg_elev[id].fill(0.0);
            }
            break;
        }
    }
}

/// Group segments into continuous roads — maximal chains through degree-2
/// nodes — so smoothing runs along a road rather than per segment (§5.4 step
/// 5). Each segment belongs to exactly one chain; roundabouts come back as a
/// single cyclic chain.
fn build_chains(graph: &Graph) -> Vec<Vec<usize>> {
    let n = graph.segment_count();
    let mut incident: Vec<Vec<usize>> = vec![Vec::new(); graph.node_count()];
    for id in 0..n {
        let seg = segment(graph, id);
        incident[seg.from as usize].push(id);
        if seg.to != seg.from {
            incident[seg.to as usize].push(id);
        }
    }
    let mut visited = vec![false; n];
    let mut chains = Vec::new();
    for start in 0..n {
        if visited[start] {
            continue;
        }
        visited[start] = true;
        let seg0 = segment(graph, start);
        let mut chain = vec![start];
        // Extend past seg0's `to` end (entering it from `from`).
        walk(graph, &incident, &mut visited, start, seg0.from, &mut chain);
        // Extend past seg0's `from` end (entering it from `to`), then prepend.
        let mut back = Vec::new();
        walk(graph, &incident, &mut visited, start, seg0.to, &mut back);
        back.reverse();
        back.extend(chain);
        chains.push(back);
    }
    chains
}

/// From `start`, walking out through the endpoint opposite `entry`, append each
/// degree-2 continuation to `out` until a junction, dead end or revisit.
fn walk(
    graph: &Graph,
    incident: &[Vec<usize>],
    visited: &mut [bool],
    start: usize,
    entry: u32,
    out: &mut Vec<usize>,
) {
    let mut cur = start;
    let mut entry_node = entry;
    loop {
        let seg = segment(graph, cur);
        if seg.from == seg.to && seg.from == entry_node {
            break; // self-loop
        }
        let exit = if seg.from == entry_node {
            seg.to
        } else {
            seg.from
        };
        let next = incident[exit as usize]
            .iter()
            .copied()
            .filter(|&s| s != cur && !visited[s])
            .collect::<Vec<usize>>();
        if next.len() != 1 {
            break; // junction, dead end, or the chain closes
        }
        let next = next[0];
        visited[next] = true;
        out.push(next);
        entry_node = exit;
        cur = next;
    }
}

/// Spike removal (§5.4 step 4) then a centred moving average (§5.4 step 5) over
/// the chain's concatenated points, split back into per-segment elevations.
fn smooth_chain(graph: &Graph, seg_elev: &mut [Vec<f64>], chain: &[usize]) {
    if chain.is_empty() {
        return;
    }
    let mut pts: Vec<[f64; 2]> = Vec::new();
    let mut elev: Vec<f64> = Vec::new();
    let mut spans: Vec<(usize, usize)> = Vec::with_capacity(chain.len());
    for &sid in chain {
        let seg = segment(graph, sid);
        spans.push((pts.len(), seg.points.len()));
        pts.extend_from_slice(&seg.points);
        elev.extend_from_slice(&seg_elev[sid]);
    }
    if elev.len() < 3 {
        return;
    }
    remove_spikes(&mut elev);
    let cum = cumulative(&pts);
    let n = elev.len();
    let half = SMOOTH_M / 2.0;

    // Ghost extension: extrapolate linearly `half` metres past each end using
    // the end gradients, so the centred window at the ends stays symmetric and
    // unbiased. A truncated window would shift the smoothed elevations and
    // compress the apparent grade at the ends of every road.
    let g0 = end_gradient(&cum, &elev, true);
    let g1 = end_gradient(&cum, &elev, false);
    let n_ghost = (half / RESAMPLE_M).ceil() as usize + 1;
    let mut ext_cum: Vec<f64> = Vec::with_capacity(n + 2 * n_ghost);
    let mut ext_elev: Vec<f64> = Vec::with_capacity(n + 2 * n_ghost);
    for k in (1..=n_ghost).rev() {
        let d = -(k as f64) * RESAMPLE_M;
        ext_cum.push(d);
        ext_elev.push(elev[0] + g0 * d);
    }
    ext_cum.extend_from_slice(&cum);
    ext_elev.extend_from_slice(&elev);
    let last = n - 1;
    for k in 1..=n_ghost {
        let d = cum[last] + (k as f64) * RESAMPLE_M;
        ext_cum.push(d);
        ext_elev.push(elev[last] + g1 * (d - cum[last]));
    }

    // The mean of the line through the points, not of the points: they sit
    // [`RESAMPLE_M`] apart, so the window's ends fall right on some of them,
    // and counting those in or out by a rounding error made steps on slopes.
    let mut area = vec![0.0; ext_cum.len()];
    for i in 1..area.len() {
        let width = ext_cum[i] - ext_cum[i - 1];
        area[i] = area[i - 1] + width * (ext_elev[i] + ext_elev[i - 1]) / 2.0;
    }
    // Area under the line up to `x`; `k` only ever moves forward.
    let up_to = |x: f64, k: &mut usize| {
        while *k + 2 < ext_cum.len() && ext_cum[*k + 1] < x {
            *k += 1;
        }
        let (a, b) = (*k, *k + 1);
        let (width, into) = (ext_cum[b] - ext_cum[a], x - ext_cum[a]);
        let slope = if width > 0.0 {
            (ext_elev[b] - ext_elev[a]) / width
        } else {
            0.0
        };
        area[a] + into * (ext_elev[a] + slope * into / 2.0)
    };
    let (mut lo, mut hi) = (0, 0);
    let smoothed: Vec<f64> = cum
        .iter()
        .map(|&x| (up_to(x + half, &mut hi) - up_to(x - half, &mut lo)) / SMOOTH_M)
        .collect();

    // Drop the ghosts and split the real points back into segments.
    for (k, &sid) in chain.iter().enumerate() {
        let (start, len) = spans[k];
        seg_elev[sid] = smoothed[start..start + len].to_vec();
    }
}

/// Gradient (rise per metre) at one end of the polyline, estimated over about
/// [`GRADE_WINDOW_M`]. Feeds the ghost extrapolation that keeps end smoothing
/// unbiased.
fn end_gradient(cum: &[f64], elev: &[f64], forward: bool) -> f64 {
    let n = cum.len();
    if n < 2 {
        return 0.0;
    }
    if forward {
        let mut hi = 0;
        while hi + 1 < n && cum[hi + 1] - cum[0] <= GRADE_WINDOW_M {
            hi += 1;
        }
        let span = cum[hi] - cum[0];
        if span > 1e-6 {
            (elev[hi] - elev[0]) / span
        } else {
            0.0
        }
    } else {
        let mut lo = n - 1;
        while lo > 0 && cum[n - 1] - cum[lo - 1] <= GRADE_WINDOW_M {
            lo -= 1;
        }
        let span = cum[n - 1] - cum[lo];
        if span > 1e-6 {
            (elev[n - 1] - elev[lo]) / span
        } else {
            0.0
        }
    }
}

/// Replace isolated spikes: a sample far from both neighbours while those
/// neighbours agree with each other (§5.4 step 4).
fn remove_spikes(elev: &mut [f64]) {
    if elev.len() < 3 {
        return;
    }
    let mut spikes = Vec::new();
    for i in 1..elev.len() - 1 {
        let (prev, cur, next) = (elev[i - 1], elev[i], elev[i + 1]);
        if (cur - prev).abs() > SPIKE_M
            && (cur - next).abs() > SPIKE_M
            && (prev - next).abs() < SPIKE_M
        {
            spikes.push(i);
        }
    }
    for &i in &spikes {
        let (prev, next) = (elev[i - 1], elev[i + 1]);
        elev[i] = (prev + next) / 2.0;
    }
}

/// Set every road meeting at a junction node to the same height there, so the
/// surface is continuous across the junction (§5.4 step 6). The change eases
/// off over [`SMOOTH_M`] of each road, or there would be a bump there.
fn equalise_junctions(graph: &Graph, seg_elev: &mut [Vec<f64>]) {
    let mut node_points: Vec<Vec<(usize, usize)>> = vec![Vec::new(); graph.node_count()];
    for id in 0..graph.segment_count() {
        let seg = segment(graph, id);
        node_points[seg.from as usize].push((id, 0));
        if seg.to != seg.from {
            node_points[seg.to as usize].push((id, seg.points.len() - 1));
        }
    }
    // How far each road's first and last points are to move.
    let mut shift = vec![[0.0; 2]; graph.segment_count()];
    for pts in node_points {
        if pts.len() < 2 {
            continue;
        }
        let mean: f64 =
            pts.iter().map(|&(sid, pi)| seg_elev[sid][pi]).sum::<f64>() / pts.len() as f64;
        for &(sid, pi) in &pts {
            shift[sid][usize::from(pi > 0)] = mean - seg_elev[sid][pi];
        }
    }
    for (id, [first, last]) in shift.into_iter().enumerate() {
        let cum = cumulative(&segment(graph, id).points);
        let total = cum.last().copied().unwrap_or(0.0);
        let ease = SMOOTH_M.min(total);
        if ease <= 0.0 {
            continue;
        }
        for (h, d) in seg_elev[id].iter_mut().zip(cum) {
            *h += first * (1.0 - d / ease).max(0.0) + last * (1.0 - (total - d) / ease).max(0.0);
        }
    }
}

/// Gradient (%) at each point over a ~[`GRADE_WINDOW_M`] span, centred on the
/// point (§5.4 step 7). Values above [`MAX_GRADE_PCT`] are clamped and flagged.
/// The final entry repeats the one before it, per the [`SegmentProfile`
/// contract](ride_core::area::SegmentProfile).
pub(crate) fn grade_profile(seg: &Segment, elev: &[f64]) -> Vec<f64> {
    let pts = &seg.points;
    let n = pts.len();
    if n < 2 || elev.len() != n {
        return vec![0.0; n];
    }
    let cum = cumulative(pts);
    let half = GRADE_WINDOW_M / 2.0;
    let mut out = vec![0.0; n];
    for i in 0..n {
        let mut lo = i;
        while lo > 0 && cum[i] - cum[lo - 1] <= half {
            lo -= 1;
        }
        let mut hi = i;
        while hi + 1 < n && cum[hi + 1] - cum[i] <= half {
            hi += 1;
        }
        let span = cum[hi] - cum[lo];
        out[i] = if span > 1e-6 {
            (elev[hi] - elev[lo]) / span * 100.0
        } else {
            0.0
        };
    }
    for (i, g) in out.iter_mut().enumerate() {
        if g.abs() > MAX_GRADE_PCT {
            tracing::warn!(
                segment = seg.id,
                at_m = cum[i],
                grade_pct = %g,
                "grade above {}% clamped for inspection",
                MAX_GRADE_PCT
            );
            *g = g.signum() * MAX_GRADE_PCT;
        }
    }
    if n >= 2 {
        let last = out[n - 2];
        out[n - 1] = last;
    }
    out
}

/// Tiny union-find with path halving, for snapping.
struct UnionFind {
    parent: Vec<usize>,
}

impl UnionFind {
    fn new(n: usize) -> Self {
        Self {
            parent: (0..n).collect(),
        }
    }
    fn find(&mut self, x: usize) -> usize {
        if self.parent[x] != x {
            let r = self.find(self.parent[x]);
            self.parent[x] = r;
        }
        self.parent[x]
    }
    fn union(&mut self, a: usize, b: usize) {
        let (ra, rb) = (self.find(a), self.find(b));
        if ra != rb {
            self.parent[ra] = rb;
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    /// Inland BNG anchor (near Milton Keynes). Fixture points are offsets in
    /// metres from here; the base keeps every coordinate inside the valid OSTN15
    /// grid extent (the BNG origin itself is offshore and fails to transform).
    const BASE_E: f64 = 350000.0;
    const BASE_N: f64 = 250000.0;

    /// Build a `RoadWay` from metre offsets off [`BASE_E`]/[`BASE_N`],
    /// round-tripped through WGS84 so `build_graph` exercises the real
    /// projection. The round trip is accurate to floating-point epsilon, well
    /// inside [`SNAP_M`].
    fn way(id: i64, pts: &[[f64; 2]], tags: &[(&str, &str)]) -> RoadWay {
        let geometry: Vec<[f64; 2]> = pts
            .iter()
            .map(|&[de, dn]| {
                let (lat, lon) = coords::bng_to_wgs84(BASE_E + de, BASE_N + dn).unwrap();
                [lon, lat]
            })
            .collect();
        let tags: BTreeMap<String, String> = tags
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        RoadWay { id, geometry, tags }
    }

    fn default_filter() -> RoadFilter {
        RoadFilter::default()
    }

    #[test]
    fn bridge_over_a_road_does_not_join() {
        // A road east–west at layer 0; a bridge north–south at layer 1 crossing
        // it. Different layers never join (§5.3 step 3), so both stay whole and
        // share no node.
        let roads = vec![
            way(
                1,
                &[[0.0, 0.0], [100.0, 0.0]],
                &[("highway", "residential")],
            ),
            way(
                2,
                &[[50.0, -50.0], [50.0, 50.0]],
                &[
                    ("highway", "residential"),
                    ("bridge", "yes"),
                    ("layer", "1"),
                ],
            ),
        ];
        let g = build_graph(&roads, &default_filter()).unwrap();
        assert_eq!(g.segment_count(), 2, "bridge and road stay whole");
        // No shared nodes: every node is touched by exactly one segment.
        let mut touch = vec![0usize; g.node_count()];
        for id in 0..g.segment_count() {
            let s = g.segment(id as u32).unwrap();
            touch[s.from as usize] += 1;
            touch[s.to as usize] += 1;
        }
        assert!(
            touch.iter().all(|&t| t <= 1),
            "bridge crosses without a shared node: {touch:?}"
        );
    }

    #[test]
    fn roundabout_becomes_a_one_way_ring() {
        // A closed square ring tagged junction=roundabout, with an approach
        // landing on its west edge. The ring splits into one-way roundabout
        // arcs; the approach connects at the touch point.
        let roads = vec![
            way(
                1,
                &[
                    [0.0, 0.0],
                    [40.0, 0.0],
                    [40.0, 40.0],
                    [0.0, 40.0],
                    [0.0, 0.0],
                ],
                &[("highway", "residential"), ("junction", "roundabout")],
            ),
            way(
                2,
                &[[-40.0, 20.0], [0.0, 20.0]],
                &[("highway", "residential"), ("name", "Approach")],
            ),
        ];
        let g = build_graph(&roads, &default_filter()).unwrap();
        // Ring arcs + approach.
        assert_eq!(g.segment_count(), 3, "ring split once by the approach");
        let ring: Vec<&Segment> = (0..g.segment_count())
            .map(|id| g.segment(id as u32).unwrap())
            .filter(|s| s.tags.roundabout)
            .collect();
        assert_eq!(ring.len(), 2, "the ring becomes two arcs");
        assert!(
            ring.iter().all(|s| s.tags.one_way),
            "roundabout arcs are one-way"
        );
        // The approach shares a node with a ring arc (they connect).
        let approach = (0..g.segment_count())
            .map(|id| g.segment(id as u32).unwrap())
            .find(|s| s.tags.name.as_deref() == Some("Approach"))
            .unwrap();
        let connected = ring
            .iter()
            .any(|r| r.from == approach.from || r.from == approach.to);
        assert!(connected, "approach meets the ring");
    }

    #[test]
    fn dual_carriageway_stays_two_separate_one_ways() {
        // Two parallel carriageways 10 m apart, each one-way, no mid crossing.
        let roads = vec![
            way(
                1,
                &[[0.0, 0.0], [100.0, 0.0]],
                &[("highway", "trunk"), ("oneway", "yes"), ("name", "A1 East")],
            ),
            way(
                2,
                &[[100.0, 10.0], [0.0, 10.0]],
                &[("highway", "trunk"), ("oneway", "yes"), ("name", "A1 West")],
            ),
        ];
        let g = build_graph(&roads, &default_filter()).unwrap();
        assert_eq!(g.segment_count(), 2, "carriageways are not merged");
        let mut touch = vec![0usize; g.node_count()];
        for id in 0..g.segment_count() {
            let s = g.segment(id as u32).unwrap();
            assert!(s.tags.one_way, "each carriageway is one-way");
            touch[s.from as usize] += 1;
            touch[s.to as usize] += 1;
        }
        assert!(touch.iter().all(|&t| t <= 1), "no shared nodes");
    }

    #[test]
    fn dead_end_has_a_degree_one_node() {
        // A main road with a stub leaving its middle; the stub's far end is a
        // dead end (degree 1), the junction has degree 3.
        let roads = vec![
            way(
                1,
                &[[0.0, 0.0], [100.0, 0.0]],
                &[("highway", "residential")],
            ),
            way(2, &[[50.0, 0.0], [50.0, 50.0]], &[("highway", "service")]),
        ];
        let g = build_graph(&roads, &default_filter()).unwrap();
        assert_eq!(g.segment_count(), 3, "main road split by the stub");
        let mut touch = vec![0usize; g.node_count()];
        for id in 0..g.segment_count() {
            let s = g.segment(id as u32).unwrap();
            touch[s.from as usize] += 1;
            touch[s.to as usize] += 1;
        }
        assert!(touch.contains(&3), "a degree-3 junction exists");
        assert!(touch.contains(&1), "a degree-1 dead end exists");
    }

    #[test]
    fn one_way_pair_respects_direction() {
        // Road A travels east (oneway=yes). Road B is drawn east but tagged
        // oneway=-1, so it travels west: its segment runs from its east end to
        // its west end with the points reversed.
        let roads = vec![
            way(
                1,
                &[[0.0, 0.0], [100.0, 0.0]],
                &[("highway", "residential"), ("oneway", "yes")],
            ),
            way(
                2,
                &[[0.0, 10.0], [100.0, 10.0]],
                &[("highway", "residential"), ("oneway", "-1")],
            ),
        ];
        let g = build_graph(&roads, &default_filter()).unwrap();
        assert_eq!(g.segment_count(), 2);
        let a = g.segment(0).unwrap();
        let b = g.segment(1).unwrap();
        assert!(a.tags.one_way && b.tags.one_way);
        // A travels west→east: from is the west end.
        assert!(
            g.node(a.from).unwrap().pos[0] < g.node(a.to).unwrap().pos[0],
            "A travels east"
        );
        // B (oneway=-1) travels east→west: from is the east end.
        assert!(
            g.node(b.from).unwrap().pos[0] > g.node(b.to).unwrap().pos[0],
            "B travels west (reversed)"
        );
    }

    // --- §5.4 elevation pipeline -------------------------------------------

    /// Synthetic plane: `elev = c + a*easting + b*northing`. Stands in for a
    /// DTM tile so the whole pipeline runs without one on disk.
    struct Plane {
        a: f64,
        b: f64,
        c: f64,
    }
    impl ElevationSource for Plane {
        fn sample(&mut self, e: f64, n: f64) -> Option<f64> {
            Some(self.c + self.a * e + self.b * n)
        }
    }

    /// Non-linear source (`elev = e²/100`) so bridge interpolation is
    /// distinguishable from sampling the middle.
    struct Squared;
    impl ElevationSource for Squared {
        fn sample(&mut self, e: f64, _n: f64) -> Option<f64> {
            Some(e * e / 100.0)
        }
    }

    #[test]
    fn flat_plane_gives_zero_grade() {
        let roads = vec![way(
            1,
            &[[0.0, 0.0], [500.0, 0.0]],
            &[("highway", "residential")],
        )];
        let g = build_graph(&roads, &default_filter()).unwrap();
        let mut plane = Plane {
            a: 0.0,
            b: 0.0,
            c: 100.0,
        };
        let profiles = attach_elevation(&g, &mut plane);
        assert_eq!(profiles.len(), g.segment_count());
        for prof in &profiles {
            for &e in &prof.elev_m {
                assert!((e - 100.0).abs() < 1e-6, "elev {e} not 100");
            }
            for &gr in &prof.grade_pct {
                assert!(gr.abs() < 1e-6, "grade {gr} not 0");
            }
        }
    }

    #[test]
    fn graded_road_gets_correct_grade() {
        // Straight east–west road; the plane rises 0.1 m per metre of easting,
        // so the grade along the road is 10%.
        let roads = vec![way(
            1,
            &[[0.0, 0.0], [1000.0, 0.0]],
            &[("highway", "residential")],
        )];
        let g = build_graph(&roads, &default_filter()).unwrap();
        let mut plane = Plane {
            a: 0.1,
            b: 0.0,
            c: 0.0,
        };
        let profiles = attach_elevation(&g, &mut plane);
        assert_eq!(profiles.len(), g.segment_count());
        for (id, prof) in profiles.iter().enumerate() {
            let seg = g.segment(id as u32).unwrap();
            assert_eq!(prof.elev_m.len(), seg.points.len());
            assert_eq!(prof.grade_pct.len(), seg.points.len());
            for &gr in &prof.grade_pct {
                assert!((gr - 10.0).abs() < 0.5, "grade {gr} not ~10%");
            }
        }
    }

    #[test]
    fn an_even_slope_has_no_steps() {
        // Off the axes, so that points are a rounding error off 5 m apart.
        let roads = vec![way(
            1,
            &[[0.0, 0.0], [700.0, 310.0]],
            &[("highway", "residential")],
        )];
        let g = build_graph(&roads, &default_filter()).unwrap();
        let (a, b, c) = (0.15, 0.1, 0.0);
        for (id, prof) in attach_elevation(&g, &mut Plane { a, b, c })
            .iter()
            .enumerate()
        {
            for (p, h) in g
                .segment(id as u32)
                .unwrap()
                .points
                .iter()
                .zip(&prof.elev_m)
            {
                let ground = a * p[0] + b * p[1];
                assert!((h - ground).abs() < 1e-3, "{h} on ground of {ground}");
            }
        }
    }

    #[test]
    fn build_area_assembles_a_complete_pack() {
        // A graded 10% road with a home anchor. `build_area` must produce a
        // pack whose profiles line up with the graph, whose elevation/grade
        // queries answer, and which keeps the home anchor.
        let roads = vec![way(
            1,
            &[[0.0, 0.0], [1000.0, 0.0]],
            &[("highway", "residential")],
        )];
        // Rises 0.1 m per metre of easting; `c` offsets the absolute BNG
        // easting so elevations near BASE_E stay near zero.
        let mut plane = Plane {
            a: 0.1,
            b: 0.0,
            c: -35000.0,
        };
        let home = Home {
            position: [BASE_E + 50.0, BASE_N],
            segment: 0,
            at_m: 50.0,
        };
        let pack = build_area(&roads, &default_filter(), &mut plane, Some(home)).unwrap();
        assert_eq!(pack.profiles.len(), pack.graph.segment_count());
        assert_eq!(pack.home.as_ref().unwrap().segment, 0);
        // 10% grade: 5 m of climb over the first 50 m.
        let elev = pack.elev_at(0, 50.0).unwrap();
        assert!((elev - 5.0).abs() < 0.5, "elev {elev} not ~5");
        let grade = pack.grade_pct_at(0, 50.0).unwrap();
        assert!((grade - 10.0).abs() < 0.5, "grade {grade} not ~10%");
    }

    #[test]
    fn tiny_segment_is_merged_into_its_neighbour() {
        // A 100 m road drawn as three ways, the middle one a 4 m fragment
        // between two degree-2 pass-through nodes. §5.3 step 4 merges the
        // fragment away without losing any road.
        let roads = vec![
            way(
                1,
                &[[0.0, 0.0], [50.0, 0.0]],
                &[("highway", "residential"), ("name", "Main")],
            ),
            way(
                2,
                &[[50.0, 0.0], [54.0, 0.0]],
                &[("highway", "residential"), ("name", "Main")],
            ),
            way(
                3,
                &[[54.0, 0.0], [100.0, 0.0]],
                &[("highway", "residential"), ("name", "Main")],
            ),
        ];
        let g = build_graph(&roads, &default_filter()).unwrap();
        assert_eq!(g.segment_count(), 2, "the 4 m fragment is merged away");
        let mut total = 0.0;
        for id in 0..g.segment_count() {
            let s = g.segment(id as u32).unwrap();
            assert!(
                s.length_m() >= MERGE_M,
                "segment {} is only {} m",
                id,
                s.length_m()
            );
            total += s.length_m();
        }
        assert!((total - 100.0).abs() < 2.0, "total length {total} not ~100");
    }

    #[test]
    fn tiny_one_way_is_not_merged() {
        // A short one-way connector is left alone even though it is tiny:
        // merging it would change which directions are usable.
        let roads = vec![
            way(1, &[[0.0, 0.0], [50.0, 0.0]], &[("highway", "residential")]),
            way(
                2,
                &[[50.0, 0.0], [54.0, 0.0]],
                &[("highway", "residential"), ("oneway", "yes")],
            ),
            way(
                3,
                &[[54.0, 0.0], [100.0, 0.0]],
                &[("highway", "residential")],
            ),
        ];
        let g = build_graph(&roads, &default_filter()).unwrap();
        assert_eq!(g.segment_count(), 3, "the one-way fragment is kept");
    }

    #[test]
    fn isolated_spike_is_removed() {
        let mut elev = vec![0.0, 0.0, 50.0, 0.0, 0.0];
        remove_spikes(&mut elev);
        assert!((elev[2]).abs() < 1e-9, "spike not removed: {elev:?}");
        // A gentle rise is not a spike and must survive.
        let mut gentle = vec![0.0, 1.0, 2.0, 3.0, 4.0];
        remove_spikes(&mut gentle);
        assert_eq!(gentle, vec![0.0, 1.0, 2.0, 3.0, 4.0]);
    }

    #[test]
    fn junction_heights_are_equalised() {
        let mut g = Graph::new();
        let a = g.add_node([0.0, 0.0]);
        let b = g.add_node([100.0, 0.0]);
        let c = g.add_node([200.0, 0.0]);
        let d = g.add_node([100.0, 100.0]);
        let tags = SegmentTags::default();
        g.add_segment(Segment {
            id: 0,
            from: a,
            to: b,
            points: vec![[0.0, 0.0], [100.0, 0.0]],
            tags: tags.clone(),
        });
        g.add_segment(Segment {
            id: 1,
            from: b,
            to: c,
            points: vec![[100.0, 0.0], [200.0, 0.0]],
            tags: tags.clone(),
        });
        g.add_segment(Segment {
            id: 2,
            from: d,
            to: b,
            points: vec![[100.0, 100.0], [100.0, 0.0]],
            tags,
        });
        g.finish();
        let mut seg_elev = vec![
            vec![0.0, 10.0], // seg 0 meets B at 10 m
            vec![20.0, 0.0], // seg 1 meets B at 20 m
            vec![0.0, 30.0], // seg 2 meets B at 30 m
        ];
        equalise_junctions(&g, &mut seg_elev);
        // All three meet at B, equalised to mean(10, 20, 30) = 20.
        assert!((seg_elev[0][1] - 20.0).abs() < 1e-9);
        assert!((seg_elev[1][0] - 20.0).abs() < 1e-9);
        assert!((seg_elev[2][1] - 20.0).abs() < 1e-9);
    }

    #[test]
    fn bridge_interpolates_between_its_ends() {
        let seg = Segment {
            id: 0,
            from: 0,
            to: 1,
            points: vec![[0.0, 0.0], [50.0, 0.0], [100.0, 0.0]],
            tags: SegmentTags {
                bridge: true,
                ..Default::default()
            },
        };
        let mut src = Squared;
        let elev = sample_segment(&seg, &mut src);
        // Ends sample the source (0 and 100); the middle interpolates to 50,
        // not the 25 it would get by sampling.
        assert!(elev[0].abs() < 1e-9);
        assert!(
            (elev[1] - 50.0).abs() < 1e-9,
            "bridge middle {} not 50",
            elev[1]
        );
        assert!((elev[2] - 100.0).abs() < 1e-9);
    }

    #[test]
    fn steep_grade_is_clamped() {
        // A plane rising 0.4 m/m is a 40% grade; above MAX_GRADE_PCT it must be
        // clamped.
        let roads = vec![way(
            1,
            &[[0.0, 0.0], [500.0, 0.0]],
            &[("highway", "residential")],
        )];
        let g = build_graph(&roads, &default_filter()).unwrap();
        let mut plane = Plane {
            a: 0.4,
            b: 0.0,
            c: 0.0,
        };
        let profiles = attach_elevation(&g, &mut plane);
        for prof in &profiles {
            for &gr in &prof.grade_pct {
                assert!(
                    gr.abs() <= MAX_GRADE_PCT + 1e-9,
                    "grade {gr} not clamped to {MAX_GRADE_PCT}"
                );
            }
        }
    }
}
