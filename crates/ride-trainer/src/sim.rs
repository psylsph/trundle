//! `sim` — the simulated bike (implementation-plan §5).
//!
//! Built before Bluetooth: everything else is developed against this. Two
//! behaviours:
//!
//! - **Direct power** (default) — set watts, the bike delivers them.
//! - **Rider model** — control effort / cadence / gear; the bike applies the
//!   gradient it was sent, so hills slow cadence unless shifted or pushed
//!   harder.
//!
//! Both add configurable smoothing and slight noise; a fixed random seed
//! gives identical results (golden traces compare byte-for-byte).
//!
//! The simulator sits behind the FTMS codec: it reads the bytes the app would
//! send to the KICKR ([`ControlCommand::decode`]) and encodes Indoor Bike
//! Data back ([`BikeData::encode`]), so the app runs the same decode path
//! against the sim as against real hardware.
//!
//! Faults (§5): `DropData3s`, `Disconnect`, `RefuseControl`,
//! `DelayReplies2s`, `PowerSpike2500`, `Malformed` — scripted through
//! [`SimBike::apply_fault`].

use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use ride_core::physics::{RiderParams, steady_state_speed};
use tokio::sync::watch;

use crate::ftms::{BikeData, ControlCommand, FtmsError, ResultCode, SimParams};

/// Power smoothing time constant, seconds (§5: "configurable smoothing").
pub const SMOOTH_TAU_S: f64 = 0.4;
/// Wheel-speed response time constant, seconds.
pub const SPEED_TAU_S: f64 = 3.0;
/// Gaussian noise on reported power, watts (standard deviation).
pub const NOISE_W: f64 = 2.0;
/// Cadence drop per percent of gradient in rider-model mode.
pub const CADENCE_DROP_PER_PCT: f64 = 0.01;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SimulationMode {
    /// Set watts, bike delivers them.
    #[default]
    DirectPower,
    /// Control effort / cadence / gear; bike applies the sent gradient.
    RiderModel,
}

/// Scriptable misbehaviour (§5). Each is armed for a fixed window or for one
/// frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// No Bike Data notifications for 3 s.
    DropData3s,
    /// Radio goes away for 4 s; commands and data stop, then reconnect.
    Disconnect,
    /// Every control response comes back `ControlNotPermitted` for 5 s.
    RefuseControl,
    /// Control responses arrive 2 s late.
    DelayReplies2s,
    /// One frame reports 2500 W (sanity filter should reject it).
    PowerSpike2500,
    /// One frame of garbage bytes the decoder must reject.
    Malformed,
}

impl Fault {
    /// Script-file spelling, e.g. `"disconnect"`.
    pub fn from_name(name: &str) -> Option<Fault> {
        match name.trim().to_ascii_lowercase().as_str() {
            "dropdata3s" | "drop_data" => Some(Fault::DropData3s),
            "disconnect" => Some(Fault::Disconnect),
            "refusecontrol" | "refuse_control" => Some(Fault::RefuseControl),
            "delayreplies2s" | "delay_replies" => Some(Fault::DelayReplies2s),
            "powerspike2500" | "power_spike" => Some(Fault::PowerSpike2500),
            "malformed" => Some(Fault::Malformed),
            _ => None,
        }
    }
}

/// How far past its own power the simulated rider can be held.
const ERG_LEGS: f64 = 1.5;

/// What the app reads off the bike each tick.
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize)]
pub struct Telemetry {
    pub power_w: f64,
    pub cadence_rpm: f64,
    pub speed_mps: f64,
    pub connected: bool,
}

#[derive(Debug, Clone, PartialEq)]
struct Pending {
    due_s: f64,
    bytes: Vec<u8>,
}

