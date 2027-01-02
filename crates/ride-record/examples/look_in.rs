//! Try the import on a real copy, into a folder that is thrown away after. Prints counts
//! only, never names or places: `cargo run --release -p ride-record --example look_in -- <zip>`

use std::time::Instant;

use ride_record::activity::Kind;
use ride_record::history::History;
use ride_record::import::look;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args().nth(1).ok_or("which zip?")?;
    let dir = tempfile::tempdir()?;
    let history = History::at(dir.path().into());
    let from = Instant::now();
    let found = look(vec![path.clone().into()], &[], &|_| true)?;
    println!("{:?}\nlooked in {:?}", found.found, from.elapsed());
    let from = Instant::now();
    println!(
        "added {} in {:?}",
        found.bring_in(&history, &|_| true)?,
        from.elapsed()
    );
    let from = Instant::now();
    let all = history.all()?;
    println!("listed {} in {:?}", all.len(), from.elapsed());
    for kind in [Kind::Outdoor, Kind::Indoor, Kind::Virtual, Kind::EBike] {
        let of: Vec<_> = all.iter().filter(|r| r.origin.kind == kind).collect();
        let with = |has: fn(&ride_record::activity::Figures) -> bool| {
            of.iter().filter(|r| has(&r.figures)).count()
        };
        println!(
            "{kind:?}: {}, with distance {}, climbing {}, power {}, heart {}; {:.0} km, {:.0} h",
            of.len(),
            with(|f| f.distance_m.is_some()),
            with(|f| f.climbing_m.is_some()),
            with(|f| f.average_power_w.is_some()),
            with(|f| f.average_heart_rate_bpm.is_some()),
            of.iter().filter_map(|r| r.figures.distance_m).sum::<f64>() / 1000.0,
            of.iter().map(|r| r.figures.duration_s).sum::<f64>() / 3600.0,
        );
    }
    let (mut slowest, mut apart) = (0.0_f64, 0);
    for ride in all.iter().step_by(25) {
        let from = Instant::now();
        if let (_, Some(a)) = history.read(&ride.file)? {
            let long = a.seconds.len() as f64;
            apart += usize::from((long - a.figures.duration_s).abs() > 0.05 * long + 30.0);
        }
        slowest = slowest.max(from.elapsed().as_secs_f64());
    }
    println!(
        "opened one in 25: slowest {slowest:.2} s; {apart} whose clock is far from the device's"
    );
    let here: Vec<_> = all.iter().map(|r| r.span()).collect();
    println!(
        "again: {:?}",
        look(vec![path.into()], &here, &|_| true)?.found
    );
    Ok(())
}
