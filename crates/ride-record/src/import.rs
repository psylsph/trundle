//! Bringing in rides recorded elsewhere, from the copy of a rider's data that Garmin
//! sends on request, or from files by themselves.
//!
//! Garmin's copy is a zip with more zips inside, of every file its devices ever sent.
//! Most are of sleep and steps. Beside them are lists of the activities, with the names
//! the rider gave them. Nothing in either says which file is which activity: they are
//! matched by when they were and how long they took.
//!
//! First a [`look`] at all there is, then [`Look::bring_in`]. Names inside a zip are
//! never used as paths, and hold the rider's email address, so they are not kept.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufReader, Cursor, Read, Seek};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, sync_channel};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use zip::ZipArchive;

use crate::RecordError;
use crate::activity::{Figures, Kind, What, more_than_none};
use crate::history::{History, Imported, NO_FILE, Origin, Span, ending, span};
use crate::read::{self, ENDINGS};

/// Zips within zips: Garmin's has one inside another.
const DEEPEST: usize = 3;
/// The largest file unpacked. A day's ride is a few megabytes.
pub(crate) const FILE_MOST: u64 = 128 << 20;
/// The largest zip within a zip, which has to fit in memory.
const ZIP_MOST: u64 = 4 << 30;
/// The names of Garmin's lists end like this.
const LIST: &str = "summarizedactivities.json";
/// A file and a line of the list this far apart are not of one ride, milliseconds.
const APART_MS: i64 = 150_000;

#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error("stopped")]
    Stopped,
    #[error("{0}")]
    Zip(#[from] zip::result::ZipError),
    #[error(transparent)]
    Record(#[from] RecordError),
    #[error("the file changed while it was being read")]
    Changed,
}

impl From<std::io::Error> for ImportError {
    fn from(e: std::io::Error) -> Self {
        Self::Record(e.into())
    }
}

/// Told how much is done, from 0 to 1. Answers whether to go on.
pub type Progress<'a> = &'a dyn Fn(f64) -> bool;

/// Whether rides that are kept cover most of another: then that is a second recording of
/// them, as nobody rides two at once. Starts and ends differ with the device, and when
/// the ends are cut off to hide a home.
pub(crate) fn covered(kept: impl Iterator<Item = Span>, other: Span) -> bool {
    let shared = |a: Span| (a.1.min(other.1) - a.0.max(other.0)).max(0);
    kept.map(shared).sum::<i64>() * 2 > other.1 - other.0
}

/// What there is to bring in, for the rider to say yes to.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Found {
    /// Rides that are not here yet.
    pub new: usize,
    /// Of those, ones with no file, only figures.
    pub no_file: usize,
    /// When the first and the last of them were.
    pub first_unix_ms: Option<i64>,
    pub last_unix_ms: Option<i64>,
    /// Rides that are here already.
    pub here: usize,
    /// Second recordings of a ride by another device. The fuller one is brought in.
    pub twice: usize,
    /// Walks, swims and the like.
    pub other: usize,
    /// Files that could not be read, and why.
    pub failed: Vec<String>,
}

/// What was found, and how to get at it.
pub struct Look {
    picked: Vec<PathBuf>,
    chosen: Vec<Chosen>,
    pub found: Found,
}

/// Where a file is: which one picked, then its place in that zip, and in the zip there.
type Place = Vec<usize>;

struct Chosen {
    place: Option<Place>,
    ride: Imported,
}

/// A ride read, without all that was recorded, which for years of rides is a lot.
struct Seen {
    place: Option<Place>,
    what: What,
    ride: Imported,
    measured: usize,
}

/// A line of Garmin's list. Times are in milliseconds and lengths in centimetres.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Listed {
    name: Option<String>,
    activity_type: Option<String>,
    start_time_gmt: Option<f64>,
    duration: Option<f64>,
    distance: Option<f64>,
    elevation_gain: Option<f64>,
    avg_power: Option<f64>,
    avg_hr: Option<f64>,
}

#[derive(Deserialize)]
struct List {
    #[serde(rename = "summarizedActivitiesExport", default)]
    activities: Vec<Listed>,
}

impl Listed {
    fn what(&self) -> What {
        What::called(self.activity_type.as_deref().unwrap_or_default())
    }

    fn span(&self) -> Option<Span> {
        Some(span(self.start_time_gmt? as i64, self.duration? / 1000.0))
    }

