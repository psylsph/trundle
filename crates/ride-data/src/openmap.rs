//! Ordnance Survey's OpenMap Local buildings, for the houses OpenStreetMap
//! does not have. Free under the Open Government Licence; Great Britain only.
//!
//! They come as one zip for each 100 km square. Only the building outlines in
//! it are fetched, about a third of the whole, and they are kept as they came:
//! when the map grows, its new tiles are cut from the same file.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::{BufReader, Read};
use std::path::Path;
use std::time::Duration;

use flate2::CrcReader;
use flate2::read::DeflateDecoder;
use reqwest::StatusCode;
use reqwest::header::{CONTENT_RANGE, RANGE};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::cache::AreaCache;
use crate::coords::bng_to_wgs84;
use crate::overpass::HOUSE_HEIGHT_M;
use crate::source::DataError;
use crate::tiles::TileId;

const SERVICE: &str = "os-openmap";
const USER_AGENT: &str = concat!("Trundle/", env!("CARGO_PKG_VERSION"));
/// Room for the zip's list of files.
const TAIL: u64 = 64 * 1024;
/// 5 km tiles along the side of a 100 km square.
const SQUARE_TILES: i32 = 20;

type Ring = Vec<[f64; 2]>;

fn bad(message: impl ToString) -> DataError {
    DataError::Parse {
        service: SERVICE.into(),
        message: message.to_string(),
    }
}

/// The National Grid letters of the 100 km square a tile is in, such as `SU`.
fn square_of(tile: TileId) -> Option<String> {
    let (e, n) = (
        tile.tx.div_euclid(SQUARE_TILES),
        tile.ty.div_euclid(SQUARE_TILES),
    );
    if !(0..7).contains(&e) || !(0..13).contains(&n) {
        return None;
    }
    // Letters run west to east then southwards, in fives, without an I.
    let letter = |x: i32, y: i32| b"ABCDEFGHJKLMNOPQRSTUVWXYZ"[((4 - y) * 5 + x) as usize] as char;
    // The grid's origin is the corner of square S, two across and one up.
    let (big_e, big_n) = (e / 5 + 2, n / 5 + 1);
    Some(
        [letter(big_e, big_n), letter(e % 5, n % 5)]
            .iter()
            .collect(),
    )
}

/// Delete the files of 100 km squares that none of `tiles` is in.
pub fn drop_unused(cache: &AreaCache, tiles: &BTreeSet<TileId>) -> Result<(), DataError> {
    let used: BTreeSet<String> = tiles
        .iter()
        .filter_map(|&t| square_of(t))
        .map(|square| format!("os_buildings_{square}.bin"))
        .collect();
    let gone = |e: std::io::Error| DataError::Cache {
        message: e.to_string(),
    };
    for entry in std::fs::read_dir(cache.root()).map_err(gone)?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with("os_buildings_") && !used.contains(&name) {
            std::fs::remove_file(entry.path()).map_err(gone)?;
        }
    }
    Ok(())
}

/// Fetch the buildings of the tiles without them (of all, with `refresh`).
pub async fn download(
    cache: &AreaCache,
    tiles: &BTreeSet<TileId>,
    refresh: bool,
) -> Result<(), DataError> {
    let mut squares: BTreeMap<String, BTreeSet<TileId>> = BTreeMap::new();
    for &tile in tiles {
        if !refresh && cache.cached_os_buildings(tile)?.is_some() {
            continue;
        }
        match square_of(tile) {
            Some(square) => _ = squares.entry(square).or_default().insert(tile),
            None => cache.put_os_buildings(tile, &[])?,
        }
    }
    for (square, wanted) in squares {
        let file = cache.root().join(format!("os_buildings_{square}.bin"));
        if refresh || !file.exists() {
            let Some(bytes) = fetch(&square).await? else {
                // All sea, or not in Great Britain.
                for tile in wanted {
                    cache.put_os_buildings(tile, &[])?;
                }
                continue;
            };
            let part = file.with_extension("part");
            let saved = std::fs::write(&part, bytes).and_then(|()| std::fs::rename(&part, &file));
            saved.map_err(cache_err)?;
        }
        let from = file.clone();
        let found = tokio::task::spawn_blocking(move || cut(&from, &wanted))
            .await
            .map_err(bad)?;
        if found.is_err() {
            // Damaged: fetch it afresh next time.
            let _ = std::fs::remove_file(&file);
        }
        for (tile, rings) in found? {
            cache.put_os_buildings(tile, &rings)?;
        }
    }
    Ok(())
}

