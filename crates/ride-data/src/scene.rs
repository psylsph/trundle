//! What the first-person scenery is built from: squares of ground with their
//! roads and shapes, and the hills beyond, cut from the saved map.

use std::sync::atomic::{AtomicUsize, Ordering};

use ride_core::area::AreaPack;
use ride_core::surface::Surface;
use serde::Serialize;
use serde_json::Value;

use crate::cache::{AreaCache, CatalogEntry};
use crate::coords::wgs84_to_bng;
use crate::dem::{Ground, UNDERPASS_M, dtm_file, fill_gaps};
use crate::dtm::DtmGrid;
use crate::pavements::{Pavements, Sides};
use crate::source::DataError;
use crate::tiles::Bbox;

/// A square's side, and the spacing of its heights, metres.
pub const SQUARE_M: f64 = 240.0;
const STEP_M: f64 = 4.0;
/// Heights beyond each edge, for verges and houses that cross it, and along a whole side.
const PAD: usize = 6;
const SIDE: usize = (SQUARE_M / STEP_M) as usize + 1 + 2 * PAD;
/// What this near a square is sent with it: hedges and banks reach across.
const MARGIN_M: f64 = 48.0;
/// The hills beyond: spacing, and how far they reach each way.
const FAR_STEP_M: f64 = 40.0;
const FAR_CELLS: usize = 200;
/// Threads surveying at once: each holds a whole raster.
const MAX_SURVEYORS: usize = 6;

type Xy = [f64; 2];

struct Shape {
    kind: String,
    bbox: Bbox,
    ring: Vec<Xy>,
    /// Of a bridge: which part, and the heights of its underside and top.
    part: Option<(String, [f64; 2])>,
}

#[derive(Serialize)]
struct Road<'a> {
    id: u32,
    #[serde(rename = "cls")]
    class: Option<&'a str>,
    rough: bool,
    bridge: bool,
    /// On the left and right, as `pts` run.
    pavement: Sides,
    /// East and north of the square's corner, and height.
    pts: Vec<[f64; 3]>,
}

#[derive(Serialize)]
struct Outline<'a> {
    kind: &'a str,
    ring: Vec<Xy>,
    #[serde(skip_serializing_if = "Option::is_none")]
    part: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    z: Option<[f64; 2]>,
}

#[derive(Serialize)]
struct Square<'a> {
    roads: Vec<Road<'a>>,
    shapes: Vec<Outline<'a>>,
}

/// One map, ready to be cut up.
pub struct Scene {
    area: AreaPack,
    ground: Ground,
    shapes: Vec<Shape>,
    road_boxes: Vec<Bbox>,
    pavements: Pavements,
}

/// Heights every [`FAR_STEP_M`] over a whole map. Surveying new ground takes
/// seconds.
pub struct Hills {
    corner: Xy,
    across: usize,
    up: usize,
    heights: Vec<f32>,
}

fn around(points: &[Xy]) -> Option<Bbox> {
    points
        .iter()
        .map(|&[e, n]| Bbox::new(e, n, e, n))
        .reduce(|a, b| a.union(&b))
}

fn touches(a: &Bbox, b: &Bbox) -> bool {
    a.min_e <= b.max_e && b.min_e <= a.max_e && a.min_n <= b.max_n && b.min_n <= a.max_n
}

