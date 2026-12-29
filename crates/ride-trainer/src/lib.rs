//! ride-trainer — Trainer trait, FTMS codec, simulator, Bluetooth.
//!
//! Async is allowed in this crate, but the `ftms` and `sim` modules stay pure
//! and sync; only `ble` touches the radio (implementation-plan §2).
//!
//! - `ftms` — pure codec: encode control commands, decode Bike Data,
//!   responses and Machine Status (Stage 0 prep, Stage 1)
//! - `ble` — Spike A control program and the radio [`driver::Link`]
//! - `driver` — the Stage 3 trainer: state machine over a `Link`, no radio
//! - `heart` — heart rate decoding and the strap's reconnect loop, no radio
//! - `sim` — the simulated bike: DirectPower + RiderModel, faults (Stage 1)

pub mod ble;
pub mod driver;
pub mod ftms;
pub mod heart;
pub mod sim;

use thiserror::Error;
use tokio::sync::watch;

use crate::ftms::{ControlCommand, SimParams};

/// What the app learns when a trainer connects (build plan §4).
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct TrainerInfo {
    /// Machine name as advertised, e.g. "KICKR CORE" or the sim's name.
    pub name: String,
    /// True for the simulator: drives the permanent TEST MODE badge and the
    /// "simulated rides are stored separately" rule (build plan §5).
    pub simulated: bool,
}

/// Cheap status for the UI badge and the debug panel (build plan §5).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrainerStatus {
    pub connected: bool,
    pub simulated: bool,
}

#[derive(Debug, Error)]
pub enum TrainerError {
    #[error("trainer is not connected")]
    NotConnected,
    #[error("ftms codec: {0}")]
    Ftms(#[from] crate::ftms::FtmsError),
    #[error("control is held by another controller — close Zwift or the Wahoo app")]
    ControlNotPermitted,
    #[error("this computer has no Bluetooth adapter")]
    NoAdapter,
    #[error("Bluetooth is switched off")]
    BluetoothOff,
    #[error("no trainer found: wake it by turning the pedals, and close other cycling apps")]
    NoDevice,
    #[error("the trainer did not answer: switch it off and on, then try again")]
    NoAnswer,
    #[error("bluetooth: {0}")]
    Ble(String),
}

/// The seam between the app and any trainer (build plan §4).
///
/// `sim::SimBike` implements it now; Stage 3 adds `ble::BleTrainer` behind
/// the same trait. Telemetry arrives over a `watch` channel the implementation
/// pushes into, so sync and async implementations share one read path and
/// several readers (UI, recorder, debug panel) can watch it.
pub trait Trainer {
    /// Scan, discover, subscribe, request control, start, prime the gradient
    /// to 0 % (build plan §4 connection sequence).
    fn connect(&mut self) -> impl Future<Output = Result<TrainerInfo, TrainerError>> + Send;
    /// Push simulation parameters (wind, gradient, Crr, Cw).
    fn set_simulation(
        &mut self,
        params: SimParams,
    ) -> impl Future<Output = Result<(), TrainerError>> + Send;
    /// Latest telemetry; `watch::Receiver` is `Clone`, so several readers are
    /// fine.
    fn telemetry(&self) -> watch::Receiver<sim::Telemetry>;
    /// Cheap status snapshot.
    fn status(&self) -> TrainerStatus;
    /// Clean disconnect (§3 Spike A pass criterion).
    fn disconnect(&mut self) -> impl Future<Output = Result<(), TrainerError>> + Send;
}

impl Trainer for sim::SimBike {
    async fn connect(&mut self) -> Result<TrainerInfo, TrainerError> {
        // Reconnect clears the radio-off flag and any fault-imposed outage.
        self.begin_connect();
        Ok(TrainerInfo {
            name: "local-ride simulator".to_string(),
            simulated: true,
        })
    }

    async fn set_simulation(&mut self, params: SimParams) -> Result<(), TrainerError> {
        if !self.connected() {
            return Err(TrainerError::NotConnected);
        }
        let bytes = ControlCommand::SetSimulation(params).encode()?;
        match self.control_response(&bytes)? {
            Some(resp) => {
                let decoded = crate::ftms::decode_control_response(&resp)?;
                if decoded.result == crate::ftms::ResultCode::ControlNotPermitted {
                    return Err(TrainerError::ControlNotPermitted);
                }
                Ok(())
            }
            // Delayed-reply fault: the command is queued; treat as accepted
            // for now — the runner sees the refusal if it ever lands.
            None => Ok(()),
        }
    }

    fn telemetry(&self) -> watch::Receiver<sim::Telemetry> {
        self.subscribe()
    }

    fn status(&self) -> TrainerStatus {
        TrainerStatus {
            connected: self.connected(),
            simulated: true,
        }
    }

    async fn disconnect(&mut self) -> Result<(), TrainerError> {
        self.begin_disconnect();
        Ok(())
    }
}
