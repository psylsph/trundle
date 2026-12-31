//! Area loading for first run and relaunch (implementation-plan §5.1, §5.2).
//!
//! An area is the set of 2.5 km DTM blocks that touch the chosen radius round
//! home. Roads come in whole 5 km tiles and are clipped to those blocks, so no
//! service ever sees a box centred on home (build plan §10). Everything goes
//! through [`CachedSource`], so building the same area again is offline.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use ride_core::area::{AreaPack, Home};
use ride_core::graph::Dir;

use crate::cache::{AreaCache, CachedSource};
use crate::coords::{self, wgs84_to_bng};
use crate::dtm::DtmGrid;
use crate::graphbuild::{AreaBuildError, ElevationSource, build_area};
use crate::source::{DataError, RoadFilter, RoadWay, Source};
use crate::tiles::{Bbox, TileId, tiles_in_bbox};

/// Side of one DTM download. 2.5 km at 1 m is 26 MB; the EA server refuses
/// more than 50 MB, which a whole 5 km tile exceeds.
pub const BLOCK_M: f64 = 2500.0;
/// Rough size of one block on disk, for the first-run estimate.
pub const BLOCK_MB: f64 = 26.0;
/// Come this close to the end of the map and the next piece is fetched: four
/// minutes' riding at 30 km/h.
pub const GROW_WITHIN_M: f64 = 2000.0;
/// Ground each side of a route on the map fetched for it alone.
pub const STRIP_M: f64 = 1000.0;
/// [`GROW_WITHIN_M`] on such a map: only for a rider who leaves the route. The
/// corners of the square looked at must stay inside [`STRIP_M`].
pub const GROW_WITHIN_STRIP_M: f64 = 650.0;
/// How far round the rider the grown map reaches. More than the corner of the
/// square [`Coverage::near_edge`] looks at, so growing once is enough.
const GROW_TO_M: f64 = 3000.0;
/// Grids held open while sampling.
const OPEN_GRIDS: usize = 6;
/// Waits between tries when a service is busy.
const RETRY_S: [u64; 3] = [5, 15, 40];

#[derive(Debug, Error)]
pub enum LoadError {
    #[error(transparent)]
    Data(#[from] DataError),
    #[error(transparent)]
    Build(#[from] AreaBuildError),
    #[error(transparent)]
    Area(#[from] ride_core::area::AreaError),
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("no rideable roads found there")]
    NoRoads,
    #[error("no elevation data there (the 1 m model covers England only)")]
    NoElevation,
}

type BlockKey = (i64, i64);

fn block_key(e: f64, n: f64) -> BlockKey {
    ((e / BLOCK_M).floor() as i64, (n / BLOCK_M).floor() as i64)
}

fn block_bbox((x, y): BlockKey) -> Bbox {
    let (e, n) = (x as f64 * BLOCK_M, y as f64 * BLOCK_M);
    Bbox::new(e, n, e + BLOCK_M, n + BLOCK_M)
}

/// What area is loaded: saved beside the pack, so the ride knows where the
/// map ends.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Coverage {
    pub blocks: BTreeSet<BlockKey>,
    /// The [`REVISION`] the map was built by.
    #[serde(default)]
    pub revision: u32,
}

/// Raise when the same downloads would give a different map, so that saved
/// ones are built again. 1: bridleways. 2: no steps in road heights.
pub const REVISION: u32 = 2;

impl Coverage {
    /// Blocks touching the circle of `radius_m` round a BNG point.
    pub fn around(e: f64, n: f64, radius_m: f64) -> Self {
        let (min, max) = (
            block_key(e - radius_m, n - radius_m),
            block_key(e + radius_m, n + radius_m),
        );
        let mut blocks = BTreeSet::new();
        for x in min.0..=max.0 {
            for y in min.1..=max.1 {
                let b = block_bbox((x, y));
                let dx = (b.min_e - e).max(0.0).max(e - b.max_e);
                let dy = (b.min_n - n).max(0.0).max(n - b.max_n);
                if dx.hypot(dy) <= radius_m {
                    blocks.insert((x, y));
                }
            }
        }
        Self {
            blocks,
            revision: REVISION,
        }
    }

