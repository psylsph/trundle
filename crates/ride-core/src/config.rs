//! `config` — rider settings, gradient-feel settings and units (§4.1).
//!
//! Rider defaults live in `physics::RiderParams` (build plan §6 table); this
//! module gathers the rest of the settings the engine and the feel pipeline
//! read. Plain data only — persistence and unit conversion happen at the
//! edges (the UI converts to km/h and km itself, §2).

use serde::{Deserialize, Serialize};

pub use crate::physics::RiderParams;

/// Gradient-feel settings (build plan §4 "Gradient feel").
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FeelSettings {
    /// The gradient-feel slider, 0–100 %, default 50: the share of the true
    /// gradient the trainer receives, not the on-screen gradient or virtual speed.
    pub slider_pct: f64,
    /// Look-ahead to offset trainer delay, seconds; start at 0.5 and tune.
    pub lookahead_s: f64,
    /// Rate limit on the sent gradient, percentage points per second.
    pub rate_pp_per_s: f64,
    /// Send at most this often, Hz.
    pub send_hz: f64,
    /// Only send when the change exceeds this, percentage points.
    pub epsilon_pct: f64,
}

impl Default for FeelSettings {
    fn default() -> Self {
        Self {
            slider_pct: 50.0,
            lookahead_s: 0.5,
            rate_pp_per_s: 2.0,
            send_hz: 2.0,
            epsilon_pct: 0.25,
        }
    }
}

impl FeelSettings {
    /// Slider → multiplier on the true gradient: 100 % is the real hill. Only
    /// what the trainer feels changes, never the screen or virtual speed.
    pub fn scale(&self) -> f64 {
        self.slider_pct.clamp(0.0, 100.0) / 100.0
    }
}

/// Display units. The engine stays metric (§2); this records the rider's
/// choice for the UI to convert with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Units {
    #[default]
    Metric,
    Imperial,
}

/// Everything the app persists about a rider.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    pub rider: RiderParams,
    pub feel: FeelSettings,
    pub units: Units,
}