fn cm(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

impl Scene {
    /// `overlays` as saved by [`crate::overlays`].
    pub fn new(cache: &AreaCache, area: AreaPack, overlays: &Value) -> Result<Self, DataError> {
        let ground = Ground::open(cache)?;
        let features = overlays["features"].as_array().map_or(&[][..], |f| f);
        let shapes = features.iter().filter_map(|f| {
            let ring: Vec<Xy> = f["geometry"]["coordinates"][0]
                .as_array()?
                .iter()
                .filter_map(|p| wgs84_to_bng(p[1].as_f64()?, p[0].as_f64()?).ok())
                .map(|(e, n)| [e, n])
                .collect();
            let about = &f["properties"];
            let part = about["part"].as_str().and_then(|part| {
                let at = |key: &str| Some(about["road"].as_f64()? + about[key].as_f64()?);
                Some((part.to_string(), [at("base")?, at("height")?]))
            });
            Some(Shape {
                kind: about["kind"].as_str()?.into(),
                part,
                bbox: around(&ring)?,
                ring,
            })
        });
        let roads = 0..area.graph.segment_count() as u32;
        let road_boxes = roads
            .map(|id| {
                let road = area.graph.segment(id);
                let found = road.and_then(|s| around(&s.points));
                // Nowhere, for a road with no points.
                found.unwrap_or(Bbox::new(0.0, 0.0, 0.0, 0.0))
            })
            .collect();
        let shapes: Vec<Shape> = shapes.collect();
        let houses = shapes.iter().filter(|s| s.kind == "building");
        let houses = houses.map(|s| s.bbox.centre().into());
        Ok(Self {
            pavements: Pavements::read(cache, &area, houses)?,
            shapes,
            ground,
            road_boxes,
            area,
        })
    }

    /// Where the map has no heights, those of the nearest road.
    fn height(&mut self, e: f64, n: f64) -> f64 {
        self.ground.at_or_beside(e, n).unwrap_or_else(|| {
            let road = self.area.graph.nearest([e, n]);
            road.and_then(|(id, at, _)| self.area.elev_at(id, at))
                .unwrap_or(0.0)
        })
    }

    /// The square with its corner at `(x, y)` times [`SQUARE_M`]: the length of
    /// some JSON as a little-endian `u32`, that JSON padded with spaces to a
    /// multiple of four, then `f32` heights, rows from south to north.
    pub fn square(&mut self, x: i32, y: i32) -> Result<Vec<u8>, DataError> {
        let (e0, n0) = (f64::from(x) * SQUARE_M, f64::from(y) * SQUARE_M);
        let bbox = Bbox::new(e0, n0, e0 + SQUARE_M, n0 + SQUARE_M).expanded(MARGIN_M);
        let from_corner = |[e, n]: Xy| [cm(e - e0), cm(n - n0)];

        let mut heights = Vec::with_capacity(SIDE * SIDE);
        for j in 0..SIDE {
            for i in 0..SIDE {
                let at = |k: usize| (k as f64 - PAD as f64) * STEP_M;
                heights.push(self.height(e0 + at(i), n0 + at(j)) as f32);
            }
        }

        let roads = self.road_boxes.iter().enumerate();
        let roads = roads
            .filter(|(_, b)| touches(b, &bbox))
            .filter_map(|(id, _)| {
                let id = id as u32;
                let road = self.area.graph.segment(id)?;
                let heights = &self.area.profile(id)?.elev_m;
                let through_hill = road.tags.tunnel && road.length_m() > UNDERPASS_M;
                if through_hill || heights.len() != road.points.len() {
                    return None;
                }
                let place = |(&p, &h): (&Xy, &f64)| {
                    let [x, y] = from_corner(p);
                    [x, y, cm(h)]
                };
                Some(Road {
                    id,
                    class: road.tags.highway.as_deref(),
                    rough: !Surface::of(&road.tags).is_paved(),
                    bridge: road.tags.bridge,
                    pavement: self.pavements.of(&self.area.graph, id),
                    pts: road.points.iter().zip(heights).map(place).collect(),
                })
            })
            .collect();
        let shapes = self
            .shapes
            .iter()
            .filter(|s| touches(&s.bbox, &bbox))
            .map(|s| Outline {
                kind: &s.kind,
                part: s.part.as_ref().map(|p| p.0.as_str()),
                z: s.part.as_ref().map(|p| p.1.map(cm)),
                ring: s.ring.iter().map(|&p| from_corner(p)).collect(),
            })
            .collect();

        let mut json =
            serde_json::to_vec(&Square { roads, shapes }).map_err(|e| DataError::Cache {
                message: e.to_string(),
            })?;
        json.resize(json.len().next_multiple_of(4), b' ');
        let mut out = (json.len() as u32).to_le_bytes().to_vec();
        out.extend(json);
        out.extend(heights.iter().flat_map(|h| h.to_le_bytes()));
        Ok(out)
    }
}

/// Heights at every multiple of [`FAR_STEP_M`] in one raster: the first one's
/// column and row, how many to a row, and the heights, `NAN` where unknown.
type FarBlock = ([i64; 2], usize, Vec<f32>);

/// Those of every raster touching `whole`. Each is worked out once, which
/// takes a good part of a second, and kept beside its raster.
fn far_blocks(cache: &AreaCache, whole: &Bbox) -> Result<Vec<FarBlock>, DataError> {
    let mut wanted = cache.catalogue()?;
    wanted.retain(|entry| touches(&entry.bbox, whole));
    let next = AtomicUsize::new(0);
    let work = || {
        let mut done = Vec::new();
        while let Some(entry) = wanted.get(next.fetch_add(1, Ordering::Relaxed)) {
            done.push(far_block(cache, entry));
        }
        done
    };
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get().min(MAX_SURVEYORS));
    Ok(std::thread::scope(|s| {
        let all: Vec<_> = (0..threads).map(|_| s.spawn(work)).collect();
        all.into_iter()
            .flat_map(|t| t.join().expect("surveying does not panic"))
            .collect()
    }))
}

