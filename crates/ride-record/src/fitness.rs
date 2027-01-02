//! How hard each ride was, for the Fitness screen: its training load, where an hour as hard
//! as can be kept up for an hour is 100.
//!
//! Load comes from power if it was measured, else from heart rate. What is measured of a
//! ride never changes, so it is kept ([`Measures`]); the loads are worked out from it
//! afresh each time, as they hang on what is known of the rider.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

use crate::RecordError;
use crate::activity::{Activity, Figures};
use crate::history::History;
use crate::log::Ride;
use crate::rides::weighted_power;

/// Raise when [`Measured`] changes, and all are made again.
const REVISION: i64 = 1;
/// The length of the effort that tells what could be kept up for an hour, seconds,
const EFFORT_S: usize = 20 * 60;
/// and the share of it that could.
const HOUR_SHARE: f64 = 0.95;
/// A heart rate counts as the highest once held this long: less is a strap slipping.
const HELD_S: usize = 5;
/// No heart beats faster, nor does a rider's legs give more.
const MOST_BPM: f64 = 220.0;
const MOST_W: f64 = 2500.0;
/// How long an FTP holds good, and a best effort tells it, if enough rides had power.
const YEAR_MS: i64 = 365 * 24 * 60 * 60 * 1000;
const ENOUGH: usize = 5;

/// What a ride tells of the rider, whoever that is.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Measured {
    /// Seconds at each heart rate.
    beats: BTreeMap<u8, u32>,
    pub highest_bpm: Option<u8>,
    /// The means of the best 20 minutes.
    effort_bpm: Option<f64>,
    effort_w: Option<f64>,
    weighted_w: Option<f64>,
    /// Seconds with a power.
    power_s: u32,
}

/// The highest mean of so many values in a row.
fn best(values: &[f64], long: usize) -> Option<f64> {
    if values.len() < long {
        return None;
    }
    let mut sum: f64 = values[..long].iter().sum();
    let mut top = sum;
    for (new, old) in values[long..].iter().zip(values) {
        sum += new - old;
        top = top.max(sum);
    }
    Some(top / long as f64)
}

/// The highest value that so many in a row all reach.
fn held(values: &[f64], long: usize) -> Option<f64> {
    let lows = values.windows(long);
    lows.map(|w| w.iter().copied().fold(f64::MAX, f64::min))
        .reduce(f64::max)
}

impl Measured {
    /// From the heart rate and power of each second of riding.
    fn of(seconds: impl Iterator<Item = (Option<f64>, Option<f64>)>) -> Self {
        let (mut bpm, mut watts, mut power_s) = (Vec::new(), Vec::new(), 0);
        for (heart, power) in seconds {
            bpm.extend(heart.filter(|b| (1.0..=MOST_BPM).contains(b)));
            let power = power.filter(|w| (0.0..=MOST_W).contains(w));
            power_s += u32::from(power.is_some());
            watts.push(power.unwrap_or(0.0));
        }
        let mut beats = BTreeMap::new();
        for b in &bpm {
            *beats.entry(b.round() as u8).or_default() += 1;
        }
        let powered = power_s > 0;
        Self {
            beats,
            highest_bpm: held(&bpm, HELD_S).map(|b| b.round() as u8),
            effort_bpm: best(&bpm, EFFORT_S),
            effort_w: best(&watts, EFFORT_S).filter(|_| powered),
            weighted_w: powered.then(|| weighted_power(&watts)),
            power_s,
        }
    }

    pub fn of_ride(ride: &Ride) -> Self {
        let samples = ride.samples.iter();
        Self::of(samples.map(|s| (s.heart_rate_bpm.map(f64::from), Some(s.power_w))))
    }

    pub fn of_activity(activity: &Activity) -> Self {
        let seconds = activity.seconds.iter();
        Self::of(seconds.map(|r| (r.heart_rate_bpm, r.power_w)))
    }

    /// Of a ride known only by its figures: as if it was steady.
    fn of_figures(f: &Figures) -> Self {
        let steady = Self::of(
            std::iter::once((f.average_heart_rate_bpm, f.average_power_w))
                .cycle()
                .take(f.duration_s as usize),
        );
        Self {
            highest_bpm: None,
            ..steady
        }
    }

    /// Seconds with a heart rate.
    pub fn heart_s(&self) -> u32 {
        self.beats.values().sum()
    }

