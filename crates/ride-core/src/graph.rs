//! `graph` — nodes, segments and the spatial index.
//!
//! Geometry is British National Grid metres (build-plan §1: WGS84 only at the
//! edges). Segments are directed: a rider traverses `from → to`, or `to → from`
//! when the segment is not one-way. Tags follow implementation-plan §7 step 2
//! of the build plan (one-way, bridge, tunnel, layer, name, class, surface,
//! roundabout); graph *building* from OSM lives in `ride-data`, this module is
//! the finished shape the engine navigates.

use serde::{Deserialize, Serialize};

pub type NodeId = u32;
pub type SegmentId = u32;

/// Grid cell edge for the spatial index, metres. Village-scale areas get a
/// handful of populated cells; a 25 km area a few thousand.
const GRID_CELL_M: f64 = 200.0;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Node {
    /// [easting, northing] in metres.
    pub pos: [f64; 2],
}

/// The tags the graph keeps (build-plan §7 "Building the graph" step 2).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SegmentTags {
    pub name: Option<String>,
    /// OSM `highway` value, kept as the road class.
    pub highway: Option<String>,
    pub surface: Option<String>,
    pub one_way: bool,
    pub bridge: bool,
    pub tunnel: bool,
    /// OSM `layer`: roads at different layers never join (build-plan §7 step 3).
    pub layer: i32,
    pub roundabout: bool,
}

/// A directed road piece. `points` run in `from → to` order, resampled about
/// every 5 m (build-plan §7 step 5).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Segment {
    pub id: SegmentId,
    pub from: NodeId,
    pub to: NodeId,
    pub points: Vec<[f64; 2]>,
    pub tags: SegmentTags,
}

impl Segment {
    pub fn length_m(&self) -> f64 {
        self.points
            .windows(2)
            .map(|w| dist(w[0], w[1]))
            .sum::<f64>()
    }

    /// Position and heading (radians, CCW from east) at `at_m` along the
    /// point order, clamped to the segment.
    pub fn point_at(&self, at_m: f64) -> ([f64; 2], f64) {
        assert!(!self.points.is_empty(), "empty segment {}", self.id);
        if self.points.len() == 1 {
            return (self.points[0], 0.0);
        }
        let mut acc = 0.0;
        for i in 0..self.points.len() - 1 {
            let (a, b) = (self.points[i], self.points[i + 1]);
            let seg = dist(a, b);
            if acc + seg >= at_m || i == self.points.len() - 2 {
                let t = if seg > 0.0 {
                    ((at_m - acc) / seg).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let p = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
                return (p, heading(a, b));
            }
            acc += seg;
        }
        (self.points[self.points.len() - 1], 0.0)
    }

    /// Heading (radians) at `at_m`, for exit ranking.
    pub fn heading_at(&self, at_m: f64) -> f64 {
        self.point_at(at_m).1
    }
}

fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    (b[0] - a[0]).hypot(b[1] - a[1])
}

fn heading(a: [f64; 2], b: [f64; 2]) -> f64 {
    (b[1] - a[1]).atan2(b[0] - a[0])
}

/// Which end of a segment the rider entered/exited, and whether the rider
/// travels in point order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Dir {
    Forward,
    Reverse,
}

impl Dir {
    pub fn flipped(self) -> Dir {
        match self {
            Dir::Forward => Dir::Reverse,
            Dir::Reverse => Dir::Forward,
        }
    }
}

/// The finished road graph: nodes, segments, adjacency and a uniform grid
/// spatial index for snapping and proximity queries.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Graph {
    nodes: Vec<Node>,
    segments: Vec<Segment>,
    /// Segments that can be entered at each node (either travel direction).
    outgoing: Vec<Vec<SegmentId>>,
    /// Segments that end at each node.
    inbound: Vec<Vec<SegmentId>>,
    grid: std::collections::BTreeMap<(i64, i64), Vec<SegmentId>>,
}

impl Graph {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_node(&mut self, pos: [f64; 2]) -> NodeId {
        self.nodes.push(Node { pos });
        (self.nodes.len() - 1) as NodeId
    }

    pub fn node(&self, id: NodeId) -> Option<&Node> {
        self.nodes.get(id as usize)
    }

    pub fn add_segment(&mut self, seg: Segment) -> SegmentId {
        let id = seg.id;
        self.segments.push(seg);
        id
    }