fn far_block(cache: &AreaCache, entry: &CatalogEntry) -> FarBlock {
    let b = &entry.bbox;
    let first = |v: f64| (v / FAR_STEP_M).ceil() as i64;
    let last = |v: f64| (v / FAR_STEP_M).floor() as i64;
    let from = [first(b.min_e), first(b.min_n)];
    let across = (last(b.max_e) - from[0] + 1).max(0) as usize;
    let up = (last(b.max_n) - from[1] + 1).max(0) as usize;

    let raster = dtm_file(cache, entry);
    let kept = raster.with_extension("far");
    // The raster's own date first: one downloaded again is surveyed again.
    let date = entry.fetched_at.to_le_bytes();
    if let Ok(bytes) = std::fs::read(&kept)
        && let Some(heights) = bytes.strip_prefix(&date[..])
        && heights.len() == across * up * 4
    {
        let heights = heights.as_chunks::<4>().0.iter();
        return (
            from,
            across,
            heights.map(|h| f32::from_le_bytes(*h)).collect(),
        );
    }
    let Ok(mut grid) = DtmGrid::open(&raster) else {
        return (from, across, vec![f32::NAN; across * up]);
    };
    let heights: Vec<f32> = (0..up)
        .flat_map(|j| (0..across).map(move |i| (i, j)))
        .map(|(i, j)| {
            let [e, n] = [from[0] + i as i64, from[1] + j as i64].map(|k| k as f64 * FAR_STEP_M);
            let found = grid.sample_bng(e, n).ok().flatten();
            found.map_or(f32::NAN, |h| h as f32)
        })
        .collect();
    let mut bytes = date.to_vec();
    bytes.extend(heights.iter().flat_map(|h| h.to_le_bytes()));
    // If it cannot be kept, it is worked out again next time. Moved into
    // place whole, so that half a file is never read.
    let half = raster.with_extension("far.part");
    let _ = std::fs::write(&half, bytes).and_then(|()| std::fs::rename(&half, &kept));
    (from, across, heights)
}

impl Hills {
    pub fn survey(cache: &AreaCache, area: &AreaPack) -> Result<Self, DataError> {
        let whole = (0..area.graph.segment_count() as u32)
            .filter_map(|id| around(&area.graph.segment(id)?.points))
            .reduce(|a, b| a.union(&b));
        let whole = whole.unwrap_or(Bbox::new(0.0, 0.0, 0.0, 0.0));
        let corner = [whole.min_e, whole.min_n].map(|v| (v / FAR_STEP_M).floor() * FAR_STEP_M);
        let count = |from: f64, to: f64| ((to - from) / FAR_STEP_M).ceil() as usize + 1;
        let (across, up) = (count(corner[0], whole.max_e), count(corner[1], whole.max_n));
        let mut heights = vec![f64::NAN; across * up];
        for (corner_of, side, block) in far_blocks(cache, &whole)? {
            let col = (corner_of[0] - (corner[0] / FAR_STEP_M) as i64) as isize;
            let row = (corner_of[1] - (corner[1] / FAR_STEP_M) as i64) as isize;
            for (k, &h) in block.iter().enumerate() {
                let i = col + (k % side) as isize;
                let j = row + (k / side) as isize;
                if h.is_finite()
                    && (0..across as isize).contains(&i)
                    && (0..up as isize).contains(&j)
                {
                    heights[j as usize * across + i as usize] = f64::from(h);
                }
            }
        }
        if heights.iter().any(|h| h.is_finite()) {
            fill_gaps(&mut heights, across);
        } else {
            let road = area.profile(0);
            let flat = road.and_then(|p| p.elev_m.first()).map_or(0.0, |&h| h);
            heights.fill(flat);
        }
        let heights = heights.into_iter().map(|h| h as f32).collect();
        Ok(Self {
            corner,
            across,
            up,
            heights,
        })
    }

