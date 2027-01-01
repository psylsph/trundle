//! Backing up to the rider's own Google Drive, and putting it back: what goes,
//! when, and where the sign-in is kept. `ride-backup` does the sending.
//!
//! Rides and routes also go the other way by themselves, unless the rider says not, so
//! that every copy of Trundle signed in to the same Drive has them all. One deleted here
//! is not fetched again, and simulated rides come only where they are backed up too.
//!
//! Nothing is sent until the rider signs in. Maps are never sent, as they can be
//! made again. Putting back only ever adds: nothing here is overwritten.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ride_backup::google::{Client, Drive, Endpoints, sign_in};
use ride_backup::sync::{self, Held, Item, Report};
use ride_backup::{BackupError, Cloud, Kind, Remote, sha256};
use ride_data::pavements::CORRECTIONS;
use ride_data::store::{Setup, SetupDraft};
use ride_record::log::Ride;
use ride_record::rides;
use serde::{Deserialize, Serialize};
use tauri::State;
use tokio::sync::{Mutex as AsyncMutex, Notify};

use crate::{AppState, routes};

/// After Trundle opens, once its own start is out of the way.
const AT_START: Duration = Duration::from_secs(15);
/// Between one go and the next, for changes here and what comes from elsewhere.
const EVERY: Duration = Duration::from_secs(30 * 60);
/// Being offline is worth a word on the start screen after this long.
const TOO_LONG_MS: i64 = 7 * 24 * 60 * 60 * 1000;
/// What the password store lists it under.
const SERVICE: &str = "Trundle Google Drive Backup";

#[derive(Default)]
pub struct Backup {
    /// Held while signing in, backing up or putting back.
    busy: AsyncMutex<()>,
    cancel: Notify,
    wake: Notify,
    now: Mutex<Now>,
}

#[derive(Default)]
struct Now {
    working: Option<&'static str>,
    done: usize,
    total: usize,
    problem: Option<Problem>,
    /// Rides and routes that came from other computers since Trundle opened.
    arrived: usize,
}

#[derive(Clone, Serialize)]
struct Problem {
    said: String,
    /// Signing in again is the cure.
    sign_in: bool,
    /// Being offline, which passes by itself.
    offline: bool,
}

impl Problem {
    fn of(e: &BackupError) -> Self {
        Self {
            said: e.to_string(),
            sign_in: *e == BackupError::SignInAgain,
            offline: *e == BackupError::Offline,
        }
    }
}

impl Backup {
    /// Back up shortly, if it is on.
    pub fn soon(&self) {
        self.wake.notify_one();
    }

    /// Say what is being done for as long as the answer is held.
    fn working(&self, what: &'static str) -> Working<'_> {
        let mut now = self.now.lock().unwrap();
        (now.working, now.done, now.total) = (Some(what), 0, 0);
        Working(self)
    }

    fn progress(&self, done: usize, total: usize) {
        let mut now = self.now.lock().unwrap();
        (now.done, now.total) = (done, total);
    }

    fn settle(&self, problem: Option<Problem>) {
        self.now.lock().unwrap().problem = problem;
    }
}

struct Working<'a>(&'a Backup);

impl Drop for Working<'_> {
    fn drop(&mut self) {
        self.0.now.lock().unwrap().working = None;
    }
}

/// What is remembered about it, beside the settings but never backed up.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    /// Tells this computer's settings file from others': random.
    computer: String,
    on: bool,
    last_unix_ms: Option<i64>,
    /// Rides on the simulated bike go, and come, too.
    simulated: bool,
    /// Rides and routes from the rider's other computers are not fetched.
    #[serde(alias = "routes_apart")]
    apart: bool,
    /// Checksums of rides, routes and others' settings that this computer has had: what
    /// is deleted here stays deleted.
    seen: BTreeSet<String>,
    /// Checksums of others' simulated rides, left where they are until wanted.
    passed_over: BTreeSet<String>,
}

