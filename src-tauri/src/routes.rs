//! What the screens need to draw a route: a GPX file about to be ridden, or a
//! ride just finished. Lines are `[lon, lat]`; profiles `[distance, height]`.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::Serialize;

use ride_core::area::AreaPack;
use ride_core::generate::{self, Shape, Terrain, Wish};
use ride_core::gpx::{self, Matched};
use ride_core::graph::{Dir, SegmentId};
use ride_core::home::way_to_start;
use ride_core::ridden::Ridden;
use ride_data::coords::{bng_to_wgs84, wgs84_to_bng};
use ride_data::graphbuild::ElevationSource;
use ride_data::paths;
use ride_record::log::{Ride, Sample};
use ride_record::rides::{self, Summary};

/// As fine as the roads themselves, so the trail stays on them round bends.
const STEP_M: f64 = 5.0;
/// A route starting nearer home than this starts at home, near enough.
const AT_HOME_M: f64 = 100.0;

#[derive(Clone, Debug, Serialize)]
pub struct RoutePreview {
    pub distance_m: f64,
    pub climbing_m: f64,
    /// Share of the file that lies on roads of the map, percent.
    pub matched_pct: f64,
    pub line: Vec<[f64; 2]>,
    pub profile: Vec<[f64; 2]>,
    /// Metres with no road on the map, ridden on the file's own line.
    pub own_m: f64,
    /// Those parts of `line`.
    pub own: Vec<Vec<[f64; 2]>>,
    /// Metres by road from home to its start, if that is any way off.
    pub to_start_m: Option<f64>,
    /// Where it runs, for the scenery: east, north, height and metres from the
    /// start.
    #[serde(skip)]
    pub path: Vec<[f64; 4]>,
}

/// The figures and shape of one finished ride. `None` is not known, never nought.
#[derive(Debug, Serialize)]
pub struct RideDetail {
    #[serde(flatten)]
    pub summary: Summary,
    pub average_speed_mps: Option<f64>,
    pub max_speed_mps: Option<f64>,
    pub max_power_w: Option<f64>,
    pub weighted_power_w: Option<f64>,
    /// The rider's FTP when they rode it, if they had set one.
    pub ftp_w: Option<u16>,
    pub average_cadence_rpm: Option<f64>,
    pub max_heart_rate_bpm: Option<u8>,
    /// Seconds in each heart rate zone.
    pub zone_seconds: Option<[u32; 5]>,
    pub line: Vec<[f64; 2]>,
    pub graph: Vec<GraphPoint>,
}

/// A few seconds of a ride, for its graphs. `None` is not known, never nought.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct GraphPoint {
    pub time_s: f64,
    pub distance_m: Option<f64>,
    /// `[lon, lat]`.
    pub at: Option<[f64; 2]>,
    pub height_m: Option<f64>,
    pub speed_mps: Option<f64>,
    pub power_w: Option<f64>,
    pub cadence_rpm: Option<f64>,
    pub heart_rate_bpm: Option<f64>,
}

/// Most points in a graph: more than this is only jitter.
pub const GRAPH_POINTS: usize = 600;

fn graph(samples: &[Sample]) -> Vec<GraphPoint> {
    let mean = |piece: &[Sample], of: fn(&Sample) -> Option<f64>| {
        let known: Vec<f64> = piece.iter().filter_map(of).collect();
        (!known.is_empty()).then(|| known.iter().sum::<f64>() / known.len() as f64)
    };
    samples
        .chunks(samples.len().div_ceil(GRAPH_POINTS).max(1))
        .filter_map(|piece| {
            let last = piece.last()?;
            Some(GraphPoint {
                time_s: last.elapsed_s,
                distance_m: Some(last.distance_m),
                at: Some(lonlat(last.position)?),
                height_m: Some(last.elevation_m),
                speed_mps: mean(piece, |s| Some(s.speed_mps)),
                // With the trainer out of touch, there is no telling.
                power_w: mean(piece, |s| s.connected.then_some(s.power_w)),
                cadence_rpm: mean(piece, |s| s.connected.then_some(s.cadence_rpm)),
                heart_rate_bpm: mean(piece, |s| s.heart_rate_bpm.map(f64::from)),
            })
        })
        .collect()
}

/// Map to fetch, in 2.5 km blocks of heights: all of it, and what is not here.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Blocks {
    pub total: usize,
    pub missing: usize,
    /// The map of England has to come as well.
    pub england: bool,
}

