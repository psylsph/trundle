//! Rides brought in from elsewhere: each file as it was recorded, untouched, and a
//! database with a row of figures for each ride.

use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};

use crate::RecordError;
use crate::activity::{Activity, Figures, Kind};
use crate::read::read;

const DATABASE: &str = "history.sqlite";
const COLUMNS: &str = "file, started_unix_ms, kind, name, source, duration_s, \
                       distance_m, climbing_m, average_power_w, average_heart_rate_bpm";

/// A ride brought in, by its figures.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Imported {
    /// Identifies the ride. Its file's name, unless it ends in [`NO_FILE`].
    pub file: String,
    pub started_unix_ms: i64,
    pub origin: Origin,
    pub figures: Figures,
}

impl Imported {
    pub fn span(&self) -> Span {
        span(self.started_unix_ms, self.figures.duration_s)
    }
}

/// When a ride was, in milliseconds: from its start, for as long as was ridden. Stops are
/// left out, as a device forgotten overnight would seem to be riding all night.
pub type Span = (i64, i64);

pub fn span(started_unix_ms: i64, duration_s: f64) -> Span {
    (
        started_unix_ms,
        started_unix_ms + (duration_s * 1000.0) as i64,
    )
}

/// Where a ride came from, and what it was called there.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Origin {
    pub kind: Kind,
    pub name: Option<String>,
    /// The service whose copy it was in; `None` for a file by itself.
    pub source: Option<String>,
}

/// The ending of a ride known only by its line in a service's list.
pub const NO_FILE: &str = "listed";

/// The folder they are kept in. Nothing is made there until something is added.
pub struct History {
    pub(crate) dir: PathBuf,
}

impl History {
    pub fn at(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// `None` if nothing was ever brought in.
    pub(crate) fn open(&self) -> Result<Option<Connection>, RecordError> {
        let path = self.dir.join(DATABASE);
        Ok(path.exists().then(|| Connection::open(path)).transpose()?)
    }

    /// Newest first.
    pub fn all(&self) -> Result<Vec<Imported>, RecordError> {
        let Some(db) = self.open()? else {
            return Ok(Vec::new());
        };
        let sql = format!("SELECT {COLUMNS} FROM rides ORDER BY started_unix_ms DESC");
        let mut rows = db.prepare(&sql)?;
        let all = rows.query_map([], from_row)?;
        Ok(all.collect::<Result<_, _>>()?)
    }

    /// One ride, and all that was recorded of it, if it came with a file. Only names
    /// that are in the database are accepted, so a name can never leave the folder.
    pub fn read(&self, file: &str) -> Result<(Imported, Option<Activity>), RecordError> {
        let db = self.open()?.ok_or(RecordError::NoSuchRide)?;
        let sql = format!("SELECT {COLUMNS} FROM rides WHERE file = ?1");
        let ride = db.query_row(&sql, [file], from_row).optional()?;
        let ride = ride.ok_or(RecordError::NoSuchRide)?;
        let ending = ending(&ride.file);
        if ending == NO_FILE {
            return Ok((ride, None));
        }
        let bytes = std::fs::read(self.dir.join(&ride.file))?;
        let activity = read(&ending, &bytes).map_err(RecordError::Unreadable)?;
        Ok((ride, Some(activity)))
    }

    pub fn adding(&self) -> Result<Adding<'_>, RecordError> {
        std::fs::create_dir_all(&self.dir)?;
        let db = Connection::open(self.dir.join(DATABASE))?;
        db.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA user_version = 1;
             CREATE TABLE IF NOT EXISTS rides (
                file TEXT PRIMARY KEY,
                started_unix_ms INTEGER NOT NULL,
                kind TEXT NOT NULL,
                name TEXT,
                source TEXT,
                duration_s REAL NOT NULL,
                distance_m REAL,
                climbing_m REAL,
                average_power_w REAL,
                average_heart_rate_bpm REAL
             );",
        )?;
        Ok(Adding { dir: &self.dir, db })
    }
}

/// Rides being added, each of them for good at once.
pub struct Adding<'a> {
    dir: &'a Path,
    db: Connection,
}

