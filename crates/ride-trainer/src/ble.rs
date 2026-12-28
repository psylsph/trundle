//! Spike A (implementation-plan §3): prove we can control a KICKR CORE.
//!
//! Scan for the FTMS service, connect, subscribe to Bike Data / Machine
//! Status / Control Point, request control, start the bike, then sweep the
//! simulated gradient from −5 % to +10 % while reading power back at ~1 Hz.
//!
//! This program is deliberately throwaway: the Stage 3 `BleTrainer` replaces
//! it with a proper `Trainer` implementation behind a trait. What it proves:
//!
//! 1. We can find and connect to a KICKR CORE without a pairing dance.
//! 2. `RequestControl` → `Start` → `SetSimulation` works over one link.
//! 3. The trainer's power readings follow the simulated gradient (the feel
//!    pipeline in §5.4 depends on this being true and responsive).
//! 4. How fast 0x11 indications come back (byte-layout.md §7).

use std::time::{Duration, Instant};

use btleplug::api::{
    Central, Characteristic, Manager as _, Peripheral as _, ScanFilter, ValueNotification,
    WriteType, bleuuid::uuid_from_u16,
};
use btleplug::platform::{Manager, Peripheral};
use thiserror::Error;
use tokio_stream::{Stream, StreamExt as _};
use tracing::{info, warn};

use crate::ftms::{
    self, ControlCommand, ControlResponse, FtmsError, MachineStatus, ResultCode, SimParams, uuid16,
};

