//! ride-cli — headless rides, area tools, FTMS spikes (implementation-plan §2).
//!
//! Stage 0 adds the two spike programs (`spike ble`, `spike hill`); Stage 1
//! adds `run` for scripted rides against fixtures.

use std::path::PathBuf;

use clap::{Parser, Subcommand};
use ride_cli::{script, village};

#[derive(Parser)]
#[command(name = "ride-cli", version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Stage 0 spike programs (implementation-plan §3).
    #[command(subcommand)]
    Spike(Spike),
    /// Write the hand-built village fixture area pack (§11 Task 4).
    BuildVillage(BuildVillageArgs),
    /// Download (or read from cache) and build the area round a point.
    BuildArea(BuildAreaArgs),
    /// Run a scripted ride against an area pack (§11 Task 4).
    Run(RunArgs),
}

#[derive(clap::Args)]
struct BuildVillageArgs {
    /// Where to write the bincode area pack.
    #[arg(long, default_value = "fixtures/village/pack.bin")]
    out: PathBuf,
}

#[derive(clap::Args)]
struct BuildAreaArgs {
    /// Centre as "lat,lon".
    at: String,
    #[arg(long, default_value_t = 10.0)]
    radius_km: f64,
    /// Download cache.
    #[arg(long, default_value = "cache/areas")]
    cache: PathBuf,
    /// Where to write the built area.
    #[arg(long, default_value = "cache/area")]
    out: PathBuf,
}

#[derive(clap::Args)]
struct RunArgs {
    /// Path to the ride script TOML.
    script: PathBuf,
    /// Print the per-second trace as JSON instead of the summary line.
    #[arg(long)]
    json: bool,
}

#[derive(Subcommand)]
enum Spike {
    /// Spike A: scan, connect and control a KICKR CORE over FTMS.
    Ble(BleArgs),
    /// Spike B: sample a DTM GeoTIFF along a line, print a gradient CSV.
    Hill(HillArgs),
}

#[derive(clap::Args)]
struct BleArgs {
    /// Seconds to scan for FTMS trainers.
    #[arg(long, default_value_t = 8)]
    scan_secs: u64,
    /// First gradient of the sweep, percent.
    #[arg(long, default_value_t = -5.0)]
    min_pct: f64,
    /// Last gradient of the sweep, percent.
    #[arg(long, default_value_t = 10.0)]
    max_pct: f64,
    /// Gradient step between points, percent.
    #[arg(long, default_value_t = 2.5)]
    step_pct: f64,
    /// Seconds to hold each gradient point while reading power.
    #[arg(long, default_value_t = 4)]
    hold_secs: u64,
}

#[derive(clap::Args)]
struct HillArgs {
    /// Path to the DTM GeoTIFF tile.
    tile: PathBuf,
    /// Semicolon-separated WGS84 points "lat,lon", bottom of the hill first.
    #[arg(long)]
    line: String,
    /// Sampling distance along the line, metres.
    #[arg(long, default_value_t = 1.0)]
    step_m: f64,
    /// Gradient baseline window, metres.
    #[arg(long, default_value_t = 20.0)]
    window_m: f64,
    /// Cross-sampling offset from the centre line, metres.
    #[arg(long, default_value_t = 1.5)]
    offset_m: f64,
    /// Moving-average smoothing window before grading, metres (0 disables).
    #[arg(long, default_value_t = 30.0)]
    smooth_m: f64,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();