fn words(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn kept(state: &AppState) -> Result<Kept, String> {
    if let Some(json) = state.store.get("backup").map_err(words)? {
        return serde_json::from_str(&json).map_err(words);
    }
    let kept = Kept {
        computer: format!("{:016x}", rand::random::<u64>()),
        ..Kept::default()
    };
    keep(state, &kept)?;
    Ok(kept)
}

fn keep(state: &AppState, kept: &Kept) -> Result<(), String> {
    let json = serde_json::to_string(kept).map_err(words)?;
    state.store.put("backup", &json).map_err(words)
}

/// Checksums of the simulated rides deleted here. Kept apart from [`Kept`], which work
/// under way may be about to write.
fn deleted(state: &AppState) -> Result<BTreeSet<String>, String> {
    let json = state.store.get("deleted_rides").map_err(words)?;
    json.map_or(Ok(BTreeSet::new()), |j| {
        serde_json::from_str(&j).map_err(words)
    })
}

/// Delete simulated rides, and remember them so that no copy comes back.
pub fn delete_simulated(state: &AppState, files: &[String]) -> Result<(), String> {
    let dir = state.rides_dir();
    let here: BTreeSet<_> = rides::finished(&dir).into_iter().map(|r| r.file).collect();
    let mut gone = deleted(state)?;
    for file in files.iter().filter(|f| here.contains(*f)) {
        gone.insert(sha256(&std::fs::read(dir.join(file)).map_err(words)?));
    }
    rides::delete_simulated(&dir, files).map_err(words)?;
    let json = serde_json::to_string(&gone).map_err(words)?;
    state.store.put("deleted_rides", &json).map_err(words)
}

/// Rides in the cloud that are known not to be wanted here.
fn unwanted(state: &AppState, kept: &Kept) -> Result<sync::Sums, String> {
    let mut sums = deleted(state)?;
    if !kept.simulated {
        sums.extend(kept.passed_over.iter().cloned());
    }
    Ok(sums.into_iter().map(|sum| (Kind::Ride, sum)).collect())
}

/// Whether this is a simulated ride where those are not wanted, which is then remembered.
fn pass_over(
    state: &AppState,
    kept: &mut Kept,
    remote: &Remote,
    bytes: &[u8],
) -> Result<bool, String> {
    if remote.kind != Kind::Ride
        || kept.simulated
        || !Ride::parse(bytes).map_err(words)?.header.simulated
    {
        return Ok(false);
    }
    kept.passed_over.insert(remote.sha256.clone());
    keep(state, kept)?;
    Ok(true)
}

/// `None` in a build that was not given one.
fn client() -> Option<Client> {
    Some(Client {
        id: option_env!("TRUNDLE_GOOGLE_ID")?.into(),
        secret: option_env!("TRUNDLE_GOOGLE_SECRET")?.into(),
    })
}

/// The sign-in, in the computer's own password store. One for each data
/// folder, so that a trial copy cannot sign the real one out.
async fn vault<T: Send + 'static>(
    computer: &str,
    work: impl FnOnce(keyring::Entry) -> keyring::Result<T> + Send + 'static,
) -> Result<T, String> {
    let computer = computer.to_string();
    // It can stop to ask the rider for a password.
    tauri::async_runtime::spawn_blocking(move || {
        keyring::Entry::new(SERVICE, &computer).and_then(work)
    })
    .await
    .map_err(words)?
    .map_err(|e| format!("This computer's password store did not work: {e}."))
}

async fn drive(kept: &Kept) -> Result<Drive, BackupError> {
    let client = client().ok_or_else(|| BackupError::Io(NOT_BUILT_IN.into()))?;
    let token = vault(&kept.computer, |e| match e.get_password() {
        Err(keyring::Error::NoEntry) => Ok(None),
        got => got.map(Some),
    });
    let token = token.await.map_err(BackupError::Io)?;
    let token = token.ok_or(BackupError::SignInAgain)?;
    Drive::new(Endpoints::default(), client, token)
}

const NOT_BUILT_IN: &str = "This copy of Trundle was built without Google Drive.";

/// Settings as they go to the cloud. Anything added later must be optional: older
/// files lack it.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Bundle {
    setup: Option<Setup>,
    feel: Option<String>,
    choices: BTreeMap<String, String>,
    /// The rider's names for routes, by the checksums of their files.
    titles: BTreeMap<String, String>,
    pavements: BTreeMap<String, String>,
}

fn corrections(path: &Path) -> Option<BTreeMap<String, String>> {
    match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).ok(),
        Err(_) if path.exists() => None,
        Err(_) => Some(BTreeMap::new()),
    }
}

/// Everything here that could have a copy; `simulated` to take in those rides.
fn gather(state: &AppState, simulated: bool) -> Result<Vec<Item>, String> {
    let (rides_dir, routes_dir) = (state.rides_dir(), state.routes_dir());
    let mut all: Vec<Item> = rides::finished(&rides_dir)
        .into_iter()
        .filter(|r| simulated || !r.simulated)
        .map(|r| Item {
            kind: Kind::Ride,
            held: Held::File(rides_dir.join(&r.file)),
            name: r.file,
        })
        .collect();
    all.extend(routes::saved(&routes_dir).into_iter().filter_map(|name| {
        Some(Item {
            kind: Kind::Route,
            held: Held::File(routes::find(&routes_dir, &name).ok()?),
            name: format!("{name}.gpx"),
        })
    }));
    let choices = state.store.get("choices").map_err(words)?;
    let pavements = state.data_dir.join("areas").join(CORRECTIONS);
    let bundle = Bundle {
        setup: state.store.setup().map_err(words)?,
        feel: state.store.get("feel").map_err(words)?,
        choices: choices
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default(),
        titles: routes::titles_by_sum(&routes_dir),
        pavements: corrections(&pavements).unwrap_or_default(),
    };
    all.push(Item {
        kind: Kind::Settings,
        name: format!("settings-{}.json", kept(state)?.computer),
        held: Held::Bytes(serde_json::to_vec_pretty(&bundle).map_err(words)?),
    });
    Ok(all)
}

