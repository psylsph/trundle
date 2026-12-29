//! `physics` — force breakdown, integration and the steady-state helper.
//!
//! Encodes build-plan §6:
//!
//! ```text
//! gravity = m · g · sin(slope)
//! rolling = Crr · m · g · cos(slope)
//! air     = ½ · ρ · CdA · v²
//! drive   = power · efficiency / max(v, 1 m/s)
//!
//! acceleration = (drive − gravity − rolling − air − brake) / (m + wheel inertia)
//! ```
//!
//! Pure and sync: no IO, no clock, no randomness. The engine calls `step` on a
//! fixed 20 Hz tick; unit tests use `steady_state_speed` against the §6 table.

use serde::{Deserialize, Serialize};

use crate::surface::Surface;

/// Standard gravity, m/s².
pub const G: f64 = 9.80665;

/// Rider, bike and kit settings (build-plan §6 defaults; mass is asked on
/// first run). Everything here is plain data — the config module (§4.1) will
/// own persistence and unit conversion.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct RiderParams {
    /// Rider plus bike, kg.
    pub mass_kg: f64,
    /// Drag area, m².
    pub cda_m2: f64,
    /// Rolling resistance coefficient; 0.005 on tarmac (§6).
    pub crr: f64,
    /// Air density, kg/m³.
    pub air_density_kg_m3: f64,
    /// Drivetrain efficiency.
    pub drivetrain_eff: f64,
    /// Wheel inertia as an equivalent mass, kg.
    pub wheel_inertia_kg: f64,
    /// Optional descent limit, m/s. `None` removes the cap; §6 defaults to
    /// 70 km/h.
    pub descent_limit_mps: Option<f64>,
    /// Braking force while the brake is held, N.
    pub brake_force_n: f64,
}

impl Default for RiderParams {
    fn default() -> Self {
        Self {
            mass_kg: 85.0,
            cda_m2: 0.32,
            crr: 0.005,
            air_density_kg_m3: 1.225,
            drivetrain_eff: 0.97,
            wheel_inertia_kg: 1.5,
            descent_limit_mps: Some(70.0 / 3.6),
            brake_force_n: 300.0,
        }
    }
}

impl RiderParams {
    /// The same rider on this ground.
    pub fn on(self, surface: Surface) -> Self {
        Self {
            crr: self.crr + surface.extra_crr(),
            ..self
        }
    }
}

/// Newtons along the direction of travel. `gravity` is positive uphill (it
/// resists motion) and negative on a descent, where it drives instead.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ForceBreakdown {
    pub gravity: f64,
    pub rolling: f64,
    pub air: f64,
    pub drive: f64,
    pub brake: f64,
}

impl ForceBreakdown {
    /// Net force along the direction of travel, N.
    pub fn net(&self) -> f64 {
        self.drive - self.gravity - self.rolling - self.air - self.brake
    }
}

/// Force breakdown at `v_mps` on a road of `grade_tan` (rise/run, e.g. 0.05
/// for 5 %) with `power_w` at the cranks and `brake_n` held.
pub fn forces(
    p: &RiderParams,
    v_mps: f64,
    grade_tan: f64,
    power_w: f64,
    brake_n: f64,
) -> ForceBreakdown {
    let theta = grade_tan.atan();
    let gravity = p.mass_kg * G * theta.sin();
    let rolling = p.crr * p.mass_kg * G * theta.cos();
    let air = 0.5 * p.air_density_kg_m3 * p.cda_m2 * v_mps * v_mps;
    let drive = power_w * p.drivetrain_eff / v_mps.max(1.0);
    ForceBreakdown {
        gravity,
        rolling,
        air,
        drive,
        brake: brake_n,
    }
}

/// Acceleration, m/s², from a force breakdown and the rider's moving mass
/// (rider + bike + wheel inertia equivalent, §6).
pub fn accel(p: &RiderParams, f: &ForceBreakdown) -> f64 {
    f.net() / (p.mass_kg + p.wheel_inertia_kg)
}

/// Advance speed by one fixed step (semi-implicit Euler), in m/s.
///
/// The bike never rolls backwards (§6): a step that would take it below zero
/// stops and holds at zero instead. The optional descent limit caps the speed
/// from above, acting as a governor.
pub fn step(
    p: &RiderParams,
    v_mps: f64,
    dt_s: f64,
    grade_tan: f64,
    power_w: f64,
    brake_n: f64,
) -> f64 {
    let v0 = v_mps.max(0.0);
    let f = forces(p, v0, grade_tan, power_w, brake_n);
    let a = accel(p, &f);
    let v = (v0 + a * dt_s).max(0.0);
    match p.descent_limit_mps {
        Some(limit) if v > limit => limit,
        _ => v,
    }
}

