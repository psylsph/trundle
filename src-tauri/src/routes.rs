//! What the screens need to draw a route: a GPX file about to be ridden, or a
//! ride just finished. Lines are `[lon, lat]`; profiles `[distance, height]`.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::Serialize;

use ride_core::area::AreaPack;
use ride_core::generate::{self, Shape, Terrain, Wish};
use ride_core::gpx::{self, Matched};
use ride_core::graph::Dir;
use ride_data::coords::{bng_to_wgs84, wgs84_to_bng};
use ride_record::log::Ride;
use ride_record::rides::{self, Summary};

/// As fine as the roads themselves, so the trail stays on them round bends.
const STEP_M: f64 = 5.0;

#[derive(Clone, Debug, Serialize)]
pub struct RoutePreview {
    pub distance_m: f64,
    pub climbing_m: f64,
    /// Share of the file that lies on roads of the map, percent.
    pub matched_pct: f64,
    pub line: Vec<[f64; 2]>,
    pub profile: Vec<[f64; 2]>,
    /// Where it runs, for the scenery: east, north, height and metres from the
    /// start.
    #[serde(skip)]
    pub path: Vec<[f64; 4]>,
}

/// The figures and shape of one finished ride.
#[derive(Debug, Serialize)]
pub struct RideDetail {
    #[serde(flatten)]
    pub summary: Summary,
    pub average_speed_mps: f64,
    pub max_speed_mps: f64,
    pub max_power_w: f64,
    pub average_cadence_rpm: f64,
    pub max_heart_rate_bpm: Option<u8>,
    /// Seconds in each heart rate zone.
    pub zone_seconds: Option<[u32; 5]>,
    pub line: Vec<[f64; 2]>,
    pub profile: Vec<[f64; 2]>,
}

/// A saved route opened again.
#[derive(Debug, Serialize)]
pub struct OpenRoute {
    pub name: String,
    pub preview: RoutePreview,
}

/// A route made up for the rider, not saved yet.
#[derive(Debug, Serialize)]
pub struct MadeRoute {
    pub name: String,
    pub gpx: String,
    pub preview: RoutePreview,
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

/// Keep a GPX file under its own name, without its folder or anything a file
/// name cannot hold. Never replaces a different route: that one gets a number.
pub fn save(dir: &Path, file: &str, xml: &str) -> std::io::Result<String> {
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
    std::fs::create_dir_all(dir)?;
    let mut name = clean.to_string();
    let mut n = 2;
    loop {
        let path = path_of(dir, &name);
        if !path.exists() {
            std::fs::write(path, xml)?;
            return Ok(name);
        }
        if std::fs::read(&path).is_ok_and(|old| old == xml.as_bytes()) {
            return Ok(name);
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
        .map(|[lat, lon]| wgs84_to_bng(lat, lon).map(|(e, n)| [e, n]))
        .collect::<Result<_, _>>()
        .map_err(|e| e.to_string())
}

/// The points of a saved route.
pub fn read(dir: &Path, name: &str) -> Result<Vec<[f64; 2]>, String> {
    track(&std::fs::read_to_string(find(dir, name)?).map_err(|e| e.to_string())?)
}

/// Fit a track to the area's roads.
pub fn fit(area: &AreaPack, track: &[[f64; 2]]) -> Result<(Matched, RoutePreview), String> {
    let m = gpx::match_track(&area.graph, track)?;
    let preview = preview(area, &m);
    Ok((m, preview))
}

/// The route as it will be ridden, with our heights, never the file's.
pub fn preview(area: &AreaPack, m: &Matched) -> RoutePreview {
    let (mut line, mut profile, mut path) = (Vec::new(), Vec::new(), Vec::new());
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
    }
    RoutePreview {
        distance_m: distance,
        climbing_m: climbing,
        matched_pct: m.matched * 100.0,
        line,
        profile,
        path,
    }
}

/// Routes from home that suit `wish`, best first.
pub fn make(area: &AreaPack, wish: Wish) -> Vec<MadeRoute> {
    let Some(home) = &area.home else {
        return Vec::new();
    };
    generate::generate(area, home.segment, home.at_m, wish)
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
            let way = towards(crate::compass(route.heading));
            let off_road = if wish.off_road { "Off-Road " } else { "" };
            let name = format!("{km} km {terrain} {off_road}{shape} {way}");
            MadeRoute {
                gpx: to_gpx(&name, &preview.line),
                name,
                preview,
            }
        })
        .collect()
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
    let max = |f: fn(&ride_record::log::Sample) -> f64| samples.iter().map(f).fold(0.0, f64::max);
    // A point every few seconds is plenty to draw.
    let every = samples.len() / 1500 + 1;
    RideDetail {
        average_speed_mps: summary.distance_m / summary.duration_s.max(1.0),
        max_speed_mps: max(|s| s.speed_mps),
        max_power_w: max(|s| s.power_w),
        average_cadence_rpm: pedalled.iter().sum::<f64>() / pedalled.len().max(1) as f64,
        zone_seconds: rides::zone_seconds(ride),
        max_heart_rate_bpm: samples.iter().filter_map(|s| s.heart_rate_bpm).max(),
        line: samples
            .iter()
            .step_by(every)
            .filter_map(|s| lonlat(s.position))
            .collect(),
        profile: samples
            .iter()
            .step_by(every)
            .map(|s| [s.distance_m, s.elevation_m])
            .collect(),
        summary,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let made = (4..12).flat_map(|h| {
            let wish = Wish {
                metres: f64::from(h) * 250.0,
                terrain: Terrain::Rolling,
                shape: Shape::Loop,
                off_road: false,
                seed: 1,
            };
            make(&area, wish)
        });
        let mut found = 0;
        for route in made {
            found += 1;
            assert!(route.name.contains(" km Rolling Loop "));
            let (_, again) = fit(&area, &track(&route.gpx).unwrap()).unwrap();
            assert!((again.distance_m - route.preview.distance_m).abs() < 30.0);
            assert!(again.matched_pct > 99.0);
        }
        assert!(found > 0);
        assert_eq!(towards(350.0), "North");
        assert_eq!(towards(230.0), "South West");
    }

    #[test]
    fn a_gpx_over_the_village_is_fitted_and_measured() {
        let area = crate::demo_area().unwrap();
        let road = area.graph.segment(0).unwrap();
        let points: String = road
            .points
            .iter()
            .filter_map(|&p| lonlat(p))
            .map(|[lon, lat]| format!("<trkpt lat=\"{lat}\" lon=\"{lon}\"/>"))
            .collect();
        let gpx = format!("<gpx><trk><trkseg>{points}</trkseg></trk></gpx>");
        let (_, route) = fit(&area, &track(&gpx).unwrap()).unwrap();
        assert!((route.distance_m - road.length_m()).abs() < 20.0);
        assert!(route.matched_pct > 99.0);
        assert!(route.line.len() > 2 && !route.profile.is_empty());
        // The painted line ends where the route does, at the road's height.
        let [e, n, h, gone] = *route.path.last().unwrap();
        assert!((gone - route.distance_m).abs() < 0.01);
        let (id, at, off) = area.graph.nearest([e, n]).unwrap();
        assert!(off < 0.01 && (area.elev_at(id, at).unwrap() - h).abs() < 0.01);
    }
}
