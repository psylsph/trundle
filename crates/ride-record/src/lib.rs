//! ride-record — ride log, crash recovery, FIT export (implementation-plan §7).
//!
//! - [`log`] — one append-only file per ride, a checksum on every record
//! - [`recorder`] — writes the log on its own thread, so a slow disk never
//!   holds up the ride
//! - [`rides`] — past and unfinished rides, and ride summaries
//! - [`fit`] — FIT export
//! - [`import`] — rides recorded elsewhere, read by [`read`] as [`activity`]s and
//!   kept in [`history`], and packed for a copy elsewhere by [`bundle`]
//! - [`fitness`] — how hard each ride was

pub mod activity;
pub mod bundle;
pub mod fit;
pub mod fitness;
pub mod history;
pub mod import;
pub mod log;
pub mod read;
pub mod recorder;
pub mod rides;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum RecordError {
    #[error("ride log: {0}")]
    Io(#[from] std::io::Error),
    #[error("not a ride log")]
    NotARideLog,
    #[error("ride log header: {0}")]
    Header(#[from] serde_json::Error),
    #[error("the ride is already finished")]
    Finished,
    #[error("no such ride")]
    NoSuchRide,
    #[error("the list of imported rides: {0}")]
    Database(#[from] rusqlite::Error),
    #[error("that ride could not be read: {0}")]
    Unreadable(String),
    #[error("a copy of imported rides could not be read: {0}")]
    Bundle(String),
    #[error("the ride recorder stopped unexpectedly")]
    Stopped,
}
