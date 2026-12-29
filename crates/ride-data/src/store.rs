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

/// Setup under way: the place chosen, before its area is downloaded and the
/// road confirmed. Kept so a failed download or a closed app loses nothing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SetupDraft {
    /// What the rider picked or typed.
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    pub mass_kg: f64,
    pub radius_km: f64,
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

    /// Save a completed setup; any draft is done with.
    pub fn save_setup(&self, setup: &Setup) -> Result<(), DataError> {
        self.put("setup", &serde_json::to_string(setup).map_err(err)?)?;
        let db = self.db.lock().map_err(err)?;
        db.execute("DELETE FROM kv WHERE key = 'draft'", [])
            .map_err(err)?;
        Ok(())
    }

    /// Change the weight alone, leaving home and any draft place as they are.
    pub fn save_mass(&self, mass_kg: f64) -> Result<(), DataError> {
        if let Some(setup) = self.setup()? {
            let setup = Setup { mass_kg, ..setup };
            self.put("setup", &serde_json::to_string(&setup).map_err(err)?)?;
        }
        if let Some(draft) = self.draft()? {
            self.save_draft(&SetupDraft { mass_kg, ..draft })?;
        }
        Ok(())
    }

    pub fn draft(&self) -> Result<Option<SetupDraft>, DataError> {
        match self.get("draft")? {
            Some(json) => serde_json::from_str(&json).map(Some).map_err(err),
            None => Ok(None),
        }
    }

    pub fn save_draft(&self, draft: &SetupDraft) -> Result<(), DataError> {
        self.put("draft", &serde_json::to_string(draft).map_err(err)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_draft_survives_reopening_until_setup_is_done() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.sqlite");
        let draft = SetupDraft {
            name: "Hardknott Pass".into(),
            lat: 54.4,
            lon: -3.2,
            mass_kg: 92.0,
            radius_km: 10.0,
        };
        Store::open(&path).unwrap().save_draft(&draft).unwrap();
        let store = Store::open(&path).unwrap();
        assert_eq!(store.draft().unwrap(), Some(draft));
        assert_eq!(store.setup().unwrap(), None);
        store
            .save_setup(&Setup {
                mass_kg: 92.0,
                radius_km: 10.0,
                home: HomeChoice {
                    lat: 54.4,
                    lon: -3.2,
                    bearing_deg: 90.0,
                },
            })
            .unwrap();
        assert_eq!(store.draft().unwrap(), None);
    }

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
        let store = Store::open(&path).unwrap();
        assert_eq!(store.setup().unwrap(), Some(setup));

        let draft = SetupDraft {
            name: "elsewhere".into(),
            lat: 54.5,
            lon: -3.1,
            mass_kg: 92.0,
            radius_km: 5.0,
        };
        store.save_draft(&draft).unwrap();
        store.save_mass(80.0).unwrap();
        let mass_kg = 80.0;
        assert_eq!(store.setup().unwrap(), Some(Setup { mass_kg, ..setup }));
        assert_eq!(
            store.draft().unwrap(),
            Some(SetupDraft { mass_kg, ..draft })
        );
    }
}