fn cache_err(e: std::io::Error) -> DataError {
    DataError::Cache {
        message: e.to_string(),
    }
}

/// The outlines of a 100 km square: a CRC-32, then the deflated shapefile.
/// `None` if there is no such square.
async fn fetch(square: &str) -> Result<Option<Vec<u8>>, DataError> {
    let client = reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| DataError::req(SERVICE, e))?;
    let url = format!(
        "https://api.os.uk/downloads/v1/products/OpenMapLocal/downloads\
         ?area={square}&format=ESRI%C2%AE+Shapefile&redirect"
    );
    let first = match part(&client, &url, 0, 1).await {
        Err(DataError::Status { status: 404, .. }) => return Ok(None),
        answer => answer?,
    };
    // Where that led: the same edition for the rest of it.
    let (url, size) = (first.url, first.size);
    let from = size.saturating_sub(TAIL);
    let tail = part(&client, &url, from, size - from).await?.bytes;
    let entry = find_buildings(&tail, from)?;
    let head = part(&client, &url, entry.at, 30).await?.bytes;
    let names = u64::from(u16_at(&head, 26)?) + u64::from(u16_at(&head, 28)?);
    let data = part(&client, &url, entry.at + 30 + names, entry.size).await?;
    let mut out = entry.crc.to_le_bytes().to_vec();
    out.extend(data.bytes);
    Ok(Some(out))
}

struct Part {
    bytes: Vec<u8>,
    /// Of the whole file.
    size: u64,
    url: String,
}

async fn part(client: &reqwest::Client, url: &str, at: u64, len: u64) -> Result<Part, DataError> {
    // The address is signed and long: no use to the rider in a message.
    let failed = |e: reqwest::Error| DataError::req(SERVICE, e.without_url());
    let range = format!("bytes={at}-{}", at + len.max(1) - 1);
    let answer = client
        .get(url)
        .header(RANGE, range)
        .send()
        .await
        .map_err(failed)?;
    let status = answer.status();
    if !status.is_success() {
        return Err(DataError::Status {
            service: SERVICE.into(),
            status: status.as_u16(),
        });
    }
    let range = answer.headers().get(CONTENT_RANGE);
    let size = range
        .and_then(|r| r.to_str().ok()?.rsplit_once('/')?.1.parse().ok())
        .filter(|_| status == StatusCode::PARTIAL_CONTENT)
        .ok_or_else(|| bad("the server sent the whole file, not a part"))?;
    let url = answer.url().to_string();
    let bytes = answer.bytes().await.map_err(failed)?.to_vec();
    Ok(Part { bytes, size, url })
}

fn bytes_at<const N: usize>(b: &[u8], at: usize) -> Result<[u8; N], DataError> {
    b.get(at..at + N)
        .and_then(|s| s.try_into().ok())
        .ok_or_else(|| bad("cut short"))
}

fn u16_at(b: &[u8], at: usize) -> Result<u16, DataError> {
    Ok(u16::from_le_bytes(bytes_at(b, at)?))
}

fn u32_at(b: &[u8], at: usize) -> Result<u32, DataError> {
    Ok(u32::from_le_bytes(bytes_at(b, at)?))
}

fn i32_at(b: &[u8], at: usize) -> Result<i32, DataError> {
    Ok(i32::from_le_bytes(bytes_at(b, at)?))
}

fn f64_at(b: &[u8], at: usize) -> Result<f64, DataError> {
    Ok(f64::from_le_bytes(bytes_at(b, at)?))
}

