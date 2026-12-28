//! ride-record — ride log, recovery, FIT export.
//!
//! Async I/O behind traits so tests use fixture implementations
//! (implementation-plan §2).
//!
//! Modules land in Stage 4 (implementation-plan §7):
//!
//! - recorder — append-only log per ride, CRC per record, fsync each record
//!   so a crash loses at most ~1 s (check demands ≤ 2 s)
//! - recovery — find headers without a finish record, offer resume/save
//! - `fit` — hand-rolled minimal FIT writer (file + record CRCs), validated
//!   with an independent decoder before each release
//! - summaries — SQLite ride summaries, simulated rides always
//!   Strava-upload-disabled