    pub fn average_bpm(&self) -> Option<f64> {
        let sum: f64 = self
            .beats
            .iter()
            .map(|(b, s)| f64::from(*b) * f64::from(*s))
            .sum();
        (!self.beats.is_empty()).then(|| sum / f64::from(self.heart_s()))
    }

    /// The load of a heart that could keep up `threshold` for an hour. Power goes up in a
    /// line with heart rate, from none at about half of that, and load with its square:
    /// which comes within a few of the loads TrainingPeaks gives to each of its zones.
    fn heart_load(&self, threshold: f64) -> f64 {
        let hard = |bpm: u8| (2.0 * f64::from(bpm) / threshold - 1.0).max(0.0).powi(2);
        let all = self.beats.iter().map(|(b, s)| hard(*b) * f64::from(*s));
        all.sum::<f64>() / 36.0
    }
}

/// A ride to work out the load of.
#[derive(Clone, Debug)]
pub struct Ridden {
    pub started_unix_ms: i64,
    pub duration_s: f64,
    /// The FTP set when it was ridden.
    pub ftp_w: Option<f64>,
    /// A motor helped, so its power says nothing of the rider's best.
    pub helped: bool,
    pub measured: Measured,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum From {
    Power,
    HeartRate,
}

/// The heart rate that could be kept up for an hour, going by the hardest rides. With
/// years of them, the very highest few are left out, as some will be a faulty strap.
pub fn threshold_bpm(rides: &[Ridden]) -> Option<f64> {
    let mut efforts: Vec<f64> = rides.iter().filter_map(|r| r.measured.effort_bpm).collect();
    efforts.sort_by(|a, b| b.total_cmp(a));
    efforts.get(efforts.len() / 100).map(|b| b * HOUR_SHARE)
}

/// What is known of the rider today.
#[derive(Clone, Copy, Debug, Default)]
pub struct Rider {
    pub threshold_bpm: Option<f64>,
    pub ftp_w: Option<f64>,
}

/// The FTP when one of these was ridden, going by the best effort of the year up to it. A
/// low guess if none of them was a hard one, so `None` unless a good few had power.
fn guessed_ftp(rides: &[Ridden], i: usize) -> Option<f64> {
    let since = rides[i].started_unix_ms - YEAR_MS;
    let lately = rides[..=i].iter().rev();
    let efforts: Vec<f64> = lately
        .take_while(|r| r.started_unix_ms >= since)
        .filter(|r| !r.helped)
        .filter_map(|r| r.measured.effort_w)
        .collect();
    let best = efforts.iter().copied().reduce(f64::max)?;
    (efforts.len() >= ENOUGH).then_some(best * HOUR_SHARE)
}

/// The load of each ride, and what it came from. `rides` are in order, oldest first.
///
/// Power is best, but only with the right FTP: the one set when it was ridden, or today's
/// for the last year. Without, heart rate does better than an FTP that is a guess, which
/// on a real rider's years made rides out to be up to twice as hard.
pub fn loads(rides: &[Ridden], rider: Rider, now_unix_ms: i64) -> Vec<Option<(f64, From)>> {
    let load = |(i, ride): (usize, &Ridden)| {
        let m = &ride.measured;
        let from_power = |ftp: Option<f64>| {
            // Power for a part of it only is no measure of the whole.
            let whole = f64::from(m.power_s) >= 0.9 * ride.duration_s && !ride.helped;
            let hard = m.weighted_w.filter(|_| whole)? / ftp.filter(|w| *w > 0.0)?;
            Some((ride.duration_s / 36.0 * hard * hard, From::Power))
        };
        let from_heart = || {
            // What is missing of this can be made up, if it is not too much.
            let known = f64::from(m.heart_s());
            let enough = known > 0.0 && known >= 0.5 * ride.duration_s;
            let load = m.heart_load(rider.threshold_bpm.filter(|_| enough)?);
            Some((load * ride.duration_s / known, From::HeartRate))
        };
        let lately = now_unix_ms - ride.started_unix_ms < YEAR_MS;
        from_power(ride.ftp_w.or(rider.ftp_w.filter(|_| lately)))
            .or_else(from_heart)
            .or_else(|| from_power(guessed_ftp(rides, i).or(rider.ftp_w)))
    };
    rides.iter().enumerate().map(load).collect()
}

/// What was measured of each ride, kept so that years of them are read only once. It can
/// be deleted: it is then made again.
pub struct Measures {
    db: Connection,
}

impl Measures {
    pub fn at(path: &Path) -> Result<Self, RecordError> {
        let db = Connection::open(path)?;
        db.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             CREATE TABLE IF NOT EXISTS measured (
                file TEXT PRIMARY KEY,
                revision INTEGER NOT NULL,
                json TEXT NOT NULL
             );",
        )?;
        Ok(Self { db })
    }