    /// Build adjacency and the spatial index. Call after all segments are in.
    pub fn finish(&mut self) {
        self.outgoing = vec![Vec::new(); self.nodes.len()];
        self.inbound = vec![Vec::new(); self.nodes.len()];
        self.grid = std::collections::BTreeMap::new();
        for seg in &self.segments {
            assert!(
                (seg.from as usize) < self.nodes.len() && (seg.to as usize) < self.nodes.len(),
                "segment {} references a missing node",
                seg.id
            );
            self.outgoing[seg.from as usize].push(seg.id);
            self.outgoing[seg.to as usize].push(seg.id);
            self.inbound[seg.to as usize].push(seg.id);
            self.inbound[seg.from as usize].push(seg.id);
            let (min, max) = bbox(seg);
            for cx in cell(min[0])..=cell(max[0]) {
                for cy in cell(min[1])..=cell(max[1]) {
                    self.grid.entry((cx, cy)).or_default().push(seg.id);
                }
            }
        }
    }

    pub fn segment(&self, id: SegmentId) -> Option<&Segment> {
        self.segments.get(id as usize)
    }

    pub fn segment_mut(&mut self, id: SegmentId) -> Option<&mut Segment> {
        self.segments.get_mut(id as usize)
    }

    pub fn segment_count(&self) -> usize {
        self.segments.len()
    }

    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    /// Segments enterable at `node`, i.e. leaving it in either travel
    /// direction: `from == node` forwards, `to == node` reversed (skipping
    /// one-way segments that only arrive).
    pub fn outgoing_at(&self, node: NodeId) -> Vec<(SegmentId, Dir)> {
        let mut out = Vec::new();
        for &id in &self.outgoing[node as usize] {
            let seg = &self.segments[id as usize];
            if seg.from == node {
                out.push((id, Dir::Forward));
            }
            if seg.to == node && !seg.tags.one_way {
                out.push((id, Dir::Reverse));
            }
        }
        out
    }

    /// Every segment within `r` metres of `pos`: segment, distance along its
    /// point order, and offset.
    pub fn within(&self, pos: [f64; 2], r: f64) -> Vec<(SegmentId, f64, f64)> {
        let mut ids = Vec::new();
        for cx in cell(pos[0] - r)..=cell(pos[0] + r) {
            for cy in cell(pos[1] - r)..=cell(pos[1] + r) {
                ids.extend(self.grid.get(&(cx, cy)).into_iter().flatten().copied());
            }
        }
        ids.sort_unstable();
        ids.dedup();
        ids.into_iter()
            .filter_map(|id| {
                let (at, off) = nearest_on_segment(&self.segments[id as usize], pos)?;
                (off <= r).then_some((id, at, off))
            })
            .collect()
    }

    /// The road a rider at `pos` heading `heading` (radians) is on: how to find
    /// the same place on a rebuilt graph, where segment ids mean nothing. At a
    /// junction or under a bridge the heading picks the road.
    pub fn locate(&self, pos: [f64; 2], heading: f64, r: f64) -> Option<(SegmentId, Dir, f64)> {
        let mut best: Option<(f64, (SegmentId, Dir, f64))> = None;
        for (id, at, off) in self.within(pos, r) {
            let seg = &self.segments[id as usize];
            let turn = (seg.heading_at(at) - heading).cos();
            for (dir, turn) in [(Dir::Forward, turn), (Dir::Reverse, -turn)] {
                if dir == Dir::Reverse && seg.tags.one_way {
                    continue;
                }
                // Square to the road counts as ten metres off it.
                let score = off + 10.0 * (1.0 - turn);
                if best.is_none_or(|b| score < b.0) {
                    best = Some((score, (id, dir, at)));
                }
            }
        }
        best.map(|b| b.1)
    }