pub struct SimBike {
    mode: SimulationMode,
    rng: StdRng,
    ema_power_w: f64,
    ema_cadence_rpm: f64,
    direct_target_w: f64,
    effort: f64,
    cadence_target_rpm: f64,
    gear: u8,
    speed_mps: f64,
    total_distance_m: f64,
    elapsed_s: f64,
    control_held: bool,
    running: bool,
    sent: SimParams,
    /// The power being held, rather than a hill (ERG).
    erg_w: Option<f64>,
    last: Telemetry,
    // fault state
    refuse_until: f64,
    drop_until: f64,
    disconnected_until: f64,
    radio_off: bool,
    delay_replies: bool,
    pending: Vec<Pending>,
    spike_next: bool,
    malformed_next: bool,
    tx: watch::Sender<Telemetry>,
}

impl SimBike {
    pub fn new(seed: u64) -> Self {
        SimBike {
            mode: SimulationMode::DirectPower,
            rng: StdRng::seed_from_u64(seed),
            ema_power_w: 0.0,
            ema_cadence_rpm: 0.0,
            direct_target_w: 0.0,
            effort: 0.6,
            cadence_target_rpm: 90.0,
            gear: 4,
            speed_mps: 0.0,
            total_distance_m: 0.0,
            elapsed_s: 0.0,
            control_held: false,
            running: false,
            sent: SimParams {
                wind_mps: 0.0,
                grade_pct: 0.0,
                crr: 0.005,
                cw_kg_per_m: 0.39,
            },
            erg_w: None,
            last: Telemetry {
                power_w: 0.0,
                cadence_rpm: 0.0,
                speed_mps: 0.0,
                connected: false,
            },
            refuse_until: 0.0,
            drop_until: 0.0,
            disconnected_until: 0.0,
            radio_off: false,
            delay_replies: false,
            pending: Vec::new(),
            spike_next: false,
            malformed_next: false,
            tx: watch::channel(Telemetry::default()).0,
        }
    }

    pub fn set_mode(&mut self, mode: SimulationMode) {
        self.mode = mode;
    }

    pub fn mode(&self) -> SimulationMode {
        self.mode
    }

    /// Direct-power target, watts (§5 keyboard: ↑/↓, 1–5, 0).
    /// The direct-power target currently set by the app (shell key map).
    pub fn direct_power_w(&self) -> f64 {
        self.direct_target_w
    }

    /// The cadence target currently set by the app (shell key map).
    pub fn cadence_rpm(&self) -> f64 {
        self.cadence_target_rpm
    }

    pub fn set_direct_power(&mut self, watts: f64) {
        self.direct_target_w = watts.max(0.0);
    }

    /// Rider model: fraction of maximum effort, 0..=1.
    pub fn set_effort(&mut self, effort: f64) {
        self.effort = effort.clamp(0.0, 1.0);
    }

    /// Rider model: cadence target, rpm.
    pub fn set_cadence(&mut self, rpm: f64) {
        self.cadence_target_rpm = rpm.clamp(40.0, 130.0);
    }

    /// Rider model: shift `[` / `]`; higher gear = more power per cadence.
    pub fn shift_gear(&mut self, delta: i32) {
        self.gear = (self.gear as i32 + delta).clamp(1, 8) as u8;
    }

    pub fn elapsed_s(&self) -> f64 {
        self.elapsed_s
    }

    pub fn connected(&self) -> bool {
        !self.radio_off && self.elapsed_s >= self.disconnected_until
    }

    /// Arm a fault (§5). Returns the fault for logging.
    pub fn apply_fault(&mut self, fault: Fault) -> Fault {
        match fault {
            Fault::DropData3s => self.drop_until = self.elapsed_s + 3.0,
            Fault::Disconnect => {
                self.disconnected_until = self.elapsed_s + 4.0;
                self.control_held = false;
                self.pending.clear();
            }
            Fault::RefuseControl => self.refuse_until = self.elapsed_s + 5.0,
            Fault::DelayReplies2s => self.delay_replies = true,
            Fault::PowerSpike2500 => self.spike_next = true,
            Fault::Malformed => self.malformed_next = true,
        }
        fault
    }

