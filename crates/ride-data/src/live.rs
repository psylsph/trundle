//! The real services together: roads from OpenStreetMap, elevation from the EA.

use std::collections::BTreeSet;

use async_trait::async_trait;

use crate::cache::AreaCache;
use crate::ealidar::EaLidarSource;
use crate::extract;
use crate::loader::Progress;
use crate::source::{DataError, ElevationRaster, RoadWay, Source};
use crate::tiles::{Bbox, TileId};

pub struct LiveSource {
    elevation: EaLidarSource,
}

impl LiveSource {
    pub fn new() -> Result<Self, DataError> {
        Ok(Self {
            elevation: EaLidarSource::new()?,
        })
    }
}

#[async_trait]
impl Source for LiveSource {
    fn name(&self) -> &'static str {
        "osm+ea-lidar"
    }

    async fn prepare(
        &self,
        cache: &AreaCache,
        tiles: &BTreeSet<TileId>,
        refresh: bool,
        progress: &mut (dyn FnMut(Progress) + Send),
    ) -> Result<bool, DataError> {
        extract::fill(cache, tiles, refresh, progress).await?;
        Ok(true)
    }

    async fn roads(&self, _bbox: &Bbox) -> Result<Vec<RoadWay>, DataError> {
        // `prepare` has put them all in the cache.
        Err(DataError::NoData {
            service: "osm".into(),
        })
    }

    async fn elevation(&self, bbox: &Bbox) -> Result<ElevationRaster, DataError> {
        self.elevation.elevation(bbox).await
    }
}
