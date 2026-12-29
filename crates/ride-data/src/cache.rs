//! Persistent tile cache and the [`Source`] wrapper around it.
//!
//! Layout (implementation-plan §5.2): permanent cache under
//! `cache/areas/<tile-id>/`, plus a SQLite DTM catalogue.
//!
//! ```text
//! cache/areas/
//!   catalog.sqlite        DTM catalogue: tile id, bbox, source, date
//!   t64_100/
//!     roads.json          cached Overpass ways (unfiltered)
//!     dtm_<e>_<n>_<w>.tif raw EA LIDAR GeoTIFF of one box within the tile
//! ```
//!
//! [`CachedSource`] wraps any [`Source`]: it checks the cache first, fetches on
//! a miss, and writes through. `refresh_*` force a re-fetch (the manual refresh
//! button); `prefetch_roads_near` is the background "next tile within 2 km of
//! the edge" loader (build plan §7).
//!
//! The SQLite connection is wrapped in a mutex so `CachedSource` stays `Sync`
//! (the [`Source`] trait requires it). Locks are never held across an await.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use async_trait::async_trait;
use rusqlite::{Connection, params};

use crate::source::{DataError, ElevationRaster, RoadWay, Source};
use crate::tiles::{Bbox, PREFETCH_MARGIN_M, TileId, near_edge, tiles_to_prefetch};

/// One row of the DTM catalogue.
#[derive(Debug, Clone, PartialEq)]
pub struct CatalogEntry {
    pub tile: TileId,
    pub bbox: Bbox,
    /// Which service produced the tile (e.g. `ea-lidar`).
    pub source: String,
    /// Fetch time, unix seconds.
    pub fetched_at: i64,
}

fn cache_err(e: std::io::Error) -> DataError {
    DataError::Cache {
        message: e.to_string(),
    }
}

fn catalogue_err(e: rusqlite::Error) -> DataError {
    DataError::Catalogue {
        message: e.to_string(),
    }
}

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS dtm_blocks (
    file TEXT PRIMARY KEY,
    tile_id TEXT NOT NULL,
    min_e REAL NOT NULL,
    min_n REAL NOT NULL,
    max_e REAL NOT NULL,
    max_n REAL NOT NULL,
    source TEXT NOT NULL,
    fetched_at INTEGER NOT NULL
);";

/// On-disk area cache: `cache/areas/<tile-id>/` for per-tile data plus a
/// SQLite DTM catalogue at `cache/areas/catalog.sqlite`.
pub struct AreaCache {
    root: PathBuf,
    db: Mutex<Connection>,
}

impl AreaCache {
    /// Opens (creating if needed) the cache rooted at `root`.
    pub fn open(root: impl AsRef<Path>) -> Result<Self, DataError> {
        let root = root.as_ref().to_path_buf();
        std::fs::create_dir_all(&root).map_err(cache_err)?;
        let db =
            Connection::open(root.join("catalog.sqlite")).map_err(|e| DataError::Catalogue {
                message: e.to_string(),
            })?;
        db.execute_batch(SCHEMA).map_err(catalogue_err)?;
        Ok(Self {
            root,
            db: Mutex::new(db),
        })
    }

    /// The cache root, e.g. `cache/areas/`.
    pub fn root(&self) -> &Path {
        &self.root
    }

    fn tile_dir(&self, tile: TileId) -> PathBuf {
        self.root.join(tile.to_string())
    }

