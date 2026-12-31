//! What is kept in the download cache, as areas a rider can recognise.

use std::collections::BTreeSet;

use serde::Serialize;

use crate::cache::AreaCache;
use crate::loader::Coverage;
use crate::openmap;
use crate::source::DataError;
use crate::tiles::{TILE_M, TileId};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// What setup downloaded round home.
    Home,
    /// Anywhere else with heights: ridden to, or round an earlier home.
    Away,
    /// Roads fetched ahead of a rider who never got there. Not rideable.
    RoadsOnly,
}

/// Neighbouring tiles of one kind.
#[derive(Clone, Debug, PartialEq)]
pub struct SavedArea {
    pub kind: Kind,
    pub tiles: BTreeSet<TileId>,
    /// The blocks with heights.
    pub ground: Coverage,
    pub bytes: u64,
    /// When the newest heights came, unix seconds.
    pub fetched_at: Option<i64>,
}

impl SavedArea {
    /// Names it for as long as nothing is downloaded or deleted.
    pub fn id(&self) -> String {
        self.tiles
            .first()
            .map(TileId::to_string)
            .unwrap_or_default()
    }

    /// The middle of its tiles, BNG metres.
    pub fn centre(&self) -> [f64; 2] {
        let n = self.tiles.len().max(1) as f64;
        let sum = |f: fn(&TileId) -> i32| self.tiles.iter().map(|t| f64::from(f(t))).sum::<f64>();
        [
            (sum(|t| t.tx) / n + 0.5) * TILE_M,
            (sum(|t| t.ty) / n + 0.5) * TILE_M,
        ]
    }
}

/// Everything kept: home first, then the rest by size. `home` is the ground
/// setup asked for.
pub fn saved(cache: &AreaCache, home: Option<&Coverage>) -> Result<Vec<SavedArea>, DataError> {
    let blocks = cache.catalogue()?;
    let high: BTreeSet<TileId> = blocks.iter().map(|b| b.tile).collect();
    let near = home.map(Coverage::road_tiles).unwrap_or_default();
    let sizes = cache.tile_sizes()?;
    let kind = |t: &TileId| {
        if !high.contains(t) {
            Kind::RoadsOnly
        } else if near.contains(t) {
            Kind::Home
        } else {
            Kind::Away
        }
    };

    let mut left: BTreeSet<TileId> = sizes.keys().copied().collect();
    let mut out = Vec::new();
    while let Some(first) = left.first().copied() {
        let kind_here = kind(&first);
        let tiles = if kind_here == Kind::Away {
            touching(first, &left, |t| kind(t) == Kind::Away)
        } else {
            left.iter()
                .copied()
                .filter(|t| kind(t) == kind_here)
                .collect()
        };
        left.retain(|t| !tiles.contains(t));
        let mine = || blocks.iter().filter(|b| tiles.contains(&b.tile));
        out.push(SavedArea {
            kind: kind_here,
            ground: Coverage::of_boxes(mine().map(|b| b.bbox)),
            bytes: tiles.iter().filter_map(|t| sizes.get(t)).sum(),
            fetched_at: mine().map(|b| b.fetched_at).max(),
            tiles,
        });
    }
    out.sort_by_key(|a| (a.kind != Kind::Home, std::cmp::Reverse(a.bytes)));
    Ok(out)
}

/// `first` and the tiles of `among` joined to it, corners included.
fn touching(
    first: TileId,
    among: &BTreeSet<TileId>,
    wanted: impl Fn(&TileId) -> bool,
) -> BTreeSet<TileId> {
    let mut found = BTreeSet::from([first]);
    let mut open = vec![first];
    while let Some(t) = open.pop() {
        for (dx, dy) in (-1..=1).flat_map(|x| (-1..=1).map(move |y| (x, y))) {
            let next = TileId::new(t.tx + dx, t.ty + dy);
            if among.contains(&next) && wanted(&next) && found.insert(next) {
                open.push(next);
            }
        }
    }
    found
}

/// Delete the tiles without heights that are not `in_use`: left from downloads
/// that were stopped, and soon cut again from the map of England.
pub fn tidy(cache: &AreaCache, in_use: &BTreeSet<TileId>) -> Result<(), DataError> {
    let high: BTreeSet<TileId> = cache.catalogue()?.iter().map(|b| b.tile).collect();
    let spare: BTreeSet<TileId> = cache
        .tile_sizes()?
        .into_keys()
        .filter(|t| !high.contains(t) && !in_use.contains(t))
        .collect();
    if spare.is_empty() {
        return Ok(());
    }
    remove(cache, &spare)
}

/// Delete tiles, and the building files that no tile needs any more.
pub fn remove(cache: &AreaCache, tiles: &BTreeSet<TileId>) -> Result<(), DataError> {
    for &tile in tiles {
        cache.remove_tile(tile)?;
    }
    openmap::drop_unused(cache, &cache.tile_sizes()?.into_keys().collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::ElevationRaster;
    use crate::tiles::Bbox;

    fn cache_with(high: &[(i32, i32)], roads: &[(i32, i32)]) -> (tempfile::TempDir, AreaCache) {
        let dir = tempfile::tempdir().unwrap();
        let cache = AreaCache::open(dir.path()).unwrap();
        for &(x, y) in high {
            let (e, n) = (f64::from(x) * TILE_M, f64::from(y) * TILE_M);
            let raster = ElevationRaster {
                bbox: Bbox::new(e, n, e + 2500.0, n + 2500.0),
                tiff: vec![0; 100],
            };
            cache.put_dtm(&raster, "test").unwrap();
        }
        for &(x, y) in high.iter().chain(roads) {
            cache.put_roads(TileId::new(x, y), &[]).unwrap();
        }
        (dir, cache)
    }

    #[test]
    fn groups_what_is_kept_and_deletes_one_group() {
        // Home at tile 90,30; a ride away at 95..96,30..31; loose roads.
        let (dir, cache) = cache_with(&[(90, 30), (95, 30), (96, 31)], &[(91, 30), (97, 30)]);
        std::fs::write(dir.path().join("os_buildings_SU.bin"), [0; 10]).unwrap();
        std::fs::write(dir.path().join("os_buildings_TL.bin"), [0; 10]).unwrap();
        let home = Coverage::around(451_000.0, 151_000.0, 500.0);
        let areas = saved(&cache, Some(&home)).unwrap();
        let kinds: Vec<_> = areas.iter().map(|a| (a.kind, a.tiles.len())).collect();
        assert_eq!(
            kinds,
            [(Kind::Home, 1), (Kind::Away, 2), (Kind::RoadsOnly, 2)]
        );
        assert_eq!(areas[1].ground.blocks.len(), 2);
        assert!(areas[1].bytes >= 200 && areas[1].fetched_at.is_some());
        assert_eq!(areas[1].centre(), [480_000.0, 155_000.0]);

        // Of the loose roads, those of a map in use stay; heights always do.
        tidy(&cache, &[TileId::new(91, 30)].into()).unwrap();
        let left = saved(&cache, Some(&home)).unwrap();
        assert_eq!(left[1], areas[1]);
        assert_eq!(left[2].tiles, [TileId::new(91, 30)].into());

        remove(&cache, &areas[1].tiles).unwrap();
        let left = saved(&cache, Some(&home)).unwrap();
        assert_eq!(left.len(), 2);
        assert_eq!(cache.catalogue().unwrap().len(), 1);
        // The buildings file of the square home is in stays.
        assert!(dir.path().join("os_buildings_SU.bin").exists());
        assert!(!dir.path().join("os_buildings_TL.bin").exists());
    }
}
