//! Environment Agency LIDAR DTM source — GeoServer WCS 2.0.1 GetCoverage.
//!
//! England's 1 m DTM, ~99 % coverage, Open Government Licence (build plan §7).
//! The tile recipe and the `E`/`N` axis-label quirk are proven in SPIKES.md
//! (spike B, Hardknott Pass): the server rejects `long`/`lat` axis labels with
//! "Invalid axis label provided", and needs a `User-Agent`.
//!
//! Scotland, Wales and Northern Ireland use their national LIDAR programmes
//! (confirm once home is known); gaps fall back to a global tile set such as
//! Mapterhorn. Those are later sources behind the same [`Source`] trait — this
//! is the England one.

use async_trait::async_trait;

use crate::source::{DataError, ElevationRaster, RoadWay, Source};
use crate::tiles::Bbox;

/// GeoServer WCS endpoint for the EA LIDAR Composite DTM 1 m collection.
pub const WCS_URL: &str =
    "https://environment.data.gov.uk/spatialdata/lidar-composite-digital-terrain-model-dtm-1m/wcs";

/// The DTM 1 m coverage id within that service.
pub const COVERAGE_ID: &str =
    "13787b9a-26a4-4775-8523-806d13af58fc__Lidar_Composite_Elevation_DTM_1m";

/// User-Agent the server requires.
const USER_AGENT: &str = concat!("Trundle/", env!("CARGO_PKG_VERSION"));

/// Build the WCS GetCoverage URL for a BNG box.
///
/// Axis labels are `E`/`N` (EPSG:27700), not `long`/`lat` — the server rejects
/// the latter. Subsets are inclusive ranges: `E(minE,maxE)`, `N(minN,maxN)`.
pub fn url_for_bbox(bbox: &Bbox) -> String {
    format!(
        "{WCS_URL}?service=WCS&version=2.0.1&request=GetCoverage&coverageId={COVERAGE_ID}&subset=E({},{})&subset=N({},{})&format=image/tiff",
        bbox.min_e, bbox.max_e, bbox.min_n, bbox.max_n,
    )
}

/// Live EA LIDAR source. Wrap in [`crate::cache::CachedSource`] before use —
/// these tiles are tens of megabytes each.
pub struct EaLidarSource {
    client: reqwest::Client,
}

impl EaLidarSource {
    pub fn new() -> Result<Self, DataError> {
        let client = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .build()
            .map_err(|e| DataError::Request {
                service: "ea-lidar".into(),
                message: e.to_string(),
            })?;
        Ok(Self { client })
    }
}

impl Default for EaLidarSource {
    fn default() -> Self {
        Self::new().expect("reqwest client builds with rustls")
    }
}

#[async_trait]
impl Source for EaLidarSource {
    fn name(&self) -> &'static str {
        "ea-lidar"
    }

    async fn roads(&self, _bbox: &Bbox) -> Result<Vec<RoadWay>, DataError> {
        // LIDAR is elevation-only; roads come from OpenStreetMap.
        Err(DataError::NoData {
            service: "ea-lidar".into(),
        })
    }

    async fn elevation(&self, bbox: &Bbox) -> Result<ElevationRaster, DataError> {
        let url = url_for_bbox(bbox);
        let resp = self
            .client
            .get(&url)
            .send()
            .await
            .map_err(|e| DataError::req("ea-lidar", e))?;
        let status = resp.status();
        if !status.is_success() {
            return Err(DataError::Status {
                service: "ea-lidar".into(),
                status: status.as_u16(),
            });
        }
        let tiff = resp
            .bytes()
            .await
            .map_err(|e| DataError::req("ea-lidar", e))?
            .to_vec();
        if tiff.is_empty() {
            return Err(DataError::NoData {
                service: "ea-lidar".into(),
            });
        }
        Ok(ElevationRaster { bbox: *bbox, tiff })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_uses_en_axis_labels_and_bng_ranges() {
        let bbox = Bbox::new(320_000.0, 500_000.0, 325_000.0, 505_000.0);
        let url = url_for_bbox(&bbox);
        assert!(url.starts_with(WCS_URL), "{url}");
        assert!(url.contains("service=WCS"));
        assert!(url.contains("version=2.0.1"));
        assert!(url.contains("request=GetCoverage"));
        assert!(url.contains(&format!("coverageId={COVERAGE_ID}")));
        // E/N subsets, BNG metres — not long/lat.
        assert!(url.contains("subset=E(320000,325000)"), "{url}");
        assert!(url.contains("subset=N(500000,505000)"), "{url}");
        assert!(!url.contains("long"), "{url}");
        assert!(!url.contains("lat="), "{url}");
        assert!(url.contains("format=image/tiff"));
    }
}
