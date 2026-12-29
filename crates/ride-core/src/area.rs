//! `area` — `AreaPack`: the road graph plus per-segment elevation and grade
//! profiles and the home anchor (§4.1). Loading and saving live here; the
//! engine only reads.
//!
//! §12 deferred this decision to Stage 1, taken now: the on-disk format is
//! **bincode** — compact and quick to load for a 25 km area. Human-readable
//! dumps stay available through `serde_json` at the edges for debugging.

use std::fs;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::graph::{Dir, Graph, NodeId, Segment, SegmentId};

#[derive(Debug, Error)]
pub enum AreaError {
    #[error("io: {0}")]
    Io(#[from] io::Error),
    #[error("bincode: {0}")]
    Bin(#[from] bincode::Error),
    #[error("graph has {0} segments but {1} profiles")]
    ProfileCountMismatch(usize, usize),
}

/// Elevation (m) and grade (%) per point, along a segment's point order.
/// `grade_pct[i]` is the grade of the piece starting at point `i`; the last
/// entry repeats the final piece's grade so every point has one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SegmentProfile {
    pub elev_m: Vec<f64>,
    pub grade_pct: Vec<f64>,
}

/// Where home is: a position plus the segment and position it snaps to. The
/// first-run flow and "take me home" (build plan §7) both anchor here.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Home {
    pub position: [f64; 2],
    pub segment: SegmentId,
    pub at_m: f64,
}

/// A ready-to-ride area: graph, elevation profiles and home.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AreaPack {
    pub graph: Graph,
    /// Indexed by segment id; the graph builder assigns contiguous ids.
    pub profiles: Vec<SegmentProfile>,
    pub home: Option<Home>,
}

impl AreaPack {
    pub fn new(
        graph: Graph,
        profiles: Vec<SegmentProfile>,
        home: Option<Home>,
    ) -> Result<Self, AreaError> {
        if profiles.len() != graph.segment_count() {
            return Err(AreaError::ProfileCountMismatch(
                graph.segment_count(),
                profiles.len(),
            ));
        }
        Ok(Self {
            graph,
            profiles,
            home,
        })
    }

    pub fn profile(&self, segment: SegmentId) -> Option<&SegmentProfile> {
        self.profiles.get(segment as usize)
    }

