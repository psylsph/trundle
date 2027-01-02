//! Reading the files other devices and services write: FIT, and GPX and TCX with times.

use chrono::{DateTime, NaiveDateTime};
use fitparser::de::{DecodeOption, from_bytes_with_options};
use fitparser::profile::MesgNum;
use fitparser::{FitDataRecord, Value};
use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use crate::activity::{Activity, Kind, Reading, Totals, What};

/// The kinds of file there are readers for, by the ends of their names.
pub const ENDINGS: [&str; 3] = ["fit", "gpx", "tcx"];
/// The number of "activity" among the kinds of FIT file.
const ACTIVITY: u8 = 4;
/// Half a turn in FIT's own unit of angle.
const SEMICIRCLES: f64 = 2_147_483_648.0;
/// Dates before 2000 are from a device that had not been told the time.
const TOO_EARLY_S: i64 = 946_684_800;

/// Read a file by the ending of its name.
pub fn read(ending: &str, bytes: &[u8]) -> Result<Activity, String> {
    match ending {
        "fit" => fit(bytes),
        "gpx" | "tcx" => xml(bytes),
        _ => Err("not a kind of file Trundle can read".into()),
    }
}

/// Whether a FIT file is of an activity. Devices write many that are not, of sleep and
/// steps and settings. Told from its first message, as reading it all takes far longer.
/// `None` if that is not to be made out.
pub fn is_activity(bytes: &[u8]) -> Option<bool> {
    first_message_kind(bytes).map(|kind| kind == ACTIVITY)
}

fn first_message_kind(bytes: &[u8]) -> Option<u8> {
    // A definition: its header, a spare byte, the byte order, whose it is (two bytes),
    // how many fields, and three bytes for each: its number, its size and its type.
    let message = bytes.get(usize::from(*bytes.first()?)..)?;
    let (number, count) = (message.get(3..5)?, usize::from(*message.get(5)?));
    if message[0] & 0xC0 != 0x40 || number != [0, 0] {
        return None;
    }
    let fields = message.get(6..6 + 3 * count)?;
    // Then the message itself, after a header of its own.
    let mut at = 6 + 3 * count + 1;
    for field in fields.as_chunks::<3>().0 {
        if field[0] == 0 {
            return message.get(at).copied();
        }
        at += usize::from(field[1]);
    }
    None
}

fn number(record: &FitDataRecord, names: &[&str]) -> Option<f64> {
    names.iter().find_map(|name| {
        let field = record.fields().iter().find(|f| f.name() == *name)?;
        let n: f64 = field.value().clone().try_into().ok()?;
        n.is_finite().then_some(n)
    })
}

fn word(record: &FitDataRecord, name: &str) -> String {
    let field = record.fields().iter().find(|f| f.name() == name);
    match field.map(|f| f.value()) {
        Some(Value::String(s)) => s.clone(),
        _ => String::new(),
    }
}

fn sport(session: &FitDataRecord) -> What {
    let sub = word(session, "sub_sport");
    match word(session, "sport").as_str() {
        "e_biking" => What::Ride(Kind::EBike),
        "cycling" => What::Ride(match sub.as_str() {
            "indoor_cycling" | "spin" => Kind::Indoor,
            "virtual_activity" => Kind::Virtual,
            "e_bike_fitness" | "e_bike_mountain" => Kind::EBike,
            _ => Kind::Outdoor,
        }),
        "" | "generic" => What::Unsaid,
        _ => What::Other,
    }
}

fn place(lon: f64, lat: f64) -> Option<[f64; 2]> {
    let real = lat.abs() <= 90.0 && lon.abs() <= 180.0 && (lat, lon) != (0.0, 0.0);
    real.then_some([lon, lat])
}