    /// Blocks within `margin_m` of a line of BNG points.
    pub fn along(line: &[[f64; 2]], margin_m: f64) -> Self {
        let mut all = Self {
            blocks: BTreeSet::new(),
            revision: REVISION,
        };
        let mut add = |[e, n]: [f64; 2]| {
            all.blocks.extend(Self::around(e, n, margin_m).blocks);
        };
        line.first().copied().map(&mut add);
        for pair in line.windows(2) {
            let ([ae, an], [be, bn]) = (pair[0], pair[1]);
            // Points can be far apart: look in between them too.
            let steps = ((be - ae).hypot(bn - an) / (margin_m / 2.0))
                .ceil()
                .max(1.0);
            for i in 1..=steps as u32 {
                let t = f64::from(i) / steps;
                add([ae + t * (be - ae), an + t * (bn - an)]);
            }
        }
        all
    }

    /// The blocks these boxes are, leaving out any of another size.
    pub fn of_boxes(boxes: impl Iterator<Item = Bbox>) -> Self {
        let blocks = boxes
            .map(|b| (b, block_key(b.centre().0, b.centre().1)))
            .filter(|&(b, key)| block_bbox(key) == b)
            .map(|(_, key)| key)
            .collect();
        Self {
            blocks,
            revision: REVISION,
        }
    }

    /// This without the ground in `tiles`; `None` if that takes nothing away.
    pub fn without(&self, tiles: &BTreeSet<TileId>) -> Option<Self> {
        let keep = |&key: &BlockKey| {
            let (e, n) = block_bbox(key).centre();
            !tiles.contains(&TileId::from_bng(e, n))
        };
        let blocks: BTreeSet<_> = self.blocks.iter().copied().filter(keep).collect();
        (blocks.len() < self.blocks.len()).then_some(Self { blocks, ..*self })
    }

    /// The part of this joined to the block a place is in; `None` if that is
    /// all of it, or the place is not on it.
    pub fn joined_to(&self, e: f64, n: f64) -> Option<Self> {
        let first = block_key(e, n);
        self.blocks.get(&first)?;
        let mut blocks = BTreeSet::from([first]);
        let mut open = vec![first];
        while let Some((x, y)) = open.pop() {
            for key in (-1..=1).flat_map(|dx| (-1..=1).map(move |dy| (x + dx, y + dy))) {
                if self.blocks.contains(&key) && blocks.insert(key) {
                    open.push(key);
                }
            }
        }
        (blocks.len() < self.blocks.len()).then_some(Self {
            blocks,
            revision: REVISION,
        })
    }

    /// The same ground, if its map was built by an older version.
    pub fn outdated(&self) -> Option<Self> {
        (self.revision < REVISION).then(|| Self {
            revision: REVISION,
            ..self.clone()
        })
    }

    /// This and the ground round a rider close to its edge; `None` while the
    /// edge is more than `within_m` off.
    pub fn grown(&self, e: f64, n: f64, within_m: f64) -> Option<Self> {
        self.near_edge(e, n, within_m).then(|| {
            let near = Self::around(e, n, GROW_TO_M);
            Self {
                blocks: self.blocks.union(&near.blocks).copied().collect(),
                ..near
            }
        })
    }

    /// The box round the blocks that `had` does not hold, if any.
    pub fn new_since(&self, had: &Self) -> Option<Bbox> {
        self.blocks
            .difference(&had.blocks)
            .map(|&k| block_bbox(k))
            .reduce(|a, b| a.union(&b))
    }

    pub fn contains(&self, e: f64, n: f64) -> bool {
        self.blocks.contains(&block_key(e, n))
    }

    /// True within `margin_m` of somewhere the map does not cover.
    pub fn near_edge(&self, e: f64, n: f64, margin_m: f64) -> bool {
        [-margin_m, 0.0, margin_m].iter().any(|dx| {
            [-margin_m, 0.0, margin_m]
                .iter()
                .any(|dy| !self.contains(e + dx, n + dy))
        })
    }

    /// How many blocks of elevation are still to download.
    pub fn missing(&self, cache: &AreaCache) -> usize {
        self.blocks
            .iter()
            .filter(|&&k| cache.dtm_path(&block_bbox(k)).is_none())
            .count()
    }

