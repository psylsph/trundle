//! `pace` — how fast the road ahead can be ridden: slower round corners and on
//! loose ground, braking in good time. A turbo has no brakes to do it with, so
//! the bike does it by itself.

use crate::surface::Surface;

/// Points along the road are this far apart, metres.
pub const STEP_M: f64 = 3.0;
/// The bend at a point is measured over this many steps either side of it.
pub const ARM: usize = 4;
/// Turned round in the road, or as good as: walking pace, m/s.
const TURNING_MPS: f64 = 2.5;
const TURNING_COS: f64 = -0.85;
/// Below this no corner is too tight.
const SLOWEST_MPS: f64 = 2.5;

/// A place on the road ahead: metres from the bike, BNG metres, the ground.
#[derive(Clone, Copy, Debug)]
pub struct Point {
    pub ahead_m: f64,
    pub at: [f64; 2],
    pub surface: Surface,
}

impl Surface {
    /// Sideways grip a careful rider uses, m/s².
    fn corner_mps2(self) -> f64 {
        match self {
            Self::Paved => 3.5,
            Self::FineGravel => 2.5,
            Self::Gravel => 2.0,
            Self::Ground => 1.8,
        }
    }

    /// How hard they brake, m/s².
    pub fn braking_mps2(self) -> f64 {
        match self {
            Self::Paved => 2.5,
            Self::FineGravel => 2.0,
            Self::Gravel | Self::Ground => 1.5,
        }
    }

    /// The fastest they let the bike run on a straight, m/s. Tarmac has the
    /// rider's own limit instead.
    fn straight_mps(self) -> f64 {
        match self {
            Self::Paved => f64::INFINITY,
            Self::FineGravel => 45.0 / 3.6,
            Self::Gravel => 38.0 / 3.6,
            Self::Ground => 32.0 / 3.6,
        }
    }
}

/// How far ahead to look at this speed: to stop in, and to see the bend whole.
pub fn look_m(v_mps: f64) -> f64 {
    let hardest = Surface::Ground.braking_mps2();
    v_mps * v_mps / (2.0 * hardest) + STEP_M * (ARM + 1) as f64
}

/// The fastest to be going at the first point of `road`, so that every bend on
/// it can be taken. `behind` is where the road came from, nearest first: a bend
/// counts until it is behind the bike.
///
/// Only sums and square roots, which come out the same on every computer.
pub fn safe_speed(behind: &[[f64; 2]; ARM], road: &[Point]) -> f64 {
    let mut safe = f64::INFINITY;
    for (i, p) in road.iter().enumerate() {
        let mut limit = p.surface.straight_mps();
        if let Some(c) = road.get(i + ARM) {
            let a = if i < ARM {
                behind[ARM - 1 - i]
            } else {
                road[i - ARM].at
            };
            limit = limit.min(bend_mps(a, p.at, c.at, p.surface));
        }
        let braking = 2.0 * p.surface.braking_mps2() * (p.ahead_m - road[0].ahead_m);
        safe = safe.min((limit * limit + braking).sqrt());
    }
    safe
}

/// The speed for a bend through three places: that of the circle through them.
fn bend_mps(a: [f64; 2], b: [f64; 2], c: [f64; 2], surface: Surface) -> f64 {
    let [ux, uy, vx, vy] = [b[0] - a[0], b[1] - a[1], c[0] - b[0], c[1] - b[1]];
    let long = |x: f64, y: f64| (x * x + y * y).sqrt();
    let (u, v) = (long(ux, uy), long(vx, vy));
    if ux * vx + uy * vy < TURNING_COS * u * v {
        return TURNING_MPS;
    }
    let cross = (ux * vy - uy * vx).abs().max(1e-6);
    let radius = u * v * long(c[0] - a[0], c[1] - a[1]) / (2.0 * cross);
    (surface.corner_mps2() * radius).sqrt().max(SLOWEST_MPS)
}

/// Speed after `dt` of braking from `v0`, when the road would have it at `free`
/// and no more than `safe` is wise.
pub fn brake(v0: f64, free: f64, safe: f64, surface: Surface, dt: f64) -> f64 {
    if free <= safe {
        return free;
    }
    // Harder than planned if need be, to be back on the plan.
    let hardest = v0 - 1.5 * surface.braking_mps2() * dt;
    free.min(safe.max(hardest)).max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// East to a corner at `at` metres, then off at `turn` radians.
    fn road(at: f64, turn: f64, surface: Surface) -> Vec<Point> {
        let place = |d: f64| match d - at {
            on if on > 0.0 => [at + on * turn.cos(), on * turn.sin()],
            _ => [d, 0.0],
        };
        let point = |i| {
            let ahead_m = f64::from(i) * STEP_M;
            Point {
                ahead_m,
                at: place(ahead_m),
                surface,
            }
        };
        (0..60).map(point).collect()
    }
    const BEHIND: [[f64; 2]; ARM] = [[-3.0, 0.0], [-6.0, 0.0], [-9.0, 0.0], [-12.0, 0.0]];
    fn kmh(at: f64, degrees: f64, surface: Surface) -> f64 {
        safe_speed(&BEHIND, &road(at, degrees.to_radians(), surface)) * 3.6
    }

    #[test]
    fn corners_are_taken_as_a_careful_rider_would() {
        assert!(kmh(60.0, 0.0, Surface::Paved) > 100.0);
        let square = kmh(0.0, 90.0, Surface::Paved);
        assert!((15.0..22.0).contains(&square), "{square}");
        assert!((35.0..60.0).contains(&kmh(0.0, 15.0, Surface::Paved)));
        assert!(kmh(0.0, 180.0, Surface::Paved) < 10.0);
        assert!(kmh(0.0, 90.0, Surface::Ground) < square);
        assert_eq!(
            kmh(30.0, 90.0, Surface::Paved),
            kmh(30.0, -90.0, Surface::Paved)
        );
    }

    #[test]
    fn braking_starts_in_good_time() {
        let far = kmh(75.0, 90.0, Surface::Paved);
        let near = kmh(30.0, 90.0, Surface::Paved);
        assert!(far > 60.0 && near < far && near > 35.0, "{far} {near}");
    }

    #[test]
    fn loose_ground_is_not_for_racing_down() {
        let speeds = [Surface::FineGravel, Surface::Gravel, Surface::Ground]
            .map(|s| kmh(60.0, 0.0, s).round());
        assert_eq!(speeds, [45.0, 38.0, 32.0]);
    }

    #[test]
    fn brakes_are_not_slammed_on() {
        let v = brake(15.0, 15.1, 3.0, Surface::Paved, 0.05);
        assert!((14.7..15.0).contains(&v), "{v}");
        assert_eq!(brake(5.0, 5.1, 9.0, Surface::Paved, 0.05), 5.1);
    }
}