/// A route from a file, or a saved one opened again.
#[derive(Debug, Serialize)]
pub struct OpenRoute {
    pub name: String,
    /// What the screens call it.
    pub title: String,
    /// `None` when none of it is on the map.
    pub preview: Option<RoutePreview>,
    /// What a map of its own would take, when a good part of it is off the
    /// map there is.
    pub map: Option<Blocks>,
}

/// A route made up for the rider, not saved yet.
#[derive(Debug, Serialize)]
pub struct MadeRoute {
    pub name: String,
    pub gpx: String,
    pub preview: RoutePreview,
    /// Metres of road the rider has not ridden, if those were asked for.
    pub new_m: Option<f64>,
    /// How far from home it starts, if it does not start there.
    pub from_home_m: Option<f64>,
}

/// One saved route, to pick from a list or a map.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RouteCard {
    pub name: String,
    pub title: String,
    pub distance_m: f64,
    pub saved_unix_ms: u64,
    /// `[lon, lat]`, drawn small: only its shape.
    pub line: Vec<[f64; 2]>,
    /// Whether it can be ridden with no more to download.
    pub ready: bool,
}

/// Most points in a line drawn small.
const CARD_POINTS: usize = 240;
/// The rider's own names for routes, by file name.
const TITLES: &str = "titles.json";
const LONGEST_TITLE: usize = 80;

/// The rider's own names for routes, by the names of their files.
fn titles(dir: &Path) -> BTreeMap<String, String> {
    std::fs::read_to_string(dir.join(TITLES))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

/// Call a saved route something else; nothing goes back to its file's name.
/// The file stays as it is: past rides and its map know it by that.
pub fn rename(dir: &Path, name: &str, title: &str) -> Result<(), String> {
    find(dir, name)?;
    retitle(dir, name, title).map_err(|e| format!("the name was not saved: {e}"))
}

fn retitle(dir: &Path, name: &str, title: &str) -> std::io::Result<()> {
    let mut all = titles(dir);
    let title: String = title
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .filter(|c| !c.is_control())
        .take(LONGEST_TITLE)
        .collect();
    let same = if title.is_empty() {
        all.remove(name).is_none()
    } else {
        all.insert(name.to_string(), title.clone()) == Some(title)
    };
    if same {
        return Ok(());
    }
    let part = dir.join("titles.part");
    std::fs::write(&part, serde_json::to_vec_pretty(&all)?)?;
    std::fs::rename(part, dir.join(TITLES))
}

/// The rider's own names for routes, by the checksums of their files: another
/// computer may keep the same route under another file name.
pub fn titles_by_sum(dir: &Path) -> BTreeMap<String, String> {
    let named = titles(dir).into_iter();
    named
        .filter_map(|(name, title)| Some((sum_of(dir, &name)?, title)))
        .collect()
}

fn sum_of(dir: &Path, name: &str) -> Option<String> {
    Some(ride_backup::sha256(
        &std::fs::read(find(dir, name).ok()?).ok()?,
    ))
}

/// Take in names given on another computer, for saved routes with none here.
pub fn adopt_titles(dir: &Path, theirs: &BTreeMap<String, String>) -> std::io::Result<()> {
    let ours = titles(dir);
    for name in saved(dir) {
        if !ours.contains_key(&name)
            && let Some(title) = sum_of(dir, &name).and_then(|sum| theirs.get(&sum))
        {
            retitle(dir, &name, title)?;
        }
    }
    Ok(())
}

/// Delete a route and its name; its map is the caller's.
pub fn delete(dir: &Path, name: &str) -> Result<(), String> {
    std::fs::remove_file(find(dir, name)?).map_err(|e| e.to_string())?;
    // A name left behind would go to the next route of this file name.
    retitle(dir, name, "").map_err(|e| e.to_string())
}

/// A name without what a website adds to the files it hands out, such as
/// `2026-12-30_3442441161_GPX Download_ Brockenhurst loop - komoot`.
fn tidy(name: &str) -> String {
    let mut parts = name.splitn(3, '_');
    let digits = |s: Option<&str>| {
        s.is_some_and(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit() || c == '-'))
    };
    let mut rest = name;
    if digits(parts.next())
        && digits(parts.next())
        && let Some(last) = parts.next()
    {
        rest = last;
    }
    for start in ["GPX Download:", "GPX Download_"] {
        rest = rest.strip_prefix(start).unwrap_or(rest).trim();
    }
    rest = rest.strip_suffix("- komoot").unwrap_or(rest).trim();
    let words = if rest.contains(' ') {
        rest.to_string()
    } else {
        rest.replace('_', " ")
    };
    let words = words.trim();
    if words.is_empty() { name } else { words }.to_string()
}

