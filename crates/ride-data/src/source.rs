//! The `Source` trait — the seam between ride code and map/elevation services.
//!
//! Ride code never calls a service directly; it goes through this trait, so the
//! backend can change without touching ride code (implementation-plan §5.2, build plan §7).
//!
//! Implementations: [`crate::live::LiveSource`] (the real services),
//! [`crate::ealidar::EaLidarSource`] (England 1 m DTM), [`crate::cache::CachedSource`]
//! (persistent cache wrapper) and [`crate::fixture::FixtureSource`] (tests).
//!
//! Bounding boxes are in BNG metres — the tile frame everything else is built
//! on. Implementations convert to whatever the upstream service wants
//! (the EA WCS takes BNG `E`/`N` directly).

use std::collections::{BTreeMap, BTreeSet};

use async_trait::async_trait;
use thiserror::Error;

use crate::cache::AreaCache;
use crate::coords::CoordError;
use crate::loader::Progress;
use crate::tiles::{Bbox, TileId};

/// One road polyline with its OSM tags. Vertices are WGS84 `[lon, lat]` pairs
/// in document order (the order OpenStreetMap has them); the graph build
/// (task 7) converts to BNG and splits them at junctions.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RoadWay {
    /// OSM way id.
    pub id: i64,
    /// Polyline vertices, `[lon, lat]`.
    pub geometry: Vec<[f64; 2]>,
    /// OSM tags: `highway`, `name`, `oneway`, `bridge`, `tunnel`, `layer`, …
    pub tags: BTreeMap<String, String>,
}

/// Raw elevation data for one BNG box: a north-up GeoTIFF.
///
/// Stored verbatim in the tile cache and catalogued in SQLite (tile id, bbox,
/// source, date). The graph build opens it with [`crate::dtm::DtmGrid`].
#[derive(Debug, Clone, PartialEq)]
pub struct ElevationRaster {
    /// The BNG box this raster covers.
    pub bbox: Bbox,
    /// Raw GeoTIFF bytes.
    pub tiff: Vec<u8>,
}

/// Anything that can go wrong fetching or caching map/elevation data.
#[derive(Debug, Error)]
pub enum DataError {
    /// The HTTP request itself failed (network, TLS, timeout).
    #[error("{service}: request failed: {message}")]
    Request { service: String, message: String },
    /// The map of England stopped coming, however often it was asked for.
    #[error(
        "the map of England can't be downloaded: check your internet connection, or try again later (what has already downloaded is kept)"
    )]
    MapUnreachable,
    /// The map of England is here but cannot be read.
    #[error("the map of England is damaged: delete {file} to download it again ({message})")]
    MapDamaged { file: String, message: String },
    /// The service replied with a non-2xx status.
    #[error("{service}: HTTP {status}")]
    Status { service: String, status: u16 },
    /// DEM tile rendering failed.
    #[error("DEM tiles: {message}")]
    Dem { message: String },
    /// The service replied, but the body could not be parsed.
    #[error("{service}: cannot parse response: {message}")]
    Parse { service: String, message: String },
    /// The service has no data for this tile (e.g. elevation outside LIDAR
    /// coverage, or a road-only source asked for DTM).
    #[error("{service}: no data for this tile")]
    NoData { service: String },
    /// A local cache read/write failed.
    #[error("cache: {message}")]
    Cache { message: String },
    /// A SQLite catalogue operation failed.
    #[error("catalogue: {message}")]
    Catalogue { message: String },
    /// A coordinate conversion failed.
    #[error(transparent)]
    Coord(#[from] CoordError),
}

impl DataError {
    /// Shorthand for a failed HTTP request against a named service.
    pub(crate) fn req(service: &str, e: reqwest::Error) -> Self {
        DataError::Request {
            service: service.to_string(),
            message: e.to_string(),
        }
    }
}

/// Which road classes the graph build keeps (build plan §7: "exclude
/// motorways, private roads, steps and footpaths; show bridleways as an
/// option"). Bikes may use bridleways and byways in England, so those are in
/// unless switched off.
///
/// Filtering lives here, not in the source: sources return *everything* the
/// service knows about, so the policy stays in one testable place and can
/// change without touching any source.
#[derive(Debug, Clone)]
pub struct RoadFilter {
    /// Bridleways are kept only when this is on (default on).
    pub include_bridleway: bool,
}

impl Default for RoadFilter {
    fn default() -> Self {
        Self {
            include_bridleway: true,
        }
    }
}

