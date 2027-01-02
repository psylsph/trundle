//! Copies of the rider's own files in their own cloud (PLAN.md §8, "A home for
//! rides other than Strava"). [`sync`] decides what to send and fetch,
//! [`google`] talks to Google Drive, [`pretend`] stands in for it in tests.
//!
//! Nothing here can delete a file from the cloud, and the only one ever
//! replaced is this computer's own settings.

pub mod google;
pub mod pretend;
pub mod sync;

use async_trait::async_trait;
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BackupError {
    #[error("Google Drive could not be reached.")]
    Offline,
    #[error("Google wants you to sign in again.")]
    SignInAgain,
    #[error("Google was not given permission, so nothing is backed up.")]
    NotAllowed,
    #[error("Nobody signed in, so Trundle stopped waiting.")]
    TimedOut,
    #[error("Your Google Drive is full.")]
    Full,
    /// Google's answer to this one request; others may still go through.
    #[error("Google Drive said no: {0}")]
    Refused(String),
    #[error("{0}")]
    Io(String),
}

impl BackupError {
    /// Whether it spoils one file only, and the next is worth trying.
    fn is_one_file(&self) -> bool {
        matches!(self, Self::Refused(_) | Self::Io(_))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    Ride,
    Route,
    Settings,
    /// Many rides recorded elsewhere, in one zip.
    History,
}

impl Kind {
    pub const ALL: [Kind; 4] = [Kind::Ride, Kind::Route, Kind::Settings, Kind::History];

    /// The folder it goes in.
    pub fn folder(self) -> &'static str {
        match self {
            Kind::Ride => "Rides",
            Kind::Route => "Routes",
            Kind::Settings => "Settings",
            Kind::History => "Imported Rides",
        }
    }

    /// What its files are marked with. Never change these.
    fn tag(self) -> &'static str {
        match self {
            Kind::Ride => "ride",
            Kind::Route => "route",
            Kind::Settings => "settings",
            Kind::History => "history",
        }
    }
}

/// A file in the cloud.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Remote {
    pub id: String,
    pub kind: Kind,
    pub name: String,
    /// Of its contents, lower-case hex: two files with the same are the same.
    pub sha256: String,
    /// RFC 3339 in UTC, so later ones sort after.
    pub modified: String,
}

#[async_trait]
pub trait Cloud: Send + Sync {
    /// Everything Trundle has put there, from every computer.
    async fn list(&self) -> Result<Vec<Remote>, BackupError>;
    async fn add(&self, kind: Kind, name: &str, bytes: &[u8]) -> Result<(), BackupError>;
    async fn replace(&self, id: &str, bytes: &[u8]) -> Result<(), BackupError>;
    async fn get(&self, id: &str) -> Result<Vec<u8>, BackupError>;
}

/// SHA-256 in the form [`Remote::sha256`] has it.
pub fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
