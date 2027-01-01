//! The ride log file.
//!
//! Eight magic bytes, then records: kind (1 byte), payload length (u16 LE),
//! payload, CRC-32 of everything before it (u32 LE). The first record is the
//! header (JSON), then one sample per second of ride time, then a finish
//! record. A crash can only damage the tail, so reading stops at the first
//! record that is cut short or fails its checksum and keeps what came before.

use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::RecordError;

/// Format version in the last three characters.
const MAGIC: &[u8; 8] = b"LRIDE001";
const HEADER: u8 = 1;
const SAMPLE: u8 = 2;
const FINISH: u8 = 3;
const NOTE: u8 = 4;
/// How much of the GPX route has been ridden (f64 LE metres).
const ROUTE: u8 = 5;
/// Longest note kept, in bytes.
const NOTE_MAX: usize = 300;
/// Samples written before heart rate was recorded are one byte shorter.
const SAMPLE_LEN_NO_HEART: usize = 10 * 8 + 4 + 1;
const SAMPLE_LEN: usize = SAMPLE_LEN_NO_HEART + 1;

/// What is known when the ride starts.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Header {
    /// Wall-clock start; everything after this is ride time.
    pub started_unix_ms: i64,
    pub simulated: bool,
    /// The demo village rather than the rider's own area.
    pub demo: bool,
    pub trainer: String,
    pub mass_kg: f64,
    pub feel_pct: f64,
    /// The saved GPX route being followed, by name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub route: Option<String>,
    /// Whether it began with the way from home to that route's start.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub from_home: bool,
    /// The earlier ride being raced, by file name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ghost: Option<String>,
    /// The rider's highest heart rate, which sets their zones.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_heart_bpm: Option<u8>,
    /// The power the rider could hold for an hour, which training load is measured against.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ftp_w: Option<u16>,
}

/// One second of riding.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    /// Ride time, pauses excluded.
    pub elapsed_s: f64,
    /// BNG metres.
    pub position: [f64; 2],
    pub at_m: f64,
    pub elevation_m: f64,
    pub distance_m: f64,
    pub speed_mps: f64,
    pub power_w: f64,
    pub cadence_rpm: f64,
    pub grade_sent_pct: f64,
    pub segment: u32,
    /// Travelling in the segment's point order.
    pub forward: bool,
    /// The trainer was talking to us.
    pub connected: bool,
    /// Beats per minute, when a monitor was giving a reading.
    pub heart_rate_bpm: Option<u8>,
}

impl Sample {
    fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(SAMPLE_LEN);
        for v in [
            self.elapsed_s,
            self.position[0],
            self.position[1],
            self.at_m,
            self.elevation_m,
            self.distance_m,
            self.speed_mps,
            self.power_w,
            self.cadence_rpm,
            self.grade_sent_pct,
        ] {
            out.extend(v.to_le_bytes());
        }
        out.extend(self.segment.to_le_bytes());
        out.push(u8::from(self.forward) | u8::from(self.connected) << 1);
        out.push(self.heart_rate_bpm.unwrap_or(0));
        out
    }

    fn decode(b: &[u8]) -> Option<Self> {
        if b.len() != SAMPLE_LEN && b.len() != SAMPLE_LEN_NO_HEART {
            return None;
        }
        let f = |i: usize| f64::from_le_bytes(b[i * 8..i * 8 + 8].try_into().unwrap());
        Some(Self {
            elapsed_s: f(0),
            position: [f(1), f(2)],
            at_m: f(3),
            elevation_m: f(4),
            distance_m: f(5),
            speed_mps: f(6),
            power_w: f(7),
            cadence_rpm: f(8),
            grade_sent_pct: f(9),
            segment: u32::from_le_bytes(b[80..84].try_into().unwrap()),
            forward: b[84] & 1 != 0,
            connected: b[84] & 2 != 0,
            heart_rate_bpm: b.get(85).copied().filter(|&bpm| bpm != 0),
        })
    }
}

/// Something that happened during the ride, in words.
#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    /// Ride time.
    pub elapsed_s: f64,
    pub text: String,
}

impl Note {
    fn encode(&self) -> Vec<u8> {
        let mut out = self.elapsed_s.to_le_bytes().to_vec();
        let end = self.text.floor_char_boundary(NOTE_MAX);
        out.extend(&self.text.as_bytes()[..end]);
        out
    }

