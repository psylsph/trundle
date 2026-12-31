//! FTMS (Fitness Machine Service) codec — pure and sync.
//!
//! Encodes control-point commands and decodes the notifications that come
//! back (Indoor Bike Data, Machine Status, control responses), following the
//! Bluetooth SIG Fitness Machine Service specification. The byte layout and
//! its provenance are documented in
//! [`fixtures/ftms/byte-layout.md`](../../../../fixtures/ftms/byte-layout.md).
//!
//! This module does no IO, knows nothing about Bluetooth, and never reads a
//! clock: everything here is a pure function of bytes, so the same vectors
//! replay identically in CI and in the field (implementation-plan §2, §4).

use thiserror::Error;

/// 16-bit short UUIDs used by FTMS trainers (KICKR CORE and friends).
pub mod uuid16 {
    /// Fitness Machine service (0x1826).
    pub const FITNESS_MACHINE_SERVICE: u16 = 0x1826;
    /// Indoor Bike Data characteristic (0x2AD2).
    pub const INDOOR_BIKE_DATA: u16 = 0x2AD2;
    /// Fitness Machine Control Point characteristic (0x2AD9).
    pub const CONTROL_POINT: u16 = 0x2AD9;
    /// Machine Status characteristic (0x2ADA).
    pub const MACHINE_STATUS: u16 = 0x2ADA;
}

/// Errors from encoding or decoding FTMS frames.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum FtmsError {
    /// The frame ended before all fields implied by the flags word were
    /// present.
    #[error("FTMS frame truncated: needed {need} more bytes, had {got}")]
    Truncated { need: usize, got: usize },
    /// The frame carried bytes past the end implied by its flags word.
    #[error("FTMS frame has {got} bytes past the end implied by its flags")]
    TrailingBytes { got: usize },
    /// A control response must start with 0x80.
    #[error("not an FTMS control response: first byte is {0:#04x}, expected 0x80")]
    NotAResponse(u8),
    /// A simulation parameter is outside what the field can hold.
    #[error("parameter out of range: {0}")]
    OutOfRange(&'static str),
    /// A control point frame carried an opcode this codec does not know.
    #[error("unknown FTMS control opcode {0:#04x}")]
    UnknownOp(u8),
}

/// Indoor Bike Simulation Parameters (spec Table 4.20).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SimParams {
    /// Wind speed, m/s. Positive is a headwind.
    pub wind_mps: f64,
    /// Gradient, percent. Positive is climbing.
    pub grade_pct: f64,
    /// Coefficient of rolling resistance (typical road tyre: 0.005).
    pub crr: f64,
    /// Drag coefficient × area, kg/m (typical upright rider: 0.39).
    pub cw_kg_per_m: f64,
}

impl Default for SimParams {
    fn default() -> Self {
        Self {
            wind_mps: 0.0,
            grade_pct: 0.0,
            crr: 0.005,
            cw_kg_per_m: 0.39,
        }
    }
}

/// A Fitness Machine Control Point command (spec Table 4.15).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ControlCommand {
    /// `0x00` — Request Control. Required before any other command.
    RequestControl,
    /// `0x01` — Reset. Also drops control we hold.
    Reset,
    /// `0x07` — Start or Resume.
    Start,
    /// `0x08 0x01` — Stop (full stop).
    Stop,
    /// `0x08 0x02` — Pause.
    Pause,
    /// `0x05` — Set Target Power, watts: the trainer holds it (ERG).
    SetTargetPower(i16),
    /// `0x11` — Set Indoor Bike Simulation Parameters.
    SetSimulation(SimParams),
}

