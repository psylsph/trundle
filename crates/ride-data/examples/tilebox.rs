//! Print the BNG bounding box of WGS84 points, for picking a DTM tile subset.
//!
//! Usage: `cargo run -p ride-data --example tilebox -- --margin-m 300 lat,lon lat,lon ...`
//!
//! Stage 0 helper for the WCS subset in the DTM spike; Stage 1's area downloader
//! will own this properly behind the tile-source trait.

use ride_data::coords::wgs84_to_bng;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut margin_m = 0.0;
    let mut pts: Vec<String> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--margin-m" {
            margin_m = args[i + 1].parse().expect("--margin-m needs a number");
            i += 2;
        } else {
            pts.push(args[i].clone());
            i += 1;
        }
    }
    if pts.is_empty() {
        eprintln!("usage: tilebox -- --margin-m 300 lat,lon [lat,lon ...]");
        std::process::exit(2);
    }
    let mut eastings = Vec::new();
    let mut northings = Vec::new();
    for p in &pts {
        let mut parts = p.split(',');
        let lat: f64 = parts.next().unwrap_or("").parse().expect("lat");
        let lon: f64 = parts.next().unwrap_or("").parse().expect("lon");
        let (e, n) = wgs84_to_bng(lat, lon).unwrap_or_else(|e| panic!("{p}: {e}"));
        eastings.push(e);
        northings.push(n);
    }
    println!(
        "long({},{});lat({},{});margin_m={margin_m}",
        (eastings.iter().cloned().fold(f64::INFINITY, f64::min) - margin_m) as i64,
        (eastings.iter().cloned().fold(f64::NEG_INFINITY, f64::max) + margin_m) as i64,
        (northings.iter().cloned().fold(f64::INFINITY, f64::min) - margin_m) as i64,
        (northings.iter().cloned().fold(f64::NEG_INFINITY, f64::max) + margin_m) as i64,
    );
}