    match Cli::parse().command {
        Command::Spike(Spike::Ble(args)) => {
            let opts = ride_trainer::ble::SpikeOptions {
                scan_secs: args.scan_secs,
                sweep_min_pct: args.min_pct,
                sweep_max_pct: args.max_pct,
                sweep_step_pct: args.step_pct,
                hold_secs: args.hold_secs,
                ..Default::default()
            };
            ride_trainer::ble::run(&opts).await?;
        }
        Command::Spike(Spike::Hill(args)) => {
            let line = parse_line(&args.line)?;
            let mut grid = ride_data::dtm::DtmGrid::open(&args.tile)?;
            let points = ride_data::dtm::profile_line(
                &mut grid,
                &line,
                args.step_m,
                args.window_m,
                args.offset_m,
                args.smooth_m,
            )?;
            print!("{}", ride_data::dtm::profile_csv(&points));
        }
        Command::BuildVillage(args) => {
            let pack = village::build();
            pack.save(&args.out)?;
            println!(
                "wrote {} ({} segments, {} nodes)",
                args.out.display(),
                pack.graph.segment_count(),
                pack.graph.node_count()
            );
        }
        Command::BuildArea(args) => build_area(args).await?,
        Command::Run(args) => {
            let text = std::fs::read_to_string(&args.script)?;
            let script: script::Script =
                toml::from_str(&text).map_err(|e| format!("{}: {e}", args.script.display()))?;
            let base = args.script.parent().unwrap_or(std::path::Path::new("."));
            let summary = script::run(&script, base).await.map_err(|e| {
                eprintln!("script failed: {e}");
                std::process::exit(1);
            })?;
            if args.json {
                println!("{}", serde_json::to_string_pretty(&summary)?);
            } else {
                println!("{}", script::summary_line(&summary));
            }
        }
    }
    Ok(())
}

async fn build_area(args: BuildAreaArgs) -> Result<(), Box<dyn std::error::Error>> {
    use ride_data::cache::{AreaCache, CachedSource};
    use ride_data::loader;

    let (lat, lon) = parse_line(&args.at)?
        .first()
        .copied()
        .ok_or("need a \"lat,lon\"")?;
    let (e, n) = ride_data::coords::wgs84_to_bng(lat, lon)?;
    let coverage = loader::Coverage::around(e, n, args.radius_km * 1000.0);
    let source = CachedSource::new(
        ride_data::live::LiveSource::new()?,
        AreaCache::open(&args.cache)?,
    );
    let started = std::time::Instant::now();
    let fetched = loader::fetch(&source, coverage, false, |p| {
        eprintln!("{} {}/{}", p.stage, p.done + 1, p.total);
    })
    .await?;
    eprintln!("fetched in {:.1} s", started.elapsed().as_secs_f64());
    let started = std::time::Instant::now();
    let (pack, coverage) = loader::build(fetched, &Default::default())?;
    eprintln!("built in {:.1} s", started.elapsed().as_secs_f64());
    loader::save(&args.out, &pack, &coverage)?;
    let grades: Vec<f64> = pack
        .profiles
        .iter()
        .flat_map(|p| p.grade_pct.iter().map(|g| g.abs()))
        .collect();
    println!(
        "wrote {} ({} segments, {} nodes, {} blocks; {} of {} points at the 25 % clamp)",
        args.out.display(),
        pack.graph.segment_count(),
        pack.graph.node_count(),
        coverage.blocks.len(),
        grades.iter().filter(|g| **g >= 25.0).count(),
        grades.len(),
    );
    Ok(())
}

/// Parse `--line "lat,lon;lat,lon;..."` into WGS84 points.
fn parse_line(s: &str) -> Result<Vec<(f64, f64)>, std::io::Error> {
    s.split(';')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(|p| {
            let mut parts = p.split(',');
            let lat: f64 = parts.next().unwrap_or("").parse().map_err(|_| bad(p))?;
            let lon: f64 = parts.next().unwrap_or("").parse().map_err(|_| bad(p))?;
            if parts.next().is_some() {
                return Err(bad(p));
            }
            Ok((lat, lon))
        })
        .collect()
}

fn bad(point: &str) -> std::io::Error {
    std::io::Error::new(
        std::io::ErrorKind::InvalidInput,
        format!("expected \"lat,lon\", got \"{point}\""),
    )
}
