//! Buildings, woods, water and fields for the 3D map (PLAN §8 Stage B), kept
//! per 5 km tile beside the roads. A download that stops part way keeps what
//! it has, and the next one carries on from there.

use std::collections::{BTreeSet, HashSet};

use serde_json::{Value, json};

use crate::cache::AreaCache;
use crate::overpass::OverpassSource;
use crate::source::DataError;
use crate::tiles::TileId;

/// Fetch the tiles not saved yet, stopping at the first failure.
pub async fn download(
    cache: &AreaCache,
    tiles: &BTreeSet<TileId>,
    source: &OverpassSource,
) -> Result<(), DataError> {
    for &tile in tiles {
        if cache.cached_overlays(tile)?.is_none() {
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
