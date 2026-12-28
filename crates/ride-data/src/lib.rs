//! ride-data — download, cache, area building.
//!
//! Async I/O behind traits so tests use fixture implementations; ride code
//! never calls a service directly, so the source can change
//! (implementation-plan §5.2).
//!
//! Stage 0 (spike B) adds:
//!
//! - `coords` — WGS84 ↔ British National Grid with the OSTN15 correction
//!   (the plan names `ostn15`; no crate by that name exists, `lonlat_bng`
//!   by the same author as the OSTN15 grid map is the maintained crate
//!   that does exactly this conversion)
//! - `dtm` — GeoTIFF DTM sampling for gradient profiling
//!
//! Task 6 adds the `Source` trait, Overpass/EA LIDAR sources, tile cache and
//! prefetch; task 7 adds the graph build and the full elevation pipeline.

pub mod coords;
pub mod dtm;