#[derive(Debug, Error)]
pub enum SpikeError {
    #[error("no Bluetooth adapter found")]
    NoAdapter,
    #[error("no FTMS device found while scanning (is the trainer on?)")]
    NoDevice,
    #[error("device is missing the {0:#06x} characteristic")]
    MissingCharacteristic(u16),
    #[error("control point did not answer op {op:#04x} within {timeout_s}s")]
    NoResponse { op: u8, timeout_s: u64 },
    #[error("control refused: {reason}")]
    Refused { reason: String },
    #[error("notification stream closed")]
    ChannelClosed,
    #[error("ble: {0}")]
    Ble(#[from] btleplug::Error),
    #[error("ftms: {0}")]
    Ftms(#[from] FtmsError),
}

/// Knobs for the spike run.
#[derive(Debug, Clone)]
pub struct SpikeOptions {
    /// Seconds to scan for FTMS trainers.
    pub scan_secs: u64,
    /// First gradient of the sweep, percent.
    pub sweep_min_pct: f64,
    /// Last gradient of the sweep, percent.
    pub sweep_max_pct: f64,
    /// Gradient step between points, percent.
    pub sweep_step_pct: f64,
    /// Seconds to hold each gradient point while reading power.
    pub hold_secs: u64,
    /// Coefficient of rolling resistance sent with each simulation frame.
    pub crr: f64,
    /// Drag coefficient × area sent with each simulation frame.
    pub cw: f64,
}

impl Default for SpikeOptions {
    fn default() -> Self {
        Self {
            scan_secs: 8,
            sweep_min_pct: -5.0,
            sweep_max_pct: 10.0,
            sweep_step_pct: 2.5,
            hold_secs: 4,
            crr: 0.005,
            cw: 0.39,
        }
    }
}

/// How long we wait for a control response before giving up.
const COMMAND_TIMEOUT: Duration = Duration::from_secs(5);

/// Run the whole spike: scan → connect → subscribe → control → sweep.
pub async fn run(opts: &SpikeOptions) -> Result<(), SpikeError> {
    info!("scanning for FTMS trainers for {}s", opts.scan_secs);
    let manager = Manager::new().await?;
    let adapters = manager.adapters().await?;
    let Some(adapter) = adapters.into_iter().next() else {
        return Err(SpikeError::NoAdapter);
    };
    adapter
        .start_scan(ScanFilter {
            services: vec![uuid_from_u16(uuid16::FITNESS_MACHINE_SERVICE)],
        })
        .await?;
    tokio::time::sleep(Duration::from_secs(opts.scan_secs)).await;
    adapter.stop_scan().await?;

    let device = adapter
        .peripherals()
        .await?
        .into_iter()
        .next()
        .ok_or(SpikeError::NoDevice)?;
    info!(device = %device.id(), "connecting to FTMS device");
    device.connect().await?;
    device.discover_services().await?;

    let mut notifications = device.notifications().await?;

    let find = |id: u16| {
        device
            .characteristics()
            .into_iter()
            .find(|c| c.uuid == uuid_from_u16(id))
            .ok_or(SpikeError::MissingCharacteristic(id))
    };
    let bike_data = find(uuid16::INDOOR_BIKE_DATA)?;
    let machine_status = find(uuid16::MACHINE_STATUS)?;
    let control_point = find(uuid16::CONTROL_POINT)?;

    device.subscribe(&bike_data).await?;
    device.subscribe(&machine_status).await?;
    device.subscribe(&control_point).await?;
    info!("subscribed to Bike Data, Machine Status and Control Point");

    let resp = send_command(
        &device,
        &control_point,
        ControlCommand::RequestControl,
        &mut notifications,
    )
    .await?;
    if resp.result != ResultCode::Success {
        return Err(SpikeError::Refused {
            reason: format!(
                "request control → {:?} (is Zwift or the Wahoo app holding control?)",
                resp.result
            ),
        });
    }
    send_command(
        &device,
        &control_point,
        ControlCommand::Start,
        &mut notifications,
    )
    .await?;
    info!("control acquired and bike started; sweeping gradient");

    let mut grade = opts.sweep_min_pct;
    while grade <= opts.sweep_max_pct + 1e-9 {
        let params = SimParams {
            wind_mps: 0.0,
            grade_pct: grade,
            crr: opts.crr,
            cw_kg_per_m: opts.cw,
        };
        let resp = send_command(
            &device,
            &control_point,
            ControlCommand::SetSimulation(params),
            &mut notifications,
        )
        .await?;
        if resp.result != ResultCode::Success {
            warn!(grade, result = ?resp.result, "trainer refused the simulation frame");
        }

        let mut frames = 0usize;
        let deadline = Instant::now() + Duration::from_secs(opts.hold_secs.max(1));
        while Instant::now() < deadline {
            let left = deadline.saturating_duration_since(Instant::now());
            let notification = match tokio::time::timeout(left, notifications.next()).await {
                Ok(Some(n)) => n,
                Ok(None) => return Err(SpikeError::ChannelClosed),
                Err(_) => break,
            };
            if notification.uuid == uuid_from_u16(uuid16::INDOOR_BIKE_DATA) {
                match ftms::decode_bike_data(&notification.value) {
                    Ok(data) => {
                        frames += 1;
                        info!(
                            grade,
                            power_w = ?data.instantaneous_power_w,
                            speed_kmh = ?data.speed_kmh,
                            cadence_rpm = ?data.instantaneous_cadence_rpm,
                            "bike data"
                        );
                    }
                    Err(e) => warn!("malformed bike data frame: {e}"),
                }
            } else if notification.uuid == uuid_from_u16(uuid16::MACHINE_STATUS) {
                match ftms::decode_machine_status(&notification.value) {
                    Ok(MachineStatus::ControlPermissionLost) => {
                        return Err(SpikeError::Refused {
                            reason: "lost control mid-sweep".into(),
                        });
                    }
                    Ok(status) => info!(grade, ?status, "machine status"),
                    Err(e) => warn!("malformed machine status frame: {e}"),
                }
            }
        }
        info!(grade, frames, "hold complete");
        grade += opts.sweep_step_pct;
    }

    // Park at 0 % so the trainer isn't left loading a hill.
    let _ = send_command(
        &device,
        &control_point,
        ControlCommand::SetSimulation(SimParams {
            wind_mps: 0.0,
            grade_pct: 0.0,
            crr: opts.crr,
            cw_kg_per_m: opts.cw,
        }),
        &mut notifications,
    )
    .await;
    device.disconnect().await?;
    info!("spike A complete");
    Ok(())
}

/// Write one control command and wait for its `0x80` response indication.
///
/// The spec allows only one outstanding command at a time, so this must not
/// be called again until it returns.
async fn send_command(
    device: &Peripheral,
    control_point: &Characteristic,
    cmd: ControlCommand,
    notifications: &mut (impl Stream<Item = ValueNotification> + Unpin),
) -> Result<ControlResponse, SpikeError> {
    let bytes = cmd.encode()?;
    let op = bytes[0];
    device
        .write(control_point, &bytes, WriteType::WithResponse)
        .await?;
    let started = Instant::now();
    loop {
        let left = COMMAND_TIMEOUT.saturating_sub(started.elapsed());
        if left.is_zero() {
            return Err(SpikeError::NoResponse {
                op,
                timeout_s: COMMAND_TIMEOUT.as_secs(),
            });
        }
        let notification = match tokio::time::timeout(left, notifications.next()).await {
            Ok(Some(n)) => n,
            Ok(None) => return Err(SpikeError::ChannelClosed),
            Err(_) => {
                return Err(SpikeError::NoResponse {
                    op,
                    timeout_s: COMMAND_TIMEOUT.as_secs(),
                });
            }
        };
        if notification.uuid != control_point.uuid {
            continue;
        }
        if let Ok(MachineStatus::ControlPermissionLost) =
            ftms::decode_machine_status(&notification.value)
        {
            return Err(SpikeError::Refused {
                reason: "control permission lost".into(),
            });
        }
        let resp = ftms::decode_control_response(&notification.value)?;
        if resp.request_op != op {
            warn!(
                expected = op,
                got = resp.request_op,
                "response for a different op"
            );
        }
        info!(
            op,
            ?resp,
            elapsed_ms = started.elapsed().as_millis(),
            "control response"
        );
        return Ok(resp);
    }
}