/// Steady-state speed, m/s: the `v` where drive balances
/// gravity + rolling + air. `drive` falls with `v` while the right-hand side
/// rises, so the difference is strictly decreasing and bisection is exact to
/// machine precision. `hi_mps` caps the search (it bounds any reachable speed).
pub fn steady_state_speed(p: &RiderParams, power_w: f64, grade_tan: f64, hi_mps: f64) -> f64 {
    let net = |v: f64| forces(p, v, grade_tan, power_w, 0.0).net();
    // At rest the bike only moves if the net force is positive (e.g. a
    // descent with no power); otherwise it holds at zero.
    if net(0.0) <= 0.0 {
        return 0.0;
    }
    if net(hi_mps) >= 0.0 {
        return hi_mps;
    }
    let mut lo = 0.0;
    let mut hi = hi_mps;
    for _ in 0..80 {
        let mid = (lo + hi) / 2.0;
        if net(mid) > 0.0 {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    (lo + hi) / 2.0
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    /// Build-plan §6 steady-state table: power W, gradient %, speed km/h.
    const TABLE: [(f64, f64, f64); 6] = [
        (100.0, 0.0, 25.3),
        (200.0, 0.0, 33.3),
        (300.0, 0.0, 38.8),
        (200.0, 5.0, 14.3),
        (200.0, 10.0, 7.9),
        (0.0, -5.0, 49.8),
    ];

    fn settle(p: &RiderParams, v0: f64, grade_tan: f64, power_w: f64, brake_n: f64) -> f64 {
        let mut v = v0;
        for _ in 0..20_000 {
            v = step(p, v, 0.05, grade_tan, power_w, brake_n);
        }
        v
    }

    #[test]
    fn steady_state_matches_plan_table() {
        let p = RiderParams::default();
        for (power_w, pct, kmh) in TABLE {
            let v = steady_state_speed(&p, power_w, pct / 100.0, 60.0);
            let got = v * 3.6;
            assert!(
                (got - kmh).abs() <= 0.2,
                "{power_w} W @ {pct}%: expected {kmh} km/h, got {got:.2}"
            );
        }
    }

    #[test]
    fn settled_speed_matches_steady_state_helper() {
        let p = RiderParams::default();
        for (power_w, pct, kmh) in TABLE {
            if power_w == 0.0 {
                continue; // descent: cap-free table row, checked below
            }
            let v = settle(&p, 0.0, pct / 100.0, power_w, 0.0);
            assert!((v * 3.6 - kmh).abs() <= 0.2, "{power_w} W @ {pct}%");
        }
    }

    #[test]
    fn never_rolls_backwards_and_holds_at_rest() {
        let p = RiderParams {
            descent_limit_mps: None,
            ..Default::default()
        };
        // 5 % climb, no power: rolls to a stop and stays there.
        let mut v = 5.0;
        for _ in 0..2_000 {
            v = step(&p, v, 0.05, 0.05, 0.0, 0.0);
            assert!(v >= 0.0, "speed went negative: {v}");
        }
        assert_eq!(v, 0.0);
        // Holding at zero on the climb changes nothing.
        for _ in 0..100 {
            v = step(&p, v, 0.05, 0.05, 0.0, 0.0);
            assert_eq!(v, 0.0);
        }
        // ... but on a descent at rest, gravity moves it forwards.
        let v = step(&p, 0.0, 0.05, -0.05, 0.0, 0.0);
        assert!(v > 0.0, "descent at rest should move: {v}");
    }

    #[test]
    fn descent_limit_caps_the_speed() {
        let capped = RiderParams::default(); // 70 km/h cap
        let uncapped = RiderParams {
            descent_limit_mps: None,
            ..Default::default()
        };
        // 10 % descent at 0 W wants ~72 km/h, above the cap.
        let v_free = settle(&uncapped, 0.0, -0.10, 0.0, 0.0);
        let v_capped = settle(&capped, 0.0, -0.10, 0.0, 0.0);
        assert!(
            v_free * 3.6 > 70.0,
            "uncapped should exceed cap: {}",
            v_free * 3.6
        );
        assert!(
            (v_capped - 70.0 / 3.6).abs() < 0.05,
            "capped: {}",
            v_capped * 3.6
        );
        // The 5 % table row (49.8 km/h) sits below the cap and is untouched.
        let v = settle(&capped, 0.0, -0.05, 0.0, 0.0);
        assert!((v * 3.6 - 49.8).abs() <= 0.2);
    }

    #[test]
    fn brake_slows_and_holds() {
        let p = RiderParams::default();
        let v_cruise = settle(&p, 0.0, 0.0, 200.0, 0.0);
        let v_braked = settle(&p, v_cruise, 0.0, 200.0, p.brake_force_n);
        assert!(
            v_braked < v_cruise,
            "brake should slow: {v_braked} vs {v_cruise}"
        );
        // Braking harder than the cruise power holds the bike at rest on flat.
        let mut v = 0.0;
        for _ in 0..200 {
            v = step(&p, v, 0.05, 0.0, 0.0, p.brake_force_n);
        }
        assert_eq!(v, 0.0);
        // The breakdown carries the brake force through.
        let f = forces(&p, 10.0, 0.0, 200.0, 300.0);
        assert_eq!(f.brake, 300.0);
        assert!((f.net() - (f.drive - f.gravity - f.rolling - f.air - f.brake)).abs() < 1e-12);
    }

    #[test]
    fn wheel_inertia_is_in_the_moving_mass() {
        let p = RiderParams::default();
        let f = forces(&p, 0.0, 0.0, 200.0, 0.0);
        let with_inertia = accel(&p, &f);
        let mut light = p;
        light.wheel_inertia_kg = 0.0;
        let without = accel(&light, &f);
        assert!(
            (with_inertia - without).abs() > 1e-6,
            "wheel inertia must change acceleration"
        );
        let expected = f.net() / (p.mass_kg + p.wheel_inertia_kg);
        assert!((with_inertia - expected).abs() < 1e-12);
    }

    #[test]
    fn drive_uses_the_one_metre_per_second_floor() {
        let p = RiderParams::default();
        let slow = forces(&p, 0.4, 0.0, 100.0, 0.0);
        let rest = forces(&p, 0.0, 0.0, 100.0, 0.0);
        assert_eq!(slow.drive, rest.drive);
        let fast = forces(&p, 10.0, 0.0, 100.0, 0.0);
        assert!((fast.drive - 100.0 * 0.97 / 10.0).abs() < 1e-12);
    }

    proptest::proptest! {
        #![proptest_config(proptest::prelude::ProptestConfig { cases: 256, ..Default::default() })]

        #[test]
        fn step_stays_finite_and_forward(
            v in 0.0f64..30.0,
            grade in -0.2f64..0.2,
            power in 0.0f64..1500.0,
            brake in 0.0f64..600.0,
            dt in 0.005f64..0.1,
        ) {
            let p = RiderParams::default();
            let f = forces(&p, v, grade, power, brake);
            prop_assert!(f.gravity.is_finite() && f.rolling.is_finite() && f.air.is_finite()
                && f.drive.is_finite() && f.brake.is_finite());
            prop_assert!(f.net().is_finite());
            let v2 = step(&p, v, dt, grade, power, brake);
            prop_assert!(v2 >= 0.0, "rolled backwards: {v2}");
            prop_assert!(v2.is_finite());
            if let Some(limit) = p.descent_limit_mps {
                prop_assert!(v2 <= limit + 1e-9, "broke descent cap: {v2}");
            }
        }

        #[test]
        fn steady_state_is_monotone_in_power(
            g1 in 0.0f64..10.0,
            g2 in 0.0f64..10.0,
            w1 in 50.0f64..800.0,
            w2 in 50.0f64..800.0,
        ) {
            let p = RiderParams::default();
            let g1 = g1 / 100.0;
            let g2 = g2 / 100.0;
            let v1 = steady_state_speed(&p, w1, g1, 60.0);
            let v2 = steady_state_speed(&p, w2, g2, 60.0);
            prop_assert!(v1.is_finite() && v2.is_finite());
            // More power at the same gradient never slows the bike.
            if (g1 - g2).abs() < 1e-12 && w1 < w2 {
                prop_assert!(v1 <= v2);
            }
            // Steeper gradient at the same power never speeds it up.
            if (w1 - w2).abs() < 1e-12 && g1 < g2 {
                prop_assert!(v1 >= v2);
            }
        }
    }
}
