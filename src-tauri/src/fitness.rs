//! The Fitness screen: every real ride with its figures and its training load. What is
//! made of them by day, month and year is up to the screen, which knows the rider's clock.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use ride_record::activity::Kind;
use ride_record::fitness::{
    From, Measured, Measures, Ridden, Rider, loads, measure_imported, threshold_bpm,
};
use ride_record::log::Ride;
use ride_record::rides::{self, Summary};
use serde::Serialize;
use tauri::State;
use tauri::ipc::Channel;

use crate::AppState;

#[derive(Debug, Serialize)]
pub struct FitnessRide {
    file: String,
    started_unix_ms: i64,
    duration_s: f64,
    distance_m: Option<f64>,
    climbing_m: Option<f64>,
    outdoor: bool,
    /// `None` with neither power nor heart rate to tell it by.
    load: Option<f64>,
    load_from: Option<From>,
    average_bpm: Option<f64>,
    highest_bpm: Option<u8>,
    /// How long there was a heart rate, which its average is over.
    heart_s: u32,
}

#[derive(Debug, Serialize)]
pub struct Fitness {
    /// Oldest first. No simulated or demo rides.
    rides: Vec<FitnessRide>,
    /// The heart rate that loads are worked out with: the rider's, or else a guess.
    threshold_bpm: Option<f64>,
}

fn words(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn fitness_of(
    state: &AppState,
    rider: Rider,
    now_unix_ms: i64,
    progress: &(dyn Fn(f64) + Sync),
) -> Result<Fitness, String> {
    // Two at once would read all the same rides.
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());

    let ours: BTreeMap<String, Ride> = rides::read_all_finished(&state.rides_dir())
        .into_iter()
        .filter(|(_, r)| !r.header.simulated && !r.header.demo)
        .collect();
    let history = state.history();
    let imported = history.all().map_err(words)?;
    let mut all: Vec<Summary> = ours
        .iter()
        .map(|(file, ride)| Summary::of(file.clone(), ride))
        .chain(imported.into_iter().map(Summary::from))
        .collect();
    all.sort_by_key(|r| r.started_unix_ms);

    let measure = |file: &str| match ours.get(file) {
        Some(ride) => Some(Measured::of_ride(ride)),
        None => measure_imported(&history, file),
    };
    let files: Vec<&str> = all.iter().map(|r| r.file.as_str()).collect();
    let mut measures = Measures::at(&state.data_dir.join("measured.sqlite")).map_err(words)?;
    let mut measured = measures.of(&files, measure, progress).map_err(words)?;

    let kind = |r: &Summary| r.imported.as_ref().map(|o| o.kind);
    let ridden: Vec<Ridden> = all
        .iter()
        .map(|r| Ridden {
            started_unix_ms: r.started_unix_ms,
            duration_s: r.duration_s,
            ftp_w: ours
                .get(&r.file)
                .and_then(|o| o.header.ftp_w)
                .map(f64::from),
            helped: kind(r) == Some(Kind::EBike),
            measured: measured.remove(&r.file).unwrap_or_default(),
        })
        .collect();
    let rider = Rider {
        threshold_bpm: rider.threshold_bpm.or_else(|| threshold_bpm(&ridden)),
        ..rider
    };
    let loads = loads(&ridden, rider, now_unix_ms);
    let rides = all.into_iter().zip(ridden).zip(loads);
    Ok(Fitness {
        rides: rides
            .map(|((r, ridden), load)| FitnessRide {
                outdoor: kind(&r).is_some_and(Kind::on_real_roads),
                file: r.file,
                started_unix_ms: r.started_unix_ms,
                duration_s: r.duration_s,
                distance_m: r.distance_m,
                climbing_m: r.climbing_m,
                load: load.map(|l| l.0),
                load_from: load.map(|l| l.1),
                average_bpm: ridden.measured.average_bpm(),
                highest_bpm: ridden.measured.highest_bpm,
                heart_s: ridden.measured.heart_s(),
            })
            .collect(),
        threshold_bpm: rider.threshold_bpm,
    })
}

/// Every ride, with what the rider has set of themselves. The first time all of them have
/// to be read, and `progress` is told of each percent.
#[tauri::command]
pub async fn fitness(
    threshold_bpm: Option<f64>,
    ftp_w: Option<f64>,
    progress: Channel<u8>,
    state: State<'_, AppState>,
) -> Result<Fitness, String> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let last = AtomicU8::new(u8::MAX);
        let on = |done: f64| {
            let now = (done * 100.0) as u8;
            if last.swap(now, Ordering::Relaxed) != now {
                // The screen may be gone.
                let _ = progress.send(now);
            }
        };
        let rider = Rider {
            threshold_bpm,
            ftp_w,
        };
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let now_unix_ms = now.map_or(0, |d| d.as_millis() as i64);
        fitness_of(&state, rider, now_unix_ms, &on)
    })
    .await
    .map_err(words)?
}

#[cfg(test)]
mod tests {
    use super::*;
    use ride_record::activity::Figures;
    use ride_record::history::{Imported, Origin};
    use ride_record::log::{Header, RideLog, Sample};

    #[test]
    fn real_rides_of_both_sorts_count_and_pretend_ones_do_not() {
        let dir = tempfile::tempdir().unwrap();
        let state = AppState::new(dir.path().into(), dir.path().join("exports")).unwrap();
        for (started_unix_ms, simulated, demo) in [
            (3_000, false, false),
            (4_000, true, false),
            (5_000, false, true),
        ] {
            let header = Header {
                started_unix_ms,
                simulated,
                demo,
                trainer: "t".into(),
                mass_kg: 85.0,
                feel_pct: 50.0,
                route: None,
                from_home: false,
                ghost: None,
                max_heart_bpm: None,
                ftp_w: Some(200),
            };
            let mut log = RideLog::create(&state.rides_dir(), &header).unwrap();
            for second in 1..=36 {
                let sample = Sample {
                    elapsed_s: f64::from(second),
                    position: [0.0, 0.0],
                    at_m: 0.0,
                    elevation_m: 0.0,
                    distance_m: 9.0,
                    speed_mps: 9.0,
                    power_w: 200.0,
                    cadence_rpm: 80.0,
                    grade_sent_pct: 0.0,
                    segment: 0,
                    forward: true,
                    connected: true,
                    heart_rate_bpm: Some(120),
                };
                log.append(&sample).unwrap();
            }
            log.finish().unwrap();
        }
        let ride = Imported {
            file: "1-garmin.listed".into(),
            started_unix_ms: 1_000,
            origin: Origin {
                kind: Kind::Outdoor,
                name: None,
                source: None,
            },
            figures: Figures {
                duration_s: 3600.0,
                average_heart_rate_bpm: Some(150.0),
                ..Figures::default()
            },
        };
        let history = state.history();
        history.adding().unwrap().add(&ride, None).unwrap();

        let of = |threshold_bpm| {
            let rider = Rider {
                threshold_bpm,
                ftp_w: None,
            };
            fitness_of(&state, rider, 10_000, &|_| {}).unwrap()
        };
        let all = of(Some(150.0));
        let told: Vec<_> = all
            .rides
            .iter()
            .map(|r| (r.outdoor, r.load.unwrap().round(), r.load_from.unwrap()))
            .collect();
        assert_eq!(
            told,
            [(true, 100.0, From::HeartRate), (false, 1.0, From::Power)]
        );
        assert_eq!(all.rides[1].highest_bpm, Some(120));
        // A guess, where the rider has not said.
        assert_eq!(of(None).threshold_bpm.unwrap().round(), 143.0);
    }
}