    fn origin(&self, kind: Kind) -> Origin {
        Origin {
            kind,
            name: self.name.clone().filter(|n| !n.trim().is_empty()),
            source: Some("Garmin".into()),
        }
    }

    /// As a ride with no file.
    fn alone(&self, kind: Kind) -> Option<Seen> {
        let started_unix_ms = self.start_time_gmt? as i64;
        let hundredth = |n: Option<f64>| n.and_then(more_than_none).map(|n| n / 100.0);
        Some(Seen {
            place: None,
            what: What::Ride(kind),
            ride: Imported {
                file: format!("{}-garmin.{NO_FILE}", started_unix_ms / 1000),
                started_unix_ms,
                origin: self.origin(kind),
                figures: Figures {
                    duration_s: more_than_none(self.duration?)? / 1000.0,
                    distance_m: hundredth(self.distance),
                    climbing_m: hundredth(self.elevation_gain),
                    average_power_w: self.avg_power.and_then(more_than_none),
                    average_heart_rate_bpm: self.avg_hr.and_then(more_than_none),
                },
            },
            measured: 0,
        })
    }
}

/// What a file turned out to be.
enum Opened {
    Ride(Box<Seen>),
    List(Vec<Listed>),
    Failed(String),
}

/// See what there is in zips and files the rider picked. `here` is when the rides were
/// that there are already.
pub fn look(
    picked: Vec<PathBuf>,
    here: &[Span],
    progress: Progress<'_>,
) -> Result<Look, ImportError> {
    let workers = std::thread::available_parallelism().map_or(2, |n| n.get().clamp(2, 8));
    // Short, as what waits in it is in memory.
    let (to_read, files) = sync_channel::<(Place, String, Vec<u8>)>(workers * 4);
    let files = Arc::new(Mutex::new(files));
    let opened = std::thread::scope(|scope| {
        let readers: Vec<_> = (0..workers)
            .map(|_| {
                let files = files.clone();
                scope.spawn(move || open_all(&files))
            })
            .collect();
        // With no reader left, a send fails instead of waiting for ever.
        drop(files);
        let mut failed = Vec::new();
        let walked = walk(
            &picked,
            &|_, name| name.ends_with(LIST) || ENDINGS.contains(&ending(name).as_str()),
            &mut |place, name, bytes, done| {
                if !progress(done) {
                    return Err(ImportError::Stopped);
                }
                match bytes {
                    Ok(bytes) => drop(to_read.send((place, name, bytes))),
                    Err(why) => failed.push(format!("{}: {why}", plain(&name))),
                }
                Ok(())
            },
        );
        drop(to_read);
        let mut opened: Vec<Opened> = failed.into_iter().map(Opened::Failed).collect();
        for reader in readers {
            // One file in a thousand may be one the reader chokes on.
            opened.extend(reader.join().unwrap_or_default());
        }
        walked.map(|()| opened)
    })?;
    Ok(choose(picked, here, opened))
}

fn open_all(files: &Mutex<Receiver<(Place, String, Vec<u8>)>>) -> Vec<Opened> {
    let mut out = Vec::new();
    loop {
        let next = files.lock().unwrap().recv();
        let Ok((place, name, bytes)) = next else {
            return out;
        };
        let read = std::panic::catch_unwind(|| open(place, &name, &bytes));
        let damaged = || Some(Opened::Failed(format!("{}: it is damaged", plain(&name))));
        out.extend(read.unwrap_or_else(|_| damaged()));
    }
}

