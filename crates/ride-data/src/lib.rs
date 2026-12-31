//! ride-data — download, cache, area building.
//!
//! Async I/O behind traits so tests use fixture implementations; ride code
//! never calls a service directly, so the source can change
//! (implementation-plan §5.2).
//!
//! Stage 0 (spike B) added:
//!
//! - `coords` — WGS84 ↔ British National Grid with the OSTN15 correction
//!   (the plan names `ostn15`; no crate by that name exists, `lonlat_bng`
//!   by the same author as the OSTN15 grid map is the maintained crate
//!   that does exactly this conversion)
//! - `dtm` — GeoTIFF DTM sampling for gradient profiling
//!
//! Task 6 adds the data layer:
//!
//! - `source` — the [`source::Source`] trait (`roads(bbox)`, `elevation(bbox)`),
//!   shared [`source::RoadWay`] / [`source::ElevationRaster`] types and the
//!   [`source::RoadFilter`] policy (applied at graph-build time, not in sources)
//! - `tiles` — the 5 km BNG tile grid and [`tiles::Bbox`]
//! - `extract` — OpenStreetMap of England as one file, and the tiles cut from it
//! - `osm` — what OpenStreetMap's tags mean to the ride
//! - `openmap` — Ordnance Survey buildings where OpenStreetMap has none
//! - `ealidar` — [`ealidar::EaLidarSource`]: England 1 m DTM via GeoServer WCS
//! - `cache` — [`cache::AreaCache`] (permanent `cache/areas/<tile-id>/` + SQLite
//!   DTM catalogue) and [`cache::CachedSource`] (cache wrapper, manual refresh)
//! - `fixture` — [`fixture::FixtureSource`] for tests (no network)
//!
//! Task 7 adds the graph build and the full elevation pipeline on top.
//!
//! Task 8 adds what first run needs: `loader` (which blocks to download,
//! build and save the area, grow it near the edge, snap home), `geocode` (postcode search) and
//! `store` (settings in SQLite); `areas` lists and deletes what is kept.

pub mod areas;
pub mod bridges;
pub mod cache;
pub mod coords;
pub mod dem;
pub mod dtm;
pub mod ealidar;
pub mod extract;
pub mod fixture;
pub mod geocode;
pub mod graphbuild;
pub mod live;
pub mod loader;
pub mod openmap;
pub mod osm;
pub mod overlays;
pub mod paths;
pub mod pavements;
pub mod scene;
pub mod source;
pub mod store;
pub mod tiles;

pub use source::{DataError, ElevationRaster, RoadFilter, RoadWay, Source};
pub use tiles::{Bbox, TileId};
