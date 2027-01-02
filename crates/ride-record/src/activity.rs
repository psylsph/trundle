//! A ride recorded by something other than Trundle, whatever kind of file it came in.
//!
//! What was not measured is `None`, never nought.

use serde::{Deserialize, Serialize};

use crate::rides::weighted_power;

/// Longer than this without a reading is a stop, seconds. Many devices write only when
/// something changes, so less is not.
const STOP_S: i64 = 10;
/// Ups and downs smaller than this are the barometer or GPS wandering, metres.
const WANDER_M: f64 = 3.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Outdoor,
    Indoor,
    /// Indoors, along roads made up by Zwift and the like: its places are not real.
    Virtual,
    EBike,
}

impl Kind {
    pub fn on_real_roads(self) -> bool {
        matches!(self, Self::Outdoor | Self::EBike)
    }
}

/// What a file, or a list of them, says an activity was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Ride(Kind),
    /// A walk, a swim.
    Other,
    Unsaid,
}

impl What {
    /// From the words Garmin, Strava and others use, in their lists and in GPX and TCX
    /// files. Strava's GPX files have numbers.
    pub fn called(word: &str) -> Self {
        let word: String = word
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .map(|c| c.to_ascii_lowercase())
            .collect();
        Self::Ride(match word.as_str() {
            "" => return Self::Unsaid,
            "cycling" | "biking" | "ride" | "1" | "roadbiking" | "roadcycling"
            | "mountainbiking" | "mountainbikeride" | "gravelcycling" | "gravelride"
            | "cyclocross" | "downhillbiking" | "enduromtb" | "trackcycling" | "bmx"
            | "recumbentcycling" | "handcycling" => Kind::Outdoor,
            "indoorcycling" | "indoorhandcycling" | "spinning" => Kind::Indoor,
            "virtualride" | "virtualcycling" => Kind::Virtual,
            "ebikefitness" | "ebikemountain" | "eenduromtb" | "ebiking" | "ebikeride" => {
                Kind::EBike
            }
            _ => return Self::Other,
        })
    }
}

/// What was known at one moment.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Reading {
    pub unix_s: i64,
    /// `[lon, lat]`.
    pub at: Option<[f64; 2]>,
    pub height_m: Option<f64>,
    /// Since the start.
    pub distance_m: Option<f64>,
    pub speed_mps: Option<f64>,
    pub power_w: Option<f64>,
    pub cadence_rpm: Option<f64>,
    pub heart_rate_bpm: Option<f64>,
}

impl Reading {
    /// Take what is not known here from another.
    fn filled_from(self, other: &Self) -> Self {
        Self {
            unix_s: self.unix_s,
            at: self.at.or(other.at),
            height_m: self.height_m.or(other.height_m),
            distance_m: self.distance_m.or(other.distance_m),
            speed_mps: self.speed_mps.or(other.speed_mps),
            power_w: self.power_w.or(other.power_w),
            cadence_rpm: self.cadence_rpm.or(other.cadence_rpm),
            heart_rate_bpm: self.heart_rate_bpm.or(other.heart_rate_bpm),
        }
    }
}

/// An activity as it was recorded.
#[derive(Clone, Debug, PartialEq)]
pub struct Activity {
    pub what: What,
    pub started_unix_ms: i64,
    /// One for each second of riding, so that the first is second nought, the next
    /// second one. Stops are left out.
    pub seconds: Vec<Reading>,
    pub figures: Figures,
}

/// The figures of a ride.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Figures {
    /// Stops left out.
    pub duration_s: f64,
    pub distance_m: Option<f64>,
    pub climbing_m: Option<f64>,
    pub average_power_w: Option<f64>,
    pub average_heart_rate_bpm: Option<f64>,
}

/// What the device added up for itself, which it can do better than we can from what
/// it wrote down.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Totals {
    pub started_unix_ms: Option<i64>,
    pub duration_s: Option<f64>,
    pub distance_m: Option<f64>,
    pub climbing_m: Option<f64>,
}

