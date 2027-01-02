//! Imported rides packed for a copy elsewhere: zips of a good many rides each, as years of
//! them are thousands of small files. A zip holds the rides' own files and a list with
//! their names and figures, which are in no file.
//!
//! A bundle never changes once made, and is known by the sum of its contents. Which rides
//! are in which is kept with the rides, so that each goes once, and one that came from
//! another computer is not sent back.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::io::{Cursor, Write};

use chrono::DateTime;
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

use crate::RecordError;
use crate::history::{History, Imported, NO_FILE, Span, ending};
use crate::import::{FILE_MOST, covered, up_to};
use crate::read::ENDINGS;

/// Files of about this much go into one, and take half of it. It is sent and fetched
/// whole, and from the start again if the connection drops.
const MOST: u64 = 32 << 20;
const LIST: &str = "rides.json";

/// Anything added later must be optional: older bundles lack it.
#[derive(Serialize, Deserialize)]
struct List {
    rides: Vec<Imported>,
}

/// Whether it is a name that this program gives a ride's file, and so safe as a path.
fn is_ours(file: &str) -> bool {
    let Some((stem, ending)) = file.split_once('.') else {
        return false;
    };
    stem.starts_with(|c: char| c.is_ascii_digit())
        && stem.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        && (ending == NO_FILE || ENDINGS.contains(&ending))
}

fn in_groups(rides: Vec<(Imported, u64)>, most: u64) -> Vec<Vec<Imported>> {
    let mut groups: Vec<Vec<Imported>> = Vec::new();
    let mut held = 0;
    for (ride, size) in rides {
        match groups.last_mut() {
            Some(group) if held + size <= most => {
                held += size;
                group.push(ride);
            }
            _ => {
                held = size;
                groups.push(vec![ride]);
            }
        }
    }
    groups
}