    /// `f32` heights every [`FAR_STEP_M`] round a place, rows from south to
    /// north, [`FAR_CELLS`] each way from the middle.
    pub fn around(&self, e: f64, n: f64) -> Vec<u8> {
        let place = |v: f64, corner: f64, i: usize, count: usize| {
            let k = (v - corner) / FAR_STEP_M + i as f64 - FAR_CELLS as f64;
            // Beyond the map, the land carries on as it was at the edge.
            (k.round().max(0.0) as usize).min(count - 1)
        };
        let side = 0..=2 * FAR_CELLS;
        side.clone()
            .flat_map(|j| side.clone().map(move |i| (i, j)))
            .flat_map(|(i, j)| {
                let col = place(e, self.corner[0], i, self.across);
                let row = place(n, self.corner[1], j, self.up);
                self.heights[row * self.across + col].to_le_bytes()
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::ElevationRaster;
    use ride_core::area::SegmentProfile;
    use ride_core::graph::{Graph, Segment, SegmentTags};
    use serde_json::json;

    /// A track running east across two squares, climbing 1 in 10; no rasters.
    fn scene(dir: &std::path::Path) -> Scene {
        let mut g = Graph::new();
        let points: Vec<Xy> = (0..=80)
            .map(|i| [480_010.0 + 5.0 * f64::from(i), 240_100.0])
            .collect();
        let (from, to) = (g.add_node(points[0]), g.add_node(points[80]));
        let profile = SegmentProfile {
            elev_m: (0..=80).map(|i| 50.0 + 0.5 * f64::from(i)).collect(),
            grade_pct: vec![10.0; 81],
        };
        g.add_segment(Segment {
            id: 0,
            from,
            to,
            points,
            tags: SegmentTags {
                highway: Some("track".into()),
                ..SegmentTags::default()
            },
        });
        g.finish();
        let area = AreaPack::new(g, vec![profile], None).unwrap();
        let (lat, lon) = crate::coords::bng_to_wgs84(480_300.0, 240_120.0).unwrap();
        let house = json!({ "features": [{
            "properties": { "kind": "building" },
            "geometry": { "type": "Polygon", "coordinates": [
                [[lon, lat], [lon + 1e-4, lat], [lon, lat + 1e-4], [lon, lat]]
            ] },
        }] });
        Scene::new(&AreaCache::open(dir).unwrap(), area, &house).unwrap()
    }

    fn open(bytes: &[u8]) -> (Value, Vec<f32>) {
        let (len, rest) = bytes.split_at(4);
        let (json, heights) = rest.split_at(u32::from_le_bytes(len.try_into().unwrap()) as usize);
        let heights = heights.as_chunks::<4>().0.iter();
        (
            serde_json::from_slice(json).unwrap(),
            heights.map(|b| f32::from_le_bytes(*b)).collect(),
        )
    }

    #[test]
    fn a_square_has_its_ground_roads_and_houses() {
        let tmp = tempfile::tempdir().unwrap();
        let mut scene = scene(tmp.path());
        // 480 000 / 240 and 240 000 / 240.
        let (west, heights) = open(&scene.square(2000, 1000).unwrap());
        assert_eq!(heights.len(), SIDE * SIDE);
        let road = &west["roads"][0];
        assert_eq!(road["pts"][0], json!([10.0, 100.0, 50.0]));
        assert_eq!(
            (&road["cls"], &road["rough"]),
            (&json!("track"), &json!(true))
        );
        assert_eq!(west["shapes"], json!([]));
        // No rasters: the ground is as high as the road.
        let middle = heights[(25 + PAD) * SIDE + 30 + PAD];
        assert!((middle - 61.0).abs() < 0.5, "{middle}");

        let (east, _) = open(&scene.square(2001, 1000).unwrap());
        assert_eq!(east["roads"][0]["id"], 0);
        assert_eq!(east["roads"][0]["pts"][0][0], -230.0);
        assert_eq!(east["shapes"][0]["kind"], "building");
        let corner = east["shapes"][0]["ring"][0][0].as_f64().unwrap();
        assert!((corner - 60.0).abs() < 0.1, "{corner}");
        assert!(east["shapes"][0].get("z").is_none());

        let (away, _) = open(&scene.square(2010, 1000).unwrap());
        assert_eq!(away, json!({ "roads": [], "shapes": [] }));
    }

    #[test]
    fn a_bridge_comes_with_its_heights_above_the_sea() {
        let tmp = tempfile::tempdir().unwrap();
        let area = scene(tmp.path()).area;
        let (lat, lon) = crate::coords::bng_to_wgs84(480_100.0, 240_100.0).unwrap();
        let deck = json!({ "features": [{
            "properties": {
                "kind": "bridge", "part": "deck", "road": 54.5, "base": 5.0, "height": 6.2,
            },
            "geometry": { "type": "Polygon", "coordinates": [
                [[lon, lat], [lon + 1e-4, lat], [lon, lat + 1e-4], [lon, lat]]
            ] },
        }] });
        let cache = AreaCache::open(tmp.path()).unwrap();
        let mut scene = Scene::new(&cache, area, &deck).unwrap();
        let (here, _) = open(&scene.square(2000, 1000).unwrap());
        let shape = &here["shapes"][0];
        assert_eq!(
            (&shape["part"], &shape["z"]),
            (&json!("deck"), &json!([59.5, 60.7]))
        );
    }

    #[test]
    fn hills_reach_beyond_the_map() {
        let tmp = tempfile::tempdir().unwrap();
        let area = scene(tmp.path()).area;
        let hills = Hills::survey(&AreaCache::open(tmp.path()).unwrap(), &area).unwrap();
        let far = hills.around(480_200.0, 240_100.0);
        assert_eq!(far.len(), (2 * FAR_CELLS + 1).pow(2) * 4);
    }

    #[test]
    fn surveyed_ground_is_kept_until_its_raster_changes() {
        let tmp = tempfile::tempdir().unwrap();
        let cache = AreaCache::open(tmp.path()).unwrap();
        let bbox = Bbox::new(480_000.0, 240_000.0, 482_500.0, 242_500.0);
        let store = |tiff: Vec<u8>| {
            cache
                .put_dtm(&ElevationRaster { bbox, tiff }, "test")
                .unwrap()
        };
        store(b"not a raster".to_vec());
        let entry = &cache.catalogue().unwrap()[0];
        let (from, across, heights) = far_block(&cache, entry);
        assert_eq!((from, across), ([12_000, 6_000], 63));
        assert!(heights.iter().all(|h| h.is_nan()));

        // What is kept is what is used, for this date and no other.
        let kept = dtm_file(&cache, entry).with_extension("far");
        assert!(!kept.exists(), "nothing learnt, nothing kept");
        let mut bytes = entry.fetched_at.to_le_bytes().to_vec();
        bytes.extend((0..63 * 63).flat_map(|_| 7f32.to_le_bytes()));
        std::fs::write(&kept, bytes).unwrap();
        assert!(far_block(&cache, entry).2.iter().all(|&h| h == 7.0));
        let newer = CatalogEntry {
            fetched_at: entry.fetched_at + 1,
            ..entry.clone()
        };
        assert!(far_block(&cache, &newer).2[0].is_nan());

        // Beyond the raster, the hills carry on as they were at its edge.
        let area = scene(tmp.path()).area;
        let hills = Hills::survey(&cache, &area).unwrap();
        assert!(hills.heights.iter().all(|&h| h == 7.0));
    }
}
