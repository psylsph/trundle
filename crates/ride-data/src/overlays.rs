//! Buildings, woods, water and fields for the 3D map (PLAN §8 Stage B), kept
//! per 5 km tile beside the roads. A download that stops part way keeps what
//! it has, and the next one carries on from there.

use std::collections::{BTreeSet, HashSet};

use serde_json::{Value, json};

use crate::cache::AreaCache;
use crate::coords::wgs84_to_bng;
use crate::overpass::OverpassSource;
use crate::source::DataError;
use crate::tiles::TileId;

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

#[cfg(test)]
mod tests {
    use super::*;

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