fn fit(bytes: &[u8]) -> Result<Activity, String> {
    let options = [
        DecodeOption::DropUnknownFields,
        DecodeOption::DropUnknownMessages,
    ];
    let all = from_bytes_with_options(bytes, &options.into()).map_err(|e| e.to_string())?;
    let time = |r: &FitDataRecord, name| {
        number(r, &[name])
            .map(|t| t as i64)
            .filter(|t| *t > TOO_EARLY_S)
    };
    let sessions: Vec<_> = all
        .iter()
        .filter(|r| r.kind() == MesgNum::Session)
        .collect();
    // A triathlon has one for each sport.
    let session = sessions
        .iter()
        .find(|s| matches!(sport(s), What::Ride(_)))
        .or(sessions.first());
    let started = session.and_then(|s| time(s, "start_time"));
    let elapsed_s = session.and_then(|s| number(s, &["total_elapsed_time"]));
    let within = |t: i64| match (sessions.len(), started, elapsed_s) {
        (2.., Some(from), Some(s)) => (from..=from + s as i64).contains(&t),
        _ => true,
    };
    let readings = all
        .iter()
        .filter(|r| r.kind() == MesgNum::Record)
        .filter_map(|r| {
            let angle = |name| number(r, &[name]).map(|a| a / SEMICIRCLES * 180.0);
            Some(Reading {
                unix_s: time(r, "timestamp").filter(|t| within(*t))?,
                at: angle("position_long")
                    .zip(angle("position_lat"))
                    .and_then(|(lon, lat)| place(lon, lat)),
                height_m: number(r, &["enhanced_altitude", "altitude"]),
                distance_m: number(r, &["distance"]),
                speed_mps: number(r, &["enhanced_speed", "speed"]),
                power_w: number(r, &["power"]),
                cadence_rpm: number(r, &["cadence"]),
                heart_rate_bpm: number(r, &["heart_rate"]),
            })
        })
        .collect();
    let totals = Totals {
        started_unix_ms: started.map(|t| t * 1000),
        duration_s: session.and_then(|s| number(s, &["total_timer_time"])),
        distance_m: session.and_then(|s| number(s, &["total_distance"])),
        climbing_m: session.and_then(|s| number(s, &["total_ascent"])),
    };
    let what = session.map_or(What::Unsaid, |s| sport(s));
    Activity::new(what, readings, totals).ok_or_else(|| NO_TIMES.into())
}

const NO_TIMES: &str = "it does not say when it was ridden";

fn unix_s(text: &str) -> Option<i64> {
    let text = text.trim();
    let zoned = DateTime::parse_from_rfc3339(text).map(|t| t.timestamp());
    zoned
        .or_else(|_| {
            NaiveDateTime::parse_from_str(text, "%Y-%m-%dT%H:%M:%S%.f")
                .map(|t| t.and_utc().timestamp())
        })
        .ok()
        .filter(|t| *t > TOO_EARLY_S)
}

fn attribute(tag: &BytesStart<'_>, name: &str) -> Option<String> {
    let found = tag.try_get_attribute(name).ok()??;
    Some(String::from_utf8_lossy(&found.value).into_owned())
}