/// One file in a zip.
#[derive(Debug, PartialEq)]
struct Entry {
    at: u64,
    size: u64,
    crc: u32,
}

/// Look up the building outlines in the end of a zip, which starts `from`
/// bytes into it.
fn find_buildings(tail: &[u8], from: u64) -> Result<Entry, DataError> {
    let end = tail
        .windows(4)
        .rposition(|w| w == b"PK\x05\x06")
        .ok_or_else(|| bad("not a zip file"))?;
    let list = u64::from(u32_at(tail, end + 16)?);
    let mut at = list
        .checked_sub(from)
        .ok_or_else(|| bad("too many files in the zip"))? as usize;
    while at < end && tail[at..].starts_with(b"PK\x01\x02") {
        let name_len = usize::from(u16_at(tail, at + 28)?);
        let rest = usize::from(u16_at(tail, at + 30)?) + usize::from(u16_at(tail, at + 32)?);
        let name = tail.get(at + 46..at + 46 + name_len);
        if name.is_some_and(|n| n.ends_with(b"_Building.shp")) {
            if u16_at(tail, at + 10)? != 8 {
                return Err(bad("the buildings are packed in an unknown way"));
            }
            return Ok(Entry {
                at: u32_at(tail, at + 42)?.into(),
                size: u32_at(tail, at + 20)?.into(),
                crc: u32_at(tail, at + 16)?,
            });
        }
        at += 46 + name_len + rest;
    }
    Err(bad("no buildings in the zip"))
}

/// The buildings of each of `wanted`, as WGS84 rings, from a file kept by
/// [`download`]. Each is in the one tile that holds its middle.
fn cut(file: &Path, wanted: &BTreeSet<TileId>) -> Result<BTreeMap<TileId, Vec<Ring>>, DataError> {
    let mut packed = BufReader::new(std::fs::File::open(file).map_err(cache_err)?);
    let mut crc = [0; 4];
    packed.read_exact(&mut crc).map_err(cache_err)?;
    let mut shp = CrcReader::new(BufReader::new(DeflateDecoder::new(packed)));

    let mut found: BTreeMap<TileId, Vec<Ring>> = wanted.iter().map(|&t| (t, vec![])).collect();
    let mut header = [0; 100];
    shp.read_exact(&mut header).map_err(bad)?;
    // Lengths count 16-bit words.
    let words = |b: [u8; 4]| u64::from(u32::from_be_bytes(b)) * 2;
    let mut left = words(bytes_at(&header, 24)?).saturating_sub(100);
    let mut record = Vec::new();
    while left > 0 {
        let mut head = [0; 8];
        shp.read_exact(&mut head).map_err(bad)?;
        let len = words(bytes_at(&head, 4)?);
        left = left
            .checked_sub(8 + len)
            .ok_or_else(|| bad("a building runs past the end"))?;
        record.clear();
        let got = (&mut shp).take(len).read_to_end(&mut record).map_err(bad)?;
        if got as u64 != len {
            return Err(bad("cut short"));
        }
        // 5 is a polygon; anything else is an empty record.
        if u32_at(&record, 0)? != 5 {
            continue;
        }
        let middle =
            |low, high| Ok::<_, DataError>((f64_at(&record, low)? + f64_at(&record, high)?) / 2.0);
        let tile = TileId::from_bng(middle(4, 20)?, middle(12, 28)?);
        if let Some(rings) = found.get_mut(&tile) {
            outlines(&record, rings)?;
        }
    }
    if shp.crc().sum() != u32::from_le_bytes(crc) {
        return Err(bad("the buildings are damaged"));
    }
    Ok(found)
}