    fn db(&self) -> Result<std::sync::MutexGuard<'_, Connection>, DataError> {
        self.db.lock().map_err(|_| DataError::Catalogue {
            message: "catalogue lock poisoned".into(),
        })
    }

    // ---- roads ----------------------------------------------------------------

    /// Cached roads for a tile, or `None` if not cached.
    pub fn cached_roads(&self, tile: TileId) -> Result<Option<Vec<RoadWay>>, DataError> {
        let path = self.tile_dir(tile).join("roads.json");
        if !path.exists() {
            return Ok(None);
        }
        let text = std::fs::read_to_string(&path).map_err(cache_err)?;
        serde_json::from_str(&text)
            .map_err(|e| DataError::Cache {
                message: format!("corrupt roads cache for {tile}: {e}"),
            })
            .map(Some)
    }

    /// Writes roads for a tile, replacing any previous cache.
    pub fn put_roads(&self, tile: TileId, ways: &[RoadWay]) -> Result<(), DataError> {
        let dir = self.tile_dir(tile);
        std::fs::create_dir_all(&dir).map_err(cache_err)?;
        let text = serde_json::to_string(ways).map_err(|e| DataError::Cache {
            message: format!("cannot serialise roads for {tile}: {e}"),
        })?;
        std::fs::write(dir.join("roads.json"), text).map_err(cache_err)?;
        Ok(())
    }

    // ---- 3D map overlays ------------------------------------------------------

    /// Saved buildings, woods and so on for a tile. A damaged file counts as
    /// not saved, so it is fetched again.
    pub fn cached_overlays(&self, tile: TileId) -> Result<Option<serde_json::Value>, DataError> {
        match std::fs::read(self.tile_dir(tile).join("overlays.json")) {
            Ok(bytes) => Ok(serde_json::from_slice(&bytes).ok()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(cache_err(e)),
        }
    }

    pub fn put_overlays(
        &self,
        tile: TileId,
        overlays: &serde_json::Value,
    ) -> Result<(), DataError> {
        let dir = self.tile_dir(tile);
        std::fs::create_dir_all(&dir).map_err(cache_err)?;
        std::fs::write(dir.join("overlays.json"), overlays.to_string()).map_err(cache_err)
    }

    /// Saved railway bridges for a tile, as lines of BNG points.
    pub fn cached_rail_bridges(
        &self,
        tile: TileId,
    ) -> Result<Option<Vec<Vec<[f64; 2]>>>, DataError> {
        match std::fs::read(self.tile_dir(tile).join("rail_bridges.json")) {
            Ok(bytes) => Ok(serde_json::from_slice(&bytes).ok()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(cache_err(e)),
        }
    }

    pub fn put_rail_bridges(&self, tile: TileId, lines: &[Vec<[f64; 2]>]) -> Result<(), DataError> {
        let dir = self.tile_dir(tile);
        std::fs::create_dir_all(&dir).map_err(cache_err)?;
        let text = serde_json::json!(lines).to_string();
        std::fs::write(dir.join("rail_bridges.json"), text).map_err(cache_err)
    }

    // ---- DTM ------------------------------------------------------------------

    /// The tile a box is filed under, and its file name. Rasters are cached
    /// per box because the EA server caps one request at 50 MB, less than a
    /// whole 5 km tile.
    fn dtm_key(&self, bbox: &Bbox) -> (TileId, String) {
        let (ce, cn) = bbox.centre();
        let name = format!(
            "dtm_{:.0}_{:.0}_{:.0}.tif",
            bbox.min_e,
            bbox.min_n,
            bbox.width()
        );
        (TileId::from_bng(ce, cn), name)
    }

    /// Where the raster for `bbox` is, if cached.
    pub fn dtm_path(&self, bbox: &Bbox) -> Option<PathBuf> {
        let (tile, name) = self.dtm_key(bbox);
        let path = self.tile_dir(tile).join(name);
        path.exists().then_some(path)
    }

    /// Cached DTM raster for a box, or `None` if not cached.
    pub fn cached_dtm(&self, bbox: &Bbox) -> Result<Option<ElevationRaster>, DataError> {
        let Some(path) = self.dtm_path(bbox) else {
            return Ok(None);
        };
        let tiff = std::fs::read(&path).map_err(cache_err)?;
        Ok(Some(ElevationRaster { bbox: *bbox, tiff }))
    }

    /// Writes a DTM raster and upserts its catalogue row. The file appears
    /// atomically, so an interrupted download is never mistaken for a tile.
    pub fn put_dtm(&self, raster: &ElevationRaster, source: &str) -> Result<(), DataError> {
        let (tile, name) = self.dtm_key(&raster.bbox);
        let dir = self.tile_dir(tile);
        std::fs::create_dir_all(&dir).map_err(cache_err)?;
        let part = dir.join(format!("{name}.part"));
        std::fs::write(&part, &raster.tiff).map_err(cache_err)?;
        std::fs::rename(&part, dir.join(&name)).map_err(cache_err)?;
        let db = self.db()?;
        db.execute(
            "INSERT OR REPLACE INTO dtm_blocks
                (file, tile_id, min_e, min_n, max_e, max_n, source, fetched_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                format!("{tile}/{name}"),
                tile.to_string(),
                raster.bbox.min_e,
                raster.bbox.min_n,
                raster.bbox.max_e,
                raster.bbox.max_n,
                source,
                unix_now(),
            ],
        )
        .map_err(catalogue_err)?;
        Ok(())
    }

    /// The whole DTM catalogue, ordered by tile id.
    pub fn catalogue(&self) -> Result<Vec<CatalogEntry>, DataError> {
        let db = self.db()?;
        let mut stmt = db
            .prepare(
                "SELECT tile_id, min_e, min_n, max_e, max_n, source, fetched_at
                 FROM dtm_blocks ORDER BY file",
            )
            .map_err(catalogue_err)?;
        let rows = stmt
            .query_map([], |row| {
                let tile_id: String = row.get(0)?;
                Ok(CatalogEntry {
                    tile: TileId::parse(&tile_id).unwrap_or(TileId::new(0, 0)),
                    bbox: Bbox::new(
                        row.get::<_, f64>(1)?,
                        row.get::<_, f64>(2)?,
                        row.get::<_, f64>(3)?,
                        row.get::<_, f64>(4)?,
                    ),
                    source: row.get(5)?,
                    fetched_at: row.get(6)?,
                })
            })
            .map_err(catalogue_err)?;
        let mut out = Vec::new();
        for entry in rows {
            out.push(entry.map_err(catalogue_err)?);
        }
        Ok(out)
    }

    /// The "delete" button: removes a tile's cached roads + DTM and its
    /// catalogue row. Missing files/rows are fine.
    pub fn remove_tile(&self, tile: TileId) -> Result<(), DataError> {
        let dir = self.tile_dir(tile);
        if dir.exists() {
            std::fs::remove_dir_all(&dir).map_err(cache_err)?;
        }
        let db = self.db()?;
        db.execute(
            "DELETE FROM dtm_blocks WHERE tile_id = ?1",
            params![tile.to_string()],
        )
        .map_err(catalogue_err)?;
        Ok(())
    }
}

/// A [`Source`] that checks [`AreaCache`] first and writes through on a miss.
///
/// Tiles are the cache unit: a bbox is keyed by the tile containing its centre
/// (the area loader always passes tile-aligned boxes, from
/// [`crate::tiles::tiles_in_radius`]). `refresh_*` bypass the cache — that's the
/// manual refresh button; `prefetch_roads_near` is the background edge loader.
pub struct CachedSource<S: Source> {
    inner: S,
    cache: AreaCache,
}

impl<S: Source> CachedSource<S> {
    pub fn new(inner: S, cache: AreaCache) -> Self {
        Self { inner, cache }
    }

    pub fn cache(&self) -> &AreaCache {
        &self.cache
    }

    pub fn inner(&self) -> &S {
        &self.inner
    }

    /// Force a re-fetch of a tile's roads, ignoring and replacing the cache.
    pub async fn refresh_roads(&self, tile: TileId) -> Result<Vec<RoadWay>, DataError> {
        let bbox = tile.bbox();
        let ways = self.inner.roads(&bbox).await?;
        self.cache.put_roads(tile, &ways)?;
        Ok(ways)
    }

    /// Force a re-fetch of a tile's DTM, ignoring and replacing the cache.
    pub async fn refresh_dtm(&self, tile: TileId) -> Result<ElevationRaster, DataError> {
        let bbox = tile.bbox();
        let raster = self.inner.elevation(&bbox).await?;
        self.cache.put_dtm(&raster, self.inner.name())?;
        Ok(raster)
    }

    /// Background prefetch (build plan §7): when the rider at `(e, n)` is
    /// within [`PREFETCH_MARGIN_M`] of the `area_bbox` edge, fetch the roads
    /// for the uncached neighbouring tiles, nearest first. Returns the tiles
    /// actually fetched. A tile the source has no roads for is skipped, not an
    /// error.
    pub async fn prefetch_roads_near(
        &self,
        e: f64,
        n: f64,
        area_bbox: &Bbox,
        cached: &HashSet<TileId>,
    ) -> Result<Vec<TileId>, DataError> {
        if !near_edge(e, n, area_bbox, PREFETCH_MARGIN_M) {
            return Ok(Vec::new());
        }
        let mut fetched = Vec::new();
        for tile in tiles_to_prefetch(e, n, cached) {
            match self.inner.roads(&tile.bbox()).await {
                Ok(ways) => {
                    self.cache.put_roads(tile, &ways)?;
                    fetched.push(tile);
                }
                Err(DataError::NoData { .. }) => continue,
                Err(e) => return Err(e),
            }
        }
        Ok(fetched)
    }
}

#[async_trait]
impl<S: Source> Source for CachedSource<S> {
    fn name(&self) -> &'static str {
        self.inner.name()
    }

    async fn roads(&self, bbox: &Bbox) -> Result<Vec<RoadWay>, DataError> {
        let (ce, cn) = bbox.centre();
        let tile = TileId::from_bng(ce, cn);
        if let Some(ways) = self.cache.cached_roads(tile)? {
            return Ok(ways);
        }
        let ways = self.inner.roads(bbox).await?;
        self.cache.put_roads(tile, &ways)?;
        Ok(ways)
    }

    async fn elevation(&self, bbox: &Bbox) -> Result<ElevationRaster, DataError> {
        if let Some(raster) = self.cache.cached_dtm(bbox)? {
            return Ok(raster);
        }
        let raster = self.inner.elevation(bbox).await?;
        self.cache.put_dtm(&raster, self.inner.name())?;
        Ok(raster)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::FixtureSource;
    use std::collections::BTreeMap;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn sample_ways() -> Vec<RoadWay> {
        vec![RoadWay {
            id: 1,
            geometry: vec![[-3.2, 54.4], [-3.21, 54.41]],
            tags: BTreeMap::from([("highway".to_string(), "tertiary".to_string())]),
        }]
    }

    /// A source that counts `roads`/`elevation` calls so cache hits are visible.
    struct CountingSource {
        roads_calls: AtomicUsize,
        elevation_calls: AtomicUsize,
    }

    impl CountingSource {
        fn new() -> Self {
            Self {
                roads_calls: AtomicUsize::new(0),
                elevation_calls: AtomicUsize::new(0),
            }
        }
    }

    #[async_trait]
    impl Source for CountingSource {
        fn name(&self) -> &'static str {
            "counting"
        }
        async fn roads(&self, _bbox: &Bbox) -> Result<Vec<RoadWay>, DataError> {
            self.roads_calls.fetch_add(1, Ordering::SeqCst);
            Ok(sample_ways())
        }
        async fn elevation(&self, _bbox: &Bbox) -> Result<ElevationRaster, DataError> {
            self.elevation_calls.fetch_add(1, Ordering::SeqCst);
            Ok(ElevationRaster {
                bbox: *_bbox,
                tiff: b"fake-tiff".to_vec(),
            })
        }
    }

    #[test]
    fn roads_round_trip_through_the_cache() {
        let dir = tempfile::tempdir().unwrap();
        let cache = AreaCache::open(dir.path()).unwrap();
        let tile = TileId::new(64, 100);
        assert_eq!(cache.cached_roads(tile).unwrap(), None);
        cache.put_roads(tile, &sample_ways()).unwrap();
        let back = cache.cached_roads(tile).unwrap().unwrap();
        assert_eq!(back, sample_ways());
        // The file really is under <root>/<tile-id>/roads.json.
        assert!(dir.path().join("t64_100").join("roads.json").exists());
    }

    #[test]
    fn dtm_round_trips_and_is_catalogued() {
        let dir = tempfile::tempdir().unwrap();
        let cache = AreaCache::open(dir.path()).unwrap();
        let tile = TileId::new(64, 100);
        let bbox = tile.bbox();
        assert_eq!(cache.cached_dtm(&tile.bbox()).unwrap(), None);
        cache
            .put_dtm(
                &ElevationRaster {
                    bbox,
                    tiff: b"fake-tiff-bytes".to_vec(),
                },
                "ea-lidar",
            )
            .unwrap();
        let back = cache.cached_dtm(&tile.bbox()).unwrap().unwrap();
        assert_eq!(back.tiff, b"fake-tiff-bytes");
        assert_eq!(back.bbox, bbox);
        // Catalogue row present with source + date.
        let cat = cache.catalogue().unwrap();
        assert_eq!(cat.len(), 1);
        assert_eq!(cat[0].tile, tile);
        assert_eq!(cat[0].source, "ea-lidar");
        assert_eq!(cat[0].bbox, bbox);
        assert!(cat[0].fetched_at > 0);
        assert!(
            dir.path()
                .join("t64_100")
                .join("dtm_320000_500000_5000.tif")
                .exists()
        );
    }

    #[test]
    fn remove_tile_clears_files_and_catalogue() {
        let dir = tempfile::tempdir().unwrap();
        let cache = AreaCache::open(dir.path()).unwrap();
        let tile = TileId::new(64, 100);
        cache.put_roads(tile, &sample_ways()).unwrap();
        cache
            .put_dtm(
                &ElevationRaster {
                    bbox: tile.bbox(),
                    tiff: b"x".to_vec(),
                },
                "ea-lidar",
            )
            .unwrap();
        cache.remove_tile(tile).unwrap();
        assert_eq!(cache.cached_roads(tile).unwrap(), None);
        assert_eq!(cache.cached_dtm(&tile.bbox()).unwrap(), None);
        assert_eq!(cache.catalogue().unwrap(), Vec::new());
        // Removing a tile that was never cached is fine.
        cache.remove_tile(TileId::new(999, 999)).unwrap();
    }

    #[tokio::test]
    async fn cached_source_fetches_once_then_serves_from_cache() {
        let dir = tempfile::tempdir().unwrap();
        let cache = AreaCache::open(dir.path()).unwrap();
        let src = CachedSource::new(CountingSource::new(), cache);
        let tile = TileId::new(64, 100);
        let bbox = tile.bbox();

        // First call: cache miss → inner fetched once.
        let ways = src.roads(&bbox).await.unwrap();
        assert_eq!(ways, sample_ways());
        assert_eq!(src.inner().roads_calls.load(Ordering::SeqCst), 1);

        // Second call: cache hit → inner not called again.
        let ways2 = src.roads(&bbox).await.unwrap();
        assert_eq!(ways2, sample_ways());
        assert_eq!(src.inner().roads_calls.load(Ordering::SeqCst), 1);

        // Elevation likewise.
        let _ = src.elevation(&bbox).await.unwrap();
        assert_eq!(src.inner().elevation_calls.load(Ordering::SeqCst), 1);
        let _ = src.elevation(&bbox).await.unwrap();
        assert_eq!(src.inner().elevation_calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn refresh_bypasses_the_cache() {
        let dir = tempfile::tempdir().unwrap();
        let cache = AreaCache::open(dir.path()).unwrap();
        let src = CachedSource::new(CountingSource::new(), cache);
        let tile = TileId::new(64, 100);
        let bbox = tile.bbox();

        let _ = src.roads(&bbox).await.unwrap();
        assert_eq!(src.inner().roads_calls.load(Ordering::SeqCst), 1);
        // Manual refresh forces a re-fetch even though it's cached.
        let _ = src.refresh_roads(tile).await.unwrap();
        assert_eq!(src.inner().roads_calls.load(Ordering::SeqCst), 2);
        // And the fresh data is now cached.
        let _ = src.roads(&bbox).await.unwrap();
        assert_eq!(src.inner().roads_calls.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn prefetch_only_fires_near_the_edge_and_skips_cached() {
        let dir = tempfile::tempdir().unwrap();
        let cache = AreaCache::open(dir.path()).unwrap();
        let src = CachedSource::new(CountingSource::new(), cache);

        // Area = one tile (64,100). Rider deep inside: no prefetch.
        let area = TileId::new(64, 100).bbox();
        let cached: HashSet<TileId> = [TileId::new(64, 100)].into_iter().collect();
        let got = src
            .prefetch_roads_near(322_500.0, 502_500.0, &area, &cached)
            .await
            .unwrap();
        assert!(got.is_empty(), "deep inside should not prefetch");
        assert_eq!(src.inner().roads_calls.load(Ordering::SeqCst), 0);

        // Rider 1 km from the west edge (inside the 2 km margin): prefetch the
        // uncached neighbours, nearest first.
        let got = src
            .prefetch_roads_near(321_000.0, 502_500.0, &area, &cached)
            .await
            .unwrap();
        assert!(!got.is_empty());
        assert_eq!(
            got[0],
            TileId::new(63, 100),
            "nearest uncached neighbour first"
        );
        // Each fetched tile is now cached, so a second pass refetches nothing.
        let cached2: HashSet<TileId> = got.iter().copied().collect();
        let again = src
            .prefetch_roads_near(321_000.0, 502_500.0, &area, &cached2)
            .await
            .unwrap();
        assert!(again.is_empty());
    }

    #[tokio::test]
    async fn fixture_source_serves_real_hardknott_roads() {
        let src = FixtureSource::new().unwrap();
        let ways = src
            .roads(&Bbox::new(320_000.0, 500_000.0, 325_000.0, 505_000.0))
            .await
            .unwrap();
        assert_eq!(ways.len(), 5);
        assert!(ways.iter().any(|w| w.id == 160456411));
        // Overpass has no elevation.
        let err = src
            .elevation(&Bbox::new(320_000.0, 500_000.0, 325_000.0, 505_000.0))
            .await
            .unwrap_err();
        assert!(matches!(err, DataError::NoData { .. }));
    }
}