impl ControlCommand {
    /// Encode as the bytes to write to the Control Point characteristic.
    ///
    /// The spec allows only one outstanding command at a time: a second write
    /// while one is pending is refused with ATT error 0xFE (procedure
    /// already in progress). Callers must wait for each response before
    /// sending the next command.
    pub fn encode(self) -> Result<Vec<u8>, FtmsError> {
        Ok(match self {
            ControlCommand::RequestControl => vec![0x00],
            ControlCommand::Reset => vec![0x01],
            ControlCommand::Start => vec![0x07],
            ControlCommand::SetTargetPower(watts) => {
                let [low, high] = watts.to_le_bytes();
                vec![0x05, low, high]
            }
            ControlCommand::Stop => vec![0x08, 0x01],
            ControlCommand::Pause => vec![0x08, 0x02],
            ControlCommand::SetSimulation(p) => {
                let grade = quantise(
                    p.grade_pct * 100.0,
                    i16::MIN as f64,
                    i16::MAX as f64,
                    "grade (±327.67 %)",
                )?;
                let wind = quantise(
                    p.wind_mps * 1000.0,
                    i16::MIN as f64,
                    i16::MAX as f64,
                    "wind speed (±32.767 m/s)",
                )?;
                let crr = quantise(p.crr * 10_000.0, 0.0, 255.0, "Crr (0..=0.0255)")?;
                let cw = quantise(p.cw_kg_per_m * 100.0, 0.0, 255.0, "Cw (0..=2.55)")?;
                let mut out = vec![0x11];
                out.extend_from_slice(&(wind as i16).to_le_bytes());
                out.extend_from_slice(&(grade as i16).to_le_bytes());
                out.push(crr as u8);
                out.push(cw as u8);
                out
            }
        })
    }

    /// Decode the bytes written to the Control Point characteristic.
    ///
    /// Mirror of [`ControlCommand::encode`]; the simulator reads what the
    /// app sends through this.
    pub fn decode(bytes: &[u8]) -> Result<ControlCommand, FtmsError> {
        let Some((&op, rest)) = bytes.split_first() else {
            return Err(FtmsError::Truncated { need: 1, got: 0 });
        };
        Ok(match op {
            0x00 => ControlCommand::RequestControl,
            0x01 => ControlCommand::Reset,
            0x07 => ControlCommand::Start,
            0x05 => match *rest {
                [low, high, ..] => ControlCommand::SetTargetPower(i16::from_le_bytes([low, high])),
                _ => {
                    return Err(FtmsError::Truncated {
                        need: 2,
                        got: rest.len(),
                    });
                }
            },
            0x08 => match rest.first() {
                Some(0x01) => ControlCommand::Stop,
                Some(0x02) => ControlCommand::Pause,
                _ => return Err(FtmsError::OutOfRange("stop/pause subopcode")),
            },
            0x11 => {
                if rest.len() < 6 {
                    return Err(FtmsError::Truncated {
                        need: 6 - rest.len(),
                        got: rest.len(),
                    });
                }
                ControlCommand::SetSimulation(SimParams {
                    wind_mps: i16::from_le_bytes([rest[0], rest[1]]) as f64 / 1000.0,
                    grade_pct: i16::from_le_bytes([rest[2], rest[3]]) as f64 / 100.0,
                    crr: rest[4] as f64 / 10_000.0,
                    cw_kg_per_m: rest[5] as f64 / 100.0,
                })
            }
            other => return Err(FtmsError::UnknownOp(other)),
        })
    }
}

/// Round to the nearest integer and check it fits the field.
fn quantise(value: f64, lo: f64, hi: f64, name: &'static str) -> Result<i64, FtmsError> {
    let rounded = value.round();
    if rounded.is_nan() || rounded < lo || rounded > hi {
        return Err(FtmsError::OutOfRange(name));
    }
    Ok(rounded as i64)
}

/// Result codes for the Control Point response (spec Table 4.24; 1-based).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResultCode {
    /// 0x01 — success.
    Success,
    /// 0x02 — the opcode is not supported by this machine.
    OpCodeNotSupported,
    /// 0x03 — the parameters were invalid.
    InvalidParameter,
    /// 0x04 — the operation failed for another reason.
    OperationFailed,
    /// 0x05 — control is held by someone else, or indications are not enabled.
    ControlNotPermitted,
    /// Anything outside 0x01..=0x05; carries the raw byte.
    Reserved(u8),
}

impl ResultCode {
    /// The wire byte for this result (spec Table 4.24 is 1-based).
    pub fn code(self) -> u8 {
        match self {
            ResultCode::Success => 0x01,
            ResultCode::OpCodeNotSupported => 0x02,
            ResultCode::InvalidParameter => 0x03,
            ResultCode::OperationFailed => 0x04,
            ResultCode::ControlNotPermitted => 0x05,
            ResultCode::Reserved(n) => n,
        }
    }
}

/// A decoded `0x80 <op> <result>` control response.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ControlResponse {
    /// The opcode of the command this responds to.
    pub request_op: u8,
    pub result: ResultCode,
    /// Spin-down (op 0x13) success carries two uint16 speeds in 0.01 km/h.
    pub spin_down_speeds_kmh: Option<(f64, f64)>,
}

