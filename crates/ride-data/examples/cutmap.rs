//! Cut tiles from the map of England into a cache, and say how long it took.
//! Downloads the map first if the cache has none: `cutmap <cache dir> <tile id ...>`

use std::collections::BTreeSet;

use ride_data::cache::AreaCache;
use ride_data::{TileId, extract};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let cache = AreaCache::open(args.next().ok_or("need a cache directory")?)?;
    let tiles: BTreeSet<TileId> = args.filter_map(|t| TileId::parse(&t)).collect();
    let started = std::time::Instant::now();
    extract::fill(&cache, &tiles, false, &mut |p| {
        eprint!("\r{} {}/{} ", p.stage, p.done, p.total);
    })
    .await?;
    println!(
        "{} tiles in {:.1} s",
        tiles.len(),
        started.elapsed().as_secs_f64()
    );
    Ok(())
}
