//! A minimal FIT activity writer (implementation-plan §7.2): one session, one
//! lap, one record a second, marked as virtual cycling. Message and field
//! numbers are from the FIT SDK profile; the tests read the result back with
//! an independent decoder.

use crate::log::{Header, Sample};
use crate::rides::{climbing_m, heart_rate};

/// Seconds from the Unix epoch to the FIT epoch, 1989-12-31 00:00 UTC.
const FIT_EPOCH: i64 = 631_065_600;
/// "Development": the maker id for software without its own.
const MAKER: u16 = 255;
const CYCLING: u8 = 2;
const VIRTUAL_ACTIVITY: u8 = 58;
const INDOOR_CYCLING: u8 = 6;
/// "No value" for a byte.
const NONE_U8: u8 = 255;

/// One field value, with its FIT base type.
enum V {
    Enum(u8),
    U8(u8),
    U16(u16),
    U32(u32),
    /// A serial number: zero means "none".
    U32z(u32),
    S32(i32),
    Str(&'static str),
}

impl V {
    fn base_type(&self) -> u8 {
        match self {
            V::Enum(_) => 0x00,
            V::U8(_) => 0x02,
            V::Str(_) => 0x07,
            V::U16(_) => 0x84,
            V::S32(_) => 0x85,
            V::U32(_) => 0x86,
            V::U32z(_) => 0x8C,
        }
    }

    fn bytes(&self) -> Vec<u8> {
        match self {
            V::Enum(v) | V::U8(v) => vec![*v],
            V::U16(v) => v.to_le_bytes().into(),
            V::U32(v) | V::U32z(v) => v.to_le_bytes().into(),
            V::S32(v) => v.to_le_bytes().into(),
            V::Str(s) => [s.as_bytes(), &[0]].concat(),
        }
    }
}

/// The FIT checksum: CRC-16 with polynomial 0xA001, a nibble at a time.
fn crc(bytes: &[u8]) -> u16 {
    const TABLE: [u16; 16] = [
        0x0000, 0xCC01, 0xD801, 0x1400, 0xF001, 0x3C00, 0x2800, 0xE401, 0xA001, 0x6C00, 0x7800,
        0xB401, 0x5000, 0x9C01, 0x8801, 0x4400,
    ];
    bytes.iter().fold(0, |crc: u16, &b| {
        [b & 0xF, b >> 4].iter().fold(crc, |c, &nibble| {
            (c >> 4) ^ TABLE[usize::from(c & 0xF)] ^ TABLE[usize::from(nibble)]
        })
    })
}

#[derive(Default)]
struct Writer {
    data: Vec<u8>,
    /// The definition in force, so it is written only when the shape changes.
    shape: Vec<u8>,
}

impl Writer {
    fn message(&mut self, number: u16, fields: &[(u8, V)]) {
        // Reserved, little endian, message number, field count, fields.
        let mut shape = vec![0, 0];
        shape.extend(number.to_le_bytes());
        shape.push(fields.len() as u8);
        for (field, v) in fields {
            shape.extend([*field, v.bytes().len() as u8, v.base_type()]);
        }
        if shape != self.shape {
            self.data.push(0x40);
            self.data.extend(&shape);
            self.shape = shape;
        }
        self.data.push(0x00);
        for (_, v) in fields {
            self.data.extend(v.bytes());
        }
    }

    fn file(self) -> Vec<u8> {
        // Header length, protocol 1.0, profile 21.32.
        let mut out = vec![14, 0x10];
        out.extend(2132u16.to_le_bytes());
        out.extend((self.data.len() as u32).to_le_bytes());
        out.extend(b".FIT");
        out.extend(crc(&out).to_le_bytes());
        out.extend(self.data);
        out.extend(crc(&out).to_le_bytes());
        out
    }
}

/// Scale, round and clamp; the top value means "invalid" in FIT.
fn u16_of(v: f64) -> u16 {
    v.round().clamp(0.0, 65_534.0) as u16
}

fn u8_of(v: f64) -> u8 {
    v.round().clamp(0.0, 254.0) as u8
}

fn u32_of(v: f64) -> u32 {
    v.round().clamp(0.0, 4_294_967_294.0) as u32
}

fn semicircles(deg: f64) -> i32 {
    (deg * (2f64.powi(31) / 180.0)).round() as i32
}

/// The ride without its first and last `trim_m`. Empty if nothing is left.
pub fn trimmed(samples: &[Sample], trim_m: f64) -> &[Sample] {
    let total = samples.last().map_or(0.0, |s| s.distance_m);
    let from = samples.partition_point(|s| s.distance_m < trim_m);
    let to = samples.partition_point(|s| s.distance_m <= total - trim_m);
    samples.get(from..to).unwrap_or_default()
}

/// What the file says the ride was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A virtual activity on real roads, with positions for a map.
    Virtual,
    /// Plain indoor cycling, without positions.
    Indoor,
}

