//! Buildings, woods, water and fields for the 3D map (PLAN §8 Stage B), kept
//! per 5 km tile beside the roads. A download that stops part way keeps what
//! it has, and the next one carries on from there.

use std::collections::{BTreeSet, HashMap, HashSet};

use ride_core::area::AreaPack;
use serde_json::{Value, json};

use crate::cache::AreaCache;
use crate::coords::wgs84_to_bng;
use crate::overpass::{Landmark, OverpassSource};
use crate::source::DataError;
use crate::tiles::{Bbox, TileId};

type Line = Vec<[f64; 2]>;

/// Fetch the railway bridges for tiles without them (for all, with `refresh`).
/// Few and small, so one request covers them all.
pub async fn download_rail_bridges(
    cache: &AreaCache,
    tiles: &BTreeSet<TileId>,
    source: &OverpassSource,
    refresh: bool,
) -> Result<(), DataError> {
    let mut wanted = Vec::new();
    for &tile in tiles {
        if refresh || cache.cached_rail_bridges(tile)?.is_none() {
            wanted.push(tile);
        }
    }
    let Some(whole) = wanted.iter().map(TileId::bbox).reduce(|a, b| a.union(&b)) else {
        return Ok(());
    };
    let found = source.rail_bridges(whole.to_wgs84_latlon()?).await?;
    let lines: Vec<Line> = found
        .into_iter()
        .filter_map(|line| {
            line.into_iter()
                .map(|[lon, lat]| wgs84_to_bng(lat, lon).ok().map(|(e, n)| [e, n]))
                .collect()
        })
        .collect();
    for tile in wanted {
        cache.put_rail_bridges(tile, &touching(&lines, tile))?;
    }
    Ok(())
}

/// Fetch the landmarks of tiles without them. Small, so one request covers all.
pub async fn download_landmarks(
    cache: &AreaCache,
    tiles: &BTreeSet<TileId>,
    source: &OverpassSource,
) -> Result<(), DataError> {
    let mut wanted = Vec::new();
    for &tile in tiles {
        if cache.cached_landmarks(tile)?.is_none() {
            wanted.push(tile);
        }
    }
    let Some(whole) = wanted.iter().map(TileId::bbox).reduce(|a, b| a.union(&b)) else {
        return Ok(());
    };
    let found = source.landmarks(whole.to_wgs84_latlon()?).await?;
    let mut by_tile: HashMap<TileId, Vec<Landmark>> = HashMap::new();
    for l in found {
        if let Ok((e, n)) = wgs84_to_bng(l.at[1], l.at[0]) {
            by_tile.entry(TileId::from_bng(e, n)).or_default().push(l);
        }
    }
    for tile in wanted {
        cache.put_landmarks(tile, by_tile.get(&tile).map_or(&[], |l| l))?;
    }
    Ok(())
}

/// The landmarks saved for `tiles`.
pub fn saved_landmarks(
    cache: &AreaCache,
    tiles: &BTreeSet<TileId>,
) -> Result<Vec<Landmark>, DataError> {
    let mut all = Vec::new();
    for &tile in tiles {
        all.extend(cache.cached_landmarks(tile)?.into_iter().flatten());
    }
    Ok(all)
}

fn touching(lines: &[Line], tile: TileId) -> Vec<Line> {
    let bbox = tile.bbox();
    let inside = |line: &&Line| line.iter().any(|p| bbox.contains(p[0], p[1]));
    lines.iter().filter(inside).cloned().collect()
}

/// Every railway bridge saved for `tiles`, and how many tiles have yet to ask.
pub fn saved_rail_bridges(
    cache: &AreaCache,
    tiles: &BTreeSet<TileId>,
) -> Result<(Vec<Line>, usize), DataError> {
    let mut lines: Vec<Line> = Vec::new();
    let mut missing = 0;
    for &tile in tiles {
        match cache.cached_rail_bridges(tile)? {
            // One across two tiles is saved with both.
            Some(found) => {
                for line in found {
                    if !lines.contains(&line) {
                        lines.push(line);
                    }
                }
            }
            None => missing += 1,
        }
    }
    Ok((lines, missing))
}

