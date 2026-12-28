//! The 5 km tile grid over the British National Grid, plus prefetch decisions.
//!
//! The build plan (§7) splits an area into tiles of about 5 km and requests
//! whole tiles, never a radius centred exactly on home. Tiles are indexed by
//! floor-dividing BNG coordinates, so a tile id is stable across runs and the
//! cache layout on disk (`cache/areas/<tile-id>/`) follows directly.
//!
//! Everything here is pure geometry — no IO — so it is unit-testable and the
//! graph build (task 7) can reuse it.

use serde::{Deserialize, Serialize};

use crate::coords::{self, CoordError};

/// Tile edge length in metres (build plan §7: "tiles of about 5 km").
pub const TILE_M: f64 = 5000.0;

/// Background-prefetch trigger: when the rider is within this many metres of
/// the loaded area's edge, the next tile loads (build plan §7).
pub const PREFETCH_MARGIN_M: f64 = 2000.0;

/// Axis-aligned bounding box in BNG metres (EPSG:27700).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Bbox {
    pub min_e: f64,
    pub min_n: f64,
    pub max_e: f64,
    pub max_n: f64,
}

impl Bbox {
    pub const fn new(min_e: f64, min_n: f64, max_e: f64, max_n: f64) -> Self {
        Self {
            min_e,
            min_n,
            max_e,
            max_n,
        }
    }

    pub fn contains(&self, e: f64, n: f64) -> bool {
        e >= self.min_e && e <= self.max_e && n >= self.min_n && n <= self.max_n
    }

    pub fn intersects(&self, other: &Bbox) -> bool {
        self.min_e <= other.max_e
            && other.min_e <= self.max_e
            && self.min_n <= other.max_n
            && other.min_n <= self.max_n
    }

    pub fn union(&self, other: &Bbox) -> Bbox {
        Bbox {
            min_e: self.min_e.min(other.min_e),
            min_n: self.min_n.min(other.min_n),
            max_e: self.max_e.max(other.max_e),
            max_n: self.max_n.max(other.max_n),
        }
    }

    pub fn width(&self) -> f64 {
        self.max_e - self.min_e
    }

    pub fn height(&self) -> f64 {
        self.max_n - self.min_n
    }

    pub fn centre(&self) -> (f64, f64) {
        (
            (self.min_e + self.max_e) / 2.0,
            (self.min_n + self.max_n) / 2.0,
        )
    }

    /// Grows the box so it fully contains every point of this one, given a
    /// margin in metres on each side.
    pub fn expanded(&self, margin_m: f64) -> Bbox {
        Bbox {
            min_e: self.min_e - margin_m,
            min_n: self.min_n - margin_m,
            max_e: self.max_e + margin_m,
            max_n: self.max_n + margin_m,
        }
    }

    /// BNG bbox → WGS84 `(min_lon, min_lat, max_lon, max_lat)`.
    ///
    /// The BNG axes are not WGS84-aligned (meridian convergence reaches a few
    /// degrees across the UK), so all four corners are converted and the
    /// min/max taken. The result is a slightly larger lat/lon box than a strict
    /// re-projection would give; that is deliberate — an Overpass or WCS query
    /// wants a superset, and the graph build filters afterwards.
    pub fn to_wgs84_latlon(&self) -> Result<(f64, f64, f64, f64), CoordError> {
        let corners = [
            (self.min_e, self.min_n),
            (self.min_e, self.max_n),
            (self.max_e, self.min_n),
            (self.max_e, self.max_n),
        ];
        let mut min_lon = f64::INFINITY;
        let mut min_lat = f64::INFINITY;
        let mut max_lon = f64::NEG_INFINITY;
        let mut max_lat = f64::NEG_INFINITY;
        for (e, n) in corners {
            let (lat, lon) = coords::bng_to_wgs84(e, n)?;
            min_lon = min_lon.min(lon);
            max_lon = max_lon.max(lon);
            min_lat = min_lat.min(lat);
            max_lat = max_lat.max(lat);
        }
        Ok((min_lon, min_lat, max_lon, max_lat))
    }
}

/// One 5 km × 5 km tile, indexed by floor-divided BNG coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Ord, PartialOrd, Serialize, Deserialize)]
pub struct TileId {
    pub tx: i32,
    pub ty: i32,
}

impl TileId {
    pub const fn new(tx: i32, ty: i32) -> Self {
        Self { tx, ty }
    }

    /// The tile containing a BNG point.
    pub fn from_bng(e: f64, n: f64) -> Self {
        Self {
            tx: (e / TILE_M).floor() as i32,
            ty: (n / TILE_M).floor() as i32,
        }
    }

    /// The tile's BNG bounding box.
    pub fn bbox(&self) -> Bbox {
        Bbox::new(
            self.tx as f64 * TILE_M,
            self.ty as f64 * TILE_M,
            (self.tx + 1) as f64 * TILE_M,
            (self.ty + 1) as f64 * TILE_M,
        )
    }