    fn decode(b: &[u8]) -> Option<Self> {
        let (at, text) = b.split_first_chunk()?;
        Some(Self {
            elapsed_s: f64::from_le_bytes(*at),
            text: String::from_utf8_lossy(text).into_owned(),
        })
    }
}

fn frame(kind: u8, payload: &[u8]) -> Vec<u8> {
    let len = u16::try_from(payload.len()).expect("ride log records are small");
    let mut out = vec![kind];
    out.extend(len.to_le_bytes());
    out.extend(payload);
    out.extend(crc32fast::hash(&out).to_le_bytes());
    out
}

/// The record at the start of `b`: kind, payload, whole length.
fn unframe(b: &[u8]) -> Option<(u8, &[u8], usize)> {
    let len = usize::from(u16::from_le_bytes([*b.get(1)?, *b.get(2)?]));
    let crc = b.get(3 + len..7 + len)?;
    let good = crc32fast::hash(&b[..3 + len]).to_le_bytes() == crc;
    good.then(|| (b[0], &b[3..3 + len], 7 + len))
}

/// A ride read back from disk.
#[derive(Clone, Debug, PartialEq)]
pub struct Ride {
    pub header: Header,
    pub samples: Vec<Sample>,
    pub notes: Vec<Note>,
    /// Metres of the route ridden when last written down.
    pub route_m: Option<f64>,
    pub finished: bool,
    /// Bytes up to the end of the last good record.
    good_len: u64,
}

impl Ride {
    /// Read a ride from a log's contents.
    pub fn parse(bytes: &[u8]) -> Result<Self, RecordError> {
        let mut rest = bytes.strip_prefix(MAGIC).ok_or(RecordError::NotARideLog)?;
        let Some((HEADER, json, used)) = unframe(rest) else {
            return Err(RecordError::NotARideLog);
        };
        let header = serde_json::from_slice(json)?;
        rest = &rest[used..];
        let (mut samples, mut notes, mut finished) = (Vec::new(), Vec::new(), false);
        let mut route_m = None;
        while !finished && let Some((kind, payload, used)) = unframe(rest) {
            match kind {
                SAMPLE => match Sample::decode(payload) {
                    Some(s) => samples.push(s),
                    None => break,
                },
                FINISH => finished = true,
                NOTE => notes.extend(Note::decode(payload)),
                ROUTE => route_m = payload.try_into().ok().map(f64::from_le_bytes).or(route_m),
                // Sound, but from a later version: not worth losing the ride.
                _ => {}
            }
            rest = &rest[used..];
        }
        Ok(Self {
            header,
            samples,
            notes,
            route_m,
            finished,
            good_len: (bytes.len() - rest.len()) as u64,
        })
    }

    /// Read a ride nobody is recording. A log in use is an IO error.
    pub fn read(path: &Path) -> Result<Self, RecordError> {
        let mut file = File::open(path)?;
        file.try_lock_shared().map_err(std::io::Error::from)?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        Self::parse(&bytes)
    }
}

/// A ride log open for writing. Locked, so a second copy of the app does not
/// mistake a ride in progress for one that crashed.
#[derive(Debug)]
pub struct RideLog {
    file: File,
    path: PathBuf,
    len: u64,
}