impl History {
    /// The list of which ride is in which bundle; `None` if nothing was ever brought in.
    fn bundled(&self) -> Result<Option<Connection>, RecordError> {
        let Some(db) = self.open()? else {
            return Ok(None);
        };
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS bundled (
                bundle TEXT NOT NULL,
                file TEXT NOT NULL,
                PRIMARY KEY (bundle, file)
             ) WITHOUT ROWID;",
        )?;
        Ok(Some(db))
    }

    fn by_bundle(&self) -> Result<BTreeMap<String, Vec<String>>, RecordError> {
        let mut all: BTreeMap<_, Vec<_>> = BTreeMap::new();
        if let Some(db) = self.bundled()? {
            let mut rows = db.prepare("SELECT bundle, file FROM bundled")?;
            for row in rows.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))? {
                let (bundle, file) = row?;
                all.entry(bundle).or_default().push(file);
            }
        }
        Ok(all)
    }

    /// Whether the ride's file is where it should be, if it has one.
    fn is_whole(&self, file: &str) -> bool {
        ending(file) == NO_FILE || self.dir.join(file).exists()
    }

    /// Bundles with nothing in them that is missing here.
    pub fn bundles_here(&self) -> Result<BTreeSet<String>, RecordError> {
        let rides: HashSet<String> = self.all()?.into_iter().map(|r| r.file).collect();
        // One that is not among the rides was left out on purpose.
        let fine = |file: &String| !rides.contains(file) || self.is_whole(file);
        let all = self.by_bundle()?.into_iter();
        Ok(all
            .filter(|(_, files)| files.iter().all(fine))
            .map(|(bundle, _)| bundle)
            .collect())
    }

    /// Rides that are in none of these bundles, oldest first, in groups of a size to
    /// [`pack`](Self::pack).
    pub fn unbundled(&self, there: &HashSet<String>) -> Result<Vec<Vec<Imported>>, RecordError> {
        let bundles = self.by_bundle()?;
        let sent: HashSet<&String> = bundles
            .iter()
            .filter(|(bundle, _)| there.contains(*bundle))
            .flat_map(|(_, files)| files)
            .collect();
        let left = self.all()?.into_iter().rev();
        let left = left.filter(|r| !sent.contains(&r.file) && self.is_whole(&r.file));
        let sized = left.map(|r| {
            let size = self.dir.join(&r.file).metadata().map_or(0, |m| m.len());
            (r, size)
        });
        Ok(in_groups(sized.collect(), MOST))
    }

    /// A bundle of these rides, and a name for it. The same rides make the same bundle.
    pub fn pack(&self, rides: &[Imported]) -> Result<(String, Vec<u8>), RecordError> {
        let list = List {
            rides: rides.to_vec(),
        };
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        let mut put = |name: &str, bytes: &[u8]| -> Result<(), RecordError> {
            zip.start_file(name, SimpleFileOptions::default())
                .map_err(std::io::Error::from)?;
            Ok(zip.write_all(bytes)?)
        };
        put(LIST, &serde_json::to_vec(&list)?)?;
        for ride in rides.iter().filter(|r| ending(&r.file) != NO_FILE) {
            put(&ride.file, &std::fs::read(self.dir.join(&ride.file))?)?;
        }
        let bytes = zip.finish().map_err(std::io::Error::from)?.into_inner();
        let day = |ride: Option<&Imported>| {
            let at = ride.and_then(|r| DateTime::from_timestamp_millis(r.started_unix_ms));
            at.unwrap_or_default().format("%Y-%m-%d").to_string()
        };
        let (from, to) = (day(rides.first()), day(rides.last()));
        let name = if from == to {
            format!("{from}.zip")
        } else {
            format!("{from} to {to}.zip")
        };
        Ok((name, bytes))
    }

    /// Remember that these are in a bundle. Best before it is sent: one that never
    /// arrives counts for nothing.
    pub fn note_bundle<'a>(
        &self,
        bundle: &str,
        files: impl IntoIterator<Item = &'a str>,
    ) -> Result<(), RecordError> {
        let Some(mut db) = self.bundled()? else {
            return Ok(());
        };
        let all = db.transaction()?;
        for file in files {
            all.execute(
                "INSERT OR IGNORE INTO bundled (bundle, file) VALUES (?1, ?2)",
                params![bundle, file],
            )?;
        }
        Ok(all.commit()?)
    }

    /// Keep the rides of a bundle that are not here, and say how many. Left out are those
    /// that are second recordings of rides here, which were at the times given.
    pub fn unpack(&self, bundle: &str, bytes: &[u8], here: &[Span]) -> Result<usize, RecordError> {
        let bad = |why: String| RecordError::Bundle(why);
        let mut zip = ZipArchive::new(Cursor::new(bytes)).map_err(|e| bad(e.to_string()))?;
        let mut file = |name: &str| {
            let file = zip.by_name(name).map_err(|e| bad(format!("{name}: {e}")))?;
            up_to(FILE_MOST, file).map_err(|e| bad(format!("{name}: {e}")))
        };
        let List { rides } = serde_json::from_slice(&file(LIST)?)?;
        if !rides.iter().all(|r| is_ours(&r.file)) {
            return Err(bad("it has files of other names".into()));
        }
        let known: HashSet<String> = self.all()?.into_iter().map(|r| r.file).collect();
        let adding = self.adding()?;
        let mut added = 0;
        for ride in &rides {
            let wanted = if known.contains(&ride.file) {
                !self.is_whole(&ride.file)
            } else {
                !covered(here.iter().copied(), ride.span())
            };
            if !wanted {
                continue;
            }
            if ending(&ride.file) == NO_FILE {
                adding.add(ride, None)?;
            } else {
                adding.add(ride, Some(&file(&ride.file)?))?;
            }
            added += 1;
        }
        self.note_bundle(bundle, rides.iter().map(|r| r.file.as_str()))?;
        Ok(added)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activity::{Figures, Kind};
    use crate::history::Origin;
    use crate::read::tests::fit_file;

    const T0: i64 = 1_700_000_000_000;
    const DAY: i64 = 86_400_000;

    fn ride(file: &str, day: i64) -> Imported {
        Imported {
            file: file.into(),
            started_unix_ms: T0 + day * DAY,
            origin: Origin {
                kind: Kind::EBike,
                name: Some("Ashby".into()),
                source: Some("Garmin".into()),
            },
            figures: Figures {
                duration_s: 600.0,
                distance_m: Some(5000.5),
                ..Figures::default()
            },
        }
    }

    fn history(dir: &tempfile::TempDir, rides: &[Imported]) -> History {
        let history = History::at(dir.path().join("history"));
        let adding = history.adding().unwrap();
        for r in rides {
            let bytes = fit_file(r.started_unix_ms, 20);
            let bytes = (ending(&r.file) != NO_FILE).then_some(&bytes[..]);
            adding.add(r, bytes).unwrap();
        }
        drop(adding);
        history
    }

    fn sums(all: &[&str]) -> HashSet<String> {
        all.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn rides_go_once_and_arrive_whole() {
        let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let all = [ride("1-a.fit", 0), ride("2-garmin.listed", 1)];
        let one = history(&a, &all);
        let groups = one.unbundled(&sums(&[])).unwrap();
        assert_eq!(groups, [all.to_vec()]);
        let (name, bytes) = one.pack(&groups[0]).unwrap();
        assert_eq!(name, "2023-11-14 to 2023-11-15.zip");
        assert_eq!(one.pack(&groups[0]).unwrap().1, bytes);
        one.note_bundle("x", groups[0].iter().map(|r| r.file.as_str()))
            .unwrap();
        // Noted, but it never arrived.
        assert_eq!(one.unbundled(&sums(&[])).unwrap().len(), 1);
        assert!(one.unbundled(&sums(&["x"])).unwrap().is_empty());

        // Somewhere nothing was ever brought in.
        let two = History::at(b.path().join("history"));
        assert!(two.unbundled(&sums(&["x"])).unwrap().is_empty());
        assert!(two.bundles_here().unwrap().is_empty());
        assert!(!b.path().join("history").exists());
        assert_eq!(two.unpack("x", &bytes, &[]).unwrap(), 2);
        assert_eq!(two.all().unwrap(), one.all().unwrap());
        assert!(two.read("1-a.fit").unwrap().1.is_some());
        assert_eq!(two.unpack("x", &bytes, &[]).unwrap(), 0);
        // And not sent back.
        assert!(two.unbundled(&sums(&["x"])).unwrap().is_empty());
        assert_eq!(two.bundles_here().unwrap(), ["x".to_string()].into());

        // A file that got lost comes back.
        std::fs::remove_file(b.path().join("history/1-a.fit")).unwrap();
        assert!(two.bundles_here().unwrap().is_empty());
        assert_eq!(two.unbundled(&sums(&[])).unwrap(), [vec![all[1].clone()]]);
        assert_eq!(two.unpack("x", &bytes, &[all[0].span()]).unwrap(), 1);
        assert!(two.read("1-a.fit").unwrap().1.is_some());
    }

    #[test]
    fn a_second_recording_of_a_ride_here_is_left_out_for_good() {
        let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let all = [ride("1-a.fit", 0), ride("2-b.fit", 1)];
        let (_, bytes) = history(&a, &all).pack(&all).unwrap();
        let two = History::at(b.path().join("history"));
        assert_eq!(two.unpack("x", &bytes, &[all[0].span()]).unwrap(), 1);
        assert_eq!(two.all().unwrap(), all[1..]);
        assert!(two.bundles_here().unwrap().contains("x"));
    }

    #[test]
    fn what_is_wrong_with_a_bundle_keeps_it_out() {
        let dir = tempfile::tempdir().unwrap();
        let history = History::at(dir.path().join("history"));
        assert!(history.unpack("x", b"rubbish", &[]).is_err());
        let zipped = |file: &str| {
            let rides = vec![ride(file, 0)];
            let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
            for (name, bytes) in [
                (LIST, serde_json::to_vec(&List { rides }).unwrap()),
                ("../1-a.fit", b"x".to_vec()),
            ] {
                zip.start_file(name, SimpleFileOptions::default()).unwrap();
                zip.write_all(&bytes).unwrap();
            }
            zip.finish().unwrap().into_inner()
        };
        // A name that leaves the folder, and a file that is not in there.
        for name in ["../1-a.fit", "1-a.fit"] {
            assert!(history.unpack("x", &zipped(name), &[]).is_err(), "{name}");
        }
        assert!(!dir.path().join("1-a.fit").exists());
        assert!(history.all().unwrap().is_empty());
        assert!(history.bundles_here().unwrap().is_empty());
        assert!(is_ours("1700000000-0a1b2c3d.fit") && is_ours("1-garmin.listed"));
        for name in ["", "a.fit", "1.fit/x", "1.ride", "1..fit", "1\\a.gpx", "1"] {
            assert!(!is_ours(name), "{name}");
        }
    }

    #[test]
    fn groups_are_of_a_size_to_send() {
        let sizes = |all: &[u64]| {
            let rides = all.iter().map(|s| (ride("1-a.fit", 0), *s)).collect();
            let groups = in_groups(rides, 10);
            groups.iter().map(Vec::len).collect::<Vec<_>>()
        };
        assert_eq!(sizes(&[4, 6, 1, 99, 0, 3]), [2, 1, 1, 2]);
        assert!(sizes(&[]).is_empty());
    }
}
