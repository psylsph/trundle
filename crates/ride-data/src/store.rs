//! Settings and small caches in SQLite (implementation-plan §5.1). Home is
//! stored only here, on this computer.

use std::path::Path;
use std::sync::Mutex;

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::source::DataError;

/// Where the rider starts: the confirmed spot on the road and the direction
/// they face. Kept as WGS84 so it re-snaps onto a rebuilt area.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct HomeChoice {
    pub lat: f64,
    pub lon: f64,
    /// Compass bearing to set off on, degrees clockwise from north.
    pub bearing_deg: f64,
}

/// Everything the first-run screen collects.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Setup {
    /// Rider plus bike, kg.
    pub mass_kg: f64,
    pub radius_km: f64,
    pub home: HomeChoice,
}

fn err(e: impl std::fmt::Display) -> DataError {
    DataError::Catalogue {
        message: e.to_string(),
    }
}

pub struct Store {
    db: Mutex<Connection>,
}

impl Store {
    pub fn open(path: &Path) -> Result<Self, DataError> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(err)?;
        }
        let db = Connection::open(path).map_err(err)?;
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS kv (key TEXT PRIMARY KEY, value TEXT NOT NULL);",
        )
        .map_err(err)?;
        Ok(Self { db: Mutex::new(db) })
    }

    pub fn get(&self, key: &str) -> Result<Option<String>, DataError> {
        let db = self.db.lock().map_err(err)?;
        db.query_row("SELECT value FROM kv WHERE key = ?1", params![key], |r| {
            r.get(0)
        })
        .optional()
        .map_err(err)
    }

    pub fn put(&self, key: &str, value: &str) -> Result<(), DataError> {
        let db = self.db.lock().map_err(err)?;
        db.execute(
            "INSERT OR REPLACE INTO kv (key, value) VALUES (?1, ?2)",
            params![key, value],
        )
        .map_err(err)?;
        Ok(())
    }

    /// The saved setup, or `None` on first run.
    pub fn setup(&self) -> Result<Option<Setup>, DataError> {
        match self.get("setup")? {
            Some(json) => serde_json::from_str(&json).map(Some).map_err(err),
            None => Ok(None),
        }
    }

    pub fn save_setup(&self, setup: &Setup) -> Result<(), DataError> {
        self.put("setup", &serde_json::to_string(setup).map_err(err)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setup_survives_reopening() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.sqlite");
        let setup = Setup {
            mass_kg: 92.0,
            radius_km: 10.0,
            home: HomeChoice {
                lat: 54.4,
                lon: -3.2,
                bearing_deg: 90.0,
            },
        };
        {
            let store = Store::open(&path).unwrap();
            assert_eq!(store.setup().unwrap(), None);
            store.save_setup(&setup).unwrap();
        }
        assert_eq!(Store::open(&path).unwrap().setup().unwrap(), Some(setup));
    }
}