    /// Feed the bytes the app wrote to the Control Point; return the response
    /// frame to notify back, if any is due now.
    ///
    /// `Ok(None)` means "no response yet": the radio is gone, or the reply is
    /// sitting in the 2 s delay queue (see [`SimBike::poll_responses`]).
    pub fn control_response(&mut self, bytes: &[u8]) -> Result<Option<Vec<u8>>, FtmsError> {
        let cmd = ControlCommand::decode(bytes)?;
        if !self.connected() {
            return Ok(None);
        }
        let mut result = ResultCode::Success;
        match cmd {
            ControlCommand::RequestControl => self.control_held = true,
            ControlCommand::Reset => {
                self.control_held = false;
                self.running = false;
            }
            ControlCommand::Start => self.running = true,
            ControlCommand::Stop | ControlCommand::Pause => self.running = false,
            ControlCommand::SetTargetPower(watts) => {
                if self.control_held {
                    self.erg_w = Some(f64::from(watts));
                    self.sent.grade_pct = 0.0;
                } else {
                    result = ResultCode::ControlNotPermitted;
                }
            }
            ControlCommand::SetSimulation(p) => {
                self.sent = p;
                self.erg_w = None;
                if !self.control_held {
                    result = ResultCode::ControlNotPermitted;
                }
            }
        }
        if self.elapsed_s < self.refuse_until {
            result = ResultCode::ControlNotPermitted;
        }
        let op = match cmd {
            ControlCommand::RequestControl => 0x00,
            ControlCommand::Reset => 0x01,
            ControlCommand::Start => 0x07,
            ControlCommand::Stop | ControlCommand::Pause => 0x08,
            ControlCommand::SetTargetPower(_) => 0x05,
            ControlCommand::SetSimulation(_) => 0x11,
        };
        let resp = vec![0x80, op, result.code()];
        if self.delay_replies {
            self.pending.push(Pending {
                due_s: self.elapsed_s + 2.0,
                bytes: resp,
            });
            return Ok(None);
        }
        Ok(Some(resp))
    }

    /// Flush control responses whose 2 s delay has elapsed.
    pub fn poll_responses(&mut self) -> Vec<Vec<u8>> {
        let mut due = Vec::new();
        self.pending.retain(|p| {
            if p.due_s <= self.elapsed_s {
                due.push(p.bytes.clone());
                false
            } else {
                true
            }
        });
        due
    }

