//! Rides recorded elsewhere: bringing them in, and what the screens show of them.
//! `ride-record` does the reading and the keeping.

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use ride_data::coords::wgs84_to_bng;
use ride_record::activity::{Activity, Reading, mean};
use ride_record::history::{History, Span, span};
use ride_record::import::{Found, ImportError, Look, look};
use ride_record::read::{ENDINGS, metres};
use ride_record::rides::{self, Summary};
use serde::Serialize;
use tauri::ipc::Channel;
use tauri::{State, WebviewWindow};
use tauri_plugin_dialog::DialogExt;

use crate::AppState;
use crate::routes::{GRAPH_POINTS, GraphPoint, RideDetail};

/// Further apart than this from one second to the next, the device lost its place.
const LOST_M: f64 = 200.0;

/// An import under way.
#[derive(Default)]
pub struct Importing {
    stop: AtomicBool,
    /// What was found, until the rider says yes to it.
    found: Mutex<Option<Look>>,
}

/// How far it has got, percent. Sent first when reading begins, as the rider may
/// take a while to pick.
#[derive(Clone, Serialize)]
pub struct Percent(u8);

fn words(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// When each ride was that is here already, simulated ones aside.
pub fn here(state: &AppState) -> Result<Vec<Span>, String> {
    let imported = state.history().all().map_err(words)?;
    let ours = rides::finished(&state.rides_dir()).into_iter();
    Ok(ours
        .filter(|r| !r.simulated && !r.demo)
        .map(|r| span(r.started_unix_ms, r.duration_s))
        .chain(imported.iter().map(|r| r.span()))
        .collect())
}

/// Do `work` off the main thread, telling the screen of each percent and stopping when
/// the rider says.
async fn watched<T: Send + 'static>(
    state: &AppState,
    progress: Channel<Percent>,
    work: impl FnOnce(&AppState, &dyn Fn(f64) -> bool) -> T + Send + 'static,
) -> Result<T, String> {
    let state = state.clone();
    state.importing.stop.store(false, Ordering::Relaxed);
    tauri::async_runtime::spawn_blocking(move || {
        let last = std::cell::Cell::new(None);
        let on = |done: f64| {
            let now = (done * 100.0) as u8;
            if last.replace(Some(now)) != Some(now) {
                // The screen may be gone; the work is still wanted.
                let _ = progress.send(Percent(now));
            }
            !state.importing.stop.load(Ordering::Relaxed)
        };
        work(&state, &on)
    })
    .await
    .map_err(words)
}

/// Let the rider pick the zip from Garmin, or rides by themselves, and see what is in
/// them. `None` if they pick nothing or stop it.
#[tauri::command]
pub async fn import_look(
    window: WebviewWindow,
    progress: Channel<Percent>,
    state: State<'_, AppState>,
) -> Result<Option<Found>, String> {
    let endings: Vec<&str> = ["zip"].into_iter().chain(ENDINGS).collect();
    let dialog = window.dialog().file().set_parent(&window);
    let dialog = dialog.add_filter("Rides", &endings);
    let picked = tauri::async_runtime::spawn_blocking(move || dialog.blocking_pick_files());
    let Some(picked) = picked.await.map_err(words)? else {
        return Ok(None);
    };
    let picked: Vec<PathBuf> = picked
        .into_iter()
        .map(|p| p.into_path().map_err(words))
        .collect::<Result<_, _>>()?;
    let looked = watched(&state, progress, move |state, on| {
        look(picked, &here(state)?, on)
            .map(Some)
            .or_else(|e| match e {
                ImportError::Stopped => Ok(None),
                e => Err(words(e)),
            })
    });
    let looked = looked.await??;
    let found = looked.as_ref().map(|l| l.found.clone());
    *state.importing.found.lock().unwrap() = looked;
    Ok(found)
}

/// Bring in what was found, and say how many rides that was.
#[tauri::command]
pub async fn import_rides(
    progress: Channel<Percent>,
    state: State<'_, AppState>,
) -> Result<usize, String> {
    let found = state.importing.found.lock().unwrap().take();
    let found = found.ok_or("choose the file again")?;
    let brought = watched(&state, progress, move |state, on| {
        found.bring_in(&state.history(), on).map_err(words)
    });
    let brought = brought.await?;
    state.backup.soon();
    brought
}

#[tauri::command]
pub fn import_stop(state: State<'_, AppState>) {
    state.importing.stop.store(true, Ordering::Relaxed);
}

/// Whether this names a ride brought in, rather than one of Trundle's own.
pub fn is_imported(file: &str) -> bool {
    !file.ends_with(".ride")
}

pub fn detail(state: &AppState, file: &str) -> Result<RideDetail, String> {
    let (ride, activity) = state.history().read(file).map_err(words)?;
    Ok(detail_of(ride.into(), activity.as_ref()))
}

fn detail_of(summary: Summary, activity: Option<&Activity>) -> RideDetail {
    let seconds = activity.map_or(&[][..], |a| &a.seconds);
    let graph = graph(seconds);
    let top = |all: &mut dyn Iterator<Item = f64>| all.reduce(f64::max);
    let recorded = top(&mut seconds.iter().filter_map(|r| r.speed_mps));
    RideDetail {
        average_speed_mps: summary.distance_m.map(|m| m / summary.duration_s.max(1.0)),
        max_speed_mps: recorded.or_else(|| top(&mut graph.iter().filter_map(|p| p.speed_mps))),
        max_power_w: top(&mut seconds.iter().filter_map(|r| r.power_w)),
        weighted_power_w: activity.and_then(Activity::weighted_power_w),
        ftp_w: None,
        average_cadence_rpm: mean(
            seconds
                .iter()
                .filter_map(|r| r.cadence_rpm)
                .filter(|c| *c > 0.0),
        ),
        max_heart_rate_bpm: top(&mut seconds.iter().filter_map(|r| r.heart_rate_bpm))
            .map(|bpm| bpm as u8),
        zone_seconds: None,
        line: graph.iter().filter_map(|p| p.at).collect(),
        graph,
        summary,
    }
}