/// Write a file whole or not at all.
fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let part = path.with_extension("part");
    std::fs::create_dir_all(path.parent().unwrap_or(path))
        .and_then(|()| std::fs::write(&part, bytes))
        .and_then(|()| std::fs::rename(&part, path))
        .map_err(|e| {
            let _ = std::fs::remove_file(&part);
            e.to_string()
        })
}

/// Keep one file that came back. `rider` becomes true with the first settings that bring
/// the rider and home, and older ones then leave those alone.
fn put_back(
    state: &AppState,
    remote: &Remote,
    bytes: &[u8],
    rider: &mut bool,
) -> Result<(), String> {
    match remote.kind {
        Kind::Ride => {
            let number = remote.name.strip_suffix(".ride").unwrap_or_default();
            if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
                return Err("it is not named like a ride".into());
            }
            if !Ride::parse(bytes).map_err(words)?.finished {
                return Err("the ride is not whole".into());
            }
            let path = state.rides_dir().join(&remote.name);
            if path.exists() {
                return Err("a different ride of this name is here already".into());
            }
            write(&path, bytes)?;
        }
        Kind::Route => {
            let xml = std::str::from_utf8(bytes).map_err(words)?;
            routes::track(xml)?;
            routes::save(&state.routes_dir(), &remote.name, xml).map_err(words)?;
        }
        Kind::Settings => put_back_settings(state, bytes, rider)?,
    }
    Ok(())
}

/// Take what this computer has never had: rides and routes from the rider's others, and
/// the names given to the routes.
async fn fetch_new(
    state: &AppState,
    cloud: &dyn Cloud,
    progress: sync::Progress<'_>,
) -> Result<Came, BackupError> {
    let io = BackupError::Io;
    let mut kept = kept(state).map_err(io)?;
    // Simulated rides too, sent or not: they are here, and may be deleted.
    let mut held = sync::sums(&gathered(state, true).await?);
    let ours = held.iter().filter(|(kind, _)| *kind != Kind::Settings);
    kept.seen.extend(ours.map(|(_, sum)| sum.clone()));
    // Before anything can go wrong: one of these may be deleted before next time.
    keep(state, &kept).map_err(io)?;
    let mut came = Came::default();
    if kept.apart {
        return Ok(came);
    }
    for kind in Kind::ALL {
        held.extend(kept.seen.iter().map(|sum| (kind, sum.clone())));
    }
    held.extend(unwanted(state, &kept).map_err(io)?);
    let mut take = |remote: &Remote, bytes: Vec<u8>| {
        if pass_over(state, &mut kept, remote, &bytes)? {
            return Ok(());
        }
        if remote.kind == Kind::Settings {
            let theirs: Bundle = serde_json::from_slice(&bytes).map_err(words)?;
            routes::adopt_titles(&state.routes_dir(), &theirs.titles).map_err(words)?;
        } else {
            put_back(state, remote, &bytes, &mut false)?;
            match remote.kind {
                Kind::Ride => came.rides += 1,
                _ => came.routes += 1,
            }
            state.backup.now.lock().unwrap().arrived += 1;
        }
        kept.seen.insert(remote.sha256.clone());
        // Each at once, as the rider can stop this at any time.
        keep(state, &kept)
    };
    let report = sync::restore(cloud, &Kind::ALL, held, &mut take, progress).await?;
    for why in &report.failed {
        eprintln!("not fetched: {why}");
    }
    Ok(came)
}

/// Names and corrections are added to those here. The rider and home are taken
/// only where none is set up, as somewhere to carry on from: its map has to be made.
fn put_back_settings(state: &AppState, bytes: &[u8], rider: &mut bool) -> Result<(), String> {
    let theirs: Bundle = serde_json::from_slice(bytes).map_err(words)?;
    routes::adopt_titles(&state.routes_dir(), &theirs.titles).map_err(words)?;
    let path = state.data_dir.join("areas").join(CORRECTIONS);
    if let Some(ours) = corrections(&path) {
        let mut all = theirs.pavements;
        all.extend(ours.clone());
        if all != ours {
            write(&path, &serde_json::to_vec_pretty(&all).map_err(words)?)?;
        }
    }
    let Some(setup) = theirs.setup else {
        return Ok(());
    };
    if *rider || state.store.setup().map_err(words)?.is_some() {
        return Ok(());
    }
    let draft = SetupDraft {
        name: "Your Saved Home".into(),
        lat: setup.home.lat,
        lon: setup.home.lon,
        mass_kg: setup.mass_kg,
        radius_km: setup.radius_km,
    };
    state.store.save_draft(&draft).map_err(words)?;
    if let Some(feel) = theirs.feel {
        state.store.put("feel", &feel).map_err(words)?;
    }
    let choices = serde_json::to_string(&theirs.choices).map_err(words)?;
    state.store.put("choices", &choices).map_err(words)?;
    *rider = true;
    Ok(())
}

