//! The real services together: roads from Overpass, elevation from the EA.

use async_trait::async_trait;

use crate::ealidar::EaLidarSource;
use crate::overpass::OverpassSource;
use crate::source::{DataError, ElevationRaster, RoadWay, Source};
use crate::tiles::Bbox;

pub struct LiveSource {
    roads: OverpassSource,
    elevation: EaLidarSource,
}

impl LiveSource {
    pub fn new() -> Result<Self, DataError> {
        Ok(Self {
            roads: OverpassSource::new()?,
            elevation: EaLidarSource::new()?,
        })
    }
}

#[async_trait]
impl Source for LiveSource {
    fn name(&self) -> &'static str {
        "overpass+ea-lidar"
    }

    async fn roads(&self, bbox: &Bbox) -> Result<Vec<RoadWay>, DataError> {
        self.roads.roads(bbox).await
    }

    async fn elevation(&self, bbox: &Bbox) -> Result<ElevationRaster, DataError> {
        self.elevation.elevation(bbox).await
    }
}