impl Activity {
    /// `None` if there is no telling when it was.
    pub fn new(what: What, mut readings: Vec<Reading>, totals: Totals) -> Option<Self> {
        readings.sort_by_key(|r| r.unix_s);
        let first = readings.first().map(|r| r.unix_s * 1000);
        let started_unix_ms = totals.started_unix_ms.or(first)?;
        let mut seconds = on_the_clock(&readings);
        leave_out_unmeasured(&mut seconds);
        let gone = || seconds.iter().rev().find_map(|r| r.distance_m);
        let figures = Figures {
            duration_s: totals
                .duration_s
                .and_then(more_than_none)
                .unwrap_or(seconds.len() as f64),
            distance_m: totals.distance_m.and_then(more_than_none).or_else(gone),
            climbing_m: totals
                .climbing_m
                .and_then(more_than_none)
                .or_else(|| climbed(&seconds)),
            average_power_w: mean(seconds.iter().filter_map(|r| r.power_w)),
            average_heart_rate_bpm: mean(seconds.iter().filter_map(|r| r.heart_rate_bpm)),
        };
        Some(Self {
            what,
            started_unix_ms,
            seconds,
            figures,
        })
    }

    /// The same effort as steady power, if power was measured.
    pub fn weighted_power_w(&self) -> Option<f64> {
        let watts: Vec<f64> = self.seconds.iter().filter_map(|r| r.power_w).collect();
        (!watts.is_empty()).then(|| weighted_power(&watts))
    }

    /// How many things were measured: of two recordings of one ride, the one with more
    /// is the one to keep.
    pub fn measured(&self) -> usize {
        let any = |of: fn(&Reading) -> bool| usize::from(self.seconds.iter().any(of));
        any(|r| r.at.is_some())
            + any(|r| r.height_m.is_some())
            + any(|r| r.distance_m.is_some())
            + any(|r| r.power_w.is_some())
            + any(|r| r.cadence_rpm.is_some())
            + any(|r| r.heart_rate_bpm.is_some())
    }
}

pub fn more_than_none(n: f64) -> Option<f64> {
    (n.is_finite() && n > 0.0).then_some(n)
}

pub fn mean(all: impl Iterator<Item = f64>) -> Option<f64> {
    let (sum, n) = all.fold((0.0, 0u32), |(sum, n), v| (sum + v, n + 1));
    (n > 0).then(|| sum / f64::from(n))
}

/// A reading for every second of riding. `readings` must be in order.
fn on_the_clock(readings: &[Reading]) -> Vec<Reading> {
    let mut out: Vec<Reading> = Vec::with_capacity(readings.len());
    for r in readings {
        if let Some(last) = out.last_mut() {
            let gap = r.unix_s - last.unix_s;
            if gap == 0 {
                *last = last.filled_from(r);
                continue;
            }
            if gap <= STOP_S {
                let held = *last;
                out.extend((1..gap).map(|k| Reading {
                    unix_s: held.unix_s + k,
                    ..held
                }));
            }
        }
        out.push(*r);
    }
    out
}

/// A device without a sensor often writes noughts for it all the way.
fn leave_out_unmeasured(seconds: &mut [Reading]) {
    let fields: [fn(&mut Reading) -> &mut Option<f64>; 5] = [
        |r| &mut r.distance_m,
        |r| &mut r.speed_mps,
        |r| &mut r.power_w,
        |r| &mut r.cadence_rpm,
        |r| &mut r.heart_rate_bpm,
    ];
    for of in fields {
        if !seconds.iter_mut().any(|r| of(r).is_some_and(|v| v > 0.0)) {
            seconds.iter_mut().for_each(|r| *of(r) = None);
        }
    }
    // No heart beats nought times a minute: that is a strap out of touch.
    for r in seconds {
        r.heart_rate_bpm = r.heart_rate_bpm.and_then(more_than_none);
    }
}