fn now_ms() -> i64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |d| d.as_millis() as i64)
}

async fn gathered(state: &AppState, simulated: bool) -> Result<Vec<Item>, BackupError> {
    let state = state.clone();
    tauri::async_runtime::spawn_blocking(move || gather(&state, simulated))
        .await
        .map_err(|e| BackupError::Io(e.to_string()))?
        .map_err(BackupError::Io)
}

/// Send what is new, then fetch rides and routes from elsewhere: what was sent, and what
/// came. `None` if the rider stopped it.
async fn back_up(state: &AppState) -> Result<Option<(Report, Came)>, BackupError> {
    let io = BackupError::Io;
    let _busy = state.backup.busy.lock().await;
    let _working = state.backup.working("backing_up");
    let work = async {
        let kept = kept(state).map_err(io)?;
        let drive = drive(&kept).await?;
        let items = gathered(state, kept.simulated).await?;
        let progress = |done, total| state.backup.progress(done, total);
        let sent = sync::back_up(&drive, &items, &progress).await?;
        Ok((sent, fetch_new(state, &drive, &progress).await?))
    };
    let done = tokio::select! {
        done = work => done,
        () = state.backup.cancel.notified() => return Ok(None),
    };
    match &done {
        Ok((report, _)) if report.failed.is_empty() => {
            let mut kept = kept(state).map_err(io)?;
            kept.last_unix_ms = Some(now_ms());
            keep(state, &kept).map_err(io)?;
            state.backup.settle(None);
        }
        Ok((report, _)) => {
            let n = report.failed.len();
            let files = if n == 1 { "file was" } else { "files were" };
            state.backup.settle(Some(Problem {
                said: format!("{n} {files} not backed up. {}", report.failed[0]),
                sign_in: false,
                offline: false,
            }));
        }
        Err(e) => state.backup.settle(Some(Problem::of(e))),
    }
    done.map(Some)
}

/// Back up by itself: soon after the start, after each ride or change to the routes,
/// and now and then.
/// Never during a ride, which needs the computer more.
pub async fn keep_up(state: AppState) {
    if client().is_none() {
        return;
    }
    let mut wait = AT_START;
    loop {
        tokio::select! {
            () = tokio::time::sleep(wait) => {}
            () = state.backup.wake.notified() => {}
        }
        wait = EVERY;
        if !kept(&state).is_ok_and(|k| k.on) || state.session.lock().await.is_some() {
            continue;
        }
        if let Err(e) = back_up(&state).await {
            eprintln!("not backed up: {e}");
        }
    }
}

#[derive(Serialize)]
pub struct Status {
    /// Whether this copy of Trundle can back up at all.
    available: bool,
    on: bool,
    /// `sign_in`, `backing_up` or `restoring`.
    working: Option<&'static str>,
    done: usize,
    total: usize,
    last_unix_ms: Option<i64>,
    problem: Option<Problem>,
    simulated: bool,
    /// Rides and routes come from the rider's other computers.
    share: bool,
    /// Rides and routes that came from other computers since Trundle opened.
    arrived: usize,
    /// The problem needs the rider, so the start screen should say so.
    urgent: bool,
}

#[tauri::command]
pub fn backup_status(state: State<'_, AppState>) -> Result<Status, String> {
    let kept = kept(&state)?;
    let now = state.backup.now.lock().unwrap();
    let problem = now.problem.clone().filter(|_| kept.on);
    let lately = kept
        .last_unix_ms
        .is_some_and(|t| now_ms() - t < TOO_LONG_MS);
    Ok(Status {
        available: client().is_some(),
        on: kept.on,
        working: now.working,
        done: now.done,
        total: now.total,
        last_unix_ms: kept.last_unix_ms,
        simulated: kept.simulated,
        share: !kept.apart,
        arrived: now.arrived,
        urgent: problem.as_ref().is_some_and(|p| !(p.offline && lately)),
        problem,
    })
}