    /// The 5 km road tiles these blocks sit in.
    pub fn road_tiles(&self) -> BTreeSet<TileId> {
        self.blocks
            .iter()
            .flat_map(|&k| tiles_in_bbox(&block_bbox(k).expanded(-1.0)))
            .collect()
    }

    /// Cut ways to the covered ground, keeping one vertex beyond each edge so
    /// roads reach it.
    fn clip(&self, ways: &[RoadWay]) -> Vec<RoadWay> {
        let mut out = Vec::new();
        for way in ways {
            let inside: Vec<bool> = way
                .geometry
                .iter()
                .map(|&[lon, lat]| wgs84_to_bng(lat, lon).is_ok_and(|(e, n)| self.contains(e, n)))
                .collect();
            let n = inside.len();
            let keep =
                |i: usize| inside[i] || (i > 0 && inside[i - 1]) || (i + 1 < n && inside[i + 1]);
            let mut run = Vec::new();
            for i in 0..=n {
                if i < n && keep(i) {
                    run.push(way.geometry[i]);
                } else if !run.is_empty() {
                    if run.len() >= 2 {
                        out.push(RoadWay {
                            id: way.id,
                            geometry: std::mem::take(&mut run),
                            tags: way.tags.clone(),
                        });
                    }
                    run.clear();
                }
            }
        }
        out
    }
}

/// Elevation across many cached blocks, opening them as needed.
struct BlockDtm {
    paths: BTreeMap<BlockKey, PathBuf>,
    open: VecDeque<(BlockKey, DtmGrid)>,
    /// A block that could not be read; reported after the build.
    failed: Option<String>,
}

impl ElevationSource for BlockDtm {
    fn sample(&mut self, easting: f64, northing: f64) -> Option<f64> {
        let key = block_key(easting, northing);
        match self.open.iter().position(|(k, _)| *k == key) {
            Some(0) => {}
            Some(i) => {
                let grid = self.open.remove(i)?;
                self.open.push_front(grid);
            }
            None => {
                let grid = match DtmGrid::open(self.paths.get(&key)?) {
                    Ok(grid) => grid,
                    Err(e) => {
                        self.failed = Some(e.to_string());
                        return None;
                    }
                };
                self.open.truncate(OPEN_GRIDS - 1);
                self.open.push_front((key, grid));
            }
        }
        let (_, grid) = self.open.front_mut()?;
        match grid.sample_bng(easting, northing) {
            Ok(v) => v,
            Err(e) => {
                self.failed = Some(e.to_string());
                None
            }
        }
    }
}

/// Progress for the first-run screen.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Progress {
    pub stage: &'static str,
    pub done: usize,
    pub total: usize,
}

fn is_busy(e: &DataError) -> bool {
    matches!(
        e,
        DataError::Status {
            status: 429 | 502 | 503 | 504,
            ..
        } | DataError::Request { .. }
    )
}

/// Run a fetch, waiting and retrying while the service is busy.
async fn patiently<T, F>(mut fetch: impl FnMut() -> F) -> Result<T, DataError>
where
    F: Future<Output = Result<T, DataError>>,
{
    for wait in RETRY_S {
        match fetch().await {
            Err(e) if is_busy(&e) => tokio::time::sleep(Duration::from_secs(wait)).await,
            other => return other,
        }
    }
    fetch().await
}

/// Downloaded (or cached) inputs, ready for the CPU-bound build.
pub struct Fetched {
    coverage: Coverage,
    roads: Vec<RoadWay>,
    dtm: BTreeMap<BlockKey, PathBuf>,
}