/// What to call a route: the rider's name for it, else the one in its file,
/// else what is worth reading of the file's own.
pub fn title(dir: &Path, name: &str, xml: Option<&str>) -> String {
    if let Some(title) = titles(dir).remove(name) {
        return title;
    }
    let read = || std::fs::read_to_string(find(dir, name).ok()?).ok();
    let inside = match xml {
        Some(xml) => gpx::name(xml),
        None => read().and_then(|xml| gpx::name(&xml)),
    };
    match inside.map(|t| tidy(&t)) {
        // Made up again alike: the file's name has the number.
        Some(t) if name.starts_with(&t) => tidy(name),
        Some(t) => t,
        None => tidy(name),
    }
}

/// The saved routes, newest first. `ready` says if a route, by name and line
/// in BNG metres, has its map.
pub fn cards(dir: &Path, ready: impl Fn(&str, &[[f64; 2]]) -> bool) -> Vec<RouteCard> {
    let card = |name: String| {
        let path = path_of(dir, &name);
        let xml = std::fs::read_to_string(&path).unwrap_or_default();
        let saved = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        // One that cannot be read is still listed, to be deleted.
        let points = track(&xml).unwrap_or_default();
        let every = points.len().div_ceil(CARD_POINTS).max(1);
        let mut few: Vec<_> = points.iter().copied().step_by(every).collect();
        few.extend(points.last());
        RouteCard {
            title: title(dir, &name, Some(&xml)),
            distance_m: points
                .windows(2)
                .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
                .sum(),
            saved_unix_ms: saved
                .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_millis() as u64),
            ready: !few.is_empty() && ready(&name, &few),
            line: few.into_iter().filter_map(lonlat).collect(),
            name,
        }
    };
    saved(dir).into_iter().map(card).collect()
}

/// A GPX file that has just been downloaded.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Downloaded {
    pub file: String,
    pub gpx: String,
}

/// Bigger than any route.
const LARGEST_GPX: u64 = 50_000_000;

/// Watches a folder for GPX files that were not in it before.
#[derive(Debug)]
pub struct Downloads {
    dir: PathBuf,
    seen: HashSet<(PathBuf, SystemTime)>,
}

impl Downloads {
    pub fn watch(dir: PathBuf) -> Self {
        let seen = Self::files(&dir).into_iter().collect();
        Self { dir, seen }
    }

    fn files(dir: &Path) -> Vec<(PathBuf, SystemTime)> {
        std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| {
                let path = e.path();
                path.extension()
                    .is_some_and(|x| x.eq_ignore_ascii_case("gpx"))
            })
            .filter_map(|e| {
                let about = e.metadata().ok()?;
                let fits = about.is_file() && about.len() <= LARGEST_GPX;
                fits.then_some((e.path(), about.modified().ok()?))
            })
            .collect()
    }

    /// The oldest new file, once it is all there. Each is told of once.
    pub fn next(&mut self) -> Option<Downloaded> {
        let mut new = Self::files(&self.dir);
        new.retain(|f| !self.seen.contains(f));
        new.sort_by_key(|f| f.1);
        new.into_iter().find_map(|found| {
            let gpx = std::fs::read_to_string(&found.0).ok()?;
            // Still being written.
            if !gpx.trim_end().ends_with("</gpx>") {
                return None;
            }
            let file = found.0.file_name()?.to_string_lossy().into_owned();
            self.seen.insert(found);
            Some(Downloaded { file, gpx })
        })
    }
}

fn path_of(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{name}.gpx"))
}

/// Saved routes by name, newest first.
pub fn saved(dir: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut found: Vec<(SystemTime, String)> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let name = name.strip_suffix(".gpx")?.to_string();
            Some((e.metadata().ok()?.modified().ok()?, name))
        })
        .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    found.into_iter().map(|(_, name)| name).collect()
}

/// Where the map fetched for one route alone is, if it has one.
pub fn map_dir(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{name}.map"))
}

/// Keep a GPX file under the name [`name_for`] gives it.
pub fn save(dir: &Path, file: &str, xml: &str) -> std::io::Result<String> {
    let name = name_for(dir, file, xml);
    let path = path_of(dir, &name);
    if !path.exists() {
        std::fs::create_dir_all(dir)?;
        // Of a route of this name deleted by hand.
        let _ = std::fs::remove_dir_all(map_dir(dir, &name));
        std::fs::write(path, xml)?;
    }
    Ok(name)
}