    /// Parses the key produced by [`TileId`]'s `Display` impl (e.g. `t64_100`).
    pub fn parse(s: &str) -> Option<TileId> {
        let rest = s.strip_prefix('t')?;
        let (tx, ty) = rest.split_once('_')?;
        Some(Self {
            tx: tx.parse().ok()?,
            ty: ty.parse().ok()?,
        })
    }

    /// The eight surrounding tiles (including diagonals), nearest-first is not
    /// implied — callers sort by distance when it matters.
    pub fn neighbours(&self) -> Vec<TileId> {
        let mut out = Vec::with_capacity(8);
        for dx in [-1, 0, 1] {
            for dy in [-1, 0, 1] {
                if dx == 0 && dy == 0 {
                    continue;
                }
                out.push(Self {
                    tx: self.tx + dx,
                    ty: self.ty + dy,
                });
            }
        }
        out
    }
}

/// Every tile that intersects the circle of `radius_m` around `(e, n)`.
///
/// Conservative on purpose (a circle's bounding box pulls in corner tiles that
/// only clip the circle): the plan asks for whole tiles, and over-fetching a
/// tile is cheaper than a hole in the network.
pub fn tiles_in_radius(e: f64, n: f64, radius_m: f64) -> Vec<TileId> {
    tiles_in_bbox(&Bbox::new(
        e - radius_m,
        n - radius_m,
        e + radius_m,
        n + radius_m,
    ))
}

/// Every tile that intersects `bbox`.
pub fn tiles_in_bbox(bbox: &Bbox) -> Vec<TileId> {
    let tx0 = (bbox.min_e / TILE_M).floor() as i32;
    let tx1 = (bbox.max_e / TILE_M).floor() as i32;
    let ty0 = (bbox.min_n / TILE_M).floor() as i32;
    let ty1 = (bbox.max_n / TILE_M).floor() as i32;
    let mut out = Vec::new();
    for tx in tx0..=tx1 {
        for ty in ty0..=ty1 {
            out.push(TileId::new(tx, ty));
        }
    }
    out
}

impl std::fmt::Display for TileId {
    /// Stable on-disk / catalogue key, e.g. `t64_100`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "t{}_{}", self.tx, self.ty)
    }
}

/// Distance from `(e, n)` to the edge of `bbox`: zero-depth to the nearest side
/// when inside, true Euclidean distance to the rectangle when outside.
fn distance_to_bbox(e: f64, n: f64, bbox: &Bbox) -> f64 {
    if bbox.contains(e, n) {
        (e - bbox.min_e)
            .min(bbox.max_e - e)
            .min((n - bbox.min_n).min(bbox.max_n - n))
    } else {
        let dx = (bbox.min_e - e).max(0.0).max(e - bbox.max_e);
        let dy = (bbox.min_n - n).max(0.0).max(n - bbox.max_n);
        dx.hypot(dy)
    }
}

/// Is `(e, n)` within `margin_m` of the `bbox` boundary? Used to trigger the
/// background prefetch (build plan §7: "when you come within 2 km of the edge").
pub fn near_edge(e: f64, n: f64, bbox: &Bbox, margin_m: f64) -> bool {
    distance_to_bbox(e, n, bbox) <= margin_m
}