/// Decode a Control Point response frame (`0x80 <op> <result> [payload]`).
pub fn decode_control_response(bytes: &[u8]) -> Result<ControlResponse, FtmsError> {
    if bytes.len() < 3 {
        return Err(FtmsError::Truncated {
            need: 3 - bytes.len(),
            got: bytes.len(),
        });
    }
    if bytes[0] != 0x80 {
        return Err(FtmsError::NotAResponse(bytes[0]));
    }
    let result = match bytes[2] {
        0x01 => ResultCode::Success,
        0x02 => ResultCode::OpCodeNotSupported,
        0x03 => ResultCode::InvalidParameter,
        0x04 => ResultCode::OperationFailed,
        0x05 => ResultCode::ControlNotPermitted,
        other => ResultCode::Reserved(other),
    };
    let spin_down = if bytes[1] == 0x13 && result == ResultCode::Success && bytes.len() >= 7 {
        Some((
            u16::from_le_bytes([bytes[3], bytes[4]]) as f64 / 100.0,
            u16::from_le_bytes([bytes[5], bytes[6]]) as f64 / 100.0,
        ))
    } else {
        None
    };
    Ok(ControlResponse {
        request_op: bytes[1],
        result,
        spin_down_speeds_kmh: spin_down,
    })
}

/// An Indoor Bike Data notification (spec §4.9, Table 4.10).
///
/// Which fields are present is set per frame by the flags word, so absent
/// fields are `None` rather than zero.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BikeData {
    pub speed_kmh: Option<f64>,
    pub average_speed_kmh: Option<f64>,
    pub instantaneous_cadence_rpm: Option<f64>,
    pub average_cadence_rpm: Option<f64>,
    /// Total distance, metres. UINT24 (3 bytes) per the SIG GSS; confirm
    /// against real frames — see byte-layout.md §7.
    pub total_distance_m: Option<f64>,
    /// Resistance level, raw UINT8, unit 1 (SIG GSS).
    pub resistance_level: Option<f64>,
    pub instantaneous_power_w: Option<i16>,
    pub average_power_w: Option<i16>,
    /// Expended energy: total, per hour, per minute. Spec §4.9.1.10–12 gates
    /// all three on flags bit 8; 0xFFFF / 0xFF mean "not available". Which
    /// combination a real trainer puts on the wire: byte-layout.md §7.
    pub expended_energy_total: Option<u16>,
    pub expended_energy_per_hour: Option<u16>,
    pub expended_energy_per_minute: Option<u8>,
    pub heart_rate_bpm: Option<u8>,
    /// Metabolic rate, raw uint8.
    pub metabolic_rate: Option<u8>,
    /// Elapsed time, seconds (UINT16 per SIG GSS).
    pub elapsed_time_s: Option<u16>,
    /// Remaining time, seconds (UINT16 per SIG GSS).
    pub remaining_time_s: Option<u16>,
}

/// 0xFFFF means "data not available" in the spec's uint16 fields.
fn non_sentinel_u16(bytes: [u8; 2]) -> Option<u16> {
    let value = u16::from_le_bytes(bytes);
    (value != 0xFFFF).then_some(value)
}

/// 0xFF means "data not available" in the spec's uint8 fields.
fn non_sentinel_u8(byte: u8) -> Option<u8> {
    (byte != 0xFF).then_some(byte)
}