/// What to call a GPX file: its own name, without its folder or anything a file
/// name cannot hold. A different route already called that gives this one a
/// number; the same one is the same.
pub fn name_for(dir: &Path, file: &str, xml: &str) -> String {
    let base = match file
        .len()
        .checked_sub(4)
        .and_then(|i| file.split_at_checked(i))
    {
        Some((stem, ext)) if ext.eq_ignore_ascii_case(".gpx") => stem,
        _ => file,
    };
    let clean: String = base
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => ' ',
            c if c.is_control() => ' ',
            c => c,
        })
        .take(80)
        .collect();
    let clean = clean.trim_matches(|c: char| c == '.' || c.is_whitespace());
    let clean = if clean.is_empty() { "Route" } else { clean };
    let mut name = clean.to_string();
    let mut n = 2;
    loop {
        let path = path_of(dir, &name);
        if !path.exists() || std::fs::read(&path).is_ok_and(|old| old == xml.as_bytes()) {
            return name;
        }
        name = format!("{clean} {n}");
        n += 1;
    }
}

/// The file of a saved route. Only names that [`saved`] lists are accepted, so
/// a name can never leave the folder.
pub fn find(dir: &Path, name: &str) -> Result<PathBuf, String> {
    saved(dir)
        .iter()
        .find(|s| *s == name)
        .map(|s| path_of(dir, s))
        .ok_or_else(|| "that route is no longer saved".into())
}

fn lonlat([e, n]: [f64; 2]) -> Option<[f64; 2]> {
    bng_to_wgs84(e, n).ok().map(|(lat, lon)| [lon, lat])
}

/// The points of a GPX file in BNG metres.
pub fn track(xml: &str) -> Result<Vec<[f64; 2]>, String> {
    gpx::parse(xml)?
        .into_iter()
        .map(|[lat, lon]| {
            let place = wgs84_to_bng(lat, lon).map(|(e, n)| [e, n]);
            place.map_err(|_| {
                format!("this route goes outside Britain, to {lat:.2}, {lon:.2}. Trundle has maps of England only")
            })
        })
        .collect()
}

/// The points of a saved route.
pub fn read(dir: &Path, name: &str) -> Result<Vec<[f64; 2]>, String> {
    track(&std::fs::read_to_string(find(dir, name)?).map_err(|e| e.to_string())?)
}

/// Fit a track to the area's roads, with paths added to `area` along the
/// track's own line where there are none. No `ground`, no paths.
pub fn fit(
    area: &mut AreaPack,
    track: &[[f64; 2]],
    ground: Option<&mut dyn ElevationSource>,
) -> Result<(Matched, RoutePreview), String> {
    if let Some(ground) = ground {
        paths::add(area, track, ground);
    }
    let m = gpx::match_track(&area.graph, track)?;
    let mut preview = preview(area, &m);
    preview.to_start_m = area
        .home
        .as_ref()
        .and_then(|home| way_to_start(&area.graph, home, &m))
        .map(|way| way.length_m(&area.graph))
        .filter(|&m| m > AT_HOME_M);
    Ok((m, preview))
}

/// The same route, but beginning with the way there from home.
pub fn from_home(area: &AreaPack, m: &Matched) -> Result<(Matched, RoutePreview), String> {
    let home = area.home.as_ref().ok_or("set your home first")?;
    let m = way_to_start(&area.graph, home, m)
        .ok_or("no road on your map leads to the start of this route")?
        .then(m);
    let preview = preview(area, &m);
    Ok((m, preview))
}

/// The route as it will be ridden, with our heights, never the file's.
pub fn preview(area: &AreaPack, m: &Matched) -> RoutePreview {
    let (mut line, mut profile, mut path) = (Vec::new(), Vec::new(), Vec::new());
    let (mut own, mut own_m) = (Vec::new(), 0.0);
    let (mut distance, mut climbing, mut last) = (0.0, 0.0, None::<f64>);
    for (i, &(id, dir)) in m.legs.iter().enumerate() {
        let Some(segment) = area.graph.segment(id) else {
            continue;
        };
        let length = segment.length_m();
        // Measured in the direction of travel.
        let along = |at: f64| match dir {
            Dir::Forward => at,
            Dir::Reverse => length - at,
        };
        let (from, to) = m.span(&area.graph, i);
        let begun = line.len();
        let mut d = from;
        loop {
            let at = along(d);
            let place = segment.point_at(at).0;
            line.extend(lonlat(place));
            if let Some(h) = area.elev_at(id, at) {
                climbing += last.map_or(0.0, |l| (h - l).max(0.0));
                last = Some(h);
                profile.push([distance + d - from, h]);
                path.push([place[0], place[1], h, distance + d - from]);
            }
            if d >= to {
                break;
            }
            d = (d + STEP_M).min(to);
        }
        distance += to - from;
        if paths::is_path(segment) {
            own_m += to - from;
            own.push(line[begun..].to_vec());
        }
    }
    RoutePreview {
        distance_m: distance,
        climbing_m: climbing,
        matched_pct: m.matched * 100.0,
        line,
        profile,
        own_m,
        own,
        to_start_m: None,
        path,
    }
}