impl RideLog {
    /// Start a new ride in `dir`.
    pub fn create(dir: &Path, header: &Header) -> Result<Self, RecordError> {
        std::fs::create_dir_all(dir)?;
        let path = dir.join(format!("{}.ride", header.started_unix_ms));
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&path)?;
        file.try_lock().map_err(std::io::Error::from)?;
        let mut log = Self { file, path, len: 0 };
        let mut start = MAGIC.to_vec();
        start.extend(frame(HEADER, &serde_json::to_vec(header)?));
        log.write(&start)?;
        log.sync()?;
        Ok(log)
    }

    /// Carry on with an unfinished ride, dropping any damaged tail.
    pub fn resume(path: &Path) -> Result<(Self, Ride), RecordError> {
        let mut file = OpenOptions::new().read(true).write(true).open(path)?;
        file.try_lock().map_err(std::io::Error::from)?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        let ride = Ride::parse(&bytes)?;
        if ride.finished {
            return Err(RecordError::Finished);
        }
        file.set_len(ride.good_len)?;
        file.seek(SeekFrom::Start(ride.good_len))?;
        let log = Self {
            file,
            path: path.to_owned(),
            len: ride.good_len,
        };
        Ok((log, ride))
    }

    /// Write whole records, or leave the file as it was.
    fn write(&mut self, bytes: &[u8]) -> Result<(), RecordError> {
        if let Err(e) = self.file.write_all(bytes) {
            // Best effort: a half-written record would hide the ones after it.
            let _ = self.file.set_len(self.len);
            let _ = self.file.seek(SeekFrom::Start(self.len));
            return Err(e.into());
        }
        self.len += bytes.len() as u64;
        Ok(())
    }

    pub fn append(&mut self, sample: &Sample) -> Result<(), RecordError> {
        self.write(&frame(SAMPLE, &sample.encode()))
    }

    pub fn note(&mut self, note: &Note) -> Result<(), RecordError> {
        self.write(&frame(NOTE, &note.encode()))
    }

    pub fn route_m(&mut self, gone_m: f64) -> Result<(), RecordError> {
        self.write(&frame(ROUTE, &gone_m.to_le_bytes()))
    }

    /// Make everything so far survive a crash or power cut.
    pub fn sync(&self) -> Result<(), RecordError> {
        Ok(self.file.sync_data()?)
    }

    /// Mark the ride complete and let go of the file.
    pub fn finish(mut self) -> Result<PathBuf, RecordError> {
        self.write(&frame(FINISH, &[]))?;
        self.sync()?;
        Ok(self.path)
    }
}