/// Get roads and elevation for the area, from the cache where possible.
/// `refresh` re-downloads everything (the manual refresh button).
pub async fn fetch<S: Source>(
    source: &CachedSource<S>,
    coverage: Coverage,
    refresh: bool,
    mut progress: impl FnMut(Progress) + Send,
) -> Result<Fetched, LoadError> {
    let tiles = coverage.road_tiles();
    let ready = source
        .inner()
        .prepare(source.cache(), &tiles, refresh, &mut progress)
        .await?;
    let mut ways: BTreeMap<i64, RoadWay> = BTreeMap::new();
    for (done, &tile) in tiles.iter().enumerate() {
        progress(Progress {
            stage: "roads",
            done,
            total: tiles.len(),
        });
        let found = patiently(async || {
            if refresh && !ready {
                source.refresh_roads(tile).await
            } else {
                source.roads(&tile.bbox()).await
            }
        })
        .await?;
        // A way crossing tiles comes back whole from each of them.
        ways.extend(found.into_iter().map(|w| (w.id, w)));
    }
    let roads = coverage.clip(&ways.into_values().collect::<Vec<_>>());
    if roads.is_empty() {
        return Err(LoadError::NoRoads);
    }

    let mut dtm = BTreeMap::new();
    for (done, &key) in coverage.blocks.iter().enumerate() {
        progress(Progress {
            stage: "elevation",
            done,
            total: coverage.blocks.len(),
        });
        let bbox = block_bbox(key);
        if refresh || source.cache().dtm_path(&bbox).is_none() {
            match patiently(|| source.inner().elevation(&bbox)).await {
                Ok(raster) => source.cache().put_dtm(&raster, source.name())?,
                // Sea, or outside England: the roads there are filled in from
                // their neighbours.
                Err(DataError::NoData { .. }) => continue,
                Err(e) => return Err(e.into()),
            }
        }
        if let Some(path) = source.cache().dtm_path(&bbox) {
            dtm.insert(key, path);
        }
    }
    if dtm.is_empty() {
        return Err(LoadError::NoElevation);
    }
    Ok(Fetched {
        coverage,
        roads,
        dtm,
    })
}

/// Build the graph and elevation profiles. CPU-bound; no network.
pub fn build(fetched: Fetched, filter: &RoadFilter) -> Result<(AreaPack, Coverage), LoadError> {
    let mut dtm = BlockDtm {
        paths: fetched.dtm,
        open: VecDeque::new(),
        failed: None,
    };
    let pack = build_area(&fetched.roads, filter, &mut dtm, None)?;
    if let Some(message) = dtm.failed {
        return Err(DataError::Cache {
            message: format!("unreadable elevation tile, try refreshing map data: {message}"),
        }
        .into());
    }
    if pack.graph.segment_count() == 0 {
        return Err(LoadError::NoRoads);
    }
    Ok((pack, fetched.coverage))
}

/// Save the built area so a relaunch needs neither network nor rebuild.
pub fn save(dir: &Path, pack: &AreaPack, coverage: &Coverage) -> Result<(), LoadError> {
    std::fs::create_dir_all(dir)?;
    pack.save(&dir.join("pack.bin.new"))?;
    let json = serde_json::to_string(coverage).map_err(std::io::Error::other)?;
    std::fs::write(dir.join("coverage.json.new"), json)?;
    // Whole files change places, so a crash cannot leave half a map.
    for file in ["pack.bin", "coverage.json"] {
        std::fs::rename(dir.join(format!("{file}.new")), dir.join(file))?;
    }
    Ok(())
}

pub fn load(dir: &Path) -> Result<(AreaPack, Coverage), LoadError> {
    let mut pack = AreaPack::load(&dir.join("pack.bin"))?;
    pack.graph.finish();
    Ok((pack, coverage(dir)?))
}

/// The ground a saved map covers, without reading the map.
pub fn coverage(dir: &Path) -> Result<Coverage, LoadError> {
    let json = std::fs::read_to_string(dir.join("coverage.json"))?;
    Ok(serde_json::from_str(&json).map_err(std::io::Error::other)?)
}

/// The road nearest a click, and the two ways you could set off along it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Snap {
    /// The point on the road, `[lon, lat]`.
    pub position: [f64; 2],
    pub name: Option<String>,
    /// Compass bearings, degrees; one entry on a one-way road.
    pub bearings: Vec<f64>,
    #[serde(skip)]
    pub segment: u32,
    #[serde(skip)]
    pub at_m: f64,
}

/// Compass bearing (clockwise from north) of a CCW-from-east heading.
pub fn compass(heading_rad: f64) -> f64 {
    (90.0 - heading_rad.to_degrees()).rem_euclid(360.0)
}