/// Most places a made-up route can be asked to pass; `pins.ts` has the same.
const MOST_PINS: usize = 10;
/// The screen puts them on a road, so further off than this is another map.
const PIN_OFF_M: f64 = 100.0;

/// The roads that places picked on the map are on, `[lon, lat]`.
fn pinned(area: &AreaPack, via: &[[f64; 2]]) -> Result<Vec<(SegmentId, f64)>, String> {
    if via.len() > MOST_PINS {
        return Err(format!("a route can have up to {MOST_PINS} places"));
    }
    let on_road = |&[lon, lat]: &[f64; 2]| {
        let (e, n) = wgs84_to_bng(lat, lon).ok()?;
        let (id, at_m, off) = area.graph.nearest([e, n])?;
        (off <= PIN_OFF_M).then_some((id, at_m))
    };
    via.iter()
        .enumerate()
        .map(|(i, pin)| on_road(pin).ok_or(format!("place {} is not on your map", i + 1)))
        .collect()
}

/// Routes from home through `via` that suit `wish`, best first. With where the rider
/// has `been`, they take in new roads.
pub fn make(
    area: &AreaPack,
    wish: Wish,
    via: &[[f64; 2]],
    been: Option<&Ridden>,
) -> Result<Vec<MadeRoute>, String> {
    let home = area.home.as_ref().ok_or("set your home first")?;
    let via = pinned(area, via)?;
    let made = generate::generate(area, home.segment, home.at_m, wish, &via, been)
        .into_iter()
        .map(|route| {
            let preview = preview(area, &route.way);
            let km = (preview.distance_m / 1000.0).round();
            let terrain = match wish.terrain {
                Terrain::Flat => "Flat",
                Terrain::Rolling => "Rolling",
                Terrain::Hilly => "Hilly",
            };
            let shape = match wish.shape {
                Shape::Loop => "Loop",
                Shape::OneWay => "One Way",
            };
            let start = preview.path.first().map_or(home.position, |p| [p[0], p[1]]);
            let off = [0, 1].map(|k| start[k] - home.position[k]);
            let from_home_m = Some(off[0].hypot(off[1])).filter(|m| *m > AT_HOME_M);
            // Where it lies from home, wherever it starts.
            let heading = from_home_m.map_or(route.heading, |_| off[1].atan2(off[0]));
            let way = towards(crate::compass(heading));
            let off_road = if wish.off_road { "Off-Road " } else { "" };
            let quiet = if wish.quiet { "Quiet " } else { "" };
            let new = if been.is_some() { "New Roads " } else { "" };
            let name = format!("{km} km {terrain} {quiet}{off_road}{new}{shape} {way}");
            MadeRoute {
                gpx: to_gpx(&name, &preview.line),
                name,
                preview,
                new_m: route.new_m,
                from_home_m,
            }
        })
        .collect();
    Ok(made)
}

fn towards(bearing_deg: f64) -> &'static str {
    const NAMES: [&str; 8] = [
        "North",
        "North East",
        "East",
        "South East",
        "South",
        "South West",
        "West",
        "North West",
    ];
    NAMES[(bearing_deg / 45.0).round().rem_euclid(8.0) as usize]
}

/// `name` is ours, so it needs no escaping.
fn to_gpx(name: &str, line: &[[f64; 2]]) -> String {
    let points: String = line
        .iter()
        .map(|[lon, lat]| format!("<trkpt lat=\"{lat:.7}\" lon=\"{lon:.7}\"/>\n"))
        .collect();
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <gpx version=\"1.1\" creator=\"Trundle\" xmlns=\"http://www.topografix.com/GPX/1/1\">\n\
         <trk><name>{name}</name><trkseg>\n{points}</trkseg></trk></gpx>\n"
    )
}