impl Adding<'_> {
    /// `bytes` is its file; `None` for a ride without one.
    pub fn add(&self, ride: &Imported, bytes: Option<&[u8]>) -> Result<(), RecordError> {
        if let Some(bytes) = bytes {
            // Whole or not at all, and before its row, which vouches for it.
            let path = self.dir.join(&ride.file);
            let part = path.with_extension("part");
            std::fs::write(&part, bytes)?;
            std::fs::rename(&part, &path)?;
        }
        let f = &ride.figures;
        self.db.execute(
            &format!(
                "INSERT OR REPLACE INTO rides ({COLUMNS})
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)"
            ),
            params![
                ride.file,
                ride.started_unix_ms,
                kind_word(ride.origin.kind),
                ride.origin.name,
                ride.origin.source,
                f.duration_s,
                f.distance_m,
                f.climbing_m,
                f.average_power_w,
                f.average_heart_rate_bpm,
            ],
        )?;
        Ok(())
    }
}

/// The ending of a file's name, in small letters.
pub(crate) fn ending(name: &str) -> String {
    let ending = Path::new(name).extension().unwrap_or_default();
    ending.to_string_lossy().to_ascii_lowercase()
}

const KINDS: [(Kind, &str); 4] = [
    (Kind::Outdoor, "outdoor"),
    (Kind::Indoor, "indoor"),
    (Kind::Virtual, "virtual"),
    (Kind::EBike, "e_bike"),
];

fn kind_word(kind: Kind) -> &'static str {
    KINDS.iter().find(|k| k.0 == kind).map_or("", |k| k.1)
}

fn from_row(row: &Row<'_>) -> rusqlite::Result<Imported> {
    let word: String = row.get(2)?;
    let kind = KINDS.iter().find(|k| k.1 == word).map(|k| k.0);
    Ok(Imported {
        file: row.get(0)?,
        started_unix_ms: row.get(1)?,
        origin: Origin {
            kind: kind.ok_or(rusqlite::Error::InvalidQuery)?,
            name: row.get(3)?,
            source: row.get(4)?,
        },
        figures: Figures {
            duration_s: row.get(5)?,
            distance_m: row.get(6)?,
            climbing_m: row.get(7)?,
            average_power_w: row.get(8)?,
            average_heart_rate_bpm: row.get(9)?,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::read::tests::fit_file;

    fn ride(file: &str, started_unix_ms: i64) -> Imported {
        Imported {
            file: file.into(),
            started_unix_ms,
            origin: Origin {
                kind: Kind::EBike,
                name: Some("Ashby".into()),
                source: None,
            },
            figures: Figures {
                duration_s: 1.0,
                distance_m: Some(5.0),
                ..Figures::default()
            },
        }
    }

    #[test]
    fn rides_are_kept_with_their_files() {
        let dir = tempfile::tempdir().unwrap();
        let history = History::at(dir.path().join("history"));
        assert_eq!(history.all().unwrap(), []);
        assert!(!dir.path().join("history").exists());

        let (old, new) = (
            ride("1.fit", 1_700_000_000_000),
            ride("2.listed", 1_800_000_000_000),
        );
        let bytes = fit_file(old.started_unix_ms, 20);
        let adding = history.adding().unwrap();
        adding.add(&old, Some(&bytes)).unwrap();
        adding.add(&new, None).unwrap();
        drop(adding);
        assert_eq!(history.all().unwrap(), [new.clone(), old.clone()]);
        assert_eq!(std::fs::read(history.dir.join("1.fit")).unwrap(), bytes);
        let (found, activity) = history.read("1.fit").unwrap();
        assert_eq!(found, old);
        assert!(activity.unwrap().figures.distance_m.is_some());
        assert_eq!(history.read("2.listed").unwrap(), (new, None));

        // A file that is there but was never added.
        std::fs::write(dir.path().join("x.fit"), &bytes).unwrap();
        for name in ["../x.fit", "history.sqlite", ""] {
            assert!(matches!(history.read(name), Err(RecordError::NoSuchRide)));
        }
    }

    #[test]
    fn every_kind_comes_back_as_it_went() {
        let dir = tempfile::tempdir().unwrap();
        let history = History::at(dir.path().into());
        for (i, (kind, _)) in KINDS.iter().enumerate() {
            let mut ride = ride(&format!("{i}.listed"), 0);
            ride.origin.kind = *kind;
            history.adding().unwrap().add(&ride, None).unwrap();
            assert_eq!(history.read(&ride.file).unwrap().0, ride);
        }
    }
}
