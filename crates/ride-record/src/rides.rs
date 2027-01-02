//! Rides on disk: what a crash left behind, and the figures for a ride.

use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::RecordError;
use crate::history::{Imported, Origin};
use crate::log::{Ride, RideLog, Sample, ends_finished};

/// Whether the rider rode from `a` to `b`. Skipping ahead, they move much
/// further than they ride.
fn rode(a: &Sample, b: &Sample) -> bool {
    let moved = (b.position[0] - a.position[0]).hypot(b.position[1] - a.position[1]);
    moved <= b.distance_m - a.distance_m + 25.0
}

/// Where a ride went, in pieces: one more each time the rider skipped ahead.
pub fn tracks(samples: &[Sample]) -> Vec<Vec<[f64; 2]>> {
    samples
        .chunk_by(rode)
        .map(|piece| piece.iter().map(|s| s.position).collect())
        .collect()
}

/// Every rise added up, but none where the rider skipped ahead.
pub(crate) fn climbing_m(samples: &[Sample]) -> f64 {
    samples
        .windows(2)
        .filter(|w| rode(&w[0], &w[1]))
        .map(|w| (w[1].elevation_m - w[0].elevation_m).max(0.0))
        .sum()
}

/// Average and highest heart rate, if there was any.
pub(crate) fn heart_rate(samples: &[Sample]) -> Option<(f64, u8)> {
    let bpm = || samples.iter().filter_map(|s| s.heart_rate_bpm);
    let max = bpm().max()?;
    Some((
        bpm().map(f64::from).sum::<f64>() / bpm().count() as f64,
        max,
    ))
}

/// The zone, 1 to 5, of a heart at `bpm`: a tenth of `max_bpm` each from half
/// of it up. Anything lower counts as the first, anything higher as the last.
pub fn heart_zone(bpm: u8, max_bpm: u8) -> usize {
    let tenths = usize::from(bpm) * 10 / usize::from(max_bpm.max(1));
    tenths.clamp(5, 9) - 4
}

/// Seconds in each zone, if the ride knows the rider's highest heart rate and
/// had a monitor.
pub fn zone_seconds(ride: &Ride) -> Option<[u32; 5]> {
    let max = ride.header.max_heart_bpm?;
    let mut seconds = [0; 5];
    // A sample is a second.
    for bpm in ride.samples.iter().filter_map(|s| s.heart_rate_bpm) {
        seconds[heart_zone(bpm, max) - 1] += 1;
    }
    (seconds != [0; 5]).then_some(seconds)
}

/// Weighted power: the steady power that would have been as hard as the ride.
/// Half-minute means, to the fourth power so that hard efforts count for more.
pub fn weighted_power_w(samples: &[Sample]) -> f64 {
    // A sample is a second.
    weighted_power(&samples.iter().map(|s| s.power_w).collect::<Vec<_>>())
}

/// The same from the watts of each second.
pub(crate) fn weighted_power(watts: &[f64]) -> f64 {
    // A ride shorter than that is one window.
    let window = watts.len().clamp(1, 30);
    let fourths: Vec<f64> = watts
        .windows(window)
        .map(|w| (w.iter().sum::<f64>() / window as f64).powi(4))
        .collect();
    (fourths.iter().sum::<f64>() / fourths.len().max(1) as f64).powf(0.25)
}

/// The figures for one ride. Those an imported ride did not record are `None`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Summary {
    /// File name within the rides folder; identifies the ride.
    pub file: String,
    pub started_unix_ms: i64,
    pub simulated: bool,
    pub demo: bool,
    pub trainer: String,
    pub duration_s: f64,
    pub distance_m: Option<f64>,
    pub climbing_m: Option<f64>,
    pub average_power_w: Option<f64>,
    /// Over the time a heart rate monitor was giving readings.
    pub average_heart_rate_bpm: Option<f64>,
    /// The saved GPX route followed, by name.
    pub route: Option<String>,
    /// For a ride brought in from elsewhere.
    pub imported: Option<Origin>,
}

impl From<Imported> for Summary {
    fn from(ride: Imported) -> Self {
        Self {
            file: ride.file,
            started_unix_ms: ride.started_unix_ms,
            simulated: false,
            demo: false,
            trainer: String::new(),
            duration_s: ride.figures.duration_s,
            distance_m: ride.figures.distance_m,
            climbing_m: ride.figures.climbing_m,
            average_power_w: ride.figures.average_power_w,
            average_heart_rate_bpm: ride.figures.average_heart_rate_bpm,
            route: None,
            imported: Some(ride.origin),
        }
    }
}