pub fn detail(summary: Summary, ride: &Ride) -> RideDetail {
    let samples = &ride.samples;
    let pedalled: Vec<f64> = samples
        .iter()
        .map(|s| s.cadence_rpm)
        .filter(|&c| c > 0.0)
        .collect();
    let max = |f: fn(&Sample) -> f64| samples.iter().map(f).fold(0.0, f64::max);
    // A point every few seconds is plenty to draw.
    let every = samples.len() / 1500 + 1;
    RideDetail {
        average_speed_mps: summary.distance_m.map(|m| m / summary.duration_s.max(1.0)),
        max_speed_mps: Some(max(|s| s.speed_mps)),
        max_power_w: Some(max(|s| s.power_w)),
        weighted_power_w: Some(rides::weighted_power_w(samples)),
        ftp_w: ride.header.ftp_w,
        average_cadence_rpm: Some(pedalled.iter().sum::<f64>() / pedalled.len().max(1) as f64),
        zone_seconds: rides::zone_seconds(ride),
        max_heart_rate_bpm: samples.iter().filter_map(|s| s.heart_rate_bpm).max(),
        line: samples
            .iter()
            .step_by(every)
            .filter_map(|s| lonlat(s.position))
            .collect(),
        graph: graph(samples),
        summary,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn graphs_are_evened_out_and_leave_gaps_where_nothing_was_known() {
        let sample = |i: u32| Sample {
            elapsed_s: f64::from(i),
            position: [450_000.0 + f64::from(i), 200_000.0],
            at_m: 0.0,
            elevation_m: 50.0,
            distance_m: f64::from(i),
            speed_mps: 5.0,
            power_w: if i <= 1200 {
                f64::from(i % 2) * 200.0
            } else {
                0.0
            },
            cadence_rpm: 80.0,
            grade_sent_pct: 0.0,
            segment: 0,
            forward: true,
            connected: i <= 1200,
            heart_rate_bpm: (i > 1200).then_some(140),
        };
        let long: Vec<_> = (1..=2400).map(sample).collect();
        let points = graph(&long);
        assert_eq!(points.len(), GRAPH_POINTS);
        let (first, last) = (&points[0], &points[GRAPH_POINTS - 1]);
        assert_eq!((first.time_s, first.power_w), (4.0, Some(100.0)));
        assert_eq!(first.heart_rate_bpm, None);
        assert_eq!((last.time_s, last.heart_rate_bpm), (2400.0, Some(140.0)));
        assert_eq!((last.power_w, last.cadence_rpm), (None, None));
        assert_eq!(graph(&long[..3]).len(), 3);
        assert!(graph(&[]).is_empty());
    }

    #[test]
    fn a_route_abroad_says_so() {
        let gpx = |lat: f64, lon: f64| {
            format!(
                r#"<gpx><trkpt lat="{lat}" lon="{lon}"/><trkpt lat="{lat}" lon="{lon}"/></gpx>"#
            )
        };
        assert_eq!(track(&gpx(51.5, -1.1)).unwrap().len(), 2);
        let problem = track(&gpx(47.4, 8.796846)).unwrap_err();
        assert!(
            problem.contains("outside Britain, to 47.40, 8.80"),
            "{problem}"
        );
    }

    #[test]
    fn routes_are_called_what_people_would_call_them() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        let file = |name: &str| format!("<gpx><trk><name>{name}</name></trk></gpx>");
        let long = "2026-12-30_3442441161_GPX Download_ Brockenhurst loop - komoot";
        let name = save(dir, long, &file("GPX Download: Brockenhurst loop")).unwrap();
        assert_eq!(title(dir, &name, None), "Brockenhurst loop");
        // With no name inside, from the file's.
        assert_eq!(title(dir, long, Some("<gpx/>")), "Brockenhurst loop");
        assert_eq!(title(dir, "ROUVY_Fell", Some("<gpx/>")), "ROUVY Fell");
        assert_eq!(title(dir, "2026-12-30_12", Some("<gpx/>")), "2026-12-30 12");
        // Two alike keep the number that tells them apart.
        let alike = Some(file("20 km Loop"));
        assert_eq!(title(dir, "20 km Loop 2", alike.as_deref()), "20 km Loop 2");

        // The rider's own name wins, and goes with the route.
        rename(dir, &name, "  Pub \n Run ").unwrap();
        assert_eq!(title(dir, &name, None), "Pub Run");
        rename(dir, &name, " ").unwrap();
        assert_eq!(title(dir, &name, None), "Brockenhurst loop");
        rename(dir, &name, "Pub Run").unwrap();
        delete(dir, &name).unwrap();
        assert!(saved(dir).is_empty() && titles(dir).is_empty());
        assert!(rename(dir, &name, "Gone").is_err());
    }

    #[test]
    fn saved_routes_are_drawn_small_and_a_broken_one_can_still_be_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let points: String = (0..=1000)
            .map(|i| {
                format!(
                    r#"<trkpt lat="{}" lon="-1.0"/>"#,
                    51.0 + f64::from(i) * 1e-4
                )
            })
            .collect();
        save(dir.path(), "North.gpx", &format!("<gpx>{points}</gpx>")).unwrap();
        save(dir.path(), "Broken.gpx", "oops").unwrap();
        let cards = cards(dir.path(), |name, line| name == "North" && line.len() > 100);
        let get = |name: &str| cards.iter().find(|c| c.name == name).unwrap();
        let north = get("North");
        assert!(
            (north.distance_m - 11_120.0).abs() < 30.0,
            "{}",
            north.distance_m
        );
        assert!(north.ready && north.line.len() <= CARD_POINTS + 1);
        assert!((north.line.last().unwrap()[1] - 51.1).abs() < 1e-4);
        assert!(!get("Broken").ready && get("Broken").line.is_empty());
    }

    #[test]
    fn only_new_and_whole_downloads_are_picked_up_and_once() {
        let dir = tempfile::tempdir().unwrap();
        let put = |name: &str, text: &str| std::fs::write(dir.path().join(name), text).unwrap();
        put("old.gpx", "<gpx></gpx>");
        let mut downloads = Downloads::watch(dir.path().into());
        assert_eq!(downloads.next(), None);
        put("photo.jpg", "x");
        put("new.gpx", "<gpx><trk>");
        assert_eq!(downloads.next(), None);
        put("new.gpx", "<gpx></gpx>\n");
        assert_eq!(downloads.next().unwrap().file, "new.gpx");
        assert_eq!(downloads.next(), None);
        assert_eq!(Downloads::watch(dir.path().join("none")).next(), None);
    }

    #[test]
    fn routes_are_kept_by_name_and_never_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path().join("routes");
        assert!(saved(&dir).is_empty());
        assert_eq!(save(&dir, "Sunday Loop.GPX", "a").unwrap(), "Sunday Loop");
        // The same file again is the same route; a different one is another.
        assert_eq!(save(&dir, "Sunday Loop.gpx", "a").unwrap(), "Sunday Loop");
        assert_eq!(save(&dir, "Sunday Loop.gpx", "b").unwrap(), "Sunday Loop 2");
        assert_eq!(saved(&dir).len(), 2);
        let path = find(&dir, "Sunday Loop").unwrap();
        assert_eq!(std::fs::read_to_string(path).unwrap(), "a");
    }

    #[test]
    fn route_names_cannot_leave_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        let routes = dir.path().join("routes");
        std::fs::write(dir.path().join("secret.gpx"), "x").unwrap();
        assert_eq!(save(&routes, "../secret.gpx", "a").unwrap(), "secret");
        assert_eq!(save(&routes, "é.gpx", "a").unwrap(), "é");
        assert_eq!(save(&routes, "..", "a").unwrap(), "Route");
        assert!(find(&routes, "../secret").is_err());
        assert!(routes.join("secret.gpx").exists());
    }

    #[test]
    fn a_route_made_up_comes_back_the_same_from_its_file() {
        let mut area = crate::demo_area().unwrap();
        let start = area.graph.segment(0).unwrap().point_at(20.0).0;
        area.home = Some(ride_core::area::Home {
            position: start,
            segment: 0,
            at_m: 20.0,
        });
        let on = |id| {
            let place = area.graph.segment(id).unwrap().point_at(30.0).0;
            lonlat(place).unwrap()
        };
        let pins = [on(area.graph.segment_count() as u32 / 2)];
        let cases = (4..12).flat_map(|h| [(h, &[][..]), (h, &pins[..])]);
        let made: Vec<_> = cases
            .flat_map(|(h, via)| {
                let wish = Wish {
                    metres: f64::from(h) * 250.0,
                    terrain: Terrain::Rolling,
                    shape: Shape::Loop,
                    off_road: false,
                    quiet: false,
                    fill: false,
                    seed: 1,
                };
                make(&area, wish, via, None).unwrap()
            })
            .collect();
        let mut found = 0;
        for route in made {
            found += 1;
            assert!(route.name.contains(" km Rolling Loop "));
            let (_, again) = fit(&mut area, &track(&route.gpx).unwrap(), None).unwrap();
            assert!((again.distance_m - route.preview.distance_m).abs() < 30.0);
            assert!(again.matched_pct > 99.0);
        }
        assert!(found > 0);
        let wish = Wish {
            metres: 1000.0,
            terrain: Terrain::Rolling,
            shape: Shape::Loop,
            off_road: false,
            quiet: false,
            fill: false,
            seed: 1,
        };
        let problem = make(&area, wish, &[pins[0], [-3.0, 54.0]], None).unwrap_err();
        assert_eq!(problem, "place 2 is not on your map");
        assert!(make(&area, wish, &[pins[0]; MOST_PINS + 1], None).is_err());
        assert_eq!(towards(350.0), "North");
        assert_eq!(towards(230.0), "South West");
    }

    #[test]
    fn a_gpx_over_the_village_is_fitted_and_measured() {
        let mut area = crate::demo_area().unwrap();
        let road = area.graph.segment(0).unwrap().clone();
        let points: String = road
            .points
            .iter()
            .filter_map(|&p| lonlat(p))
            .map(|[lon, lat]| format!("<trkpt lat=\"{lat}\" lon=\"{lon}\"/>"))
            .collect();
        let gpx = format!("<gpx><trk><trkseg>{points}</trkseg></trk></gpx>");
        let (_, route) = fit(&mut area, &track(&gpx).unwrap(), None).unwrap();
        assert!((route.distance_m - road.length_m()).abs() < 20.0);
        assert!(route.matched_pct > 99.0);
        assert!(route.line.len() > 2 && !route.profile.is_empty());
        assert!(route.own.is_empty() && route.to_start_m.is_none());
        // The painted line ends where the route does, at the road's height.
        let [e, n, h, gone] = *route.path.last().unwrap();
        assert!((gone - route.distance_m).abs() < 0.01);
        let (id, at, off) = area.graph.nearest([e, n]).unwrap();
        assert!(off < 0.01 && (area.elev_at(id, at).unwrap() - h).abs() < 0.01);
    }
    #[test]
    fn a_route_away_from_home_can_begin_with_the_way_there() {
        let mut area = crate::demo_area().unwrap();
        let road = area.graph.segment(0).unwrap().clone();
        let far = (0..area.graph.segment_count() as u32)
            .filter_map(|id| area.graph.segment(id))
            .max_by(|a, b| {
                let off = |s: &ride_core::graph::Segment| {
                    (s.points[0][0] - road.points[0][0]).hypot(s.points[0][1] - road.points[0][1])
                };
                off(a).total_cmp(&off(b))
            })
            .unwrap()
            .clone();
        area.home = Some(ride_core::area::Home {
            position: road.point_at(20.0).0,
            segment: 0,
            at_m: 20.0,
        });
        let (m, there) = fit(&mut area, &far.points, None).unwrap();
        let to_start = there.to_start_m.unwrap();
        assert!(to_start > AT_HOME_M);
        let (whole, preview) = from_home(&area, &m).unwrap();
        assert_eq!((whole.legs[0].0, whole.start_at_m), (0, 20.0));
        assert!((preview.distance_m - to_start - there.distance_m).abs() < 0.1);
    }

    #[test]
    fn a_route_over_a_field_shows_which_part_has_no_road() {
        struct Flat;
        impl ElevationSource for Flat {
            fn sample(&mut self, _: f64, _: f64) -> Option<f64> {
                Some(100.0)
            }
        }
        let mut area = crate::demo_area().unwrap();
        let mut track = area.graph.segment(0).unwrap().points.clone();
        let [e, n] = track[0];
        // Away from every road.
        let way = (0..8)
            .map(|k| f64::from(k) * std::f64::consts::FRAC_PI_4)
            .map(|a| [e + 300.0 * a.sin(), n + 300.0 * a.cos()])
            .max_by(|a, b| {
                let off = |p: &[f64; 2]| area.graph.nearest(*p).unwrap().2;
                off(a).total_cmp(&off(b))
            })
            .unwrap();
        track.insert(0, way);
        assert!(fit(&mut area, &track, None).unwrap().1.own.is_empty());
        let (_, route) = fit(&mut area, &track, Some(&mut Flat)).unwrap();
        assert!(route.own_m > 100.0 && route.own_m < route.distance_m);
        assert_eq!(route.own.len(), 1);
        assert_eq!(route.own[0][0], route.line[0]);
        assert!(route.matched_pct > 99.0);
    }
}