    /// Advance the bike by `dt` seconds; return an encoded Indoor Bike Data
    /// frame, or `None` when the fault window drops data.
    pub fn tick(&mut self, dt: f64) -> Option<Vec<u8>> {
        self.elapsed_s += dt;
        if !self.connected() {
            return None;
        }

        // Target power for this mode.
        let grade = self.sent.grade_pct;
        let target = match self.mode {
            SimulationMode::DirectPower => self.direct_target_w,
            SimulationMode::RiderModel => {
                let cadence_eff = (self.cadence_target_rpm
                    * (1.0 - CADENCE_DROP_PER_PCT * grade.clamp(-30.0, 30.0)))
                .clamp(40.0, 130.0);
                let gear_w = 60.0 + 60.0 * f64::from(self.gear);
                self.effort * gear_w * (cadence_eff / 90.0)
            }
        };
        // Held to a power, these legs manage half as much again as they were
        // asked for. Beyond that they are ground down.
        let legs = target;
        let bogged = self.erg_w.is_some_and(|w| w > legs * ERG_LEGS);
        let target = self.erg_w.map_or(legs, |w| w.min(legs * ERG_LEGS));
        let target = if self.running { target } else { 0.0 };

        // Exponential smoothing + slight noise.
        let alpha = 1.0 - (-dt / SMOOTH_TAU_S).exp();
        self.ema_power_w += (target - self.ema_power_w) * alpha;
        if self.ema_power_w < 0.0 {
            self.ema_power_w = 0.0;
        }
        // Box–Muller: seeded Gaussian noise keeps golden traces identical.
        let u1: f64 = self.rng.random_range(f64::EPSILON..1.0);
        let u2: f64 = self.rng.random_range(0.0..1.0);
        let noise = (-2.0 * u1.ln()).sqrt() * (2.0 * std::f64::consts::PI * u2).cos() * NOISE_W;
        let mut power = self.ema_power_w + noise;
        if !self.running {
            power = 0.0;
        }
        if self.spike_next {
            power = 2500.0;
            self.spike_next = false;
        }

        // Cadence and wheel speed follow.
        let cadence_target = if self.running && legs > 0.0 {
            match self.mode {
                _ if bogged => 40.0,
                SimulationMode::DirectPower => (60.0 + power * 0.15).clamp(40.0, 130.0),
                SimulationMode::RiderModel => (self.cadence_target_rpm
                    * (1.0 - CADENCE_DROP_PER_PCT * grade.clamp(-30.0, 30.0)))
                .clamp(40.0, 130.0),
            }
        } else {
            0.0
        };
        let beta = 1.0 - (-dt / SMOOTH_TAU_S).exp();
        self.ema_cadence_rpm += (cadence_target - self.ema_cadence_rpm) * beta;

        let speed_target = if self.running {
            let rider = RiderParams::default();
            let hi = rider.descent_limit_mps.unwrap_or(70.0 / 3.6);
            steady_state_speed(&rider, power, grade / 100.0, hi)
        } else {
            0.0
        };
        let gamma = 1.0 - (-dt / SPEED_TAU_S).exp();
        self.speed_mps += (speed_target - self.speed_mps) * gamma;
        if self.speed_mps < 0.0 {
            self.speed_mps = 0.0;
        }
        self.total_distance_m += self.speed_mps * dt;

        self.last = Telemetry {
            power_w: power.max(0.0),
            cadence_rpm: self.ema_cadence_rpm,
            speed_mps: self.speed_mps,
            connected: true,
        };
        // watch::Sender::send is sync, so a sync sim can push just like the
        // async BLE task will.
        let _ = self.tx.send(self.last);

        if self.malformed_next {
            self.malformed_next = false;
            // Garbage: wrong flags length / unknown fields; decode must reject.
            return Some(vec![0xFF, 0xFF, 0x5A, 0x11, 0x00, 0x99]);
        }
        if self.elapsed_s < self.drop_until {
            return None;
        }

        let frame = BikeData {
            speed_kmh: Some(self.speed_mps * 3.6),
            instantaneous_cadence_rpm: Some(self.ema_cadence_rpm),
            total_distance_m: Some(self.total_distance_m),
            instantaneous_power_w: Some(power.round().clamp(0.0, 32_767.0) as i16),
            elapsed_time_s: Some(self.elapsed_s as u16),
            ..BikeData::default()
        };
        Some(frame.encode())
    }

    /// Latest telemetry snapshot (the trait's `telemetry` hands out the
    /// watch receiver instead).
    pub fn latest(&self) -> Telemetry {
        self.last
    }

    /// Crate-internal hooks for the `Trainer` impl in the crate root.
    pub(crate) fn subscribe(&self) -> watch::Receiver<Telemetry> {
        self.tx.subscribe()
    }

    pub(crate) fn begin_connect(&mut self) {
        self.radio_off = false;
        self.disconnected_until = 0.0;
        self.control_held = false;
        self.running = false;
        self.pending.clear();
    }

