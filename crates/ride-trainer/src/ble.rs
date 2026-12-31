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
    #[error("no KICKR found while scanning (turn the pedals to wake it)")]
    NoDevice,
    #[error("stopped by Ctrl+C")]
    Interrupted,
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
///
/// Once a trainer is found, every way out (success, error, Ctrl+C) parks it
/// at 0 % and disconnects.
pub async fn run(opts: &SpikeOptions) -> Result<(), SpikeError> {
    let device = find_kickr(opts.scan_secs).await?;
    let result = tokio::select! {
        r = sweep(&device, opts) => r,
        _ = tokio::signal::ctrl_c() => Err(SpikeError::Interrupted),
    };
    park(&device, opts).await;
    device.disconnect().await?;
    info!("disconnected");
    result?;
    info!("spike A complete");
    Ok(())
}

/// Scan until a device named KICKR turns up, for at most `scan_secs`.
///
/// Matches on the name, not the FTMS service: other gym machines speak FTMS
/// too, and the name can arrive in a packet that a service filter drops.
async fn find_kickr(scan_secs: u64) -> Result<Peripheral, SpikeError> {
    info!("scanning for a KICKR for up to {scan_secs}s");
    let manager = Manager::new().await?;
    let adapters = manager.adapters().await?;
    let Some(adapter) = adapters.into_iter().next() else {
        return Err(SpikeError::NoAdapter);
    };
    adapter.start_scan(ScanFilter::default()).await?;
    let deadline = Instant::now() + Duration::from_secs(scan_secs);
    let mut found = None;
    while found.is_none() && Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(500)).await;
        for p in adapter.peripherals().await? {
            let name = p.properties().await?.and_then(|props| props.local_name);
            if let Some(name) = name.filter(|n| n.contains("KICKR")) {
                info!(name, "found trainer");
                found = Some(p);
                break;
            }
        }
    }
    adapter.stop_scan().await?;
    found.ok_or(SpikeError::NoDevice)
}

/// Connect, take control and step through the gradients.
async fn sweep(device: &Peripheral, opts: &SpikeOptions) -> Result<(), SpikeError> {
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
        device,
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
        device,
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
            device,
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
                            raw = %format_args!("{:02x?}", notification.value),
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

    Ok(())
}