pub fn snap(pack: &AreaPack, lat: f64, lon: f64) -> Result<Snap, coords::CoordError> {
    let (e, n) = wgs84_to_bng(lat, lon)?;
    // An empty graph is rejected at build time.
    let (segment, at_m, _) = pack.graph.nearest([e, n]).unwrap_or((0, 0.0, 0.0));
    let (position, bearings, name) = match pack.graph.segment(segment) {
        Some(seg) => {
            let (p, h) = seg.point_at(at_m);
            let (lat, lon) = coords::bng_to_wgs84(p[0], p[1])?;
            let mut bearings = vec![compass(h)];
            if !seg.tags.one_way {
                bearings.push(compass(h + std::f64::consts::PI));
            }
            ([lon, lat], bearings, seg.tags.name.clone())
        }
        None => ([lon, lat], Vec::new(), None),
    };
    Ok(Snap {
        position,
        name,
        bearings,
        segment,
        at_m,
    })
}

/// Anchor the saved home on this pack: where to start and which way to face.
pub fn place_home(
    pack: &mut AreaPack,
    lat: f64,
    lon: f64,
    bearing_deg: f64,
) -> Result<(Home, Dir), coords::CoordError> {
    let s = snap(pack, lat, lon)?;
    let apart = |a: f64| ((a - bearing_deg + 540.0).rem_euclid(360.0) - 180.0).abs();
    let dir = match s.bearings[..] {
        [f, r] if apart(r) < apart(f) => Dir::Reverse,
        _ => Dir::Forward,
    };
    let (e, n) = wgs84_to_bng(s.position[1], s.position[0])?;
    let home = Home {
        position: [e, n],
        segment: s.segment,
        at_m: s.at_m,
    };
    pack.home = Some(home.clone());
    Ok((home, dir))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::coords::bng_to_wgs84;
    use crate::source::ElevationRaster;
    use async_trait::async_trait;
    use std::io::Cursor;
    use std::sync::atomic::{AtomicBool, Ordering};
    use tiff::encoder::{TiffEncoder, colortype::Gray32Float};
    use tiff::tags::Tag;

    /// A 1 m GeoTIFF of `bbox`, rising 5 m per 100 m eastward.
    fn slope_tiff(bbox: &Bbox) -> Vec<u8> {
        let side = BLOCK_M as u32;
        let data: Vec<f32> = (0..side * side)
            .map(|i| ((bbox.min_e - 320_000.0) + f64::from(i % side)) as f32 * 0.05 + 500.0)
            .collect();
        let mut out = Cursor::new(Vec::new());
        {
            let mut enc = TiffEncoder::new(&mut out).unwrap();
            let mut img = enc.new_image::<Gray32Float>(side, side).unwrap();
            img.encoder()
                .write_tag(Tag::ModelPixelScaleTag, &[1.0f64, 1.0, 0.0][..])
                .unwrap();
            img.encoder()
                .write_tag(
                    Tag::ModelTiepointTag,
                    &[0.0f64, 0.0, 0.0, bbox.min_e, bbox.max_n, 0.0][..],
                )
                .unwrap();
            img.write_data(&data).unwrap();
        }
        out.into_inner()
    }

    struct Fake {
        offline: AtomicBool,
    }

    impl Fake {
        fn check(&self) -> Result<(), DataError> {
            if self.offline.load(Ordering::SeqCst) {
                return Err(DataError::Status {
                    service: "fake".into(),
                    status: 500,
                });
            }
            Ok(())
        }
    }

    #[async_trait]
    impl Source for Fake {
        fn name(&self) -> &'static str {
            "fake"
        }

        async fn roads(&self, _bbox: &Bbox) -> Result<Vec<RoadWay>, DataError> {
            self.check()?;
            // One road running east out of the area.
            let geometry = (0..40)
                .map(|i| {
                    let (lat, lon) =
                        bng_to_wgs84(321_000.0 + 200.0 * f64::from(i), 501_000.0).unwrap();
                    [lon, lat]
                })
                .collect();
            Ok(vec![RoadWay {
                id: 1,
                geometry,
                tags: BTreeMap::from([
                    ("highway".into(), "residential".into()),
                    ("name".into(), "East Road".into()),
                ]),
            }])
        }

        async fn elevation(&self, bbox: &Bbox) -> Result<ElevationRaster, DataError> {
            self.check()?;
            Ok(ElevationRaster {
                bbox: *bbox,
                tiff: slope_tiff(bbox),
            })
        }
    }

    #[test]
    fn coverage_takes_only_blocks_near_the_circle() {
        let c = Coverage::around(321_250.0, 501_250.0, 1000.0);
        assert_eq!(c.blocks.len(), 1);
        assert_eq!(c.road_tiles(), BTreeSet::from([TileId::new(64, 100)]));
        let big = Coverage::around(321_250.0, 501_250.0, 10_000.0);
        assert!(
            (60..=80).contains(&big.blocks.len()),
            "{}",
            big.blocks.len()
        );
        assert!(big.contains(321_250.0, 501_250.0));
        assert!(c.near_edge(322_480.0, 501_000.0, 50.0));
        assert!(!c.near_edge(321_250.0, 501_250.0, 50.0));
    }

    #[test]
    fn coverage_grows_only_near_its_edge_and_once_is_enough() {
        let small = Coverage::around(321_250.0, 501_250.0, 10_000.0);
        assert_eq!(small.grown(321_250.0, 501_250.0, GROW_WITHIN_M), None);
        // Riding east until the edge is close.
        let e = (0..)
            .map(|i| 321_250.0 + 50.0 * f64::from(i))
            .find(|&e| small.near_edge(e, 501_250.0, GROW_WITHIN_M))
            .unwrap();
        let big = small.grown(e, 501_250.0, GROW_WITHIN_M).unwrap();
        assert!(small.blocks.is_subset(&big.blocks));
        assert_eq!(big.grown(e, 501_250.0, GROW_WITHIN_M), None);
        // A few blocks, not another whole area.
        assert!((1..=6).contains(&(big.blocks.len() - small.blocks.len())));
        let new = big.new_since(&small).unwrap();
        assert!(new.min_e > e && new.width() <= 2.0 * BLOCK_M, "{new:?}");
        assert_eq!(small.new_since(&big), None);
    }

    #[test]
    fn ground_not_joined_to_home_can_be_told_apart() {
        let home = Coverage::around(321_250.0, 501_250.0, 5000.0);
        assert_eq!(home.joined_to(321_250.0, 501_250.0), None);
        let mut both = home.clone();
        both.blocks
            .extend(Coverage::around(361_250.0, 501_250.0, 3000.0).blocks);
        assert_eq!(both.joined_to(321_250.0, 501_250.0), Some(home));
        assert_eq!(both.joined_to(0.0, 0.0), None);
    }

    #[test]
    fn a_strip_of_map_follows_a_route_and_grows_only_for_a_rider_who_leaves_it() {
        // Two points 20 km apart, slantwise.
        let line = [[321_250.0, 501_250.0], [337_250.0, 513_250.0]];
        let strip = Coverage::along(&line, STRIP_M);
        for i in 0..=1000 {
            let t = f64::from(i) / 1000.0;
            let (e, n) = (321_250.0 + 16_000.0 * t, 501_250.0 + 12_000.0 * t);
            assert!(strip.contains(e, n));
            assert_eq!(strip.grown(e, n, GROW_WITHIN_STRIP_M), None, "{t}");
        }
        assert!(!strip.contains(321_250.0, 513_250.0));
        // 12 to 25 blocks, where the circle round it all has over 60.
        assert!(
            (12..=25).contains(&strip.blocks.len()),
            "{}",
            strip.blocks.len()
        );
        assert!(
            strip
                .grown(325_000.0, 509_000.0, GROW_WITHIN_STRIP_M)
                .is_some()
        );
        assert!(Coverage::along(&[], STRIP_M).blocks.is_empty());
        assert_eq!(Coverage::along(&line[..1], STRIP_M).blocks.len(), 1);
    }

    /// The rider's place, speed and distance carry over to the grown map.
    #[tokio::test]
    async fn the_map_grows_under_a_ride_in_progress() {
        use ride_core::engine::{Engine, RideAction, RideConfig, Start};

        let dir = tempfile::tempdir().unwrap();
        let cache = AreaCache::open(dir.path().join("areas")).unwrap();
        let online = Fake {
            offline: AtomicBool::new(false),
        };
        let source = CachedSource::new(online, cache);
        let filter = RoadFilter::default();
        let small = Coverage::around(321_250.0, 501_250.0, 1000.0);
        let got = fetch(&source, small.clone(), false, |_| {}).await.unwrap();
        let (pack, _) = build(got, &filter).unwrap();
        let start = pack.graph.locate([321_100.0, 501_000.0], 0.0, 5.0).unwrap();
        let start = Start {
            segment: start.0,
            dir: start.1,
            at_m: start.2,
        };
        let mut engine = Engine::new(RideConfig::default(), pack, start);
        let ride = |engine: &mut Engine, s: u32| {
            (0..20 * s)
                .map(|_| engine.step(0.05, 200.0, RideAction::Camera))
                .last()
                .unwrap()
        };
        let before = ride(&mut engine, 120);

        let [e, n] = before.position;
        let got = fetch(
            &source,
            small.grown(e, n, GROW_WITHIN_M).unwrap(),
            false,
            |_| {},
        );
        let (grown, coverage) = build(got.await.unwrap(), &filter).unwrap();
        assert!(coverage.contains(323_000.0, 501_000.0));
        let (segment, dir, at_m) = grown.graph.locate([e, n], before.heading, 5.0).unwrap();
        engine.change_area(grown, Start { segment, dir, at_m }, None);
        let after = engine.step(0.05, 200.0, RideAction::Camera);
        assert!((after.position[0] - e).hypot(after.position[1] - n) < 1.0);
        assert!((after.speed - before.speed).abs() < 0.1);
        assert!((after.distance - before.distance).abs() < 1.0);
        // On past where the old map stopped.
        assert!(ride(&mut engine, 900).position[0] > 323_000.0);
    }

    #[tokio::test]
    async fn builds_an_area_then_rebuilds_and_reloads_it_offline() {
        let dir = tempfile::tempdir().unwrap();
        let cache = AreaCache::open(dir.path().join("areas")).unwrap();
        let source = CachedSource::new(
            Fake {
                offline: AtomicBool::new(false),
            },
            cache,
        );
        let coverage = Coverage::around(321_250.0, 501_250.0, 1500.0);
        let filter = RoadFilter::default();
        assert_eq!(coverage.missing(source.cache()), coverage.blocks.len());
        let mut stages = Vec::new();
        let got = fetch(&source, coverage.clone(), false, |p| stages.push(p.stage))
            .await
            .unwrap();
        assert_eq!(coverage.missing(source.cache()), 0);
        assert!(stages.contains(&"roads") && stages.contains(&"elevation"));
        let (pack, cov) = build(got, &filter).unwrap();

        // Clipped to the covered ground (give or take one vertex).
        let length: f64 = (0..pack.graph.segment_count() as u32)
            .map(|i| pack.graph.segment(i).unwrap().length_m())
            .sum();
        assert!((1000.0..4500.0).contains(&length), "{length}");
        // The 5 % slope comes through from the GeoTIFFs.
        let grade = pack.grade_pct_at(0, 500.0).unwrap();
        assert!((grade.abs() - 5.0).abs() < 0.2, "{grade}");

        source.inner().offline.store(true, Ordering::SeqCst);
        let again = fetch(&source, coverage, false, |_| {}).await.unwrap();
        assert_eq!(build(again, &filter).unwrap().0, pack);

        let out = dir.path().join("area");
        save(&out, &pack, &cov).unwrap();
        let (mut loaded, loaded_cov) = load(&out).unwrap();
        assert_eq!(loaded_cov, cov);
        assert_eq!(loaded_cov.outdated(), None);
        // As saved before there were revisions.
        let blocks = serde_json::json!({ "blocks": cov.blocks });
        let old: Coverage = serde_json::from_value(blocks).unwrap();
        assert_eq!(old.outdated(), Some(cov));

        let (lat, lon) = bng_to_wgs84(321_500.0, 501_020.0).unwrap();
        let s = snap(&loaded, lat, lon).unwrap();
        assert_eq!(s.name.as_deref(), Some("East Road"));
        assert_eq!(s.bearings.len(), 2);
        let (_, east) = place_home(&mut loaded, lat, lon, 90.0).unwrap();
        let (_, west) = place_home(&mut loaded, lat, lon, 270.0).unwrap();
        assert_ne!(east, west);
        assert!(loaded.home.is_some());
    }
}