    pub(crate) fn begin_disconnect(&mut self) {
        self.radio_off = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ftms::decode_bike_data;

    fn running(seed: u64) -> SimBike {
        let mut sim = SimBike::new(seed);
        sim.control_response(&ControlCommand::RequestControl.encode().unwrap())
            .unwrap();
        sim.control_response(&ControlCommand::Start.encode().unwrap())
            .unwrap();
        sim.set_direct_power(200.0);
        sim
    }

    #[test]
    fn holds_a_power_as_far_as_the_legs_allow() {
        let mut bike = SimBike::new(1);
        let ask = |bike: &mut SimBike, command: ControlCommand| {
            bike.control_response(&command.encode().unwrap()).unwrap();
            (0..200).for_each(|_| {
                bike.tick(0.05);
            });
            bike.latest()
        };
        bike.set_direct_power(180.0);
        ask(&mut bike, ControlCommand::RequestControl);
        ask(&mut bike, ControlCommand::Start);
        let held = ask(&mut bike, ControlCommand::SetTargetPower(230));
        assert!((held.power_w - 230.0).abs() < 15.0 && held.cadence_rpm > 80.0);
        let bogged = ask(&mut bike, ControlCommand::SetTargetPower(400));
        assert!((bogged.power_w - 270.0).abs() < 15.0 && bogged.cadence_rpm < 45.0);
        bike.set_direct_power(0.0);
        let still = ask(&mut bike, ControlCommand::SetTargetPower(200));
        assert!(still.power_w < 15.0 && still.cadence_rpm < 5.0);
        // A gradient ends it.
        bike.set_direct_power(180.0);
        let free = ask(
            &mut bike,
            ControlCommand::SetSimulation(SimParams::default()),
        );
        assert!((free.power_w - 180.0).abs() < 15.0);
    }

    #[test]
    fn direct_power_converges_and_moves() {
        let mut sim = running(1);
        for _ in 0..200 {
            sim.tick(0.05);
        }
        let t = sim.latest();
        assert!(t.connected);
        assert!(
            (t.power_w - 200.0).abs() < 10.0,
            "power {t:?} should sit near 200 W"
        );
        assert!(t.speed_mps > 3.0, "speed {t:?}");
        assert!(sim.total_distance_m > 0.0);
    }

    #[test]
    fn same_seed_same_trace() {
        let mut a = running(7);
        let mut b = running(7);
        for _ in 0..100 {
            let fa = a.tick(0.05);
            let fb = b.tick(0.05);
            assert_eq!(fa, fb);
        }
        assert_eq!(a.latest(), b.latest());
    }

    #[test]
    fn rider_model_hills_slow_cadence() {
        let mut sim = SimBike::new(3);
        sim.control_response(&ControlCommand::RequestControl.encode().unwrap())
            .unwrap();
        sim.control_response(&ControlCommand::Start.encode().unwrap())
            .unwrap();
        sim.set_mode(SimulationMode::RiderModel);
        sim.set_cadence(90.0);
        let flat = sim.control_response(
            &ControlCommand::SetSimulation(SimParams {
                wind_mps: 0.0,
                grade_pct: 0.0,
                crr: 0.005,
                cw_kg_per_m: 0.39,
            })
            .encode()
            .unwrap(),
        );
        assert!(flat.is_ok());
        for _ in 0..200 {
            sim.tick(0.05);
        }
        let flat_cadence = sim.latest().cadence_rpm;
        sim.control_response(
            &ControlCommand::SetSimulation(SimParams {
                wind_mps: 0.0,
                grade_pct: 10.0,
                crr: 0.005,
                cw_kg_per_m: 0.39,
            })
            .encode()
            .unwrap(),
        )
        .unwrap();
        for _ in 0..200 {
            sim.tick(0.05);
        }
        let hill_cadence = sim.latest().cadence_rpm;
        assert!(
            hill_cadence < flat_cadence,
            "hill {hill_cadence} should be below flat {flat_cadence}"
        );
    }

    #[test]
    fn control_without_request_is_refused() {
        let mut sim = SimBike::new(4);
        let resp = sim
            .control_response(
                &ControlCommand::SetSimulation(SimParams {
                    wind_mps: 0.0,
                    grade_pct: 5.0,
                    crr: 0.005,
                    cw_kg_per_m: 0.39,
                })
                .encode()
                .unwrap(),
            )
            .unwrap()
            .unwrap();
        let decoded = crate::ftms::decode_control_response(&resp).unwrap();
        assert_eq!(decoded.result, ResultCode::ControlNotPermitted);
    }

    #[test]
    fn refuse_control_fault_refuses_everything() {
        let mut sim = running(5);
        sim.apply_fault(Fault::RefuseControl);
        let resp = sim
            .control_response(&ControlCommand::Start.encode().unwrap())
            .unwrap()
            .unwrap();
        let decoded = crate::ftms::decode_control_response(&resp).unwrap();
        assert_eq!(decoded.result, ResultCode::ControlNotPermitted);
    }

    #[test]
    fn drop_data_fault_silences_three_seconds() {
        let mut sim = running(6);
        sim.apply_fault(Fault::DropData3s);
        for _ in 0..60 {
            assert!(sim.tick(0.05).is_none());
        }
        assert!(sim.tick(0.05).is_some());
    }

    #[test]
    fn disconnect_fault_then_reconnect() {
        let mut sim = running(7);
        sim.apply_fault(Fault::Disconnect);
        assert!(!sim.connected());
        assert!(sim.tick(0.05).is_none());
        assert!(
            sim.control_response(&ControlCommand::Start.encode().unwrap())
                .unwrap()
                .is_none()
        );
        for _ in 0..100 {
            sim.tick(0.05);
        }
        assert!(sim.connected());
        assert!(sim.tick(0.05).is_some());
        // control was dropped on disconnect: must re-request.
        let resp = sim
            .control_response(
                &ControlCommand::SetSimulation(SimParams {
                    wind_mps: 0.0,
                    grade_pct: 1.0,
                    crr: 0.005,
                    cw_kg_per_m: 0.39,
                })
                .encode()
                .unwrap(),
            )
            .unwrap()
            .unwrap();
        let decoded = crate::ftms::decode_control_response(&resp).unwrap();
        assert_eq!(decoded.result, ResultCode::ControlNotPermitted);
    }

    #[test]
    fn delayed_replies_arrive_two_seconds_late() {
        let mut sim = running(8);
        sim.apply_fault(Fault::DelayReplies2s);
        assert!(
            sim.control_response(&ControlCommand::Start.encode().unwrap())
                .unwrap()
                .is_none()
        );
        assert!(sim.poll_responses().is_empty());
        for _ in 0..41 {
            sim.tick(0.05);
        }
        assert_eq!(sim.poll_responses().len(), 1);
    }

    #[test]
    fn power_spike_reports_2500_once() {
        let mut sim = running(9);
        sim.apply_fault(Fault::PowerSpike2500);
        let frame = sim.tick(0.05).unwrap();
        let data = decode_bike_data(&frame).unwrap();
        assert_eq!(data.instantaneous_power_w, Some(2500));
        let frame = sim.tick(0.05).unwrap();
        let data = decode_bike_data(&frame).unwrap();
        assert!(data.instantaneous_power_w.unwrap() < 400);
    }

    #[test]
    fn malformed_frame_is_rejected_by_the_decoder() {
        let mut sim = running(10);
        sim.apply_fault(Fault::Malformed);
        let frame = sim.tick(0.05).unwrap();
        assert!(decode_bike_data(&frame).is_err());
    }

    #[test]
    fn control_commands_round_trip_through_the_codec() {
        let cmds = [
            ControlCommand::RequestControl,
            ControlCommand::Reset,
            ControlCommand::Start,
            ControlCommand::Stop,
            ControlCommand::Pause,
            ControlCommand::SetSimulation(SimParams {
                wind_mps: 1.5,
                grade_pct: 3.5,
                crr: 0.005,
                cw_kg_per_m: 0.39,
            }),
        ];
        for cmd in cmds {
            let bytes = cmd.encode().unwrap();
            assert_eq!(ControlCommand::decode(&bytes).unwrap(), cmd);
        }
    }

    #[test]
    fn bike_data_round_trips_through_the_codec() {
        let data = BikeData {
            speed_kmh: Some(12.34),
            instantaneous_cadence_rpm: Some(88.0),
            // UINT24 metres: whole metres only on the wire.
            total_distance_m: Some(1234.0),
            instantaneous_power_w: Some(213),
            elapsed_time_s: Some(65),
            ..BikeData::default()
        };
        let back = decode_bike_data(&data.encode()).unwrap();
        assert_eq!(back, data);
    }

    #[test]
    fn fault_names_parse() {
        assert_eq!(Fault::from_name("Disconnect"), Some(Fault::Disconnect));
        assert_eq!(Fault::from_name("power_spike"), Some(Fault::PowerSpike2500));
        assert_eq!(Fault::from_name("nonsense"), None);
    }
}
