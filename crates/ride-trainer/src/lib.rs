//! ride-trainer — Trainer trait, FTMS codec, simulator, Bluetooth.
//!
//! Async is allowed in this crate, but the `ftms` and `sim` modules stay pure
//! and sync; only `ble` touches the radio (implementation-plan §2).
//!
//! - `ftms` — pure codec: encode control commands, decode Bike Data,
//!   responses and Machine Status (Stage 0 prep, Stage 1)
//! - `ble` — Spike A control program, then the Stage 3 `BleTrainer`
//! - `sim` — the simulated bike: DirectPower + RiderModel, faults (Stage 1)

pub mod ble;
pub mod ftms;