/// Set 0 % so the trainer isn't left loading a hill. Best effort: the link
/// may already be gone, so failures are only logged.
async fn park(device: &Peripheral, opts: &SpikeOptions) {
    let Some(control_point) = device
        .characteristics()
        .into_iter()
        .find(|c| c.uuid == uuid_from_u16(uuid16::CONTROL_POINT))
    else {
        return;
    };
    let flat = ControlCommand::SetSimulation(SimParams {
        wind_mps: 0.0,
        grade_pct: 0.0,
        crr: opts.crr,
        cw_kg_per_m: opts.cw,
    });
    // Twice: an interrupted sweep can leave one command still unanswered.
    for _ in 0..2 {
        let outcome = match device.notifications().await {
            Ok(mut n) => send_command(device, &control_point, flat, &mut n).await,
            Err(e) => Err(e.into()),
        };
        match outcome {
            Ok(resp) if resp.result == ResultCode::Success => {
                info!("trainer set to 0 %");
                return;
            }
            other => warn!(?other, "could not confirm 0 %"),
        }
    }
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

// ---- the radio behind the Stage 3 trainer -----------------------------------

use crate::TrainerError;
use crate::driver::{Link, LinkEvent, LinkInfo};
use crate::heart::HeartLink;
use btleplug::api::CentralState;
use btleplug::platform::Adapter;
use tokio::sync::mpsc;

/// Supported Inclination Range characteristic.
const INCLINE_RANGE: u16 = 0x2AD5;
/// Supported Power Range characteristic.
const POWER_RANGE: u16 = 0x2AD8;

fn radio(e: btleplug::Error) -> TrainerError {
    TrainerError::Ble(e.to_string())
}

async fn adapter() -> Result<Adapter, TrainerError> {
    let manager = Manager::new().await.map_err(radio)?;
    let adapter = manager
        .adapters()
        .await
        .map_err(radio)?
        .into_iter()
        .next()
        .ok_or(TrainerError::NoAdapter)?;
    if matches!(adapter.adapter_state().await, Ok(CentralState::PoweredOff)) {
        return Err(TrainerError::BluetoothOff);
    }
    Ok(adapter)
}

/// A KICKR CORE (or any FTMS bike) over Bluetooth.
#[derive(Default)]
pub struct BtleLink {
    device: Option<Peripheral>,
    control: Option<Characteristic>,
    pump: Option<tokio::task::JoinHandle<()>>,
}

impl BtleLink {
    async fn find() -> Result<Peripheral, TrainerError> {
        let adapter = adapter().await?;
        let service = uuid_from_u16(uuid16::FITNESS_MACHINE_SERVICE);
        adapter
            .start_scan(ScanFilter {
                services: vec![service],
            })
            .await
            .map_err(radio)?;
        let mut found = None;
        for _ in 0..16 {
            tokio::time::sleep(Duration::from_millis(500)).await;
            for p in adapter.peripherals().await.map_err(radio)? {
                let Ok(Some(props)) = p.properties().await else {
                    continue;
                };
                // Some systems ignore the scan filter.
                let kickr = props.local_name.is_some_and(|n| n.contains("KICKR"));
                if kickr || props.services.contains(&service) {
                    found = Some(p);
                    if kickr {
                        break;
                    }
                }
            }
            if found.is_some() {
                break;
            }
        }
        let _ = adapter.stop_scan().await;
        found.ok_or(TrainerError::NoDevice)
    }
}

impl Link for BtleLink {
    async fn open(&mut self) -> Result<(LinkInfo, mpsc::Receiver<LinkEvent>), TrainerError> {
        let device = Self::find().await?;
        self.device = Some(device.clone());
        device.connect().await.map_err(radio)?;
        device.discover_services().await.map_err(radio)?;
        let find = |id: u16| {
            device
                .characteristics()
                .into_iter()
                .find(|c| c.uuid == uuid_from_u16(id))
        };
        let need = |id: u16| {
            find(id)
                .ok_or_else(|| TrainerError::Ble(format!("trainer lacks characteristic {id:#06x}")))
        };
        let data = need(uuid16::INDOOR_BIKE_DATA)?;
        let control = need(uuid16::CONTROL_POINT)?;
        let mut notifications = device.notifications().await.map_err(radio)?;
        device.subscribe(&data).await.map_err(radio)?;
        device.subscribe(&control).await.map_err(radio)?;
        if let Some(status) = find(uuid16::MACHINE_STATUS) {
            device.subscribe(&status).await.map_err(radio)?;
        }
        let incline_pct = match find(INCLINE_RANGE) {
            Some(c) => device.read(&c).await.ok().and_then(|b| incline_range(&b)),
            None => None,
        };
        let power_w = match find(POWER_RANGE) {
            Some(c) => device.read(&c).await.ok().and_then(|b| range(&b)),
            None => None,
        };
        let name = device
            .properties()
            .await
            .ok()
            .flatten()
            .and_then(|p| p.local_name)
            .unwrap_or_else(|| "FTMS trainer".into());
        let (tx, rx) = mpsc::channel(64);
        let watched = device.clone();
        self.pump = Some(tokio::spawn(async move {
            let mut alive = tokio::time::interval(Duration::from_millis(500));
            loop {
                let event = tokio::select! {
                    n = notifications.next() => match n {
                        Some(n) if n.uuid == uuid_from_u16(uuid16::INDOOR_BIKE_DATA) => {
                            LinkEvent::BikeData(n.value)
                        }
                        Some(n) if n.uuid == uuid_from_u16(uuid16::CONTROL_POINT) => {
                            LinkEvent::Response(n.value)
                        }
                        Some(n) if n.uuid == uuid_from_u16(uuid16::MACHINE_STATUS) => {
                            LinkEvent::Status(n.value)
                        }
                        Some(_) => continue,
                        None => LinkEvent::Gone,
                    },
                    _ = alive.tick() => match watched.is_connected().await {
                        Ok(true) => continue,
                        _ => LinkEvent::Gone,
                    },
                };
                let gone = event == LinkEvent::Gone;
                if tx.send(event).await.is_err() || gone {
                    break;
                }
            }
        }));
        self.control = Some(control);
        Ok((
            LinkInfo {
                name,
                incline_pct,
                power_w,
            },
            rx,
        ))
    }

    async fn write(&mut self, bytes: &[u8]) -> Result<(), TrainerError> {
        let (Some(device), Some(control)) = (&self.device, &self.control) else {
            return Err(TrainerError::NotConnected);
        };
        device
            .write(control, bytes, WriteType::WithResponse)
            .await
            .map_err(radio)
    }

    async fn close(&mut self) {
        if let Some(pump) = self.pump.take() {
            pump.abort();
        }
        self.control = None;
        if let Some(device) = self.device.take() {
            let _ = device.disconnect().await;
        }
    }
}

const HEART_RATE_SERVICE: u16 = 0x180D;
const HEART_RATE_MEASUREMENT: u16 = 0x2A37;

/// A heart rate strap or watch over Bluetooth.
#[derive(Default)]
pub struct BtleHeart {
    /// Set while scanning, so `close` can stop an abandoned scan.
    scanning: Option<Adapter>,
    device: Option<Peripheral>,
    /// The strap this ride started with; reconnecting never picks another.
    name: Option<String>,
    pump: Option<tokio::task::JoinHandle<()>>,
}

impl BtleHeart {
    /// The nearest strap, by signal strength.
    async fn find(&mut self) -> Result<(Peripheral, String), TrainerError> {
        let adapter = adapter().await?;
        let service = uuid_from_u16(HEART_RATE_SERVICE);
        let filter = ScanFilter {
            services: vec![service],
        };
        self.scanning = Some(adapter.clone());
        adapter.start_scan(filter).await.map_err(radio)?;
        for _ in 0..20 {
            tokio::time::sleep(Duration::from_millis(500)).await;
            let mut best: Option<(i16, Peripheral, String)> = None;
            for p in adapter.peripherals().await.map_err(radio)? {
                let Ok(Some(props)) = p.properties().await else {
                    continue;
                };
                let name = props.local_name.unwrap_or_else(|| "heart rate".into());
                // Some trainers pass a strap on; the trainer's link is not ours.
                let trainer = name.contains("KICKR")
                    || props
                        .services
                        .contains(&uuid_from_u16(uuid16::FITNESS_MACHINE_SERVICE));
                let other = self.name.as_ref().is_some_and(|n| *n != name);
                if !props.services.contains(&service) || trainer || other {
                    continue;
                }
                let rssi = props.rssi.unwrap_or(i16::MIN);
                if best.as_ref().is_none_or(|(r, ..)| rssi > *r) {
                    best = Some((rssi, p, name));
                }
            }
            if let Some((_, p, name)) = best {
                self.stop_scan().await;
                return Ok((p, name));
            }
        }
        self.stop_scan().await;
        Err(TrainerError::NoDevice)
    }

    async fn stop_scan(&mut self) {
        if let Some(adapter) = self.scanning.take() {
            let _ = adapter.stop_scan().await;
        }
    }
}

impl HeartLink for BtleHeart {
    async fn open(&mut self) -> Result<(String, mpsc::Receiver<Vec<u8>>), TrainerError> {
        let (device, name) = self.find().await?;
        self.device = Some(device.clone());
        device.connect().await.map_err(radio)?;
        device.discover_services().await.map_err(radio)?;
        let measurement = uuid_from_u16(HEART_RATE_MEASUREMENT);
        let characteristic = device
            .characteristics()
            .into_iter()
            .find(|c| c.uuid == measurement)
            .ok_or_else(|| TrainerError::Ble("no heart rate measurement".into()))?;
        let mut notifications = device.notifications().await.map_err(radio)?;
        device.subscribe(&characteristic).await.map_err(radio)?;
        self.name = Some(name.clone());
        let (tx, rx) = mpsc::channel(16);
        self.pump = Some(tokio::spawn(async move {
            let mut alive = tokio::time::interval(Duration::from_millis(500));
            loop {
                tokio::select! {
                    n = notifications.next() => match n {
                        Some(n) if n.uuid == measurement => {
                            if tx.send(n.value).await.is_err() {
                                break;
                            }
                        }
                        Some(_) => {}
                        None => break,
                    },
                    _ = alive.tick() => {
                        if !matches!(device.is_connected().await, Ok(true)) {
                            break;
                        }
                    }
                }
            }
        }));
        Ok((name, rx))
    }

    async fn close(&mut self) {
        self.stop_scan().await;
        if let Some(pump) = self.pump.take() {
            pump.abort();
        }
        if let Some(device) = self.device.take() {
            let _ = device.disconnect().await;
        }
    }
}

/// Min and max inclination from two little-endian `i16` in 0.1 %.
fn incline_range(bytes: &[u8]) -> Option<(f64, f64)> {
    range(bytes).map(|(min, max)| (min / 10.0, max / 10.0))
}

/// The two little-endian `i16` that a range starts with.
fn range(bytes: &[u8]) -> Option<(f64, f64)> {
    let at = |i: usize| {
        let pair = bytes.get(i..i + 2)?;
        Some(f64::from(i16::from_le_bytes([pair[0], pair[1]])))
    };
    let (min, max) = (at(0)?, at(2)?);
    (min < max).then_some((min, max))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inclination_range_is_tenths_of_a_percent() {
        // −10 % to 20 %, increment 0.5 %.
        assert_eq!(
            incline_range(&[0x9C, 0xFF, 0xC8, 0x00, 0x05, 0x00]),
            Some((-10.0, 20.0))
        );
        assert_eq!(incline_range(&[0x00]), None);
        // 0 to 2000 W, increment 1 W.
        assert_eq!(
            range(&[0x00, 0x00, 0xD0, 0x07, 0x01, 0x00]),
            Some((0.0, 2000.0))
        );
    }
}