/// Sign in through the browser and turn backing up on. False if stopped.
#[tauri::command]
pub async fn backup_sign_in(
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
) -> Result<bool, String> {
    let client = client().ok_or(NOT_BUILT_IN)?;
    let _busy = state.backup.busy.lock().await;
    let _working = state.backup.working("sign_in");
    let open = |page: &str| tauri_plugin_opener::open_url(page, None::<&str>).map_err(words);
    let google = Endpoints::default();
    let token = tokio::select! {
        token = sign_in(&google, &client, open) => token.map_err(words)?,
        () = state.backup.cancel.notified() => return Ok(false),
    };
    let mut kept = kept(&state)?;
    vault(&kept.computer, move |e| e.set_password(&token)).await?;
    kept.on = true;
    keep(&state, &kept)?;
    state.backup.settle(None);
    let _ = window.unminimize();
    let _ = window.set_focus();
    Ok(true)
}

/// Rides and routes that came from the rider's other computers.
#[derive(Debug, Default, PartialEq, Serialize)]
struct Came {
    rides: usize,
    routes: usize,
}

#[derive(Serialize)]
pub struct Sent {
    rides: usize,
    routes: usize,
    arrived: Came,
}

/// Back up now. Nothing comes back if it was stopped, or went wrong in a way that
/// the status tells.
#[tauri::command]
pub async fn backup_now(state: State<'_, AppState>) -> Result<Option<Sent>, String> {
    Ok(match back_up(&state).await {
        Ok(Some((sent, arrived))) if sent.failed.is_empty() => Some(Sent {
            rides: sent.rides,
            routes: sent.routes,
            arrived,
        }),
        _ => None,
    })
}

#[derive(Serialize)]
pub struct Restored {
    rides: usize,
    routes: usize,
    /// The rider's settings and home came too: the screens have to start again.
    rider: bool,
    failed: Vec<String>,
}

/// Fetch all that is not here, whether or not it ever was, but no simulated rides that were
/// deleted here or are not wanted. `rider` is as for [`put_back`].
async fn restore(
    state: &AppState,
    cloud: &dyn Cloud,
    rider: &mut bool,
    progress: sync::Progress<'_>,
) -> Result<Report, BackupError> {
    let io = BackupError::Io;
    let mut kept = kept(state).map_err(io)?;
    // Simulated ones too: they are here, so they are not missing.
    let mut held = sync::sums(&gathered(state, true).await?);
    held.extend(unwanted(state, &kept).map_err(io)?);
    let mut passed = 0;
    let mut take = |remote: &Remote, bytes: Vec<u8>| {
        if pass_over(state, &mut kept, remote, &bytes)? {
            passed += 1;
            return Ok(());
        }
        put_back(state, remote, &bytes, rider)
    };
    let mut report = sync::restore(cloud, &Kind::ALL, held, &mut take, progress).await?;
    report.rides -= passed;
    Ok(report)
}

/// Bring back what is not here. `None` if the rider stopped it: what had come by
/// then is kept.
#[tauri::command]
pub async fn backup_restore(state: State<'_, AppState>) -> Result<Option<Restored>, String> {
    let _busy = state.backup.busy.lock().await;
    let _working = state.backup.working("restoring");
    let mut rider = false;
    let work = async {
        let drive = drive(&kept(&state).map_err(BackupError::Io)?).await?;
        let progress = |done, total| state.backup.progress(done, total);
        restore(&state, &drive, &mut rider, &progress).await
    };
    let report = tokio::select! {
        done = work => done.map_err(words)?,
        () = state.backup.cancel.notified() => return Ok(None),
    };
    Ok(Some(Restored {
        rides: report.rides,
        routes: report.routes,
        rider,
        failed: report.failed,
    }))
}

/// The rider's choices: whether rides on the simulated bike are backed up too (ones
/// already sent stay there), and whether rides and routes come from their other computers.
#[tauri::command]
pub async fn backup_choose(
    simulated: bool,
    share: bool,
    state: State<'_, AppState>,
) -> Result<(), String> {
    // Waits for work under way, which writes what is kept when it ends.
    let _busy = state.backup.busy.lock().await;
    let mut kept = kept(&state)?;
    kept.simulated = simulated;
    kept.apart = !share;
    keep(&state, &kept)?;
    state.backup.soon();
    Ok(())
}

/// Stop whatever it is doing.
#[tauri::command]
pub fn backup_cancel(state: State<'_, AppState>) {
    state.backup.cancel.notify_waiters();
}

/// Turn it off and forget the sign-in. What is in Google Drive stays there.
#[tauri::command]
pub async fn backup_off(state: State<'_, AppState>) -> Result<(), String> {
    state.backup.cancel.notify_waiters();
    let _busy = state.backup.busy.lock().await;
    let mut kept = kept(&state)?;
    // Off first: it must stay off even if the password store will not open.
    kept.on = false;
    kept.last_unix_ms = None;
    keep(&state, &kept)?;
    state.backup.settle(None);
    vault(&kept.computer, |e| match e.delete_credential() {
        Err(keyring::Error::NoEntry) => Ok(()),
        done => done,
    })
    .await
}