    /// Of every one of these files, measuring those not yet known with `measure`, several at
    /// once. One it cannot read counts as having nothing measured, and is tried again next time.
    pub fn of(
        &mut self,
        files: &[&str],
        measure: impl Fn(&str) -> Option<Measured> + Sync,
        progress: &(dyn Fn(f64) + Sync),
    ) -> Result<BTreeMap<String, Measured>, RecordError> {
        let mut known = BTreeMap::new();
        {
            let mut rows = self
                .db
                .prepare("SELECT file, json FROM measured WHERE revision = ?1")?;
            for row in rows.query_map([REVISION], |r| Ok((r.get(0)?, r.get::<_, String>(1)?)))? {
                let (file, json) = row?;
                if let Ok(measured) = serde_json::from_str(&json) {
                    known.insert(file, measured);
                }
            }
        }
        let new: Vec<&str> = files
            .iter()
            .copied()
            .filter(|f| !known.contains_key(*f))
            .collect();
        if new.is_empty() {
            return Ok(known);
        }
        let workers = std::thread::available_parallelism().map_or(2, |n| n.get().clamp(2, 8));
        let (next, done) = (AtomicUsize::new(0), Mutex::new(Vec::new()));
        std::thread::scope(|scope| {
            for _ in 0..workers {
                scope.spawn(|| {
                    while let Some(file) = new.get(next.fetch_add(1, Ordering::Relaxed)) {
                        // A reader that chokes on one file must not lose the rest.
                        let read = std::panic::AssertUnwindSafe(|| measure(file));
                        let measured = std::panic::catch_unwind(read).ok().flatten();
                        let mut done = done.lock().unwrap();
                        done.push((file.to_string(), measured));
                        progress(done.len() as f64 / new.len() as f64);
                    }
                });
            }
        });
        let all = self.db.transaction()?;
        for (file, measured) in done.into_inner().unwrap() {
            let Some(measured) = measured else { continue };
            all.execute(
                "INSERT OR REPLACE INTO measured (file, revision, json) VALUES (?1, ?2, ?3)",
                params![file, REVISION, serde_json::to_string(&measured)?],
            )?;
            known.insert(file, measured);
        }
        all.commit()?;
        Ok(known)
    }
}