/// Decode an Indoor Bike Data notification frame.
///
/// Per spec Table 4.10 the flags word is unusual: **bit 0 ("More Data") is
/// inverted** — 0 means the Instantaneous Speed field is present — while
/// bits 1..=12 are normal (1 means present). If the frame length does not
/// match what the flags imply we flag it rather than guess; see
/// byte-layout.md §7.
pub fn decode_bike_data(bytes: &[u8]) -> Result<BikeData, FtmsError> {
    if bytes.len() < 2 {
        return Err(FtmsError::Truncated {
            need: 2,
            got: bytes.len(),
        });
    }
    let flags = u16::from_le_bytes([bytes[0], bytes[1]]);
    let mut pos = 2usize;
    macro_rules! take {
        ($n:expr) => {{
            if pos + $n > bytes.len() {
                return Err(FtmsError::Truncated {
                    need: $n - (bytes.len() - pos),
                    got: bytes.len() - pos,
                });
            }
            let slice = &bytes[pos..pos + $n];
            pos += $n;
            slice
        }};
    }
    macro_rules! u16le {
        () => {{
            let s = take!(2);
            u16::from_le_bytes([s[0], s[1]])
        }};
    }

    let mut data = BikeData::default();
    if flags & 0x0001 == 0 {
        data.speed_kmh = Some(u16le!() as f64 / 100.0);
    }
    if flags & 0x0002 != 0 {
        data.average_speed_kmh = Some(u16le!() as f64 / 100.0);
    }
    if flags & 0x0004 != 0 {
        data.instantaneous_cadence_rpm = Some(u16le!() as f64 * 0.5);
    }
    if flags & 0x0008 != 0 {
        data.average_cadence_rpm = Some(u16le!() as f64 * 0.5);
    }
    if flags & 0x0010 != 0 {
        // UINT24 little endian (SIG GSS, org.bluetooth.characteristic.indoor_bike_data).
        let s = take!(3);
        data.total_distance_m =
            Some((s[0] as u32 | (s[1] as u32) << 8 | (s[2] as u32) << 16) as f64);
    }
    if flags & 0x0020 != 0 {
        data.resistance_level = Some(take!(1)[0] as f64);
    }
    if flags & 0x0040 != 0 {
        let s = take!(2);
        data.instantaneous_power_w = Some(i16::from_le_bytes([s[0], s[1]]));
    }
    if flags & 0x0080 != 0 {
        let s = take!(2);
        data.average_power_w = Some(i16::from_le_bytes([s[0], s[1]]));
    }
    if flags & 0x0100 != 0 {
        let s = take!(2);
        data.expended_energy_total = non_sentinel_u16([s[0], s[1]]);
        let s = take!(2);
        data.expended_energy_per_hour = non_sentinel_u16([s[0], s[1]]);
        data.expended_energy_per_minute = non_sentinel_u8(take!(1)[0]);
    }
    if flags & 0x0200 != 0 {
        data.heart_rate_bpm = non_sentinel_u8(take!(1)[0]);
    }
    if flags & 0x0400 != 0 {
        data.metabolic_rate = non_sentinel_u8(take!(1)[0]);
    }
    if flags & 0x0800 != 0 {
        data.elapsed_time_s = Some(u16le!());
    }
    if flags & 0x1000 != 0 {
        data.remaining_time_s = Some(u16le!());
    }
    if pos != bytes.len() {
        return Err(FtmsError::TrailingBytes {
            got: bytes.len() - pos,
        });
    }
    Ok(data)
}