impl Summary {
    pub fn of(file: String, ride: &Ride) -> Self {
        let n = ride.samples.len().max(1) as f64;
        let last = ride.samples.last();
        Self {
            file,
            started_unix_ms: ride.header.started_unix_ms,
            simulated: ride.header.simulated,
            demo: ride.header.demo,
            trainer: ride.header.trainer.clone(),
            duration_s: last.map_or(0.0, |s| s.elapsed_s),
            distance_m: Some(last.map_or(0.0, |s| s.distance_m)),
            climbing_m: Some(climbing_m(&ride.samples)),
            average_power_w: Some(ride.samples.iter().map(|s| s.power_w).sum::<f64>() / n),
            average_heart_rate_bpm: heart_rate(&ride.samples).map(|(mean, _)| mean),
            route: ride.header.route.clone(),
            imported: None,
        }
    }

    pub fn read(path: &Path) -> Result<Self, RecordError> {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        Ok(Self::of(name.into_owned(), &Ride::read(path)?))
    }
}

/// Rides that never finished and that nobody is recording, newest first.
/// Files that cannot be read are left alone, and so are rides with nothing
/// in them.
pub fn unfinished(dir: &Path) -> Vec<Summary> {
    list(dir, false)
}

/// Completed rides, newest first.
pub fn finished(dir: &Path) -> Vec<Summary> {
    list(dir, true)
}

fn list(dir: &Path, want_finished: bool) -> Vec<Summary> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut found: Vec<Summary> = entries
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "ride"))
        .filter(|p| ends_finished(p).is_ok_and(|f| f == want_finished))
        .filter_map(|p| Summary::read(&p).ok())
        .filter(|s| s.distance_m.is_some_and(|m| m > 0.0))
        .collect();
    found.sort_by_key(|s| std::cmp::Reverse(s.started_unix_ms));
    found
}

/// The path of an unfinished ride by its file name. Only names that
/// [`unfinished`] lists are accepted, so a name can never leave the folder.
pub fn find_unfinished(dir: &Path, file: &str) -> Result<PathBuf, RecordError> {
    unfinished(dir)
        .iter()
        .find(|s| s.file == file)
        .map(|s| dir.join(&s.file))
        .ok_or(RecordError::NoSuchRide)
}

/// A completed ride by its file name, with the same care over names.
pub fn read_finished(dir: &Path, file: &str) -> Result<Ride, RecordError> {
    match finished(dir).iter().find(|s| s.file == file) {
        Some(s) => Ride::read(&dir.join(&s.file)),
        None => Err(RecordError::NoSuchRide),
    }
}

/// Every completed ride and its file name, oldest first.
pub fn read_all_finished(dir: &Path) -> Vec<(String, Ride)> {
    let mut all: Vec<_> = finished(dir)
        .into_iter()
        .filter_map(|s| Some((s.file.clone(), Ride::read(&dir.join(&s.file)).ok()?)))
        .collect();
    all.reverse();
    all
}

/// Delete rides made with the simulated bike. If any of `files` is a real ride, or not
/// a completed one, nothing is deleted.
pub fn delete_simulated(dir: &Path, files: &[String]) -> Result<(), RecordError> {
    let here = finished(dir);
    let simulated = |f: &String| here.iter().any(|s| s.simulated && s.file == *f);
    if !files.iter().all(simulated) {
        return Err(RecordError::NoSuchRide);
    }
    for file in files {
        std::fs::remove_file(dir.join(file))?;
    }
    Ok(())
}

