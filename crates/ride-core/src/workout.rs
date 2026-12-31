//! Riding to a power instead of a hill (ERG): what to ask of the trainer from
//! moment to moment, so that it is firm without being a wall (PLAN.md §8).
//!
//! So far one step only: a power held until the rider has had enough.

use serde::Serialize;

/// Asked for while nobody is pedalling: next to nothing.
const LET_GO_W: f64 = 25.0;
/// How long a new target takes to come on.
const EASE_S: f64 = 3.0;
/// How long the power takes to build from rest, or after a rescue.
const BUILD_S: f64 = 5.0;
/// Legs below this, and short of the power, are being ground to a halt...
const BOGGED_RPM: f64 = 50.0;
const BOGGED_SHARE: f64 = 0.9;
/// ...if it goes on this long. Then this much of the target is left...
const BOGGED_S: f64 = 4.0;
const RELIEF: f64 = 0.5;
/// ...within this long, until the legs are back to here.
const RELIEF_S: f64 = 1.0;
const FREED_RPM: f64 = 60.0;
/// Less than either of these is not pedalling. A trainer may not know the
/// cadence, so any power counts too.
const TURNING_RPM: f64 = 15.0;
const TURNING_W: f64 = 15.0;
/// Readings drop out for a moment now and then.
const STILL_S: f64 = 1.5;
/// Between one power sent and the next.
const SEND_S: f64 = 0.5;

/// What the trainer is doing for the rider.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    /// For the rider to pedal.
    Waiting,
    Building,
    Holding,
    /// Easier for a while: the legs were being ground to a halt.
    Relief,
    /// The trainer cannot hold a power. The hills are back and the target is
    /// only there to follow.
    Follow,
}

/// For the screen.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct View {
    pub target_w: f64,
    pub phase: Phase,
    /// Time pedalled.
    pub ridden_s: f64,
}

/// A power being held.
#[derive(Clone, Debug)]
pub struct Hold {
    target_w: f64,
    phase: Phase,
    now_w: f64,
    /// How fast that is changing, W/s.
    rate: f64,
    still_s: f64,
    bogged_s: f64,
    ridden_s: f64,
    sent_w: f64,
    since_sent_s: f64,
}

impl Hold {
    /// From the power being ridden now, so that it does not go slack first.
    pub fn new(target_w: f64, power_w: f64) -> Self {
        let mut hold = Self {
            target_w,
            phase: Phase::Waiting,
            now_w: LET_GO_W,
            rate: 0.0,
            still_s: 0.0,
            bogged_s: 0.0,
            ridden_s: 0.0,
            sent_w: LET_GO_W,
            since_sent_s: 0.0,
        };
        if power_w >= TURNING_W {
            hold.now_w = power_w.max(LET_GO_W);
            hold.sent_w = hold.now_w.round();
            hold.go(Phase::Building, EASE_S);
        }
        hold
    }

    pub fn set_target(&mut self, watts: f64) {
        self.target_w = watts;
        match self.phase {
            Phase::Holding | Phase::Building => self.go(Phase::Building, EASE_S),
            Phase::Relief => self.go(Phase::Relief, RELIEF_S),
            Phase::Waiting | Phase::Follow => {}
        }
    }

    /// The trainer turned out not to be able to do this.
    pub fn only_follow(&mut self) {
        self.phase = Phase::Follow;
    }

    pub fn follows_only(&self) -> bool {
        self.phase == Phase::Follow
    }

    /// What the trainer is being taken to.
    fn goal_w(&self) -> f64 {
        match self.phase {
            Phase::Waiting => LET_GO_W,
            Phase::Relief => (self.target_w * RELIEF).max(LET_GO_W),
            _ => self.target_w,
        }
    }

    fn go(&mut self, phase: Phase, within_s: f64) {
        self.phase = phase;
        self.bogged_s = 0.0;
        self.rate = (self.goal_w() - self.now_w).abs() / within_s;
    }

    /// `dt` seconds on. `riding` is false while paused or cut off from the
    /// trainer. Returns the power to ask for, in whole watts.
    pub fn step(&mut self, dt: f64, power_w: f64, cadence_rpm: f64, riding: bool) -> f64 {
        let turning = riding && (cadence_rpm >= TURNING_RPM || power_w >= TURNING_W);
        self.still_s = if turning { 0.0 } else { self.still_s + dt };
        if turning {
            self.ridden_s += dt;
        }
        if self.phase == Phase::Follow {
            return self.target_w;
        }
        if !riding || self.still_s > STILL_S {
            if self.phase != Phase::Waiting {
                self.phase = Phase::Waiting;
                // At once: whoever starts again must not meet a wall.
                self.since_sent_s = SEND_S;
            }
            self.now_w = LET_GO_W;
        } else if self.phase == Phase::Waiting && turning {
            self.go(Phase::Building, BUILD_S);
        }

        // No cadence at all is a trainer that does not measure it.
        let bogged =
            cadence_rpm > 0.0 && cadence_rpm < BOGGED_RPM && power_w < self.now_w * BOGGED_SHARE;
        self.bogged_s = if bogged { self.bogged_s + dt } else { 0.0 };
        match self.phase {
            Phase::Building | Phase::Holding if self.bogged_s > BOGGED_S => {
                self.go(Phase::Relief, RELIEF_S);
            }
            Phase::Relief if cadence_rpm >= FREED_RPM => self.go(Phase::Building, BUILD_S),
            _ => {}
        }

        let (goal, most) = (self.goal_w(), self.rate * dt);
        self.now_w += (goal - self.now_w).clamp(-most, most);
        if self.phase == Phase::Building && (self.now_w - goal).abs() < 0.5 {
            self.phase = Phase::Holding;
        }
        self.since_sent_s += dt;
        if self.since_sent_s >= SEND_S && self.sent_w != self.now_w.round() {
            self.since_sent_s = 0.0;
            self.sent_w = self.now_w.round();
        }
        self.sent_w
    }