    /// Nearest point on the graph to `pos`: segment, distance along its point
    /// order, and the offset from the centre line, metres.
    pub fn nearest(&self, pos: [f64; 2]) -> Option<(SegmentId, f64, f64)> {
        let (cx, cy) = (cell(pos[0]), cell(pos[1]));
        let mut best: Option<(SegmentId, f64, f64)> = None;
        // Expand the search ring; once the best hit is closer than the ring
        // already searched, no closer segment can be outside it.
        for ring in 0..=64i64 {
            for dx in -ring..=ring {
                for dy in -ring..=ring {
                    if ring > 0 && dx.abs().max(dy.abs()) != ring {
                        continue;
                    }
                    let Some(ids) = self.grid.get(&(cx + dx, cy + dy)) else {
                        continue;
                    };
                    for &id in ids {
                        if let Some((at, off)) =
                            nearest_on_segment(&self.segments[id as usize], pos)
                            && best.is_none_or(|b| off < b.2)
                        {
                            best = Some((id, at, off));
                        }
                    }
                }
            }
            if let Some(b) = best
                && b.2 <= ring as f64 * GRID_CELL_M
            {
                break;
            }
        }
        // Query far outside every tile: fall back to a full scan so snapping
        // still works instead of giving up.
        if best.is_none() {
            for seg in &self.segments {
                if let Some((at, off)) = nearest_on_segment(seg, pos)
                    && best.is_none_or(|b| off < b.2)
                {
                    best = Some((seg.id, at, off));
                }
            }
        }
        best
    }
}

fn cell(v: f64) -> i64 {
    (v / GRID_CELL_M).floor() as i64
}

fn bbox(seg: &Segment) -> ([f64; 2], [f64; 2]) {
    let mut min = [f64::INFINITY, f64::INFINITY];
    let mut max = [f64::NEG_INFINITY, f64::NEG_INFINITY];
    for p in &seg.points {
        min[0] = min[0].min(p[0]);
        min[1] = min[1].min(p[1]);
        max[0] = max[0].max(p[0]);
        max[1] = max[1].max(p[1]);
    }
    (min, max)
}