#[cfg(test)]
mod tests {
    use ride_backup::pretend::PretendCloud;
    use ride_data::store::HomeChoice;
    use ride_record::log::{Header, RideLog, Sample};

    use super::*;

    const GPX: &str = r#"<gpx version="1.1" creator="t"><trk><trkseg>
        <trkpt lat="54.40" lon="-3.20"/><trkpt lat="54.41" lon="-3.21"/></trkseg></trk></gpx>"#;

    fn computer(dir: &Path) -> AppState {
        AppState::new(dir.into(), dir.join("exports")).unwrap()
    }

    fn ride(state: &AppState, started_unix_ms: i64, finished: bool) {
        ride_on(state, started_unix_ms, finished, false);
    }

    fn ride_on(state: &AppState, started_unix_ms: i64, finished: bool, simulated: bool) {
        let header = Header {
            started_unix_ms,
            simulated,
            demo: true,
            trainer: "t".into(),
            mass_kg: 85.0,
            feel_pct: 50.0,
            route: None,
            from_home: false,
            ghost: None,
            max_heart_bpm: None,
            ftp_w: None,
        };
        let mut log = RideLog::create(&state.rides_dir(), &header).unwrap();
        let sample = Sample {
            elapsed_s: 1.0,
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
            heart_rate_bpm: None,
        };
        log.append(&sample).unwrap();
        if finished {
            log.finish().unwrap();
        }
    }

    async fn send(from: &AppState, cloud: &PretendCloud) {
        let items = gather(from, false).unwrap();
        let report = sync::back_up(cloud, &items, &|_, _| {}).await.unwrap();
        assert_eq!(report.failed, [""; 0]);
    }

    async fn fetch(to: &AppState, cloud: &PretendCloud) -> (Report, bool) {
        let mut rider = false;
        let report = restore(to, cloud, &mut rider, &|_, _| {}).await.unwrap();
        (report, rider)
    }

    fn set_up(state: &AppState, mass_kg: f64) -> Setup {
        let home = HomeChoice {
            lat: 54.4,
            lon: -3.2,
            bearing_deg: 90.0,
        };
        let setup = Setup {
            mass_kg,
            radius_km: 10.0,
            home,
        };
        state.store.save_setup(&setup).unwrap();
        setup
    }