impl BikeData {
    /// Encode as an Indoor Bike Data notification frame.
    ///
    /// Mirror of [`decode_bike_data`]: a `None` field is omitted and its
    /// flag bit cleared. Bit 0 stays the inverted one — 0 means Instantaneous
    /// Speed is present, 1 means it is not (spec Table 4.10). The simulator
    /// emits frames through this so the app decodes exactly what it would
    /// receive off the radio.
    pub fn encode(&self) -> Vec<u8> {
        // bit 0 inverted: 0 = speed present.
        let mut flags = if self.speed_kmh.is_some() {
            0u16
        } else {
            0x0001
        };
        if self.average_speed_kmh.is_some() {
            flags |= 0x0002;
        }
        if self.instantaneous_cadence_rpm.is_some() {
            flags |= 0x0004;
        }
        if self.average_cadence_rpm.is_some() {
            flags |= 0x0008;
        }
        if self.total_distance_m.is_some() {
            flags |= 0x0010;
        }
        if self.resistance_level.is_some() {
            flags |= 0x0020;
        }
        if self.instantaneous_power_w.is_some() {
            flags |= 0x0040;
        }
        if self.average_power_w.is_some() {
            flags |= 0x0080;
        }
        let energy = self.expended_energy_total.is_some()
            || self.expended_energy_per_hour.is_some()
            || self.expended_energy_per_minute.is_some();
        if energy {
            flags |= 0x0100;
        }
        if self.heart_rate_bpm.is_some() {
            flags |= 0x0200;
        }
        if self.metabolic_rate.is_some() {
            flags |= 0x0400;
        }
        if self.elapsed_time_s.is_some() {
            flags |= 0x0800;
        }
        if self.remaining_time_s.is_some() {
            flags |= 0x1000;
        }

        let u16le = |v: f64| -> u16 { (v * 100.0).round().clamp(0.0, 65_435.0) as u16 };
        let mut out = Vec::with_capacity(32);
        out.extend_from_slice(&flags.to_le_bytes());
        if let Some(v) = self.speed_kmh {
            out.extend_from_slice(&u16le(v).to_le_bytes());
        }
        if let Some(v) = self.average_speed_kmh {
            out.extend_from_slice(&u16le(v).to_le_bytes());
        }
        if let Some(v) = self.instantaneous_cadence_rpm {
            out.extend_from_slice(&((v * 2.0).round() as u16).to_le_bytes());
        }
        if let Some(v) = self.average_cadence_rpm {
            out.extend_from_slice(&((v * 2.0).round() as u16).to_le_bytes());
        }
        if let Some(v) = self.total_distance_m {
            let d = (v.round() as u64) & 0xFF_FFFF;
            out.extend_from_slice(&(d as u32).to_le_bytes()[..3]);
        }
        if let Some(v) = self.resistance_level {
            out.push(v.round().clamp(0.0, 255.0) as u8);
        }
        if let Some(v) = self.instantaneous_power_w {
            out.extend_from_slice(&v.to_le_bytes());
        }
        if let Some(v) = self.average_power_w {
            out.extend_from_slice(&v.to_le_bytes());
        }
        if energy {
            out.extend_from_slice(&self.expended_energy_total.unwrap_or(0xFFFF).to_le_bytes());
            out.extend_from_slice(
                &self
                    .expended_energy_per_hour
                    .unwrap_or(0xFFFF)
                    .to_le_bytes(),
            );
            out.push(self.expended_energy_per_minute.unwrap_or(0xFF));
        }
        if let Some(v) = self.heart_rate_bpm {
            out.push(v);
        }
        if let Some(v) = self.metabolic_rate {
            out.push(v);
        }
        if let Some(v) = self.elapsed_time_s {
            out.extend_from_slice(&v.to_le_bytes());
        }
        if let Some(v) = self.remaining_time_s {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out
    }
}

/// A Machine Status notification (spec Table 4.26).
#[derive(Debug, Clone, PartialEq)]
pub enum MachineStatus {
    /// `0x02` — stopped or paused by the user; carries Control Info
    /// (bit 0 distinguishes pause from stop).
    StoppedOrPaused { control_info: u8 },
    /// `0x04` — started or resumed by the user.
    StartedOrResumed,
    /// `0x08` — target power changed (e.g. by another controller).
    TargetPowerChanged { watts: i16 },
    /// `0x12` — simulation parameters changed (by anyone, including us).
    SimulationParametersChanged(SimParams),
    /// `0xFF` — we lost control: another controller took over.
    ControlPermissionLost,
    /// Anything else; carries the raw opcode and remaining bytes.
    Unknown { op: u8, params: Vec<u8> },
}

/// Decode a Machine Status notification frame.
pub fn decode_machine_status(bytes: &[u8]) -> Result<MachineStatus, FtmsError> {
    if bytes.is_empty() {
        return Err(FtmsError::Truncated { need: 1, got: 0 });
    }
    let (op, rest) = (bytes[0], &bytes[1..]);
    Ok(match op {
        0x02 => MachineStatus::StoppedOrPaused {
            control_info: *rest.first().ok_or(FtmsError::Truncated {
                need: 1,
                got: rest.len(),
            })?,
        },
        0x04 => MachineStatus::StartedOrResumed,
        0x08 => {
            if rest.len() < 2 {
                return Err(FtmsError::Truncated {
                    need: 2,
                    got: rest.len(),
                });
            }
            MachineStatus::TargetPowerChanged {
                watts: i16::from_le_bytes([rest[0], rest[1]]),
            }
        }
        0x12 => {
            let params = parse_sim_params(rest).ok_or(FtmsError::Truncated {
                need: 6,
                got: rest.len(),
            })?;
            MachineStatus::SimulationParametersChanged(params)
        }
        0xFF => MachineStatus::ControlPermissionLost,
        op => MachineStatus::Unknown {
            op,
            params: rest.to_vec(),
        },
    })
}

/// Parse the six-byte simulation parameter array (Table 4.20 layout).
fn parse_sim_params(bytes: &[u8]) -> Option<SimParams> {
    if bytes.len() < 6 {
        return None;
    }
    Some(SimParams {
        wind_mps: i16::from_le_bytes([bytes[0], bytes[1]]) as f64 / 1000.0,
        grade_pct: i16::from_le_bytes([bytes[2], bytes[3]]) as f64 / 100.0,
        crr: bytes[4] as f64 / 10_000.0,
        cw_kg_per_m: bytes[5] as f64 / 100.0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(s: &str) -> Vec<u8> {
        s.split_whitespace()
            .map(|b| u8::from_str_radix(b, 16).expect("valid hex byte"))
            .collect()
    }

    #[derive(serde::Deserialize)]
    struct Fixture {
        #[serde(default)]
        simulation: Vec<SimVector>,
        #[serde(default)]
        response: Vec<ResponseVector>,
        #[serde(default)]
        bike_data: Vec<BikeDataVector>,
        #[serde(default)]
        machine_status: Vec<StatusVector>,
    }

    #[derive(serde::Deserialize)]
    struct SimVector {
        name: String,
        write: String,
        wind_mps: f64,
        grade_pct: f64,
        crr: f64,
        cw: f64,
    }

    #[derive(serde::Deserialize)]
    struct ResponseVector {
        name: String,
        bytes: String,
        request_op: u8,
        result: String,
    }

    #[derive(serde::Deserialize)]
    struct BikeDataVector {
        name: String,
        bytes: String,
        #[serde(default)]
        speed_kmh: Option<f64>,
        #[serde(default)]
        cadence_rpm: Option<f64>,
        #[serde(default)]
        power_w: Option<i16>,
        #[serde(default)]
        heart_rate_bpm: Option<u8>,
        #[serde(default)]
        elapsed_time_s: Option<u16>,
        #[serde(default)]
        expect_error: Option<String>,
    }

    #[derive(serde::Deserialize)]
    struct StatusVector {
        name: String,
        bytes: String,
        op: u8,
    }

    fn fixture() -> Fixture {
        toml::from_str(include_str!("../../../fixtures/ftms/test-vectors.toml"))
            .expect("fixtures/ftms/test-vectors.toml parses")
    }

    #[test]
    fn target_power_is_little_endian_watts() {
        let hold = ControlCommand::SetTargetPower(300);
        assert_eq!(hold.encode().unwrap(), [0x05, 0x2C, 0x01]);
        assert_eq!(ControlCommand::decode(&[0x05, 0x2C, 0x01]), Ok(hold));
        assert!(ControlCommand::decode(&[0x05, 0x2C]).is_err());
    }

    #[test]
    fn control_commands_encode_to_spec_bytes() {
        assert_eq!(ControlCommand::RequestControl.encode().unwrap(), hex("00"));
        assert_eq!(ControlCommand::Reset.encode().unwrap(), hex("01"));
        assert_eq!(ControlCommand::Start.encode().unwrap(), hex("07"));
        assert_eq!(ControlCommand::Stop.encode().unwrap(), hex("08 01"));
        assert_eq!(ControlCommand::Pause.encode().unwrap(), hex("08 02"));
    }

    #[test]
    fn simulation_vectors_encode_exactly() {
        for v in fixture().simulation {
            let params = SimParams {
                wind_mps: v.wind_mps,
                grade_pct: v.grade_pct,
                crr: v.crr,
                cw_kg_per_m: v.cw,
            };
            assert_eq!(
                ControlCommand::SetSimulation(params).encode().unwrap(),
                hex(&v.write),
                "{}",
                v.name
            );
        }
    }

    #[test]
    fn out_of_range_params_are_rejected() {
        let too_steep = SimParams {
            wind_mps: 0.0,
            grade_pct: 400.0,
            crr: 0.005,
            cw_kg_per_m: 0.39,
        };
        assert!(matches!(
            ControlCommand::SetSimulation(too_steep).encode(),
            Err(FtmsError::OutOfRange(_))
        ));
        let big_cw = SimParams {
            wind_mps: 0.0,
            grade_pct: 0.0,
            crr: 0.005,
            cw_kg_per_m: 3.0,
        };
        assert!(matches!(
            ControlCommand::SetSimulation(big_cw).encode(),
            Err(FtmsError::OutOfRange(_))
        ));
    }

    #[test]
    fn response_vectors_decode() {
        for v in fixture().response {
            let resp = decode_control_response(&hex(&v.bytes)).unwrap();
            assert_eq!(resp.request_op, v.request_op, "{}", v.name);
            let expected = match v.result.as_str() {
                "Success" => ResultCode::Success,
                "OpCodeNotSupported" => ResultCode::OpCodeNotSupported,
                "InvalidParameter" => ResultCode::InvalidParameter,
                "OperationFailed" => ResultCode::OperationFailed,
                "ControlNotPermitted" => ResultCode::ControlNotPermitted,
                other => panic!("{}: unknown result {other}", v.name),
            };
            assert_eq!(resp.result, expected, "{}", v.name);
        }
    }

    #[test]
    fn non_response_frames_are_rejected() {
        assert!(matches!(
            decode_control_response(&hex("00 01 02")),
            Err(FtmsError::NotAResponse(0x00))
        ));
        assert!(matches!(
            decode_control_response(&[0x80]),
            Err(FtmsError::Truncated { .. })
        ));
    }

    #[test]
    fn bike_data_vectors_decode() {
        for v in fixture().bike_data {
            let bytes = hex(&v.bytes);
            if let Some(expect) = &v.expect_error {
                let err = decode_bike_data(&bytes).expect_err(&v.name);
                if expect.contains("Truncated") {
                    assert!(matches!(err, FtmsError::Truncated { .. }), "{}", v.name);
                } else {
                    assert!(
                        matches!(err, FtmsError::TrailingBytes { .. }),
                        "{}: {err:?}",
                        v.name
                    );
                }
                continue;
            }
            let data = decode_bike_data(&bytes).unwrap();
            assert_eq!(data.speed_kmh, v.speed_kmh, "{}", v.name);
            assert_eq!(data.instantaneous_cadence_rpm, v.cadence_rpm, "{}", v.name);
            assert_eq!(data.instantaneous_power_w, v.power_w, "{}", v.name);
            assert_eq!(data.heart_rate_bpm, v.heart_rate_bpm, "{}", v.name);
            assert_eq!(data.elapsed_time_s, v.elapsed_time_s, "{}", v.name);
        }
    }

    #[test]
    fn machine_status_vectors_decode() {
        for v in fixture().machine_status {
            let status = decode_machine_status(&hex(&v.bytes)).unwrap();
            match v.op {
                255 => assert_eq!(status, MachineStatus::ControlPermissionLost, "{}", v.name),
                8 => assert_eq!(
                    status,
                    MachineStatus::TargetPowerChanged { watts: 250 },
                    "{}",
                    v.name
                ),
                18 => {
                    let MachineStatus::SimulationParametersChanged(params) = status else {
                        panic!(
                            "{}: expected simulation parameters changed, got {status:?}",
                            v.name
                        );
                    };
                    assert_eq!(
                        params,
                        SimParams {
                            wind_mps: 0.0,
                            grade_pct: 3.5,
                            crr: 0.005,
                            cw_kg_per_m: 0.39,
                        },
                        "{}",
                        v.name
                    );
                }
                op => panic!("{}: unhandled op {op:#04x}", v.name),
            }
        }
    }

    #[test]
    fn unknown_machine_status_is_carried_not_dropped() {
        let status = decode_machine_status(&hex("20 01 02")).unwrap();
        assert_eq!(
            status,
            MachineStatus::Unknown {
                op: 0x20,
                params: vec![0x01, 0x02],
            }
        );
    }

    #[test]
    fn many_flags_frame_decodes() {
        // Flags 0x0A44: bit 0 = 0 → speed present; bits 2, 6, 9, 11 = 1 →
        // cadence, power, heart rate, elapsed time present. 11 bytes total.
        let data = decode_bike_data(&hex("44 0A B8 0B B4 00 FA 00 55 D2 04")).unwrap();
        assert_eq!(data.speed_kmh, Some(30.0));
        assert_eq!(data.instantaneous_cadence_rpm, Some(90.0));
        assert_eq!(data.instantaneous_power_w, Some(250));
        assert_eq!(data.heart_rate_bpm, Some(85));
        assert_eq!(data.elapsed_time_s, Some(1234));
        assert_eq!(data.average_power_w, None);
    }

    #[test]
    fn truncated_frame_is_an_error() {
        let err = decode_bike_data(&hex("40 00 FA")).unwrap_err();
        assert!(matches!(err, FtmsError::Truncated { .. }));
    }
}