/// Fetch the tiles not saved yet (all, with `refresh`), stopping at the first failure.
pub async fn download(
    cache: &AreaCache,
    tiles: &BTreeSet<TileId>,
    source: &OverpassSource,
    refresh: bool,
) -> Result<(), DataError> {
    for &tile in tiles {
        if refresh || cache.cached_overlays(tile)?.is_none() {
            let found = source.overlays(tile.bbox().to_wgs84_latlon()?).await?;
            cache.put_overlays(tile, &found)?;
        }
    }
    Ok(())
}

/// Everything saved for `tiles` as one collection, and how many are missing.
pub fn saved(cache: &AreaCache, tiles: &BTreeSet<TileId>) -> Result<(Value, usize), DataError> {
    let mut features = Vec::new();
    let mut seen = HashSet::new();
    let mut missing = 0;
    for &tile in tiles {
        let Some(mut found) = cache.cached_overlays(tile)? else {
            missing += 1;
            continue;
        };
        if let Some(Value::Array(list)) = found.get_mut("features").map(Value::take) {
            // Something crossing tiles comes back whole from each of them.
            features.extend(
                list.into_iter()
                    .filter(|f| seen.insert(f["geometry"].to_string())),
            );
        }
    }
    let all = json!({ "type": "FeatureCollection", "features": features });
    Ok((all, missing))
}

/// Leave out buildings that a road runs right through, in one side and out of
/// another: an archway, a covered yard or an outline drawn too big. They are
/// drawn solid, so the ride would go through a wall. One a road only ends in
/// stays.
pub fn clear_of_roads(features: &mut Vec<Value>, area: &AreaPack) {
    const CELL_M: f64 = 100.0;
    let cell = |v: f64| (v / CELL_M).floor() as i64;
    let mut rings: Vec<(usize, Line)> = Vec::new();
    let mut cells: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (i, f) in features.iter().enumerate() {
        if f["properties"]["kind"] != "building" {
            continue;
        }
        let Some(ring) = f["geometry"]["coordinates"][0].as_array() else {
            continue;
        };
        let ring: Line = ring
            .iter()
            .filter_map(|c| {
                let (e, n) = wgs84_to_bng(c[1].as_f64()?, c[0].as_f64()?).ok()?;
                Some([e, n])
            })
            .collect();
        let Some(whole) = ring
            .iter()
            .map(|p| Bbox::new(p[0], p[1], p[0], p[1]))
            .reduce(|a, b| a.union(&b))
        else {
            continue;
        };
        for x in cell(whole.min_e)..=cell(whole.max_e) {
            for y in cell(whole.min_n)..=cell(whole.max_n) {
                cells.entry((x, y)).or_default().push(rings.len());
            }
        }
        rings.push((i, ring));
    }

    let mut hit = HashSet::new();
    for id in 0..area.graph.segment_count() as u32 {
        let Some(road) = area.graph.segment(id).filter(|s| !s.tags.tunnel) else {
            continue;
        };
        // How often the road crosses each outline.
        let mut walls: HashMap<usize, usize> = HashMap::new();
        for step in road.points.windows(2) {
            let (a, b) = (step[0], step[1]);
            let mut near = HashSet::new();
            for x in cell(a[0].min(b[0]))..=cell(a[0].max(b[0])) {
                for y in cell(a[1].min(b[1]))..=cell(a[1].max(b[1])) {
                    near.extend(cells.get(&(x, y)).into_iter().flatten().copied());
                }
            }
            for r in near {
                let ring = &rings[r].1;
                let crossed = ring.windows(2).filter(|w| cross(a, b, w[0], w[1])).count();
                if crossed > 0 {
                    *walls.entry(r).or_default() += crossed;
                }
            }
        }
        hit.extend(
            walls
                .iter()
                .filter(|(_, n)| **n >= 2)
                .map(|(r, _)| rings[*r].0),
        );
    }
    let mut i = 0;
    features.retain(|_| {
        i += 1;
        !hit.contains(&(i - 1))
    });
}