fn open(place: Place, name: &str, bytes: &[u8]) -> Option<Opened> {
    let failed = |why: String| Some(Opened::Failed(format!("{}: {why}", plain(name))));
    if name.ends_with(LIST) {
        return match serde_json::from_slice::<Vec<List>>(bytes) {
            Ok(lists) => Some(Opened::List(
                lists.into_iter().flat_map(|l| l.activities).collect(),
            )),
            Err(e) => failed(e.to_string()),
        };
    }
    let ending = ending(name);
    let by_itself = place.len() == 1;
    if ending == "fit" && read::is_activity(bytes) == Some(false) {
        // Thousands of these are in the zip, as expected.
        return by_itself.then(|| failed("it is not of a ride".into()))?;
    }
    let activity = match read::read(&ending, bytes) {
        Ok(activity) => activity,
        // Routes and courses are kept among the activities.
        Err(_) if ending != "fit" && !by_itself => return None,
        Err(why) => return failed(why),
    };
    let has_places = activity.seconds.iter().any(|r| r.at.is_some());
    let what = match activity.what {
        // The rider picked it, so a ride it is.
        What::Unsaid if by_itself && has_places => What::Ride(Kind::Outdoor),
        What::Unsaid if by_itself => What::Ride(Kind::Indoor),
        what => what,
    };
    let second = activity.started_unix_ms / 1000;
    Some(Opened::Ride(Box::new(Seen {
        what,
        measured: activity.measured(),
        ride: Imported {
            file: format!("{second}-{:08x}.{ending}", crc32fast::hash(bytes)),
            started_unix_ms: activity.started_unix_ms,
            origin: Origin {
                kind: Kind::Outdoor,
                name: None,
                source: (!by_itself).then(|| "Garmin".into()),
            },
            figures: activity.figures,
        },
        place: Some(place),
    })))
}

/// Put files and lists together, and pick out the rides that are new.
fn choose(picked: Vec<PathBuf>, here: &[Span], opened: Vec<Opened>) -> Look {
    let mut found = Found::default();
    let (mut seen, mut listed) = (Vec::new(), Vec::new());
    for one in opened {
        match one {
            Opened::Ride(ride) => seen.push(*ride),
            Opened::List(mut list) => listed.append(&mut list),
            Opened::Failed(why) => found.failed.push(why),
        }
    }
    found.failed.sort();
    listed.retain(|l| l.span().is_some());

    let mut filed = vec![false; listed.len()];
    for one in &mut seen {
        let (from, to) = one.ride.span();
        let apart = |l: &Listed| {
            let (a, b) = l.span()?;
            ((a - from).abs() <= APART_MS).then(|| (a - from).abs() + (b - to).abs())
        };
        let nearest = (0..listed.len())
            .filter_map(|i| Some((apart(&listed[i])?, i)))
            .min();
        if let Some((_, i)) = nearest {
            filed[i] = true;
            // The rider can put right there what the device had wrong.
            if listed[i].what() != What::Unsaid {
                one.what = listed[i].what();
            }
            one.ride.origin = listed[i].origin(Kind::Outdoor);
        }
    }
    let unfiled = listed.iter().zip(filed).filter(|(_, filed)| !filed);
    for (l, _) in unfiled {
        match l.what() {
            What::Ride(kind) => seen.extend(l.alone(kind)),
            _ => found.other += 1,
        }
    }

    // The fullest first, as of two of one ride the first is taken.
    seen.sort_by(|a, b| {
        let by = |s: &Seen| (std::cmp::Reverse(s.measured), s.ride.started_unix_ms);
        by(a).cmp(&by(b)).then(a.ride.file.cmp(&b.ride.file))
    });
    let mut chosen: Vec<Chosen> = Vec::new();
    for mut one in seen {
        let What::Ride(kind) = one.what else {
            found.other += 1;
            continue;
        };
        one.ride.origin.kind = kind;
        let now = one.ride.span();
        if covered(here.iter().copied(), now) {
            found.here += 1;
        } else if covered(chosen.iter().map(|c| c.ride.span()), now) {
            found.twice += 1;
        } else {
            found.no_file += usize::from(one.place.is_none());
            chosen.push(Chosen {
                place: one.place,
                ride: one.ride,
            });
        }
    }
    let starts = || chosen.iter().map(|c| c.ride.started_unix_ms);
    found.new = chosen.len();
    (found.first_unix_ms, found.last_unix_ms) = (starts().min(), starts().max());
    Look {
        picked,
        chosen,
        found,
    }
}