/// Tiles to prefetch when the rider nears the area edge: the uncached
/// neighbours of the rider's tile, nearest-first.
///
/// The area-based trigger (which tile counts as "the area") lands with the area
/// concept in task 7/8; this is the self-contained target-set computation.
pub fn tiles_to_prefetch(
    e: f64,
    n: f64,
    cached: &std::collections::HashSet<TileId>,
) -> Vec<TileId> {
    let here = TileId::from_bng(e, n);
    let mut out: Vec<TileId> = here
        .neighbours()
        .into_iter()
        .filter(|t| !cached.contains(t))
        .collect();
    // Nearest-first by centre distance, so the tile the rider is actually
    // heading towards loads before the diagonal ones.
    let (ce, cn) = here.bbox().centre();
    out.sort_by(|a, b| {
        let (ae, an) = a.bbox().centre();
        let (be, bn) = b.bbox().centre();
        ((ae - ce).hypot(an - cn))
            .partial_cmp(&((be - ce).hypot(bn - cn)))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tile_index_is_floor_division_and_round_trips() {
        // Hardknott Pass region (from the spike B tile box).
        let t = TileId::from_bng(322_000.0, 501_000.0);
        assert_eq!(t, TileId::new(64, 100));
        let bb = t.bbox();
        assert_eq!(bb, Bbox::new(320_000.0, 500_000.0, 325_000.0, 505_000.0));
        // A point inside the tile maps back to the same tile.
        assert_eq!(TileId::from_bng(bb.min_e + 1.0, bb.min_n + 1.0), t);
        assert_eq!(TileId::from_bng(bb.max_e - 1.0, bb.max_n - 1.0), t);
    }

    #[test]
    fn tile_id_string_round_trips() {
        let t = TileId::new(64, 100);
        assert_eq!(t.to_string(), "t64_100");
        assert_eq!(TileId::parse("t64_100"), Some(t));
        assert_eq!(TileId::parse("nope"), None);
        assert_eq!(TileId::parse("t64"), None);
        // Negative indices survive the round trip.
        let neg = TileId::new(-3, 7);
        assert_eq!(TileId::parse(&neg.to_string()), Some(neg));
    }

    #[test]
    fn tiles_in_radius_covers_the_whole_circle() {
        // A 10 km radius around a tile centre must pull in every tile the
        // circle can touch: the 3×3 block plus margin.
        let tiles = tiles_in_radius(322_500.0, 502_500.0, 10_000.0);
        use std::collections::HashSet;
        let set: HashSet<TileId> = tiles.into_iter().collect();
        for tx in 62..=66 {
            for ty in 98..=102 {
                assert!(set.contains(&TileId::new(tx, ty)), "missing t{tx}_{ty}");
            }
        }
        // But not tiles a whole tile beyond the circle.
        assert!(!set.contains(&TileId::new(61, 100)));
    }

    #[test]
    fn tiles_in_bbox_is_the_exact_span() {
        let bb = Bbox::new(320_000.0, 500_000.0, 325_001.0, 505_000.0);
        let tiles = tiles_in_bbox(&bb);
        assert_eq!(tiles.len(), 4, "a 1 m overflow into the next column");
        assert!(tiles.contains(&TileId::new(64, 100)));
        assert!(tiles.contains(&TileId::new(65, 100)));
    }

    #[test]
    fn near_edge_triggers_within_the_margin_only() {
        let bb = Bbox::new(320_000.0, 500_000.0, 325_000.0, 505_000.0);
        // A 5 km tile with a 2 km margin leaves only a central 1 km square that
        // is "not near" — every other point is within 2 km of some edge.
        assert!(!near_edge(322_500.0, 502_500.0, &bb, 2_000.0)); // centre
        assert!(!near_edge(322_400.0, 502_400.0, &bb, 2_000.0)); // still central
        // 1 km from the west edge: near.
        assert!(near_edge(321_000.0, 502_500.0, &bb, 2_000.0));
        // Exactly 2 km from the west edge: near (the margin is inclusive).
        assert!(near_edge(322_000.0, 502_500.0, &bb, 2_000.0));
        // Outside but within the margin: near.
        assert!(near_edge(319_000.0, 502_500.0, &bb, 2_000.0));
        // Far outside: not near.
        assert!(!near_edge(310_000.0, 502_500.0, &bb, 2_000.0));
    }

    #[test]
    fn prefetch_skips_cached_and_sorts_nearest_first() {
        let cached: std::collections::HashSet<TileId> = [
            TileId::new(63, 100),
            TileId::new(65, 100),
            TileId::new(64, 101),
        ]
        .into_iter()
        .collect();
        // Rider in tile (64,100), heading north: the uncached neighbour to the
        // north should come first.
        let want = tiles_to_prefetch(322_500.0, 502_500.0, &cached);
        assert_eq!(want.first(), Some(&TileId::new(64, 99)));
        // Every returned tile is uncached.
        for t in &want {
            assert!(!cached.contains(t), "prefetched a cached tile {t:?}");
        }
        // Diagonals are included.
        assert!(want.contains(&TileId::new(63, 99)));
    }

    #[test]
    fn bbox_wgs84_conversion_grows_the_box_and_stays_sane() {
        let bb = Bbox::new(320_905.0, 500_814.0, 324_146.0, 501_910.0);
        let (min_lon, min_lat, max_lon, max_lat) = bb.to_wgs84_latlon().unwrap();
        // Hardknott is around 54.4 N, 3.2 W.
        assert!(min_lat > 54.0 && max_lat < 55.0, "lat {min_lat}..{max_lat}");
        assert!(min_lon > -4.0 && max_lon < -3.0, "lon {min_lon}..{max_lon}");
        assert!(min_lon < max_lon && min_lat < max_lat);
    }

    #[test]
    fn bbox_helpers() {
        let a = Bbox::new(0.0, 0.0, 10.0, 10.0);
        let b = Bbox::new(5.0, 5.0, 15.0, 15.0);
        assert!(a.intersects(&b) && b.intersects(&a));
        assert!(!a.intersects(&Bbox::new(20.0, 20.0, 30.0, 30.0)));
        assert_eq!(a.union(&b), Bbox::new(0.0, 0.0, 15.0, 15.0));
        assert_eq!(a.centre(), (5.0, 5.0));
        assert_eq!(a.expanded(2.0), Bbox::new(-2.0, -2.0, 12.0, 12.0));
        assert!(a.contains(5.0, 5.0));
        assert!(!a.contains(15.0, 5.0));
    }
}