/// Keep an unfinished ride as it stands.
pub fn save_unfinished(dir: &Path, file: &str) -> Result<Summary, RecordError> {
    let (log, _) = RideLog::resume(&find_unfinished(dir, file)?)?;
    Summary::read(&log.finish()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::log::Header;
    use crate::log::tests::{header, sample};

    fn crashed(dir: &Path, started_unix_ms: i64, seconds: u32) {
        let header = Header {
            started_unix_ms,
            ..header()
        };
        let mut log = RideLog::create(dir, &header).unwrap();
        (1..=seconds).for_each(|i| log.append(&sample(i)).unwrap());
    }

    #[test]
    fn only_simulated_rides_can_be_deleted() {
        let dir = tempfile::tempdir().unwrap();
        for (started_unix_ms, simulated) in [(1, true), (2, true), (3, false)] {
            let header = Header {
                started_unix_ms,
                simulated,
                ..header()
            };
            let mut log = RideLog::create(dir.path(), &header).unwrap();
            log.append(&sample(5)).unwrap();
            log.finish().unwrap();
        }
        let delete = |files: &[&str]| {
            let files: Vec<_> = files.iter().map(|f| f.to_string()).collect();
            delete_simulated(dir.path(), &files)
        };
        assert!(delete(&["1.ride", "3.ride"]).is_err());
        assert!(delete(&["../x.ride"]).is_err());
        assert_eq!(finished(dir.path()).len(), 3);
        delete(&["1.ride", "2.ride"]).unwrap();
        let left: Vec<_> = finished(dir.path()).into_iter().map(|s| s.file).collect();
        assert_eq!(left, ["3.ride"]);
    }

    #[test]
    fn summary_adds_up() {
        let dir = tempfile::tempdir().unwrap();
        crashed(dir.path(), 1, 101);
        let s = &unfinished(dir.path())[0];
        assert_eq!(s.duration_s, 101.0);
        assert_eq!(s.distance_m, Some(505.0));
        assert!((s.climbing_m.unwrap() - 10.0).abs() < 1e-6);
        assert!((s.average_power_w.unwrap() - 200.0).abs() < 1e-9);
        assert_eq!(s.average_heart_rate_bpm, Some(140.0));
    }

    #[test]
    fn lists_crashed_rides_newest_first_and_saves_them() {
        let dir = tempfile::tempdir().unwrap();
        crashed(dir.path(), 1, 10);
        crashed(dir.path(), 2, 20);
        crashed(dir.path(), 3, 0);
        std::fs::write(dir.path().join("junk.ride"), b"not a ride").unwrap();
        let names: Vec<_> = unfinished(dir.path()).into_iter().map(|s| s.file).collect();
        assert_eq!(names, ["2.ride", "1.ride"]);

        let saved = save_unfinished(dir.path(), "2.ride").unwrap();
        assert_eq!(saved.duration_s, 20.0);
        assert_eq!(unfinished(dir.path()).len(), 1);
        assert_eq!(finished(dir.path()), [saved]);
        assert_eq!(
            read_finished(dir.path(), "2.ride").unwrap().samples.len(),
            20
        );
        assert!(read_finished(dir.path(), "1.ride").is_err());
        assert!(save_unfinished(dir.path(), "2.ride").is_err());
        assert!(find_unfinished(dir.path(), "../1.ride").is_err());
    }

    #[test]
    fn a_hill_skipped_is_not_a_hill_climbed() {
        let mut samples: Vec<_> = (1..=100).map(sample).collect();
        let climbed = climbing_m(&samples);
        for s in &mut samples[50..] {
            s.position[1] += 800.0;
            s.elevation_m += 60.0;
        }
        assert!((climbing_m(&samples) - climbed).abs() < 0.11);
        assert_eq!(
            tracks(&samples).iter().map(Vec::len).collect::<Vec<_>>(),
            [50, 50]
        );
    }

    #[test]
    fn zones_are_tenths_of_the_highest_heart_rate() {
        let zones = [40, 100, 119, 120, 140, 160, 179, 180, 210].map(|b| heart_zone(b, 200));
        assert_eq!(zones, [1, 1, 1, 2, 3, 4, 4, 5, 5]);

        let dir = tempfile::tempdir().unwrap();
        crashed(dir.path(), 1, 100);
        let mut ride = Ride::read(&dir.path().join("1.ride")).unwrap();
        assert_eq!(zone_seconds(&ride), None);
        // 140 bpm, bar every fifth second without a reading.
        ride.header.max_heart_bpm = Some(200);
        assert_eq!(zone_seconds(&ride), Some([0, 0, 80, 0, 0]));
    }

    #[test]
    fn hard_efforts_raise_the_weighted_power() {
        let ride = |watts: &dyn Fn(u32) -> f64, seconds: u32| {
            let samples: Vec<_> = (0..seconds)
                .map(|i| Sample {
                    power_w: watts(i),
                    ..sample(i + 1)
                })
                .collect();
            weighted_power_w(&samples)
        };
        assert!((ride(&|_| 200.0, 3600) - 200.0).abs() < 1e-9);
        assert!((ride(&|_| 200.0, 10) - 200.0).abs() < 1e-9);
        assert_eq!(ride(&|_| 200.0, 0), 0.0);
        // Ten minutes at 100 W and ten at 300 W: the fourth root of the mean
        // of the fourth powers is 253 W, where the plain average is 200 W.
        let mixed = ride(&|i| if i / 600 % 2 == 0 { 100.0 } else { 300.0 }, 7200);
        assert!((mixed - 253.0).abs() < 2.0, "{mixed}");
        // Swings of a few seconds are smoothed away.
        let quick = ride(&|i| if i % 2 == 0 { 100.0 } else { 300.0 }, 3600);
        assert!((quick - 200.0).abs() < 0.1, "{quick}");
    }

    #[test]
    fn no_folder_means_no_rides() {
        assert!(unfinished(Path::new("does/not/exist")).is_empty());
    }
}