/// Whether the file ends in a finish record, without reading the whole ride.
pub(crate) fn ends_finished(path: &Path) -> std::io::Result<bool> {
    let want = frame(FINISH, &[]);
    let mut file = File::open(path)?;
    if file.metadata()?.len() < want.len() as u64 {
        return Ok(false);
    }
    file.seek(SeekFrom::End(-(want.len() as i64)))?;
    let mut tail = Vec::new();
    file.read_to_end(&mut tail)?;
    Ok(tail == want)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn header() -> Header {
        Header {
            started_unix_ms: 1_700_000_000_000,
            simulated: true,
            demo: true,
            trainer: "stand-in".into(),
            mass_kg: 85.0,
            feel_pct: 50.0,
            route: None,
            from_home: false,
            ghost: None,
            max_heart_bpm: None,
            ftp_w: None,
        }
    }

    /// Second `i` of a steady 5 m/s, 200 W climb of 0.1 m/s.
    pub fn sample(i: u32) -> Sample {
        let t = f64::from(i);
        Sample {
            elapsed_s: t,
            position: [400_000.0 + 5.0 * t, 300_000.0],
            at_m: 5.0 * t,
            elevation_m: 50.0 + 0.1 * t,
            distance_m: 5.0 * t,
            speed_mps: 5.0,
            power_w: 200.0,
            cadence_rpm: 85.0,
            grade_sent_pct: 1.0,
            segment: 3,
            forward: true,
            connected: !i.is_multiple_of(7),
            heart_rate_bpm: (!i.is_multiple_of(5)).then_some(140),
        }
    }

    fn unfinished(dir: &Path, n: u32) -> PathBuf {
        let mut log = RideLog::create(dir, &header()).unwrap();
        for i in 1..=n {
            log.append(&sample(i)).unwrap();
        }
        log.path.clone()
    }

    #[test]
    fn a_finished_ride_reads_back_exactly() {
        let dir = tempfile::tempdir().unwrap();
        let mut log = RideLog::create(dir.path(), &header()).unwrap();
        for i in 1..=20 {
            log.append(&sample(i)).unwrap();
        }
        let path = log.finish().unwrap();
        let ride = Ride::read(&path).unwrap();
        assert_eq!(ride.header, header());
        assert_eq!(ride.samples, (1..=20).map(sample).collect::<Vec<_>>());
        assert!(ride.finished);
        assert!(ends_finished(&path).unwrap());
    }

    #[test]
    fn cut_anywhere_keeps_every_whole_record_before_the_cut() {
        let dir = tempfile::tempdir().unwrap();
        let bytes = std::fs::read(unfinished(dir.path(), 5)).unwrap();
        let record = SAMPLE_LEN + 7;
        let samples_start = bytes.len() - 5 * record;
        for cut in samples_start..=bytes.len() {
            let ride = Ride::parse(&bytes[..cut]).unwrap();
            assert_eq!(ride.samples.len(), (cut - samples_start) / record);
            assert!(!ride.finished);
        }
        for cut in 0..samples_start {
            assert!(Ride::parse(&bytes[..cut]).is_err());
        }
    }

    #[test]
    fn notes_and_unknown_records_do_not_disturb_the_samples() {
        let dir = tempfile::tempdir().unwrap();
        let mut log = RideLog::create(dir.path(), &header()).unwrap();
        let note = |text: String| Note {
            elapsed_s: 1.5,
            text,
        };
        log.append(&sample(1)).unwrap();
        log.note(&note("♥ lost".into())).unwrap();
        log.write(&frame(200, b"from the future")).unwrap();
        log.note(&note("é".repeat(400))).unwrap();
        log.append(&sample(2)).unwrap();
        let ride = Ride::read(&log.finish().unwrap()).unwrap();
        assert_eq!(ride.samples, [sample(1), sample(2)]);
        assert_eq!(ride.notes, [note("♥ lost".into()), note("é".repeat(150))]);
        assert!(ride.finished);
    }

    #[test]
    fn rides_from_before_heart_rate_still_read() {
        let dir = tempfile::tempdir().unwrap();
        let mut bytes = std::fs::read(unfinished(dir.path(), 0)).unwrap();
        bytes.extend(frame(SAMPLE, &sample(1).encode()[..SAMPLE_LEN_NO_HEART]));
        bytes.extend(frame(SAMPLE, &sample(2).encode()));
        let old = Sample {
            heart_rate_bpm: None,
            ..sample(1)
        };
        assert_eq!(Ride::parse(&bytes).unwrap().samples, [old, sample(2)]);
    }

    #[test]
    fn the_route_and_how_far_along_it_survive_a_crash() {
        let dir = tempfile::tempdir().unwrap();
        let header = Header {
            route: Some("Sunday Loop".into()),
            from_home: true,
            ..header()
        };
        let mut log = RideLog::create(dir.path(), &header).unwrap();
        for i in 1..=3 {
            log.append(&sample(i)).unwrap();
            log.route_m(100.0 * f64::from(i)).unwrap();
        }
        let path = log.path.clone();
        drop(log);
        let ride = Ride::read(&path).unwrap();
        assert_eq!(ride.header, header);
        assert_eq!(ride.route_m, Some(300.0));
        assert_eq!(ride.samples.len(), 3);
        // Rides without one say nothing about it, as before routes existed.
        assert!(
            !serde_json::to_string(&tests::header())
                .unwrap()
                .contains("route")
        );
    }

    #[test]
    fn a_flipped_bit_is_caught() {
        let dir = tempfile::tempdir().unwrap();
        let mut bytes = std::fs::read(unfinished(dir.path(), 5)).unwrap();
        let at = bytes.len() - 2 * (SAMPLE_LEN + 7) + 10;
        bytes[at] ^= 1;
        assert_eq!(Ride::parse(&bytes).unwrap().samples.len(), 3);
    }

    #[test]
    fn resuming_drops_the_damaged_tail_and_carries_on() {
        let dir = tempfile::tempdir().unwrap();
        let path = unfinished(dir.path(), 5);
        let len = std::fs::metadata(&path).unwrap().len();
        let file = OpenOptions::new().write(true).open(&path).unwrap();
        file.set_len(len - 3).unwrap();
        drop(file);

        let (mut log, ride) = RideLog::resume(&path).unwrap();
        assert_eq!(ride.samples.last(), Some(&sample(4)));
        log.append(&sample(5)).unwrap();
        log.append(&sample(6)).unwrap();
        log.finish().unwrap();
        let ride = Ride::read(&path).unwrap();
        assert_eq!(ride.samples, (1..=6).map(sample).collect::<Vec<_>>());
        assert!(matches!(
            RideLog::resume(&path).unwrap_err(),
            RecordError::Finished
        ));
    }

    #[test]
    fn a_ride_in_progress_is_locked() {
        let dir = tempfile::tempdir().unwrap();
        let log = RideLog::create(dir.path(), &header()).unwrap();
        assert!(Ride::read(&log.path).is_err());
        assert!(RideLog::resume(&log.path).is_err());
    }
}