    /// Elevation (m) at `at_m` along the segment's point order, interpolated.
    pub fn elev_at(&self, segment: SegmentId, at_m: f64) -> Option<f64> {
        let seg = self.graph.segment(segment)?;
        let prof = self.profile(segment)?;
        if seg.points.is_empty() || prof.elev_m.len() != seg.points.len() {
            return None;
        }
        let cum = cumulative(&seg.points);
        let total = *cum.last().unwrap_or(&0.0);
        let at = at_m.clamp(0.0, total);
        for i in 0..cum.len() - 1 {
            if at <= cum[i + 1] || i == cum.len() - 2 {
                let span = cum[i + 1] - cum[i];
                let t = if span > 0.0 {
                    ((at - cum[i]) / span).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                return Some(prof.elev_m[i] + (prof.elev_m[i + 1] - prof.elev_m[i]) * t);
            }
        }
        Some(*prof.elev_m.last().unwrap_or(&0.0))
    }

    /// Grade (%) at `at_m` in the segment's point order (not travel
    /// direction).
    pub fn grade_pct_at(&self, segment: SegmentId, at_m: f64) -> Option<f64> {
        let seg = self.graph.segment(segment)?;
        let prof = self.profile(segment)?;
        if seg.points.len() < 2 || prof.grade_pct.is_empty() {
            return None;
        }
        let cum = cumulative(&seg.points);
        let total = *cum.last().unwrap_or(&0.0);
        let at = at_m.clamp(0.0, total);
        let mut idx = 0usize;
        for (i, &c) in cum.iter().enumerate().take(seg.points.len() - 1) {
            if c <= at {
                idx = i;
            }
        }
        Some(prof.grade_pct[idx.min(prof.grade_pct.len() - 1)])
    }

    /// Grade (%) signed along travel direction `dir`.
    pub fn grade_pct_along(&self, segment: SegmentId, dir: Dir, at_m: f64) -> f64 {
        match self.grade_pct_at(segment, at_m) {
            Some(g) => match dir {
                Dir::Forward => g,
                Dir::Reverse => -g,
            },
            None => 0.0,
        }
    }

    /// Signed grade along travel direction over the next `metres`, clamped at
    /// the segment end. Feeds the feel look-ahead and `gradient_ahead`.
    pub fn gradient_ahead(&self, segment: SegmentId, dir: Dir, at_m: f64, metres: f64) -> f64 {
        let Some(seg) = self.graph.segment(segment) else {
            return 0.0;
        };
        let len = seg.length_m();
        let (a, b) = match dir {
            Dir::Forward => (at_m.clamp(0.0, len), (at_m + metres).clamp(0.0, len)),
            Dir::Reverse => (at_m.clamp(0.0, len), (at_m - metres).clamp(0.0, len)),
        };
        let span = (b - a).abs();
        if span < 1e-6 {
            return self.grade_pct_along(segment, dir, a);
        }
        let e0 = self.elev_at(segment, a).unwrap_or(0.0);
        let e1 = self.elev_at(segment, b).unwrap_or(0.0);
        (e1 - e0) / span * 100.0
    }

    /// Cut a road in two at `at_m` along its point order, with a junction
    /// between. The first part keeps the id. `None` if there is no such place.
    pub fn split(&mut self, segment: SegmentId, at_m: f64) -> Option<NodeId> {
        let height = self.elev_at(segment, at_m)?;
        let road = self.graph.segment(segment)?;
        let cum = cumulative(&road.points);
        if at_m <= 0.0 || at_m >= *cum.last()? {
            return None;
        }
        let place = road.point_at(at_m).0;
        // The first point past the cut, and the first at or past it.
        let after = cum.partition_point(|&c| c <= at_m);
        let until = cum.partition_point(|&c| c < at_m);
        let id = self.graph.segment_count() as SegmentId;
        let node = self.graph.add_node(place);

        let mut rest = self.graph.segment(segment)?.clone();
        rest.id = id;
        rest.from = node;
        rest.points.splice(..after, [place]);
        let road = self.graph.segment_mut(segment)?;
        road.to = node;
        road.points.truncate(until);
        road.points.push(place);
        self.graph.add_segment(rest);
        self.graph.finish();

        let profile = self.profiles.get_mut(segment as usize)?;
        let mut rest = profile.clone();
        let grade = profile.grade_pct[after - 1];
        rest.elev_m.splice(..after, [height]);
        rest.grade_pct.splice(..after, [grade]);
        profile.elev_m.truncate(until);
        profile.elev_m.push(height);
        profile.grade_pct.truncate(until);
        profile.grade_pct.push(grade);
        self.profiles.push(rest);

        if let Some(home) = &mut self.home
            && home.segment == segment
            && home.at_m > at_m
        {
            home.segment = id;
            home.at_m -= at_m;
        }
        Some(node)
    }

    /// Add a road between junctions already there; its id must be the next one.
    pub fn add_road(&mut self, road: Segment, profile: SegmentProfile) -> SegmentId {
        let id = self.graph.add_segment(road);
        self.profiles.push(profile);
        self.graph.finish();
        id
    }

    pub fn save(&self, path: &Path) -> Result<(), AreaError> {
        let bytes = bincode::serialize(self)?;
        fs::write(path, bytes)?;
        Ok(())
    }

    pub fn load(path: &Path) -> Result<Self, AreaError> {
        let bytes = fs::read(path)?;
        Ok(bincode::deserialize(&bytes)?)
    }
}

/// Cumulative distance along the point order, metres.
fn cumulative(points: &[[f64; 2]]) -> Vec<f64> {
    let mut out = vec![0.0];
    for w in points.windows(2) {
        let d = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
        out.push(*out.last().unwrap_or(&0.0) + d);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::{Dir, Graph, Segment, SegmentTags};

    fn flat_seg(id: SegmentId, from: u32, to: u32, pts: Vec<[f64; 2]>) -> Segment {
        Segment {
            id,
            from,
            to,
            points: pts,
            tags: SegmentTags::default(),
        }
    }

    fn hill_pack() -> AreaPack {
        let mut g = Graph::new();
        let a = g.add_node([0.0, 0.0]);
        let b = g.add_node([100.0, 10.0]);
        g.add_segment(flat_seg(0, a, b, vec![[0.0, 0.0], [100.0, 0.0]]));
        g.finish();
        let prof = SegmentProfile {
            elev_m: vec![0.0, 10.0],
            grade_pct: vec![10.0, 10.0],
        };
        AreaPack::new(g, vec![prof], None).unwrap()
    }

    #[test]
    fn elev_and_grade_along_and_against() {
        let p = hill_pack();
        assert!((p.elev_at(0, 50.0).unwrap() - 5.0).abs() < 1e-9);
        assert!((p.grade_pct_along(0, Dir::Forward, 50.0) - 10.0).abs() < 1e-9);
        assert!((p.grade_pct_along(0, Dir::Reverse, 50.0) + 10.0).abs() < 1e-9);
    }

    #[test]
    fn gradient_ahead_flips_with_direction() {
        let p = hill_pack();
        let fwd = p.gradient_ahead(0, Dir::Forward, 0.0, 20.0);
        let rev = p.gradient_ahead(0, Dir::Reverse, 100.0, 20.0);
        assert!((fwd - 10.0).abs() < 1e-6, "fwd {fwd}");
        assert!((rev + 10.0).abs() < 1e-6, "rev {rev}");
        // Clamped at the summit: ahead of the end is the remaining slope.
        let edge = p.gradient_ahead(0, Dir::Forward, 95.0, 20.0);
        assert!((edge - 10.0).abs() < 1e-6);
    }

    #[test]
    fn profile_count_is_validated() {
        let mut g = Graph::new();
        let a = g.add_node([0.0, 0.0]);
        let b = g.add_node([1.0, 0.0]);
        g.add_segment(flat_seg(0, a, b, vec![[0.0, 0.0], [1.0, 0.0]]));
        g.finish();
        assert!(matches!(
            AreaPack::new(g, vec![], None),
            Err(AreaError::ProfileCountMismatch(1, 0))
        ));
    }

    #[test]
    fn save_load_roundtrip() {
        let p = hill_pack();
        let path = std::env::temp_dir().join(format!(
            "trundle-area-{}-{}.bin",
            std::process::id(),
            line!()
        ));
        p.save(&path).unwrap();
        let q = AreaPack::load(&path).unwrap();
        assert_eq!(p, q);
        fs::remove_file(&path).ok();
    }
}
