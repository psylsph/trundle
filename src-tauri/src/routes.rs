//! What the screens need to draw a route: a GPX file about to be ridden, or a
//! ride just finished. Lines are `[lon, lat]`; profiles `[distance, height]`.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::Serialize;

use ride_core::area::AreaPack;
use ride_core::generate::{self, Shape, Terrain, Wish};
use ride_core::gpx::{self, Matched};
use ride_core::graph::Dir;
use ride_core::home::way_to_start;
use ride_data::coords::{bng_to_wgs84, wgs84_to_bng};
use ride_data::graphbuild::ElevationSource;
use ride_data::paths;
use ride_record::log::Ride;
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

/// Map to fetch, in 2.5 km blocks of heights: all of it, and what is not here.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Blocks {
    pub total: usize,
    pub missing: usize,
}

/// A route from a file, or a saved one opened again.
#[derive(Debug, Serialize)]
pub struct OpenRoute {
    pub name: String,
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
        let made: Vec<_> = (4..12)
            .flat_map(|h| {
                let wish = Wish {
                    metres: f64::from(h) * 250.0,
                    terrain: Terrain::Rolling,
                    shape: Shape::Loop,
                    off_road: false,
                    seed: 1,
                };
                make(&area, wish)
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