impl Look {
    /// Keep the new rides, and say how many. Stopped part way, those so far stay, and
    /// another go brings the rest.
    pub fn bring_in(
        &self,
        history: &History,
        progress: Progress<'_>,
    ) -> Result<usize, ImportError> {
        let adding = history.adding()?;
        let mut added = 0;
        for c in self.chosen.iter().filter(|c| c.place.is_none()) {
            adding.add(&c.ride, None)?;
            added += 1;
        }
        let by_place: BTreeMap<&Place, &Imported> = self
            .chosen
            .iter()
            .filter_map(|c| Some((c.place.as_ref()?, &c.ride)))
            .collect();
        let walked = walk(
            &self.picked,
            &|place, _| by_place.contains_key(place),
            &mut |place, _, bytes, done| {
                if !progress(done) {
                    return Err(ImportError::Stopped);
                }
                let (Some(ride), Ok(bytes)) = (by_place.get(&place), bytes) else {
                    return Err(ImportError::Changed);
                };
                if !ride
                    .file
                    .contains(&format!("-{:08x}.", crc32fast::hash(&bytes)))
                {
                    return Err(ImportError::Changed);
                }
                adding.add(ride, Some(&bytes))?;
                added += 1;
                Ok(())
            },
        );
        match walked {
            Ok(()) | Err(ImportError::Stopped) => Ok(added),
            Err(e) => Err(e),
        }
    }
}

/// The name of a file as its device had it. Garmin puts the rider's email address, which
/// is not to be shown, and a number in front.
fn plain(name: &str) -> String {
    let name = name.rsplit(['/', '\\']).next().unwrap_or(name);
    match name.rfind('@') {
        Some(at) => name[at..]
            .split_once('_')
            .map_or("a file", |(_, rest)| rest)
            .into(),
        None => name.into(),
    }
}

type Want<'a> = &'a dyn Fn(&Place, &str) -> bool;
/// Given a place, the name there in small letters, what it holds, and how much is done.
type Visit<'a> =
    &'a mut dyn FnMut(Place, String, Result<Vec<u8>, String>, f64) -> Result<(), ImportError>;

/// Every file wanted, in the zips picked and the zips inside those, in order.
fn walk(picked: &[PathBuf], want: Want<'_>, visit: Visit<'_>) -> Result<(), ImportError> {
    for (i, path) in picked.iter().enumerate() {
        let share = (
            i as f64 / picked.len() as f64,
            (i + 1) as f64 / picked.len() as f64,
        );
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if ending(&name) == "zip" {
            let mut zip = ZipArchive::new(BufReader::new(File::open(path)?))?;
            walk_zip(&mut zip, &vec![i], share, want, visit)?;
        } else if want(&vec![i], &name) {
            let bytes = up_to(FILE_MOST, File::open(path)?);
            visit(vec![i], name.into_owned(), bytes, share.0)?;
        }
    }
    Ok(())
}

fn walk_zip<R: Read + Seek>(
    zip: &mut ZipArchive<R>,
    at: &Place,
    (from, to): (f64, f64),
    want: Want<'_>,
    visit: Visit<'_>,
) -> Result<(), ImportError> {
    let sizes: Vec<u64> = (0..zip.len())
        .map(|i| zip.by_index_raw(i).map_or(0, |f| f.compressed_size()))
        .collect();
    let all = sizes.iter().sum::<u64>().max(1) as f64;
    let mut gone = 0;
    for (i, size) in sizes.iter().enumerate() {
        let share = |n: u64| from + (to - from) * n as f64 / all;
        let part = (share(gone), share(gone + size));
        gone += size;
        let mut place = at.clone();
        place.push(i);
        let Some(Ok(name)) = zip.name_for_index(i).map(|n| n.map(|n| n.to_lowercase())) else {
            continue;
        };
        let inner = ending(&name) == "zip";
        if !(inner && place.len() <= DEEPEST || !inner && want(&place, &name)) {
            continue;
        }
        let most = if inner { ZIP_MOST } else { FILE_MOST };
        let bytes = match zip.by_index(i) {
            Ok(file) => up_to(most, file),
            Err(e) => Err(e.to_string()),
        };
        if !inner {
            visit(place, name, bytes, part.0)?;
            continue;
        }
        let opened = bytes.and_then(|b| ZipArchive::new(Cursor::new(b)).map_err(|e| e.to_string()));
        match opened {
            Ok(mut zip) => walk_zip(&mut zip, &place, part, want, visit)?,
            Err(why) => visit(place, name, Err(why), part.0)?,
        }
    }
    Ok(())
}

