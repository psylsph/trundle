//! ride-record — ride log, crash recovery, FIT export (implementation-plan §7).
//!
//! - [`log`] — one append-only file per ride, a checksum on every record
//! - [`recorder`] — writes the log on its own thread, so a slow disk never
//!   holds up the ride
//! - [`rides`] — past and unfinished rides, and ride summaries
//! - [`fit`] — FIT export

pub mod fit;
pub mod log;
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
    #[error("the ride recorder stopped unexpectedly")]
    Stopped,
}