/// GPX and TCX name their parts differently enough to be read as one.
fn xml(bytes: &[u8]) -> Result<Activity, String> {
    let mut reader = Reader::from_reader(bytes);
    let mut readings: Vec<Reading> = Vec::new();
    // The point being read, with its time once that is known.
    let mut point: Option<(Reading, Option<i64>)> = None;
    let (mut lat, mut lon) = (None, None);
    let mut what = What::Unsaid;
    // The element being read; a link has a type of its own, of no interest.
    let (mut inside, mut in_link) = (Vec::new(), false);
    loop {
        match reader.read_event().map_err(|e| e.to_string())? {
            Event::Start(tag) => {
                inside = tag.local_name().as_ref().to_vec();
                match inside.as_slice() {
                    b"trkpt" | b"Trackpoint" => {
                        point = Some(Default::default());
                        let degrees = |name| attribute(&tag, name)?.trim().parse::<f64>().ok();
                        (lat, lon) = (degrees("lat"), degrees("lon"));
                    }
                    b"link" => in_link = true,
                    b"Activity" => {
                        what = attribute(&tag, "Sport").map_or(what, |s| What::called(&s));
                    }
                    _ => {}
                }
            }
            Event::Text(text) => {
                let text = String::from_utf8_lossy(&text);
                let text = text.trim();
                if inside == b"type" && !in_link && point.is_none() {
                    what = What::called(text);
                }
                let Some((now, time)) = &mut point else {
                    continue;
                };
                let n = text.parse::<f64>().ok().filter(|n| n.is_finite());
                match inside.as_slice() {
                    b"time" | b"Time" => *time = unix_s(text),
                    b"LatitudeDegrees" => lat = n,
                    b"LongitudeDegrees" => lon = n,
                    b"ele" | b"AltitudeMeters" => now.height_m = n,
                    b"DistanceMeters" => now.distance_m = n,
                    b"Speed" | b"speed" => now.speed_mps = n,
                    b"power" | b"Watts" | b"PowerInWatts" => now.power_w = n,
                    b"cad" | b"Cadence" => now.cadence_rpm = n,
                    // A point has no other "Value".
                    b"hr" | b"Value" => now.heart_rate_bpm = n,
                    _ => {}
                }
            }
            Event::End(tag) => {
                inside.clear();
                match tag.local_name().as_ref() {
                    b"trkpt" | b"Trackpoint" => {
                        if let Some((now, Some(unix_s))) = point.take() {
                            readings.push(Reading {
                                unix_s,
                                at: lon.zip(lat).and_then(|(lon, lat)| place(lon, lat)),
                                ..now
                            });
                        }
                    }
                    b"link" => in_link = false,
                    _ => {}
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if readings.iter().all(|r| r.distance_m.is_none()) {
        measure(&mut readings);
    }
    Activity::new(what, readings, Totals::default()).ok_or_else(|| NO_TIMES.into())
}

/// Work out how far along each place is.
fn measure(readings: &mut [Reading]) {
    let (mut gone, mut last) = (0.0, None);
    for r in readings {
        if let Some(at) = r.at {
            gone += last.map_or(0.0, |from| metres(from, at));
            last = Some(at);
            r.distance_m = Some(gone);
        }
    }
}

/// Between two places `[lon, lat]`.
pub fn metres(a: [f64; 2], b: [f64; 2]) -> f64 {
    let half = |d: f64| (d.to_radians() / 2.0).sin().powi(2);
    let across = a[1].to_radians().cos() * b[1].to_radians().cos();
    let h = half(b[1] - a[1]) + across * half(b[0] - a[0]);
    2.0 * 6_371_000.0 * h.sqrt().min(1.0).asin()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::fit::activity;
    use crate::log::tests::{header, sample};
    use std::convert::Infallible;

    /// A FIT file of `seconds` of riding, from our own writer.
    pub(crate) fn fit_file(started_unix_ms: i64, seconds: u32) -> Vec<u8> {
        let header = crate::log::Header {
            started_unix_ms,
            ..header()
        };
        let samples: Vec<_> = (1..=seconds).map(sample).collect();
        let place = |[e, n]: [f64; 2]| {
            Ok::<_, Infallible>((54.0 + (n - 300_000.0) / 1e5, -3.0 + (e - 400_000.0) / 1e5))
        };
        activity(&header, &samples, "Mill Lane Loop", place)
            .unwrap()
            .unwrap()
    }

    #[test]
    fn a_fit_file_is_read() {
        let bytes = fit_file(1_700_000_000_000, 101);
        assert_eq!(is_activity(&bytes), Some(true));
        let ride = read("fit", &bytes).unwrap();
        assert!(matches!(ride.what, What::Ride(_)), "{:?}", ride.what);
        assert!((ride.started_unix_ms - 1_700_000_000_000).abs() <= 1000);
        let f = ride.figures;
        assert!((f.duration_s - 100.0).abs() <= 1.0, "{f:?}");
        assert!((f.distance_m.unwrap() - 505.0).abs() < 6.0, "{f:?}");
        assert!((f.average_power_w.unwrap() - 200.0).abs() < 1.0);
        assert!((f.average_heart_rate_bpm.unwrap() - 140.0).abs() < 1.0);
        let [lon, lat] = ride.seconds[0].at.unwrap();
        assert!(
            (lon + 3.0).abs() < 1.5 && (lat - 54.0).abs() < 1.5,
            "{lon} {lat}"
        );
        assert!(ride.seconds[0].height_m.is_some() && ride.seconds[0].speed_mps.is_some());
    }

    #[test]
    fn files_that_are_not_of_activities_are_told_at_a_glance() {
        let mut bytes = fit_file(1_700_000_000_000, 5);
        let header = usize::from(bytes[0]);
        let count = usize::from(bytes[header + 5]);
        let fields: Vec<_> = bytes[header + 6..][..3 * count].to_vec();
        let before = fields.chunks(3).take_while(|f| f[0] != 0);
        let at = header + 6 + 3 * count + 1 + before.map(|f| usize::from(f[1])).sum::<usize>();
        assert_eq!(bytes[at], ACTIVITY);
        bytes[at] = 32;
        assert_eq!(is_activity(&bytes), Some(false));
        for cut in 0..40 {
            assert_ne!(is_activity(&bytes[..cut]), Some(true));
        }
        assert!(read("fit", b"not one at all").is_err());
    }

    #[test]
    fn a_gpx_file_with_times_is_read() {
        let xml = r#"<?xml version="1.0"?><gpx xmlns:x="a"><metadata><link href="b">
            <type>text/html</type></link></metadata><trk><name>Loop</name><type>cycling</type><trkseg>
            <trkpt lat="52.0" lon="-1.0"><ele>50</ele><time>2020-05-01T10:00:00Z</time><extensions>
              <power>150</power><x:TrackPointExtension><x:hr>120</x:hr><x:cad>80</x:cad>
              </x:TrackPointExtension></extensions></trkpt>
            <trkpt lat="52.001" lon="-1.0"><ele>60</ele><time>2020-05-01T10:00:05.000Z</time></trkpt>
            </trkseg></trk></gpx>"#;
        let ride = read("gpx", xml.as_bytes()).unwrap();
        assert_eq!(ride.what, What::Ride(Kind::Outdoor));
        assert_eq!(ride.started_unix_ms, 1_588_327_200_000);
        assert_eq!(ride.seconds.len(), 6);
        assert_eq!(ride.seconds[0].power_w, Some(150.0));
        assert_eq!(ride.seconds[0].heart_rate_bpm, Some(120.0));
        assert_eq!(ride.seconds[0].cadence_rpm, Some(80.0));
        assert!((ride.figures.distance_m.unwrap() - 111.2).abs() < 0.1);
        assert_eq!(ride.figures.climbing_m, Some(10.0));
        let route = r#"<gpx><trk><trkseg><trkpt lat="52" lon="-1"/></trkseg></trk></gpx>"#;
        assert_eq!(read("gpx", route.as_bytes()), Err(NO_TIMES.into()));
    }

    #[test]
    fn a_tcx_file_is_read() {
        let point = |s: u32| {
            format!(
                "<Trackpoint><Time>2020-05-01T10:00:0{s}Z</Time><Position><LatitudeDegrees>52\
                 </LatitudeDegrees><LongitudeDegrees>-1</LongitudeDegrees></Position>\
                 <AltitudeMeters>50</AltitudeMeters><DistanceMeters>{}</DistanceMeters>\
                 <HeartRateBpm><Value>130</Value></HeartRateBpm><Cadence>90</Cadence><Extensions>\
                 <ns3:TPX><ns3:Speed>8.5</ns3:Speed><ns3:Watts>210</ns3:Watts></ns3:TPX>\
                 </Extensions></Trackpoint>",
                s * 8
            )
        };
        let xml = format!(
            "<TrainingCenterDatabase xmlns:ns3=\"a\"><Activities><Activity Sport=\"Biking\"><Lap>\
             <DistanceMeters>9999</DistanceMeters><AverageHeartRateBpm><Value>99</Value>\
             </AverageHeartRateBpm><Track>{}{}</Track></Lap></Activity></Activities>\
             </TrainingCenterDatabase>",
            point(1),
            point(2)
        );
        let ride = read("tcx", xml.as_bytes()).unwrap();
        assert_eq!(ride.what, What::Ride(Kind::Outdoor));
        let last = ride.seconds[1];
        assert_eq!(last.at, Some([-1.0, 52.0]));
        assert_eq!((last.distance_m, last.speed_mps), (Some(16.0), Some(8.5)));
        assert_eq!((last.power_w, last.cadence_rpm), (Some(210.0), Some(90.0)));
        assert_eq!(ride.figures.average_heart_rate_bpm, Some(130.0));
    }
}
