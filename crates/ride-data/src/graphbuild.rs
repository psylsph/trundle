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
fn resample(pts: &[[f64; 2]], step: f64) -> Vec<[f64; 2]> {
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

/// Segment tags carried from the parent way (§5.3 step 2).
fn segment_tags(w: &Way) -> SegmentTags {
    SegmentTags {
        name: w.tags.get("name").cloned(),
        highway: w.tags.get("highway").cloned(),
        surface: w.tags.get("surface").cloned(),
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

    graph.finish();
    Ok(graph)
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
}