    pub fn view(&self) -> View {
        View {
            target_w: self.target_w,
            phase: self.phase,
            ridden_s: self.ridden_s,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ride on for `seconds`; the last power asked for.
    fn on(h: &mut Hold, seconds: f64, power_w: f64, cadence_rpm: f64) -> f64 {
        (0..(seconds * 20.0) as u32)
            .map(|_| h.step(0.05, power_w, cadence_rpm, true))
            .last()
            .unwrap()
    }

    fn held(target_w: f64) -> Hold {
        let mut h = Hold::new(target_w, 0.0);
        on(&mut h, 10.0, target_w, 90.0);
        assert_eq!(h.view().phase, Phase::Holding);
        h
    }

    #[test]
    fn waits_for_the_legs_then_builds() {
        let mut h = Hold::new(200.0, 0.0);
        assert_eq!(on(&mut h, 60.0, 0.0, 0.0), LET_GO_W);
        assert_eq!((h.view().phase, h.view().ridden_s), (Phase::Waiting, 0.0));
        let half = on(&mut h, 2.5, 60.0, 80.0);
        assert!((80.0..130.0).contains(&half), "{half}");
        assert_eq!(on(&mut h, 3.5, 200.0, 85.0), 200.0);
        assert_eq!(h.view().phase, Phase::Holding);
        assert!((h.view().ridden_s - 6.0).abs() < 1e-6);
    }

    #[test]
    fn starts_from_the_power_being_ridden() {
        let mut h = Hold::new(160.0, 220.0);
        let asked: Vec<_> = (0..100).map(|_| h.step(0.05, 200.0, 90.0, true)).collect();
        assert_eq!((asked[0], asked[99]), (220.0, 160.0));
        assert!(asked.windows(2).all(|w| w[1] <= w[0]));
    }

    #[test]
    fn a_new_target_eases_in_with_few_messages() {
        let mut h = held(150.0);
        h.set_target(250.0);
        let mut sent = vec![150.0];
        for _ in 0..80 {
            let w = h.step(0.05, 200.0, 90.0, true);
            if sent.last() != Some(&w) {
                sent.push(w);
            }
        }
        assert_eq!(sent.last(), Some(&250.0));
        assert!(sent.len() <= 9, "{sent:?}");
        assert!(
            sent.windows(2)
                .all(|w| (0.0..=20.0).contains(&(w[1] - w[0])))
        );
    }

    #[test]
    fn lets_go_when_the_rider_stops_or_pauses_and_stops_the_clock() {
        let mut h = held(220.0);
        let ridden = h.view().ridden_s;
        // One missed reading is nothing.
        assert_eq!(on(&mut h, 1.0, 0.0, 0.0), 220.0);
        on(&mut h, 1.0, 220.0, 90.0);
        assert_eq!(on(&mut h, 2.0, 0.0, 0.0), LET_GO_W);
        assert_eq!(on(&mut h, 30.0, 0.0, 0.0), LET_GO_W);
        assert!((h.view().ridden_s - ridden - 1.0).abs() < 1e-6);
        assert!(on(&mut h, 1.0, 40.0, 60.0) < 80.0);

        let mut h = held(220.0);
        assert_eq!(h.step(0.05, 220.0, 90.0, false), LET_GO_W);
        assert_eq!(h.view().phase, Phase::Waiting);
    }

    #[test]
    fn frees_legs_that_are_ground_to_a_halt() {
        let mut h = held(300.0);
        // Slow, but the power is there: some like it.
        assert_eq!(on(&mut h, 20.0, 295.0, 45.0), 300.0);
        assert_eq!(on(&mut h, 3.5, 200.0, 45.0), 300.0);
        assert_eq!(on(&mut h, 2.5, 200.0, 42.0), 150.0);
        assert_eq!(h.view().phase, Phase::Relief);
        // Not until the legs are properly back.
        assert_eq!(on(&mut h, 5.0, 150.0, 55.0), 150.0);
        assert!(on(&mut h, 1.0, 150.0, 75.0) < 200.0);
        assert_eq!(on(&mut h, 5.0, 300.0, 85.0), 300.0);
    }

    #[test]
    fn works_with_a_trainer_that_does_not_know_the_cadence() {
        let mut h = Hold::new(180.0, 0.0);
        on(&mut h, 2.0, 25.0, 0.0);
        assert_eq!(on(&mut h, 20.0, 150.0, 0.0), 180.0);
        assert_eq!(h.view().phase, Phase::Holding);
    }

    #[test]
    fn only_shows_the_target_when_the_trainer_cannot_hold_it() {
        let mut h = held(200.0);
        h.only_follow();
        h.set_target(210.0);
        on(&mut h, 5.0, 0.0, 0.0);
        assert!(h.follows_only());
        assert_eq!(h.view().target_w, 210.0);
    }
}