/// A FIT activity of `samples`, or `None` with nothing to write. `lat_lon`
/// turns BNG metres into WGS84 degrees; positions it cannot place are an
/// error, never a made-up point.
///
/// Time and distance count from the first sample given, so a trimmed ride
/// does not say how much was cut.
pub fn activity<E>(
    header: &Header,
    samples: &[Sample],
    kind: Kind,
    lat_lon: impl Fn([f64; 2]) -> Result<(f64, f64), E>,
) -> Result<Option<Vec<u8>>, E> {
    let (Some(first), Some(last)) = (samples.first(), samples.last()) else {
        return Ok(None);
    };
    let origin = header.started_unix_ms.div_euclid(1000) - FIT_EPOCH;
    let stamp = |s: &Sample| (origin + s.elapsed_s as i64) as u32;
    let (start, end) = (stamp(first), stamp(last));
    let product = if header.simulated {
        "Trundle simulator"
    } else {
        "Trundle"
    };
    let sub_sport = match kind {
        Kind::Virtual => VIRTUAL_ACTIVITY,
        Kind::Indoor => INDOOR_CYCLING,
    };

    let mut w = Writer::default();
    w.message(
        0, // file_id
        &[
            (0, V::Enum(4)), // activity
            (1, V::U16(MAKER)),
            (2, V::U16(1)),
            (3, V::U32z(1)),
            (4, V::U32(start)),
            (8, V::Str(product)),
        ],
    );
    w.message(
        23, // device_info
        &[
            (253, V::U32(start)),
            (0, V::U8(0)), // the recording device
            (2, V::U16(MAKER)),
            (4, V::U16(1)),
            (27, V::Str(product)),
        ],
    );
    let timer = |w: &mut Writer, at: u32, kind: u8| {
        w.message(
            21, // event: the timer
            &[(253, V::U32(at)), (0, V::Enum(0)), (1, V::Enum(kind))],
        );
    };
    timer(&mut w, start, 0); // start

    // Left out altogether on a ride without a monitor.
    let heart = heart_rate(samples);
    let mut before = None;
    for s in samples {
        let at = stamp(s);
        if before.is_some_and(|b| at <= b) {
            continue;
        }
        before = Some(at);
        let mut fields = vec![(253, V::U32(at))];
        if kind == Kind::Virtual {
            let (lat, lon) = lat_lon(s.position)?;
            fields.extend([(0, V::S32(semicircles(lat))), (1, V::S32(semicircles(lon)))]);
        }
        fields.extend([
            (2, V::U16(u16_of((s.elevation_m + 500.0) * 5.0))),
            (5, V::U32(u32_of((s.distance_m - first.distance_m) * 100.0))),
            (6, V::U16(u16_of(s.speed_mps * 1000.0))),
            (7, V::U16(u16_of(s.power_w))),
            (4, V::U8(u8_of(s.cadence_rpm))),
        ]);
        if heart.is_some() {
            fields.push((3, V::U8(s.heart_rate_bpm.unwrap_or(NONE_U8))));
        }
        w.message(20, &fields); // record
    }
    timer(&mut w, end, 4); // stop all

    let seconds = f64::from(end - start);
    let time = u32_of(seconds * 1000.0);
    let metres = last.distance_m - first.distance_m;
    let mean = |f: fn(&Sample) -> f64| samples.iter().map(f).sum::<f64>() / samples.len() as f64;
    let max = |f: fn(&Sample) -> f64| samples.iter().map(f).fold(0.0, f64::max);
    let speed = u16_of(metres / seconds.max(1.0) * 1000.0);
    let top_speed = u16_of(max(|s| s.speed_mps) * 1000.0);
    let (power, top_power) = (u16_of(mean(|s| s.power_w)), u16_of(max(|s| s.power_w)));
    let cadence = u8_of(mean(|s| s.cadence_rpm));
    let ascent = u16_of(climbing_m(samples));

    let (mean_heart, top_heart) =
        heart.map_or((NONE_U8, NONE_U8), |(mean, max)| (u8_of(mean), max));

    w.message(
        19, // lap
        &[
            (254, V::U16(0)),
            (253, V::U32(end)),
            (0, V::Enum(9)), // lap
            (1, V::Enum(1)), // stop
            (2, V::U32(start)),
            (7, V::U32(time)),
            (8, V::U32(time)),
            (9, V::U32(u32_of(metres * 100.0))),
            (13, V::U16(speed)),
            (14, V::U16(top_speed)),
            (15, V::U8(mean_heart)),
            (16, V::U8(top_heart)),
            (17, V::U8(cadence)),
            (19, V::U16(power)),
            (20, V::U16(top_power)),
            (21, V::U16(ascent)),
            (25, V::Enum(CYCLING)),
            (39, V::Enum(sub_sport)),
        ],
    );
    w.message(
        18, // session
        &[
            (254, V::U16(0)),
            (253, V::U32(end)),
            (0, V::Enum(8)), // session
            (1, V::Enum(1)), // stop
            (2, V::U32(start)),
            (5, V::Enum(CYCLING)),
            (6, V::Enum(sub_sport)),
            (7, V::U32(time)),
            (8, V::U32(time)),
            (9, V::U32(u32_of(metres * 100.0))),
            (14, V::U16(speed)),
            (15, V::U16(top_speed)),
            (16, V::U8(mean_heart)),
            (17, V::U8(top_heart)),
            (18, V::U8(cadence)),
            (20, V::U16(power)),
            (21, V::U16(top_power)),
            (22, V::U16(ascent)),
            (25, V::U16(0)),
            (26, V::U16(1)),
        ],
    );
    w.message(
        34, // activity
        &[
            (253, V::U32(end)),
            (0, V::U32(time)),
            (1, V::U16(1)),
            (2, V::Enum(0)),  // manual: one sport
            (3, V::Enum(26)), // activity
            (4, V::Enum(1)),  // stop
        ],
    );
    Ok(Some(w.file()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::log::tests::{header, sample};
    use fitparser::{FitDataRecord, Value, profile::MesgNum};
    use std::convert::Infallible;

    fn place([e, n]: [f64; 2]) -> Result<(f64, f64), Infallible> {
        Ok((54.0 + (n - 300_000.0) / 1e5, -3.0 + (e - 400_000.0) / 1e5))
    }

    fn write(header: &Header, samples: &[Sample]) -> Vec<FitDataRecord> {
        let bytes = activity(header, samples, Kind::Virtual, place)
            .unwrap()
            .unwrap();
        // The decoder checks both checksums.
        fitparser::from_bytes(&bytes).unwrap()
    }

    fn of(all: &[FitDataRecord], kind: MesgNum) -> Vec<&FitDataRecord> {
        all.iter().filter(|r| r.kind() == kind).collect()
    }

    fn text(r: &FitDataRecord, name: &str) -> String {
        field(r, name).to_string()
    }

    fn number(r: &FitDataRecord, name: &str) -> f64 {
        field(r, name).clone().try_into().unwrap()
    }

    fn field<'a>(r: &'a FitDataRecord, name: &str) -> &'a Value {
        let found = r.fields().iter().find(|f| f.name() == name);
        found
            .unwrap_or_else(|| panic!("{:?} has no {name}: {r:?}", r.kind()))
            .value()
    }

    #[test]
    fn an_independent_decoder_reads_the_ride_back() {
        let samples: Vec<_> = (1..=101).map(sample).collect();
        let all = write(&header(), &samples);

        let id = of(&all, MesgNum::FileId)[0];
        assert_eq!(text(id, "type"), "activity");
        assert_eq!(text(id, "product_name"), "Trundle simulator");

        let records = of(&all, MesgNum::Record);
        assert_eq!(records.len(), 101);
        let r = records[10];
        assert_eq!(number(r, "power"), 200.0);
        assert_eq!(number(r, "cadence"), 85.0);
        assert_eq!(number(r, "heart_rate"), 140.0);
        // Second 5 had no reading: a gap, not a zero.
        assert!(records[4].fields().iter().all(|f| f.name() != "heart_rate"));
        let names: Vec<_> = r.fields().iter().map(|f| f.name()).collect();
        let named = |a: &str, b: &str| {
            let n = if names.contains(&a) { a } else { b };
            number(r, n)
        };
        assert!((named("enhanced_speed", "speed") - 5.0).abs() < 1e-6);
        assert!((named("enhanced_altitude", "altitude") - 51.1).abs() < 0.11);
        assert!((number(r, "distance") - 50.0).abs() < 1e-6);
        let degrees = |name| number(r, name) * 180.0 / 2f64.powi(31);
        assert!((degrees("position_lat") - 54.0).abs() < 1e-6);
        assert!((degrees("position_long") - (-3.0 + 55.0 / 1e5)).abs() < 1e-6);

        for kind in [MesgNum::Session, MesgNum::Lap] {
            let s = of(&all, kind)[0];
            assert_eq!(text(s, "sport"), "cycling");
            assert_eq!(text(s, "sub_sport"), "virtual_activity");
            assert_eq!(number(s, "total_timer_time"), 100.0);
            assert_eq!(number(s, "total_distance"), 500.0);
            assert_eq!(number(s, "avg_power"), 200.0);
            assert_eq!(number(s, "avg_heart_rate"), 140.0);
            assert_eq!(number(s, "max_heart_rate"), 140.0);
            assert_eq!(number(s, "total_ascent"), 10.0);
        }
        assert_eq!(of(&all, MesgNum::Activity).len(), 1);
        assert_eq!(of(&all, MesgNum::Event).len(), 2);
    }

    #[test]
    fn trimming_hides_both_ends_and_what_was_cut() {
        let samples: Vec<_> = (1..=101).map(sample).collect();
        let kept = trimmed(&samples, 200.0);
        assert_eq!(kept.first().unwrap().distance_m, 200.0);
        assert_eq!(kept.last().unwrap().distance_m, 305.0);
        let all = write(&header(), kept);
        assert_eq!(number(of(&all, MesgNum::Record)[0], "distance"), 0.0);
        assert_eq!(
            number(of(&all, MesgNum::Session)[0], "total_distance"),
            105.0
        );
        assert!(trimmed(&samples[..60], 200.0).is_empty());
        assert_eq!(trimmed(&samples, 0.0).len(), 101);
        assert!(
            activity(&header(), &[], Kind::Virtual, place)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn real_rides_do_not_claim_to_be_simulated() {
        let real = Header {
            simulated: false,
            ..header()
        };
        let all = write(&real, &[sample(1), sample(2)]);
        let id = of(&all, MesgNum::FileId)[0];
        assert_eq!(text(id, "product_name"), "Trundle");
    }

    #[test]
    fn a_ride_without_a_monitor_has_no_heart_rate() {
        let plain = |i| Sample {
            heart_rate_bpm: None,
            ..sample(i)
        };
        let all = write(&header(), &[plain(1), plain(2)]);
        let names = all.iter().flat_map(|r| r.fields()).map(|f| f.name());
        assert!(!names.into_iter().any(|n| n.contains("heart_rate")));
    }

    #[test]
    fn indoor_has_no_positions_and_says_indoor_cycling() {
        let samples: Vec<_> = (1..=101).map(sample).collect();
        let bytes = activity(&header(), &samples, Kind::Indoor, place)
            .unwrap()
            .unwrap();
        let all = fitparser::from_bytes(&bytes).unwrap();

        for kind in [MesgNum::Session, MesgNum::Lap] {
            let s = of(&all, kind)[0];
            assert_eq!(text(s, "sub_sport"), "indoor_cycling");
        }
        assert!(
            all.iter()
                .flat_map(|r| r.fields())
                .all(|f| !f.name().contains("position"))
        );

        let virtual_all = write(&header(), &samples);
        assert_eq!(
            of(&all, MesgNum::Record).len(),
            of(&virtual_all, MesgNum::Record).len()
        );
        assert_eq!(
            number(of(&all, MesgNum::Session)[0], "total_distance"),
            number(of(&virtual_all, MesgNum::Session)[0], "total_distance")
        );
    }

    #[test]
    fn a_damaged_file_is_noticed() {
        let mut bytes = activity(&header(), &[sample(1), sample(2)], Kind::Virtual, place)
            .unwrap()
            .unwrap();
        let mid = bytes.len() / 2;
        bytes[mid] ^= 1;
        assert!(fitparser::from_bytes(&bytes).is_err());
    }
}