/// Distance along the segment and perpendicular offset of `pos`, metres.
fn nearest_on_segment(seg: &Segment, pos: [f64; 2]) -> Option<(f64, f64)> {
    if seg.points.is_empty() {
        return None;
    }
    let mut best: Option<(f64, f64)> = None;
    let mut acc = 0.0;
    for i in 0..seg.points.len() - 1 {
        let (a, b) = (seg.points[i], seg.points[i + 1]);
        let edge = dist(a, b);
        let (at, offset) = if edge == 0.0 {
            (acc, dist(a, pos))
        } else {
            let ux = (b[0] - a[0]) / edge;
            let uy = (b[1] - a[1]) / edge;
            let wx = pos[0] - a[0];
            let wy = pos[1] - a[1];
            let t = (wx * ux + wy * uy).clamp(0.0, edge);
            // To the piece itself, not the line it lies on.
            (acc + t, (wx - ux * t).hypot(wy - uy * t))
        };
        if best.is_none_or(|(_, off)| offset < off) {
            best = Some((at, offset));
        }
        acc += edge;
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line_seg(
        id: SegmentId,
        from: NodeId,
        to: NodeId,
        pts: Vec<[f64; 2]>,
        one_way: bool,
    ) -> Segment {
        Segment {
            id,
            from,
            to,
            points: pts,
            tags: SegmentTags {
                one_way,
                name: Some(format!("seg{id}")),
                ..Default::default()
            },
        }
    }

    #[test]
    fn length_and_point_at_follow_the_polyline() {
        let seg = line_seg(
            0,
            0,
            1,
            vec![[0.0, 0.0], [100.0, 0.0], [100.0, 50.0]],
            false,
        );
        assert!((seg.length_m() - 150.0).abs() < 1e-9);
        let (p, h) = seg.point_at(60.0);
        assert!((p[0] - 60.0).abs() < 1e-9 && p[1].abs() < 1e-9);
        assert!(h.abs() < 1e-9, "heading east: {h}");
        let (p, h) = seg.point_at(120.0);
        assert!((p[0] - 100.0).abs() < 1e-9 && (p[1] - 20.0).abs() < 1e-9);
        assert!(
            (h - std::f64::consts::FRAC_PI_2).abs() < 1e-9,
            "heading north: {h}"
        );
        // Clamped at both ends.
        assert_eq!(seg.point_at(-5.0).0, [0.0, 0.0]);
        assert_eq!(seg.point_at(999.0).0, [100.0, 50.0]);
    }

    #[test]
    fn nearest_finds_segment_and_offset() {
        let mut g = Graph::new();
        let a = g.add_node([0.0, 0.0]);
        let b = g.add_node([1000.0, 0.0]);
        let c = g.add_node([1000.0, 1000.0]);
        g.add_segment(line_seg(
            0,
            a,
            b,
            vec![[0.0, 0.0], [500.0, 0.0], [1000.0, 0.0]],
            false,
        ));
        g.add_segment(line_seg(
            1,
            b,
            c,
            vec![[1000.0, 0.0], [1000.0, 1000.0]],
            false,
        ));
        g.finish();
        let (id, at, off) = g.nearest([480.0, 25.0]).expect("hit");
        assert_eq!(id, 0);
        assert!((at - 480.0).abs() < 1.0, "at: {at}");
        assert!((off - 25.0).abs() < 1.0, "off: {off}");
        let (id, _, _) = g.nearest([1020.0, 500.0]).expect("hit");
        assert_eq!(id, 1);
        // Far outside the grid still finds something (ring search).
        assert!(g.nearest([5000.0, 5000.0]).is_some());
    }

    #[test]
    fn outgoing_respects_one_way() {
        let mut g = Graph::new();
        let a = g.add_node([0.0, 0.0]);
        let b = g.add_node([100.0, 0.0]);
        g.add_segment(line_seg(0, a, b, vec![[0.0, 0.0], [100.0, 0.0]], true));
        g.add_segment(line_seg(1, b, a, vec![[100.0, 0.0], [0.0, 0.0]], false));
        g.finish();
        // At b: seg0 only arrives (one-way), seg1 starts there in point
        // order (b → a), so it is enterable forwards.
        let out = g.outgoing_at(b);
        assert_eq!(out, vec![(1, Dir::Forward)]);
        // At a: seg0 leaves forwards; seg1 arrives at a but is two-way, so it
        // can be entered in reverse (a → b).
        let out = g.outgoing_at(a);
        assert_eq!(out, vec![(0, Dir::Forward), (1, Dir::Reverse)]);
    }

    #[test]
    fn nearest_ignores_a_distant_piece_that_is_merely_in_line() {
        let mut g = Graph::new();
        let mut add = |id, a: [f64; 2], b: [f64; 2]| {
            let (from, to) = (g.add_node(a), g.add_node(b));
            g.add_segment(Segment {
                id,
                from,
                to,
                points: vec![a, b],
                tags: SegmentTags::default(),
            });
        };
        // Points exactly along the first road's line, 80 m short of its end.
        add(0, [100.0, 0.0], [150.0, 0.0]);
        add(1, [0.0, 10.0], [50.0, 10.0]);
        g.finish();
        let (id, _, off) = g.nearest([20.0, 0.0]).unwrap();
        assert_eq!(id, 1);
        assert!((off - 10.0).abs() < 1e-9);
    }

    #[test]
    fn a_place_is_found_again_by_position_and_heading() {
        // A road going east, one crossing over it going north, one-way.
        let mut g = Graph::new();
        let ends = [[0.0, 0.0], [100.0, 0.0], [50.0, -50.0], [50.0, 50.0]];
        for p in ends {
            g.add_node(p);
        }
        for (id, from, to, one_way) in [(0, 0, 1, false), (1, 2, 3, true)] {
            g.add_segment(Segment {
                id,
                from,
                to,
                points: vec![ends[from as usize], ends[to as usize]],
                tags: SegmentTags {
                    one_way,
                    ..Default::default()
                },
            });
        }
        g.finish();
        let (east, north) = (0.0, std::f64::consts::FRAC_PI_2);
        let west = std::f64::consts::PI;
        let at = [50.0, 0.0];
        assert_eq!(g.locate(at, east, 5.0), Some((0, Dir::Forward, 50.0)));
        assert_eq!(g.locate(at, west, 5.0), Some((0, Dir::Reverse, 50.0)));
        assert_eq!(g.locate(at, north, 5.0), Some((1, Dir::Forward, 50.0)));
        // Never the wrong way up a one-way road.
        let one_way = g.locate([50.0, 40.0], -north, 5.0).unwrap();
        assert_eq!((one_way.0, one_way.1), (1, Dir::Forward));
        assert_eq!(g.locate([500.0, 0.0], east, 5.0), None);

        // Everything within reach and nothing beyond it, across grid cells.
        assert_eq!(g.within([45.0, 3.0], 4.0), [(0, 45.0, 3.0)]);
        assert_eq!(g.within([45.0, 3.0], 5.0).len(), 2);
        assert_eq!(g.within([45.0, 3.0], 2.0), []);
        assert_eq!(g.within([-250.0, 0.0], 251.0), [(0, 0.0, 250.0)]);
    }
}