/// Add the outer rings of a shapefile polygon; courtyards are left out.
fn outlines(record: &[u8], out: &mut Vec<Ring>) -> Result<(), DataError> {
    let (parts, points) = (i32_at(record, 36)? as usize, i32_at(record, 40)? as usize);
    let first = |part: usize| {
        if part == parts {
            Ok(points)
        } else {
            Ok::<_, DataError>(i32_at(record, 44 + 4 * part)? as usize)
        }
    };
    for part in 0..parts {
        let mut ring: Ring = Vec::new();
        for i in first(part)?..first(part + 1)? {
            let at = 44 + 4 * parts + 16 * i;
            ring.push([f64_at(record, at)?, f64_at(record, at + 8)?]);
        }
        let twice_area: f64 = ring
            .windows(2)
            .map(|w| w[0][0] * w[1][1] - w[1][0] * w[0][1])
            .sum();
        // Outer rings run clockwise.
        if twice_area >= 0.0 {
            continue;
        }
        for p in &mut ring {
            let (lat, lon) = bng_to_wgs84(p[0], p[1])?;
            *p = [lon, lat].map(|v| (v * 1e7).round() / 1e7);
        }
        out.push(ring);
    }
    Ok(())
}

/// Add the saved buildings of `tiles` to a map, wherever it has none in their
/// place. Returns how many tiles are not saved yet.
pub fn fill_gaps(
    map: &mut Value,
    cache: &AreaCache,
    tiles: &BTreeSet<TileId>,
) -> Result<usize, DataError> {
    let Some(features) = map["features"].as_array_mut() else {
        return Ok(0);
    };
    let mut there = Placed::default();
    for f in features.iter() {
        if f["properties"]["kind"] == "building"
            && let Ok(ring) = Ring::deserialize(&f["geometry"]["coordinates"][0])
        {
            there.add(ring);
        }
    }
    let mut missing = 0;
    for &tile in tiles {
        let Some(rings) = cache.cached_os_buildings(tile)? else {
            missing += 1;
            continue;
        };
        for ring in rings.iter().filter(|r| !there.is_built_on(r)) {
            features.push(json!({
                "type": "Feature",
                "properties": { "kind": "building", "height_m": HOUSE_HEIGHT_M },
                "geometry": { "type": "Polygon", "coordinates": [ring] },
            }));
        }
    }
    Ok(missing)
}

/// Buildings that can be looked up by place.
#[derive(Default)]
struct Placed {
    rings: Vec<Ring>,
    cells: HashMap<[i32; 2], Vec<usize>>,
}

/// The lookup cells a ring touches, each some 100 to 200 m across.
fn cells_of(ring: &[[f64; 2]]) -> impl Iterator<Item = [i32; 2]> + use<> {
    let span = |axis: usize| {
        let cell = |v: f64| (v / 0.002).floor() as i32;
        let along = || ring.iter().map(move |p| cell(p[axis]));
        along().min().unwrap_or(0)..=along().max().unwrap_or(-1)
    };
    let (across, up) = (span(0), span(1));
    across.flat_map(move |x| up.clone().map(move |y| [x, y]))
}

impl Placed {
    fn add(&mut self, ring: Ring) {
        for cell in cells_of(&ring) {
            self.cells.entry(cell).or_default().push(self.rings.len());
        }
        self.rings.push(ring);
    }

    fn is_built_on(&self, ring: &Ring) -> bool {
        cells_of(ring)
            .filter_map(|cell| self.cells.get(&cell))
            .flatten()
            .any(|&i| overlap(&self.rings[i], ring))
    }
}