    #[tokio::test]
    async fn a_new_computer_gets_everything_back() {
        let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (old, new) = (computer(a.path()), computer(b.path()));
        let cloud = PretendCloud::default();
        ride(&old, 1, true);
        ride(&old, 2, true);
        // Not over yet, so not sent.
        ride(&old, 3, false);
        routes::save(&old.routes_dir(), "Loop.gpx", GPX).unwrap();
        routes::rename(&old.routes_dir(), "Loop", "Sunday").unwrap();
        write(
            &old.data_dir.join("areas/pavements.json"),
            br#"{"A":"north"}"#,
        )
        .unwrap();
        // A map, which must stay behind.
        write(&old.data_dir.join("routes/Loop.map/pack.bin"), b"big").unwrap();
        set_up(&old, 92.0);
        old.store.put("feel", "70").unwrap();
        old.store.put("choices", r#"{"ftp":"250"}"#).unwrap();
        send(&old, &cloud).await;
        assert_eq!(cloud.names().len(), 4);
        // Backing up the new one first must not put its empty settings in the way.
        send(&new, &cloud).await;

        let (report, rider) = fetch(&new, &cloud).await;
        assert_eq!((report.rides, report.routes, rider), (2, 1, true));
        assert_eq!(report.failed, [""; 0]);
        assert_eq!(rides::finished(&new.rides_dir()).len(), 2);
        assert_eq!(routes::title(&new.routes_dir(), "Loop", None), "Sunday");
        let fixed = corrections(&new.data_dir.join("areas/pavements.json")).unwrap();
        assert_eq!(fixed["A"], "north");
        let draft = new.store.draft().unwrap().unwrap();
        assert_eq!((draft.lat, draft.mass_kg), (54.4, 92.0));
        assert_eq!(new.store.get("feel").unwrap().as_deref(), Some("70"));
        let choices = new.store.get("choices").unwrap().unwrap();
        assert_eq!(choices, r#"{"ftp":"250"}"#);
        assert_eq!(new.store.setup().unwrap(), None);

        let (again, _) = fetch(&new, &cloud).await;
        assert_eq!(again, Report::default());
    }

    #[tokio::test]
    async fn rides_and_routes_appear_on_the_other_computer_once() {
        let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (one, two) = (computer(a.path()), computer(b.path()));
        let cloud = PretendCloud::default();
        // As each does by itself: send, then fetch.
        let turn = async |who: &AppState| {
            let items = gather(who, false).unwrap();
            sync::back_up(&cloud, &items, &|_, _| {}).await.unwrap();
            let came = fetch_new(who, &cloud, &|_, _| {}).await.unwrap();
            (came.rides, came.routes)
        };
        set_up(&one, 92.0);
        ride(&one, 1, true);
        routes::save(&one.routes_dir(), "Loop.gpx", GPX).unwrap();
        routes::rename(&one.routes_dir(), "Loop", "Sunday").unwrap();
        // Another route that happens to have the same file name.
        let other = GPX.replace("54.41", "54.42");
        routes::save(&two.routes_dir(), "Loop.gpx", &other).unwrap();
        turn(&one).await;

        // Not if the rider wants them apart.
        let set_apart = |apart| {
            let kept = Kept {
                apart,
                ..kept(&two).unwrap()
            };
            keep(&two, &kept).unwrap();
        };
        set_apart(true);
        assert_eq!(turn(&two).await, (0, 0));
        set_apart(false);
        assert_eq!(turn(&two).await, (1, 1));
        let dir = two.routes_dir();
        assert_eq!(routes::saved(&dir).len(), 2);
        // The name goes with the route, not with the one called the same.
        assert_eq!(routes::title(&dir, "Loop 2", None), "Sunday");
        assert_eq!(routes::title(&dir, "Loop", None), "Loop");
        assert_eq!(rides::finished(&two.rides_dir()).len(), 1);
        // Home waits for Restore.
        assert_eq!(two.store.draft().unwrap(), None);
        assert_eq!(turn(&one).await, (0, 1));
        assert_eq!(turn(&one).await, (0, 0));
        assert_eq!(turn(&two).await, (0, 0));

        // Deleted on one, it stays away there and stays put on the other.
        routes::delete(&dir, "Loop 2").unwrap();
        assert_eq!(turn(&two).await, (0, 0));
        assert_eq!(turn(&one).await, (0, 0));
        assert_eq!(routes::saved(&dir), ["Loop"]);
        assert_eq!(routes::saved(&one.routes_dir()).len(), 2);
        // Until it is asked for.
        assert_eq!(fetch(&two, &cloud).await.0.routes, 1);
    }

    #[tokio::test]
    async fn simulated_rides_come_only_where_wanted_and_stay_deleted() {
        let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (one, two) = (computer(a.path()), computer(b.path()));
        let cloud = PretendCloud::default();
        ride_on(&one, 1, true, true);
        ride(&one, 2, true);
        let items = gather(&one, true).unwrap();
        sync::back_up(&cloud, &items, &|_, _| {}).await.unwrap();
        let fetched = async |who: &AppState| {
            let came = fetch_new(who, &cloud, &|_, _| {}).await.unwrap();
            let here = rides::finished(&who.rides_dir()).into_iter();
            (came.rides, here.map(|r| r.file).collect::<Vec<_>>())
        };
        assert_eq!(fetched(&two).await, (1, vec!["2.ride".to_string()]));
        // Fetched once to find that out, and not again.
        assert_eq!(kept(&two).unwrap().passed_over.len(), 1);
        assert_eq!(fetched(&two).await.0, 0);

        let wanted = Kept {
            simulated: true,
            ..kept(&two).unwrap()
        };
        keep(&two, &wanted).unwrap();
        assert_eq!(fetched(&two).await.0, 1);
        delete_simulated(&two, &["1.ride".into()]).unwrap();
        assert_eq!(fetched(&two).await, (0, vec!["2.ride".to_string()]));
        // Nor does Restore bring it back, though it would a real ride that was lost.
        std::fs::remove_file(two.rides_dir().join("2.ride")).unwrap();
        assert_eq!(fetch(&two, &cloud).await.0.rides, 1);
        assert_eq!(rides::finished(&two.rides_dir())[0].file, "2.ride");

        // Restore leaves them out where they were never wanted, and does not count them.
        let c = tempfile::tempdir().unwrap();
        let three = computer(c.path());
        assert_eq!(fetch(&three, &cloud).await.0.rides, 1);
        assert_eq!(fetch(&three, &cloud).await.0, Report::default());

        // Deleted where it was made, with simulated rides not wanted there.
        assert_eq!(fetched(&one).await.0, 0);
        delete_simulated(&one, &["1.ride".into()]).unwrap();
        assert_eq!(fetched(&one).await, (0, vec!["2.ride".to_string()]));
    }

    #[test]
    fn a_choice_made_before_rides_were_shared_still_holds() {
        let old: Kept = serde_json::from_str(r#"{"routes_apart":true}"#).unwrap();
        assert!(old.apart);
    }

    #[test]
    fn simulated_rides_stay_here_unless_asked_for() {
        let dir = tempfile::tempdir().unwrap();
        let state = computer(dir.path());
        ride_on(&state, 1, true, true);
        ride_on(&state, 2, true, false);
        let rides = |simulated| {
            let all = gather(&state, simulated).unwrap();
            let rides = all.into_iter().filter(|i| i.kind == Kind::Ride);
            rides.map(|i| i.name).collect::<Vec<_>>()
        };
        assert!(!kept(&state).unwrap().simulated);
        assert_eq!(rides(false), ["2.ride"]);
        assert_eq!(rides(true), ["2.ride", "1.ride"]);
    }

    #[tokio::test]
    async fn home_comes_from_the_newest_settings() {
        let cloud = PretendCloud::default();
        for mass_kg in [80.0, 95.0] {
            let dir = tempfile::tempdir().unwrap();
            let state = computer(dir.path());
            set_up(&state, mass_kg);
            send(&state, &cloud).await;
        }
        let dir = tempfile::tempdir().unwrap();
        let new = computer(dir.path());
        assert!(fetch(&new, &cloud).await.1);
        assert_eq!(new.store.draft().unwrap().unwrap().mass_kg, 95.0);
    }

    #[tokio::test]
    async fn nothing_already_here_is_changed() {
        let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (one, two) = (computer(a.path()), computer(b.path()));
        let cloud = PretendCloud::default();
        let fixes = "areas/pavements.json";
        set_up(&one, 92.0);
        ride(&one, 1, true);
        routes::save(&one.routes_dir(), "Loop.gpx", GPX).unwrap();
        routes::rename(&one.routes_dir(), "Loop", "Theirs").unwrap();
        write(&one.data_dir.join(fixes), br#"{"A":"north","B":"both"}"#).unwrap();
        send(&one, &cloud).await;

        let mine = set_up(&two, 70.0);
        two.store.put("choices", r#"{"ftp":"200"}"#).unwrap();
        ride(&two, 1, false);
        let before = std::fs::read(two.rides_dir().join("1.ride")).unwrap();
        routes::save(&two.routes_dir(), "Loop.gpx", GPX).unwrap();
        routes::rename(&two.routes_dir(), "Loop", "Mine").unwrap();
        write(&two.data_dir.join(fixes), br#"{"A":"south"}"#).unwrap();

        let (report, rider) = fetch(&two, &cloud).await;
        assert!(!rider);
        assert_eq!(report.failed.len(), 1);
        assert_eq!(
            std::fs::read(two.rides_dir().join("1.ride")).unwrap(),
            before
        );
        assert_eq!(two.store.setup().unwrap(), Some(mine));
        assert_eq!(two.store.draft().unwrap(), None);
        let choices = two.store.get("choices").unwrap().unwrap();
        assert_eq!(choices, r#"{"ftp":"200"}"#);
        assert_eq!(routes::title(&two.routes_dir(), "Loop", None), "Mine");
        let fixed = corrections(&two.data_dir.join(fixes)).unwrap();
        assert_eq!((&*fixed["A"], &*fixed["B"]), ("south", "both"));
    }

    /// By hand, as build machines have no password store:
    /// `cargo test -p ride-desktop password_store -- --ignored`.
    #[tokio::test]
    #[ignore = "uses this computer's password store"]
    async fn the_password_store_keeps_and_forgets() {
        let name = "trundle-test";
        vault(name, |e| e.set_password("kept")).await.unwrap();
        let got = vault(name, |e| e.get_password()).await;
        vault(name, |e| e.delete_credential()).await.unwrap();
        assert_eq!(got.unwrap(), "kept");
        assert!(vault(name, |e| e.get_password()).await.is_err());
    }

    #[test]
    fn a_file_that_is_not_what_it_says_is_not_kept() {
        let dir = tempfile::tempdir().unwrap();
        let state = computer(dir.path());
        for (kind, name) in [
            (Kind::Ride, "1.ride"),
            (Kind::Ride, "../1.ride"),
            (Kind::Ride, ".ride"),
            (Kind::Route, "a.gpx"),
            (Kind::Settings, "settings-1.json"),
        ] {
            let remote = Remote {
                id: "1".into(),
                kind,
                name: name.into(),
                sha256: String::new(),
                modified: String::new(),
            };
            let kept = put_back(&state, &remote, b"rubbish", &mut false);
            assert!(kept.is_err(), "{name}");
        }
        assert!(!state.rides_dir().exists());
        assert!(routes::saved(&state.routes_dir()).is_empty());
    }
}