/// What a zip says of its sizes is not to be trusted.
pub(crate) fn up_to(most: u64, from: impl Read) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    from.take(most + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > most {
        return Err("it is too large".into());
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::read::tests::fit_file;
    use std::cell::Cell;
    use std::io::Write;
    use std::path::Path;
    use zip::ZipWriter;
    use zip::write::SimpleFileOptions;

    const T0: i64 = 1_700_000_000_000;
    const HOUR: i64 = 3_600_000;
    const GO: Progress<'static> = &|_| true;

    fn zipped(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, bytes) in files {
            zip.start_file(*name, SimpleFileOptions::default()).unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    fn line(name: &str, kind: &str, from: i64, seconds: i64) -> String {
        format!(
            r#"{{"name":"{name}","activityType":"{kind}","startTimeGmt":{from}.0,
                "duration":{ms}.0,"distance":123400.0,"avgPower":0.0}}"#,
            ms = seconds * 1000
        )
    }

    /// A copy such as Garmin sends, of a made-up rider.
    fn copy(dir: &Path) -> PathBuf {
        let mut sleep = fit_file(T0, 5);
        // Its kind, in the first message after a definition of five fields.
        let at = (0..60)
            .find(|&i| {
                let mut b = sleep.clone();
                b[i] = 32;
                sleep[i] == 4 && read::is_activity(&b) == Some(false)
            })
            .unwrap();
        sleep[at] = 32;
        let gpx = format!(
            "<gpx><trk><trkseg>{}</trkseg></trk></gpx>",
            (0..60)
                .map(|s| format!(
                    "<trkpt lat=\"52.{s:03}\" lon=\"-1\"><time>2023-11-15T02:13:{s:02}Z</time></trkpt>"
                ))
                .collect::<String>()
        );
        let inner = zipped(&[
            ("rider@example.com_1.fit", &fit_file(T0, 600)),
            ("rider@example.com_2.fit", &sleep),
            ("rider@example.com_3_mill.fit", b"broken"),
            ("rider@example.com_4.fit", &fit_file(T0 + HOUR, 300)),
            ("rider@example.com_5.gpx", gpx.as_bytes()),
            ("rider@example.com_6.gpx", b"<gpx><rte/></gpx>"),
        ]);
        let list = format!(
            r#"[{{"summarizedActivitiesExport":[{}]}}]"#,
            [
                line("Ashby Loop", "gravel_cycling", T0 + 400, 600),
                line("Dog", "walking", T0 + HOUR, 300),
                line("From a Phone", "cycling", T0 + 4 * HOUR - 7000, 60),
                line("By Hand", "indoor_cycling", T0 + 8 * HOUR, 1800),
                // The watch had it too, but Garmin has no file of that.
                line("Watch", "indoor_cycling", T0 + 5000, 590),
            ]
            .join(",")
        );
        let outer = zipped(&[
            (
                "DI_CONNECT/Fitness/rider@example.com_1_summarizedActivities.json",
                list.as_bytes(),
            ),
            ("DI_CONNECT/Uploaded/Part1.zip", &inner),
            ("../../outside.txt", b"no"),
        ]);
        let path = dir.join("copy.zip");
        std::fs::write(&path, outer).unwrap();
        path
    }

    #[test]
    fn a_copy_from_garmin_is_sorted_out_and_brought_in_once() {
        let dir = tempfile::tempdir().unwrap();
        let history = History::at(dir.path().join("history"));
        let path = copy(dir.path());
        let first = look(vec![path.clone()], &[], GO).unwrap();
        let found = &first.found;
        assert_eq!((found.new, found.no_file), (3, 1), "{found:?}");
        assert_eq!(
            (found.here, found.twice, found.other),
            (0, 1, 1),
            "{found:?}"
        );
        // Our own writer's first reading is a second in.
        assert_eq!(found.first_unix_ms, Some(T0 + 1000));
        assert_eq!(found.last_unix_ms, Some(T0 + 8 * HOUR));
        assert!(!dir.path().join("history").exists());

        assert_eq!(first.bring_in(&history, GO).unwrap(), 3);
        let all = history.all().unwrap();
        let told: Vec<_> = all
            .iter()
            .map(|r| (r.origin.name.as_deref().unwrap(), r.origin.kind))
            .collect();
        assert_eq!(
            told,
            [
                ("By Hand", Kind::Indoor),
                ("From a Phone", Kind::Outdoor),
                ("Ashby Loop", Kind::Outdoor)
            ]
        );
        // From the list, in its own units; nought watts is no power meter.
        assert_eq!(all[0].figures.distance_m, Some(1234.0));
        assert_eq!(all[0].figures.duration_s, 1800.0);
        assert_eq!(all[0].figures.average_power_w, None);
        for ride in &all {
            assert!(!ride.file.contains("rider"), "{}", ride.file);
            assert_eq!(
                history.read(&ride.file).unwrap().1.is_none(),
                ride.file.ends_with(NO_FILE)
            );
        }

        let here: Vec<_> = all.iter().map(Imported::span).collect();
        let again = look(vec![path], &here, GO).unwrap().found;
        assert_eq!((again.new, again.here, again.twice), (0, 4, 0), "{again:?}");
    }

    #[test]
    fn what_cannot_be_read_is_named_without_the_email_address() {
        let dir = tempfile::tempdir().unwrap();
        let found = look(vec![copy(dir.path())], &[], GO).unwrap().found;
        assert_eq!(found.failed.len(), 1, "{found:?}");
        assert!(found.failed[0].starts_with("3_mill.fit: "), "{found:?}");
        assert_eq!(plain("a/b@c.d_x@y.com"), "a file");
    }

    #[test]
    fn files_by_themselves_are_rides() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Morning.FIT");
        std::fs::write(&path, fit_file(T0, 100)).unwrap();
        let history = History::at(dir.path().join("history"));
        let found = look(vec![path.clone()], &[], GO).unwrap();
        assert_eq!(found.bring_in(&history, GO).unwrap(), 1);
        assert_eq!(history.all().unwrap()[0].origin.source, None);

        // Trundle's own ride, with its ends cut off in the copy.
        let ours = (T0 - 30_000, T0 + 130_000);
        assert_eq!(look(vec![path.clone()], &[ours], GO).unwrap().found.here, 1);
        std::fs::write(&path, b"x").unwrap();
        assert_eq!(
            look(vec![path.clone()], &[], GO)
                .unwrap()
                .found
                .failed
                .len(),
            1
        );
        assert!(found.bring_in(&history, GO).is_err());
        assert!(look(vec![dir.path().join("none.zip")], &[], GO).is_err());
    }

    #[test]
    fn it_can_be_stopped() {
        let dir = tempfile::tempdir().unwrap();
        let history = History::at(dir.path().join("history"));
        let path = copy(dir.path());
        let stopped = look(vec![path.clone()], &[], &|_| false);
        assert!(matches!(stopped, Err(ImportError::Stopped)));
        let found = look(vec![path], &[], GO).unwrap();
        let goes = Cell::new(0);
        let once = |_| goes.replace(goes.get() + 1) == 0;
        // The one without a file, and one with.
        assert_eq!(found.bring_in(&history, &once).unwrap(), 2);
        assert_eq!(history.all().unwrap().len(), 2);
    }

    #[test]
    fn progress_goes_from_nothing_to_all() {
        let dir = tempfile::tempdir().unwrap();
        let last = Cell::new(0.0);
        let on = |done: f64| {
            assert!((last.get()..=1.0).contains(&done));
            last.set(done);
            true
        };
        look(vec![copy(dir.path())], &[], &on).unwrap();
        assert!(last.get() > 0.1);
    }

    #[test]
    fn zips_do_not_nest_for_ever_nor_unpack_without_end() {
        let dir = tempfile::tempdir().unwrap();
        let mut bytes = zipped(&[("a.fit", &fit_file(T0, 100))]);
        for _ in 0..6 {
            bytes = zipped(&[("b.zip", &bytes)]);
        }
        let path = dir.path().join("deep.zip");
        std::fs::write(&path, bytes).unwrap();
        assert_eq!(look(vec![path], &[], GO).unwrap().found.new, 0);
        assert!(up_to(1000, std::io::repeat(0)).is_err());
        assert_eq!(up_to(1000, &[1; 1000][..]).unwrap().len(), 1000);
    }

    #[test]
    fn a_ride_is_only_left_out_if_most_of_it_is_kept() {
        let of = |kept: &[Span], other| covered(kept.iter().copied(), other);
        assert!(of(&[(0, 100)], (5, 103)));
        assert!(of(&[(0, 100)], (40, 60)));
        // A short one does not stand for the whole day, but two halves do.
        assert!(!of(&[(40, 60)], (0, 100)));
        assert!(of(&[(0, 45), (50, 95)], (0, 100)));
        assert!(!of(&[(0, 100)], (100, 200)));
        assert!(!of(&[], (0, 100)));
    }
}