/// Whether two closed rings share any ground.
fn overlap(a: &Ring, b: &Ring) -> bool {
    let inside = |p: [f64; 2], ring: &Ring| {
        let crossed = ring.windows(2).filter(|w| {
            let ([x0, y0], [x1, y1]) = (w[0], w[1]);
            (y0 > p[1]) != (y1 > p[1]) && p[0] < x0 + (p[1] - y0) / (y1 - y0) * (x1 - x0)
        });
        crossed.count() % 2 == 1
    };
    let side = |a: [f64; 2], b: [f64; 2], p: [f64; 2]| {
        (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
    };
    let cross = |p: &[[f64; 2]], q: &[[f64; 2]]| {
        side(p[0], p[1], q[0]) * side(p[0], p[1], q[1]) < 0.0
            && side(q[0], q[1], p[0]) * side(q[0], q[1], p[1]) < 0.0
    };
    a.iter().any(|&p| inside(p, b))
        || b.iter().any(|&p| inside(p, a))
        || a.windows(2).any(|p| b.windows(2).any(|q| cross(p, q)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{Compression, Crc, write::DeflateEncoder};
    use std::io::Write;

    const TILE: TileId = TileId::new(93, 27);

    /// A clockwise square, as shapefiles draw outer rings.
    fn square(e: f64, n: f64, side: f64) -> Ring {
        vec![
            [e, n],
            [e, n + side],
            [e + side, n + side],
            [e + side, n],
            [e, n],
        ]
    }

    fn shapefile(buildings: &[Vec<Ring>]) -> Vec<u8> {
        let mut shp = vec![0; 100];
        for rings in buildings {
            let all: Vec<_> = rings.iter().flatten().copied().collect();
            let edge = |axis: usize, pick: fn(f64, f64) -> f64| {
                all.iter().map(|p| p[axis]).reduce(pick).unwrap()
            };
            let mut r = 5i32.to_le_bytes().to_vec();
            for v in [
                edge(0, f64::min),
                edge(1, f64::min),
                edge(0, f64::max),
                edge(1, f64::max),
            ] {
                r.extend(v.to_le_bytes());
            }
            r.extend((rings.len() as i32).to_le_bytes());
            r.extend((all.len() as i32).to_le_bytes());
            let mut first = 0i32;
            for ring in rings {
                r.extend(first.to_le_bytes());
                first += ring.len() as i32;
            }
            r.extend(all.iter().flatten().flat_map(|v| v.to_le_bytes()));
            shp.extend(1u32.to_be_bytes());
            shp.extend((r.len() as u32 / 2).to_be_bytes());
            shp.extend(r);
        }
        let words = (shp.len() as u32 / 2).to_be_bytes();
        shp[24..28].copy_from_slice(&words);
        shp
    }

    /// As [`fetch`] returns it.
    fn packed(shp: &[u8]) -> Vec<u8> {
        let mut crc = Crc::new();
        crc.update(shp);
        let mut out = crc.sum().to_le_bytes().to_vec();
        let mut deflate = DeflateEncoder::new(&mut out, Compression::fast());
        deflate.write_all(shp).unwrap();
        deflate.finish().unwrap();
        out
    }

    #[test]
    fn grid_letters() {
        let at = |e: f64, n: f64| square_of(TileId::from_bng(e, n));
        assert_eq!(at(466_000.0, 136_000.0).unwrap(), "SU");
        assert_eq!(at(530_000.0, 180_000.0).unwrap(), "TQ");
        assert_eq!(at(321_000.0, 501_000.0).unwrap(), "NY");
        assert_eq!(at(1_000.0, 1_000.0).unwrap(), "SV");
        assert_eq!(at(447_000.0, 1_141_000.0).unwrap(), "HU");
        assert_eq!(at(-1.0, 100_000.0), None);
        assert_eq!(at(710_000.0, 100_000.0), None);
    }

    #[test]
    fn finds_the_buildings_in_a_zip() {
        let mut tail = b"the end of some file".to_vec();
        let list = tail.len() as u32;
        for (name, at) in [("SU_ImportantBuilding.shp", 7u32), ("SU_Building.shp", 900)] {
            let mut e = b"PK\x01\x02".to_vec();
            e.resize(46, 0);
            e[10] = 8;
            e[16..20].copy_from_slice(&77u32.to_le_bytes());
            e[20..24].copy_from_slice(&1234u32.to_le_bytes());
            e[28] = name.len() as u8;
            e[30] = 3;
            e[42..46].copy_from_slice(&at.to_le_bytes());
            e.extend(name.bytes());
            e.extend([0; 3]);
            tail.extend(e);
        }
        tail.extend(b"PK\x05\x06");
        tail.extend([0; 12]);
        tail.extend((5000 + list).to_le_bytes());
        tail.extend([0; 2]);
        let entry = Entry {
            at: 900,
            size: 1234,
            crc: 77,
        };
        assert_eq!(find_buildings(&tail, 5000).unwrap(), entry);
        // The list starts before what was fetched.
        assert!(find_buildings(&tail, 6000).is_err());
        assert!(find_buildings(b"<html>", 0).is_err());
    }

    #[tokio::test]
    async fn cuts_new_tiles_from_the_file_kept() {
        let dir = tempfile::tempdir().unwrap();
        let cache = AreaCache::open(dir.path()).unwrap();
        let mut courtyard = square(466_010.0, 136_010.0, 5.0);
        courtyard.reverse();
        let shp = shapefile(&[
            vec![square(466_000.0, 136_000.0, 20.0), courtyard],
            vec![square(471_000.0, 136_000.0, 10.0)],
        ]);
        let file = dir.path().join("os_buildings_SU.bin");
        std::fs::write(&file, packed(&shp)).unwrap();

        download(&cache, &[TILE].into(), false).await.unwrap();
        let rings = cache.cached_os_buildings(TILE).unwrap().unwrap();
        assert_eq!(rings.len(), 1, "no courtyard, nor the next tile's");
        let (lat, lon) = bng_to_wgs84(466_000.0, 136_000.0).unwrap();
        assert!((rings[0][0][0] - lon).abs() < 1e-6 && (rings[0][0][1] - lat).abs() < 1e-6);
        let next = TileId::new(94, 27);
        assert_eq!(cache.cached_os_buildings(next).unwrap(), None);

        let mut damaged = packed(&shp);
        damaged[0] ^= 1;
        std::fs::write(&file, damaged).unwrap();
        assert!(download(&cache, &[next].into(), false).await.is_err());
        assert_eq!(cache.cached_os_buildings(next).unwrap(), None);
        assert!(!file.exists(), "to be fetched afresh");
    }

    #[test]
    fn only_gaps_are_filled() {
        let dir = tempfile::tempdir().unwrap();
        let cache = AreaCache::open(dir.path()).unwrap();
        let ring = |x: f64, side: f64| {
            let mut ring = square(-1.0 + x * 1e-4, 51.0, side * 1e-4);
            // As saved: a last digit can change on the way through a file.
            for v in ring.iter_mut().flatten() {
                *v = (*v * 1e7).round() / 1e7;
            }
            ring
        };
        let feature = |kind: &str, ring: Ring| {
            json!({ "type": "Feature", "properties": { "kind": kind },
                "geometry": { "type": "Polygon", "coordinates": [ring] } })
        };
        let mut map = json!({ "features": [
            feature("building", ring(0.0, 2.0)),
            feature("green", ring(8.0, 9.0)),
        ] });
        let tiles = [TILE, TileId::new(94, 27)].into();
        assert_eq!(fill_gaps(&mut map, &cache, &tiles).unwrap(), 2);

        // Half over the house there, within it, round it, beside it, on grass.
        let found = [
            ring(1.0, 2.0),
            ring(0.5, 0.5),
            ring(-0.5, 5.0),
            ring(5.0, 1.0),
            ring(9.0, 1.0),
        ];
        cache.put_os_buildings(TILE, &found).unwrap();
        assert_eq!(fill_gaps(&mut map, &cache, &tiles).unwrap(), 1);
        let all = map["features"].as_array().unwrap();
        assert_eq!(all.len(), 4);
        assert_eq!(all[2]["geometry"]["coordinates"], json!([found[3]]));
        assert_eq!(all[3]["properties"]["height_m"], 8.0);
    }

    #[test]
    fn a_cross_overlaps_without_a_corner_inside() {
        let bar = |w: f64, h: f64| vec![[-w, -h], [-w, h], [w, h], [w, -h], [-w, -h]];
        assert!(overlap(&bar(5.0, 1.0), &bar(1.0, 5.0)));
    }
}