/// Every rise of any size added up.
fn climbed(seconds: &[Reading]) -> Option<f64> {
    let mut heights = seconds.iter().filter_map(|r| r.height_m);
    let mut low = heights.next()?;
    let mut sum = 0.0;
    for h in heights {
        if h >= low + WANDER_M {
            sum += h - low;
            low = h;
        } else if h < low {
            low = h;
        }
    }
    Some(sum)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn reading(unix_s: i64) -> Reading {
        Reading {
            unix_s,
            ..Reading::default()
        }
    }

    fn ride(readings: Vec<Reading>) -> Activity {
        Activity::new(What::Unsaid, readings, Totals::default()).unwrap()
    }

    #[test]
    fn gaps_are_filled_but_stops_are_not() {
        let watts = |unix_s, w| Reading {
            power_w: Some(w),
            ..reading(unix_s)
        };
        // 100 W held for three seconds, a stop of a minute, then 300 W for one.
        let ride = ride(vec![
            watts(1003, 300.0),
            watts(1000, 100.0),
            watts(1063, 300.0),
        ]);
        let power: Vec<_> = ride.seconds.iter().map(|r| r.power_w.unwrap()).collect();
        assert_eq!(power, [100.0, 100.0, 100.0, 300.0, 300.0]);
        assert_eq!(ride.figures.duration_s, 5.0);
        assert_eq!(ride.figures.average_power_w, Some(180.0));
        assert_eq!(ride.started_unix_ms, 1_000_000);
    }

    #[test]
    fn what_was_not_measured_is_not_nought() {
        let blank = |unix_s| Reading {
            power_w: Some(0.0),
            distance_m: Some(0.0),
            heart_rate_bpm: Some(if unix_s == 2 { 0.0 } else { 120.0 }),
            ..reading(unix_s)
        };
        let ride = ride((1..=3).map(blank).collect());
        let f = ride.figures;
        assert_eq!(
            (f.average_power_w, f.distance_m, f.climbing_m),
            (None, None, None)
        );
        assert_eq!(f.average_heart_rate_bpm, Some(120.0));
        assert_eq!(ride.weighted_power_w(), None);
        assert_eq!(ride.measured(), 1);
    }

    #[test]
    fn two_readings_in_one_second_make_one() {
        let heart = Reading {
            heart_rate_bpm: Some(140.0),
            ..reading(5)
        };
        let power = Reading {
            power_w: Some(200.0),
            ..reading(5)
        };
        let ride = ride(vec![heart, power]);
        assert_eq!(ride.seconds.len(), 1);
        assert_eq!(ride.measured(), 2);
    }

    #[test]
    fn a_wandering_height_is_not_a_climb() {
        let at = |(i, h): (usize, &f64)| Reading {
            height_m: Some(*h),
            ..reading(i as i64)
        };
        let of = |h: &[f64]| climbed(&h.iter().enumerate().map(at).collect::<Vec<_>>());
        assert_eq!(of(&[50.0, 51.0, 50.0, 52.0, 50.0]), Some(0.0));
        assert_eq!(of(&[50.0, 55.0, 60.0, 40.0, 50.0]), Some(20.0));
        assert_eq!(of(&[]), None);
    }

    #[test]
    fn the_words_for_rides_are_known() {
        use Kind::*;
        for (word, kind) in [
            ("road_biking", Outdoor),
            ("Biking", Outdoor),
            ("1", Outdoor),
            ("indoor_cycling", Indoor),
            ("virtual_ride", Virtual),
            ("VirtualRide", Virtual),
            ("e_bike_fitness", EBike),
        ] {
            assert_eq!(What::called(word), What::Ride(kind), "{word}");
        }
        for word in ["walking", "motorcycling", "10", "lap_swimming"] {
            assert_eq!(What::called(word), What::Other, "{word}");
        }
        assert_eq!(What::called(""), What::Unsaid);
    }
}