/// Whether the lines `a`–`b` and `c`–`d` cross.
fn cross(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]) -> bool {
    let left = |p: [f64; 2], q: [f64; 2], r: [f64; 2]| {
        (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0]) > 0.0
    };
    left(a, b, c) != left(a, b, d) && left(c, d, a) != left(c, d, b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::coords::bng_to_wgs84;
    use ride_core::graph::{Graph, Segment, SegmentTags};

    #[test]
    fn a_building_a_road_goes_through_is_left_out() {
        let mut graph = Graph::new();
        let points = vec![
            [400_000.0, 200_000.0],
            [400_040.0, 200_000.0],
            [400_100.0, 200_000.0],
        ];
        let (from, to) = (graph.add_node(points[0]), graph.add_node(points[2]));
        graph.add_segment(Segment {
            id: 0,
            from,
            to,
            points,
            tags: SegmentTags::default(),
        });
        graph.finish();
        let area = AreaPack {
            graph,
            profiles: Vec::new(),
            home: None,
        };
        let shape = |kind: &str, e: f64, n: f64| {
            let ring: Vec<_> = [
                [0.0, 0.0],
                [10.0, 0.0],
                [10.0, 10.0],
                [0.0, 10.0],
                [0.0, 0.0],
            ]
            .iter()
            .map(|[x, y]| {
                let (lat, lon) = bng_to_wgs84(e + x, n + y).unwrap();
                [lon, lat]
            })
            .collect();
            json!({ "properties": { "kind": kind, "at": [e, n] },
                    "geometry": { "type": "Polygon", "coordinates": [ring] } })
        };
        let mut all = vec![
            // Across it, over the bend in the line.
            shape("building", 400_035.0, 199_995.0),
            // Beside it, at its end, and not a building.
            shape("building", 400_035.0, 200_002.0),
            shape("building", 400_095.0, 199_995.0),
            shape("wood", 400_035.0, 199_995.0),
        ];
        let left = all[1..].to_vec();
        clear_of_roads(&mut all, &area);
        assert_eq!(all, left);
    }

    #[test]
    fn a_rail_bridge_across_two_tiles_comes_back_once() {
        let tmp = tempfile::tempdir().unwrap();
        let cache = AreaCache::open(tmp.path()).unwrap();
        let (a, b) = (
            TileId::from_bng(462_000.0, 132_000.0),
            TileId::from_bng(467_000.0, 132_000.0),
        );
        let tiles = BTreeSet::from([a, b]);
        assert_eq!(saved_rail_bridges(&cache, &tiles).unwrap(), (vec![], 2));

        let across = vec![[464_990.0, 132_000.0], [465_010.0, 132_000.0]];
        let within = vec![[467_000.0, 132_000.0], [467_010.0, 132_000.0]];
        let all = [across.clone(), within.clone()];
        for tile in [a, b] {
            cache.put_rail_bridges(tile, &touching(&all, tile)).unwrap();
        }
        assert_eq!(cache.cached_rail_bridges(a).unwrap().unwrap().len(), 1);
        assert_eq!(
            saved_rail_bridges(&cache, &tiles).unwrap(),
            (vec![across, within], 0)
        );
    }

    fn shape(x: f64) -> Value {
        json!({
            "type": "Feature",
            "properties": { "kind": "wood" },
            "geometry": { "type": "Polygon", "coordinates": [[[x, 1.0], [x, 2.0], [x, 1.0]]] },
        })
    }

    #[test]
    fn joins_tiles_without_repeats_and_counts_the_missing() {
        let dir = tempfile::tempdir().unwrap();
        let cache = AreaCache::open(dir.path()).unwrap();
        let tile = |e| TileId::from_bng(e, 501_000.0);
        let (a, b, c) = (tile(321_000.0), tile(326_000.0), tile(331_000.0));
        let tiles = [a, b, c].into();
        assert_eq!(saved(&cache, &tiles).unwrap().1, 3);

        let of = |list: Vec<Value>| json!({ "type": "FeatureCollection", "features": list });
        cache
            .put_overlays(a, &of(vec![shape(1.0), shape(2.0)]))
            .unwrap();
        cache
            .put_overlays(b, &of(vec![shape(2.0), shape(3.0)]))
            .unwrap();
        let (all, missing) = saved(&cache, &tiles).unwrap();
        assert_eq!(all["features"].as_array().unwrap().len(), 3);
        assert_eq!(missing, 1);
    }
}