/// Measure a ride that was brought in.
pub fn measure_imported(history: &History, file: &str) -> Option<Measured> {
    let (ride, activity) = history.read(file).ok()?;
    Some(match activity {
        Some(activity) => Measured::of_activity(&activity),
        None => Measured::of_figures(&ride.figures),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: i64 = 86_400_000;
    const NOW: i64 = 1_800_000_000_000;

    fn steady(seconds: usize, bpm: Option<f64>, watts: Option<f64>) -> Measured {
        Measured::of(std::iter::repeat_n((bpm, watts), seconds))
    }

    fn ride(days_ago: i64, measured: Measured) -> Ridden {
        Ridden {
            started_unix_ms: NOW - days_ago * DAY,
            duration_s: 3600.0,
            ftp_w: None,
            helped: false,
            measured,
        }
    }

    fn of(rides: &[Ridden], threshold_bpm: Option<f64>, ftp_w: Option<f64>) -> Vec<(i64, From)> {
        let rider = Rider {
            threshold_bpm,
            ftp_w,
        };
        let all = loads(rides, rider, NOW).into_iter();
        all.map(|l| l.map_or((-1, From::Power), |(n, from)| (n.round() as i64, from)))
            .collect()
    }

    #[test]
    fn an_hour_as_hard_as_can_be_is_a_hundred() {
        let hour = |bpm, watts| [ride(1, steady(3600, bpm, watts))];
        let both = (Some(160.0), Some(250.0));
        assert_eq!(
            of(&hour(both.0, both.1), Some(160.0), Some(250.0)),
            [(100, From::Power)]
        );
        assert_eq!(
            of(&hour(both.0, None), Some(160.0), Some(250.0)),
            [(100, From::HeartRate)]
        );
        assert_eq!(
            of(&hour(Some(70.0), None), Some(160.0), None),
            [(0, From::HeartRate)]
        );
        // Two hours at 60 %.
        let mut easy = ride(1, steady(7200, None, Some(150.0)));
        easy.duration_s = 7200.0;
        assert_eq!(of(&[easy], None, Some(250.0)), [(72, From::Power)]);
        assert_eq!(of(&hour(None, None), Some(160.0), Some(250.0))[0].0, -1);
        assert_eq!(of(&hour(Some(150.0), None), None, None)[0].0, -1);
    }

    #[test]
    fn power_counts_only_with_an_ftp_that_is_known() {
        let hour = || steady(3600, Some(160.0), Some(200.0));
        let old = ride(800, hour());
        let set = Ridden {
            ftp_w: Some(200.0),
            ..old.clone()
        };
        let helped = Ridden {
            helped: true,
            ..ride(1, hour())
        };
        let rides = [old, set, ride(300, hour()), helped];
        assert_eq!(
            of(&rides, Some(160.0), Some(400.0)),
            [
                (100, From::HeartRate),
                (100, From::Power),
                (25, From::Power),
                (100, From::HeartRate)
            ]
        );
    }

    #[test]
    fn with_power_alone_the_ftp_is_guessed_from_the_year_before() {
        let mut rides: Vec<_> = (0..6)
            .map(|i| ride(900 - i, steady(3600, None, Some(190.0))))
            .collect();
        rides.insert(0, ride(1400, steady(3600, None, Some(900.0))));
        // 190 W for 20 minutes is an FTP of 180.5, but four rides are not enough to say.
        let all = of(&rides, None, None);
        let want = (100.0 / 0.95_f64.powi(2)).round() as i64;
        assert_eq!(
            all.iter().map(|l| l.0).collect::<Vec<_>>(),
            [-1, -1, -1, -1, -1, want, want]
        );
    }

    #[test]
    fn a_strap_that_slips_sets_no_record() {
        let beats = (0..1300).map(|i| match i {
            50..53 => 210.0,
            60 => 250.0,
            100..110 => 181.0,
            _ => 150.0,
        });
        let m = Measured::of(beats.map(|b| (Some(b), None)));
        assert_eq!(m.highest_bpm, Some(181));
        assert_eq!((m.heart_s(), m.power_s), (1299, 0));
        assert!((150.0..151.0).contains(&m.average_bpm().unwrap()));
        assert_eq!(Measured::of(std::iter::empty()), Measured::default());
    }

    #[test]
    fn the_hardest_rides_give_the_threshold() {
        let of = |bpm: &[f64]| {
            let rides: Vec<_> = bpm
                .iter()
                .map(|b| ride(1, steady(1200, Some(*b), None)))
                .collect();
            threshold_bpm(&rides).map(|b| b.round())
        };
        assert_eq!(of(&[100.0, 180.0, 160.0]), Some(171.0));
        assert_eq!(of(&[]), None);
        // One of many with a faulty strap is left out.
        let mut many = vec![160.0; 120];
        many.push(219.0);
        assert_eq!(of(&many), Some(152.0));
        assert_eq!(
            threshold_bpm(&[ride(1, steady(1199, Some(150.0), None))]),
            None
        );
    }

    #[test]
    fn rides_are_measured_once() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("m.sqlite");
        let asked = AtomicUsize::new(0);
        let measure = |file: &str| {
            asked.fetch_add(1, Ordering::Relaxed);
            assert!(file != "panics");
            (file != "bad").then(|| steady(1300, Some(150.0), Some(200.0)))
        };
        let go = |files: &[&str]| {
            let got = Measures::at(&path).unwrap().of(files, measure, &|_| {});
            (got.unwrap().len(), asked.swap(0, Ordering::Relaxed))
        };
        assert_eq!(go(&["a", "b", "bad", "panics"]), (2, 4));
        assert_eq!(go(&["a", "b", "c", "bad"]), (3, 2));
        assert_eq!(go(&["a"]), (3, 0));
        let kept = Measures::at(&path)
            .unwrap()
            .of(&["a"], |_| None, &|_| {})
            .unwrap();
        assert_eq!(kept["a"], steady(1300, Some(150.0), Some(200.0)));
    }

    #[test]
    fn a_ride_with_no_file_counts_as_steady() {
        let m = Measured::of_figures(&Figures {
            duration_s: 3600.0,
            average_heart_rate_bpm: Some(140.0),
            ..Figures::default()
        });
        assert_eq!((m.average_bpm(), m.highest_bpm), (Some(140.0), None));
        assert_eq!(
            of(&[ride(1, m)], Some(140.0), None),
            [(100, From::HeartRate)]
        );
    }
}