impl RoadFilter {
    /// True if a way with these tags should be kept in the graph.
    pub fn keep(&self, tags: &BTreeMap<String, String>) -> bool {
        let tag = |key: &str| tags.get(key).map(String::as_str);
        // A right of way holds over private ground, and whatever the way is
        // drawn as.
        let right_of_way = match tag("designation") {
            Some("byway_open_to_all_traffic" | "restricted_byway") => true,
            Some("public_bridleway") => self.include_bridleway,
            _ => false,
        };
        let bikes_allowed =
            right_of_way || matches!(tag("bicycle"), Some("yes" | "designated" | "permissive"));
        if matches!(tag("bicycle"), Some("no" | "dismount" | "private")) {
            return false;
        }
        // Private / no-access land is not rideable unless bikes are let in.
        if matches!(tag("access"), Some("private" | "no")) && !bikes_allowed {
            return false;
        }
        let Some(highway) = tag("highway") else {
            // No highway tag: not a road we ride.
            return false;
        };
        // Driveways and car parks are private ground, and each would pop up
        // as a junction on the way past.
        if matches!(
            tag("service"),
            Some("driveway" | "parking_aisle" | "drive-through")
        ) && !bikes_allowed
        {
            return false;
        }
        match highway {
            "motorway" | "motorway_link" | "steps" => false,
            // Not (or not yet) somewhere to ride.
            "proposed" | "construction" | "abandoned" | "platform" | "corridor" | "elevator"
            | "raceway" | "bus_guideway" => false,
            // OSM's footpaths; some are shared-use and say so.
            "footway" | "footpath" | "path" | "pedestrian" => bikes_allowed,
            "bridleway" => self.include_bridleway,
            // residential, tertiary, cycleway, track, …
            _ => true,
        }
    }
}

/// A map/elevation data source.
///
/// Bounding boxes are BNG metres. `roads` returns ways unfiltered (apply
/// [`RoadFilter`] at graph-build time); `elevation` returns a raw GeoTIFF.
/// A source that only serves one of the two returns
/// [`DataError::NoData`] for the other.
#[async_trait]
pub trait Source: Send + Sync {
    /// Human-readable name, recorded in the DTM catalogue.
    fn name(&self) -> &'static str;

    /// Put the roads of all `tiles` in the cache at once, where that is quicker
    /// than [`Source::roads`] for each. False if this source does not.
    async fn prepare(
        &self,
        _cache: &AreaCache,
        _tiles: &BTreeSet<TileId>,
        _refresh: bool,
        _progress: &mut (dyn FnMut(Progress) + Send),
    ) -> Result<bool, DataError> {
        Ok(false)
    }

    /// All highway ways intersecting `bbox`, unfiltered.
    async fn roads(&self, bbox: &Bbox) -> Result<Vec<RoadWay>, DataError>;

    /// Elevation raster covering `bbox`, as raw GeoTIFF bytes.
    async fn elevation(&self, bbox: &Bbox) -> Result<ElevationRaster, DataError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tags(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn filter_keeps_normal_roads() {
        let f = RoadFilter::default();
        assert!(f.keep(&tags(&[("highway", "residential")])));
        assert!(f.keep(&tags(&[("highway", "tertiary")])));
        assert!(f.keep(&tags(&[("highway", "cycleway")])));
        assert!(f.keep(&tags(&[("highway", "track")])));
    }

    #[test]
    fn filter_drops_motorway_steps_footpath() {
        let f = RoadFilter::default();
        assert!(!f.keep(&tags(&[("highway", "motorway")])));
        assert!(!f.keep(&tags(&[("highway", "motorway_link")])));
        assert!(!f.keep(&tags(&[("highway", "steps")])));
        assert!(!f.keep(&tags(&[("highway", "footpath")])));
    }

    #[test]
    fn footpaths_need_explicit_bike_access() {
        let f = RoadFilter::default();
        for highway in ["footway", "path", "pedestrian"] {
            assert!(!f.keep(&tags(&[("highway", highway)])), "{highway}");
            assert!(f.keep(&tags(&[("highway", highway), ("bicycle", "designated")])));
        }
        assert!(!f.keep(&tags(&[("highway", "residential"), ("bicycle", "no")])));
        assert!(!f.keep(&tags(&[("highway", "construction")])));
        assert!(!f.keep(&tags(&[("highway", "service"), ("service", "driveway")])));
        assert!(f.keep(&tags(&[("highway", "service")])));
    }

    #[test]
    fn filter_drops_private_access() {
        let f = RoadFilter::default();
        assert!(!f.keep(&tags(&[("highway", "track"), ("access", "private")])));
        assert!(!f.keep(&tags(&[("highway", "residential"), ("access", "no")])));
    }

    #[test]
    fn bridleways_can_be_left_out() {
        let off = RoadFilter {
            include_bridleway: false,
        };
        let by_right = [("highway", "path"), ("designation", "public_bridleway")];
        assert!(!off.keep(&tags(&by_right)));
        assert!(!off.keep(&tags(&[("highway", "bridleway")])));
        let on = RoadFilter::default();
        assert!(on.keep(&tags(&by_right)));
        assert!(on.keep(&tags(&[("highway", "bridleway")])));
        // But private still wins.
        assert!(!on.keep(&tags(&[("highway", "bridleway"), ("access", "private")])));
    }

    #[test]
    fn a_right_of_way_crosses_private_ground() {
        let f = RoadFilter::default();
        let farm = |designation, bicycle| {
            f.keep(&tags(&[
                ("highway", "track"),
                ("access", "private"),
                ("designation", designation),
                ("bicycle", bicycle),
            ]))
        };
        assert!(farm("public_bridleway", ""));
        assert!(farm("restricted_byway", ""));
        assert!(!farm("public_footpath", ""));
        assert!(!farm("public_bridleway", "no"));
    }

    #[test]
    fn filter_needs_a_highway_tag() {
        let f = RoadFilter::default();
        assert!(!f.keep(&tags(&[("name", "Main St")])));
        assert!(!f.keep(&tags(&[])));
    }
}