fn graph(seconds: &[Reading]) -> Vec<GraphPoint> {
    let size = seconds.len().div_ceil(GRAPH_POINTS).max(1);
    let mut before: Option<f64> = None;
    seconds
        .chunks(size)
        .enumerate()
        .map(|(i, piece)| {
            let of = |of: fn(&Reading) -> Option<f64>| mean(piece.iter().filter_map(of));
            let last = |of: fn(&Reading) -> Option<f64>| piece.iter().rev().find_map(of);
            let distance_m = last(|r| r.distance_m);
            let gone = distance_m.zip(before).map(|(now, before)| now - before);
            before = distance_m.or(before);
            GraphPoint {
                time_s: (i * size + piece.len() - 1) as f64,
                distance_m,
                at: piece.iter().rev().find_map(|r| r.at),
                height_m: last(|r| r.height_m),
                speed_mps: of(|r| r.speed_mps).or(gone.map(|m| m.max(0.0) / piece.len() as f64)),
                power_w: of(|r| r.power_w),
                cadence_rpm: of(|r| r.cadence_rpm),
                heart_rate_bpm: of(|r| r.heart_rate_bpm),
            }
        })
        .collect()
}

/// Where a ride went, in pieces, `[lon, lat]`. `None` for one on no real roads.
pub fn track(state: &AppState, file: &str) -> Result<Option<Vec<Vec<[f64; 2]>>>, String> {
    let (ride, activity) = state.history().read(file).map_err(words)?;
    let Some(activity) = activity.filter(|_| ride.origin.kind.on_real_roads()) else {
        return Ok(None);
    };
    let places: Vec<_> = activity.seconds.iter().filter_map(|r| r.at).collect();
    Ok((!places.is_empty()).then(|| pieces(&places)))
}

fn pieces(places: &[[f64; 2]]) -> Vec<Vec<[f64; 2]>> {
    places
        .chunk_by(|a, b| metres(*a, *b) < LOST_M)
        .map(<[_]>::to_vec)
        .collect()
}

/// In BNG metres. Places out of Great Britain count as somewhere off every map.
pub fn on_the_grid(track: &[Vec<[f64; 2]>]) -> Vec<[f64; 2]> {
    let grid = |[lon, lat]: [f64; 2]| {
        wgs84_to_bng(lat, lon).map_or([f64::MAX; 2], |(east, north)| [east, north])
    };
    track.iter().flatten().map(|p| grid(*p)).collect()
}

impl AppState {
    pub fn history(&self) -> History {
        History::at(self.data_dir.join("history"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ride_record::activity::{Figures, Kind, Totals, What};
    use ride_record::history::{Imported, Origin};

    fn imported() -> Imported {
        Imported {
            file: "1.fit".into(),
            started_unix_ms: 1_700_000_000_000,
            origin: Origin {
                kind: Kind::Outdoor,
                name: None,
                source: None,
            },
            figures: Figures::default(),
        }
    }

    #[test]
    fn what_was_not_recorded_is_left_out_of_the_detail() {
        let second = |i: i64| Reading {
            unix_s: 1_700_000_000 + i,
            distance_m: Some(6.0 * i as f64),
            heart_rate_bpm: Some(120.0 + (i % 2) as f64),
            ..Reading::default()
        };
        let what = What::Ride(Kind::Outdoor);
        let a = Activity::new(what, (0..1200).map(second).collect(), Totals::default()).unwrap();
        let d = detail_of(imported().into(), Some(&a));
        assert_eq!(d.graph.len(), GRAPH_POINTS);
        assert_eq!((d.max_power_w, d.weighted_power_w), (None, None));
        assert_eq!(
            (d.average_cadence_rpm, d.max_heart_rate_bpm),
            (None, Some(121))
        );
        // Not recorded, but plain from the distance.
        assert!((d.max_speed_mps.unwrap() - 6.0).abs() < 1e-9);
        let last = &d.graph[GRAPH_POINTS - 1];
        assert_eq!((last.time_s, last.distance_m), (1199.0, Some(7194.0)));
        assert_eq!((last.at, last.height_m, last.power_w), (None, None, None));
        assert!(d.line.is_empty());

        let bare = detail_of(imported().into(), None);
        assert!(bare.graph.is_empty() && bare.average_speed_mps.is_none());
    }

    #[test]
    fn a_track_breaks_where_the_device_lost_its_place() {
        let track = pieces(&[[-1.0, 52.0], [-1.0, 52.0001], [-1.0, 52.1], [-1.0, 52.1001]]);
        assert_eq!(track.iter().map(Vec::len).collect::<Vec<_>>(), [2, 2]);
        let grid = on_the_grid(&[vec![[-1.0, 52.0], [120.0, -30.0]]]);
        assert!((400_000.0..500_000.0).contains(&grid[0][0]));
        assert_eq!(grid[1], [f64::MAX; 2]);
    }

    #[test]
    fn only_trundles_own_rides_end_in_ride() {
        assert!(!is_imported("1700000000000.ride"));
        assert!(is_imported("1700000000-0a1b2c3d.fit") && is_imported("1-garmin.listed"));
    }
}
