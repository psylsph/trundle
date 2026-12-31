//! ride-core — physics, road graph, navigation, GPX, engine, area types.
//!
//! Rules (implementation-plan §1, §2): **no IO, no async, no networking, no
//! Tauri, no clock.** Pure data in, pure data out. Everything seeded: same
//! inputs plus same seed equals byte-identical outputs, so scripted rides can
//! be golden-tested.
//!
//! Modules land in Stage 1 (implementation-plan §4.1):
//!
//! - `physics` — force breakdown, integration, steady-state helper ✅
//! - `graph` — nodes, segments, spatial index ✅
//! - `nav` — junction lookahead, exit ranking, selection lock, U-turns ✅
//! - `engine` — the 20 Hz fixed step, `RideConfig`, `RideAction`, `Snapshot` ✅
//! - `gpx` — parse, match to the roads, follow ✅
//! - `path` — the cheapest way along the roads between two places ✅
//! - `home` — the shortest way back by road ✅
//! - `generate` — makes up a route: how far, how hilly, a loop or one way ✅
//! - `area` — `AreaPack` load/save ✅
//! - `company` — riding friends and the ghost of an earlier ride ✅
//! - `stretch` — climbs and sprints from earlier rides, and the best times ✅
//! - `workout` — holding a power instead of feeling the hills (ERG) ✅
//! - `config` — rider settings, gradient-feel settings, units ✅

pub mod area;
pub mod company;
pub mod config;
pub mod engine;
pub mod generate;
pub mod gpx;
pub mod graph;
pub mod home;
pub mod nav;
pub mod pace;
pub mod path;
pub mod physics;
pub mod ridden;
pub mod stretch;
pub mod surface;
pub mod workout;
