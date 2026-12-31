//! OpenStreetMap of England as one file, made each day by Geofabrik, and the
//! tiles cut from it: roads, what the 3D map draws, railway bridges and
//! landmarks.
//!
//! A map server asked for each tile is slow and often too busy to answer. This
//! is one download, kept, and nobody is told which part of it is wanted.
//!
//! The file lists all points, then all ways, then all relations, each by
//! number and not by place, so cutting reads all of it. That is worth doing
//! once for many tiles and all they need, never tile by tile.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use osmpbf::{
    BlobDecode, BlobReader, BlobType, ByteOffset, Element, PrimitiveBlock, RelMemberType,
};
use reqwest::StatusCode;
use reqwest::header::{CONTENT_RANGE, RANGE};
use serde_json::{Value, json};

use crate::cache::AreaCache;
use crate::coords::wgs84_to_bng;
use crate::loader::Progress;
use crate::osm::{self, Landmark};
use crate::overlays::{Line, touching};
use crate::source::{DataError, RoadWay};
use crate::tiles::TileId;

const URL: &str = "https://download.geofabrik.de/europe/united-kingdom/england-latest.osm.pbf";
const USER_AGENT: &str = concat!("Trundle/", env!("CARGO_PKG_VERSION"));
const SERVICE: &str = "geofabrik";
const FILE: &str = "england.osm.pbf";
/// Asked for map data again, keep a file newer than this: it is 1.7 GB, and
/// little changes in a week.
const FRESH: Duration = Duration::from_secs(7 * 24 * 3600);
/// Waits between tries once the download stops coming.
const RETRY_S: [u64; 3] = [5, 15, 40];
/// Ways are looked for this far outside a tile: one can cross its corner with
/// no point inside.
const MARGIN_M: f64 = 1000.0;

type Tags = BTreeMap<String, String>;

/// One download or cut at a time: the next may find its tiles already there.
static BUSY: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Whether the map of England is on this computer.
pub fn is_here(cache: &AreaCache) -> bool {
    cache.root().join(FILE).exists()
}

/// The map of England as kept, all of it or a part still to be finished.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
pub struct Kept {
    pub bytes: u64,
    /// When it came, unix seconds.
    pub fetched_at: Option<i64>,
    pub whole: bool,
}

pub fn kept(cache: &AreaCache) -> Option<Kept> {
    let file = cache.root().join(FILE);
    let look = |file: &Path, whole| {
        let about = file.metadata().ok()?;
        let since = about.modified().ok()?.duration_since(std::time::UNIX_EPOCH);
        Some(Kept {
            bytes: about.len(),
            fetched_at: since.ok().map(|t| t.as_secs() as i64),
            whole,
        })
    };
    look(&file, true).or_else(|| look(&file.with_extension("part"), false))
}

/// Delete the map of England. Tiles already cut from it stay.
pub async fn remove(cache: &AreaCache) -> Result<(), DataError> {
    let _not_in_use = BUSY.lock().await;
    let file = cache.root().join(FILE);
    let part = file.with_extension("part");
    for gone in [&file, &part, &edition(&part)] {
        match std::fs::remove_file(gone) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(cache_err(e)),
            _ => {}
        }
    }
    Ok(())
}

/// What a tile lacks.
struct Lacks {
    roads: bool,
    overlays: bool,
    rail_bridges: bool,
    landmarks: bool,
}

impl Lacks {
    fn of(cache: &AreaCache, tile: TileId) -> Result<Self, DataError> {
        Ok(Self {
            roads: !cache.has_roads(tile),
            overlays: cache.cached_overlays(tile)?.is_none(),
            rail_bridges: cache.cached_rail_bridges(tile)?.is_none(),
            landmarks: cache.cached_landmarks(tile)?.is_none(),
        })
    }

    fn any(&self) -> bool {
        self.roads || self.overlays || self.rail_bridges || self.landmarks
    }
}

/// Whether [`fill`] would have to download the map of England for these tiles.
pub fn needs_download(cache: &AreaCache, tiles: &BTreeSet<TileId>) -> bool {
    !is_here(cache)
        && tiles
            .iter()
            .any(|&t| Lacks::of(cache, t).is_ok_and(|l| l.any()))
}

/// Put everything OpenStreetMap has for `tiles` in the cache, leaving what is
/// there already alone unless `refresh`. Downloads the map of England first if
/// it is not here, or with `refresh` if it is old.
pub async fn fill(
    cache: &AreaCache,
    tiles: &BTreeSet<TileId>,
    refresh: bool,
    progress: &mut (dyn FnMut(Progress) + Send),
) -> Result<(), DataError> {
    let _one_at_a_time = BUSY.lock().await;
    let mut wanted = BTreeMap::new();
    for &tile in tiles {
        let lacks = if refresh {
            Lacks {
                roads: true,
                overlays: true,
                rail_bridges: true,
                landmarks: true,
            }
        } else {
            Lacks::of(cache, tile)?
        };
        if lacks.any() {
            wanted.insert(tile, lacks);
        }
    }
    if wanted.is_empty() {
        return Ok(());
    }
    let file = cache.root().join(FILE);
    if !file.exists() || (refresh && !is_fresh(&file)) {
        download(URL, &file, &RETRY_S, progress).await?;
    }
    progress(Progress {
        stage: "cutting",
        done: 0,
        total: 1,
    });
    let these = wanted.keys().copied().collect();
    let cut = tokio::task::spawn_blocking(move || cut(&file, &these))
        .await
        .map_err(|e| DataError::Cache {
            message: e.to_string(),
        })??;
    for (tile, found) in cut {
        let lacks = &wanted[&tile];
        if lacks.overlays {
            cache.put_overlays(tile, &found.overlays)?;
        }
        if lacks.rail_bridges {
            cache.put_rail_bridges(tile, &found.rail_bridges)?;
        }
        if lacks.landmarks {
            cache.put_landmarks(tile, &found.landmarks)?;
        }
        if lacks.roads {
            cache.put_roads(tile, &found.roads)?;
        }
    }
    Ok(())
}

fn is_fresh(file: &Path) -> bool {
    let age = file.metadata().and_then(|m| m.modified());
    age.is_ok_and(|t| t.elapsed().is_ok_and(|age| age < FRESH))
}

fn cache_err(e: std::io::Error) -> DataError {
    DataError::Cache {
        message: e.to_string(),
    }
}

// ---- download -----------------------------------------------------------------

/// Fetch `url` to `file`, carrying on from where an earlier try stopped.
async fn download(
    url: &str,
    file: &Path,
    waits: &[u64],
    progress: &mut (dyn FnMut(Progress) + Send),
) -> Result<(), DataError> {
    let client = reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| DataError::req(SERVICE, e))?;
    let part = file.with_extension("part");
    let mut waits_left = waits.iter();
    loop {
        let had = size_of(&part);
        match download_more(&client, url, &part, progress).await {
            Ok(()) => break,
            Err(DataError::Request { .. } | DataError::Status { .. }) => {}
            Err(e) => return Err(e),
        }
        if size_of(&part) > had {
            // It is coming, if in pieces.
            waits_left = waits.iter();
        }
        let Some(&wait) = waits_left.next() else {
            return Err(DataError::MapUnreachable);
        };
        tokio::time::sleep(Duration::from_secs(wait)).await;
    }
    std::fs::rename(&part, file).map_err(cache_err)?;
    let _ = std::fs::remove_file(edition(&part));
    Ok(())
}

fn size_of(file: &Path) -> u64 {
    file.metadata().map_or(0, |m| m.len())
}

/// Where the address of the edition being downloaded is written down: a new
/// one comes out each day, and half of each would be no map.
fn edition(part: &Path) -> PathBuf {
    part.with_extension("part-url")
}

/// One try: `Ok` once all of it is in `part`.
async fn download_more(
    client: &reqwest::Client,
    url: &str,
    part: &Path,
    progress: &mut (dyn FnMut(Progress) + Send),
) -> Result<(), DataError> {
    let mut had = size_of(part);
    let begun = std::fs::read_to_string(edition(part)).ok();
    let mut answer = match begun.filter(|_| had > 0) {
        Some(same) => {
            let ask = client.get(same).header(RANGE, format!("bytes={had}-"));
            Some(ask.send().await.map_err(|e| DataError::req(SERVICE, e))?)
        }
        None => None,
    };
    // Unless the rest is on its way, start again: that edition may be gone.
    if let Some(a) = &answer
        && a.status() != StatusCode::PARTIAL_CONTENT
    {
        if a.status().is_server_error() || a.status() == StatusCode::TOO_MANY_REQUESTS {
            return Err(status(a));
        }
        answer = None;
    }
    let mut answer = match answer {
        Some(rest) => rest,
        None => {
            let whole = client.get(url).send().await;
            let whole = whole.map_err(|e| DataError::req(SERVICE, e))?;
            if whole.status() != StatusCode::OK {
                return Err(status(&whole));
            }
            had = 0;
            File::create(part).map_err(cache_err)?;
            std::fs::write(edition(part), whole.url().as_str()).map_err(cache_err)?;
            whole
        }
    };
    let total = match answer.headers().get(CONTENT_RANGE) {
        Some(range) => range
            .to_str()
            .ok()
            .and_then(|r| r.rsplit_once('/')?.1.parse().ok()),
        None => answer.content_length(),
    }
    .ok_or_else(|| DataError::Parse {
        service: SERVICE.into(),
        message: "no size given for the map".into(),
    })?;

    let mut out = File::options().append(true).open(part).map_err(cache_err)?;
    let mb = |bytes: u64| (bytes / 1_000_000) as usize;
    let mut told = None;
    loop {
        if told != Some(mb(had)) {
            told = Some(mb(had));
            progress(Progress {
                stage: "england",
                done: mb(had),
                total: mb(total),
            });
        }
        let chunk = answer.chunk().await;
        let Some(chunk) = chunk.map_err(|e| DataError::req(SERVICE, e))? else {
            break;
        };
        out.write_all(&chunk).map_err(cache_err)?;
        had += chunk.len() as u64;
    }
    if had != total {
        return Err(DataError::Request {
            service: SERVICE.into(),
            message: format!("{had} of {total} bytes came"),
        });
    }
    out.sync_all().map_err(cache_err)
}

fn status(answer: &reqwest::Response) -> DataError {
    DataError::Status {
        service: SERVICE.into(),
        status: answer.status().as_u16(),
    }
}

// ---- cutting ------------------------------------------------------------------

/// What there is in one tile.
struct Cut {
    roads: Vec<RoadWay>,
    overlays: Value,
    rail_bridges: Vec<Line>,
    landmarks: Vec<Landmark>,
}

/// A box in degrees: west, south, east, north.
type Degrees = (f64, f64, f64, f64);

/// Points as the file has them: number, then longitude and latitude in units
/// of 1e-7 degrees.
type Point = (i64, [i32; 2]);

fn lonlat([lon, lat]: [i32; 2]) -> [f64; 2] {
    [f64::from(lon) / 1e7, f64::from(lat) / 1e7]
}

/// Squares of a hundredth of a degree close to any wanted tile.
struct Near(HashSet<[i32; 2]>);

impl Near {
    const SIDE: i32 = 100_000;

    fn square([lon, lat]: [i32; 2]) -> [i32; 2] {
        [lon.div_euclid(Self::SIDE), lat.div_euclid(Self::SIDE)]
    }

    fn to(boxes: impl Iterator<Item = Degrees>) -> Self {
        let mut squares = HashSet::new();
        for (west, south, east, north) in boxes {
            let square = |lon: f64, lat: f64| Self::square([lon, lat].map(|v| (v * 1e7) as i32));
            let (low, high) = (square(west, south), square(east, north));
            for x in low[0]..=high[0] {
                squares.extend((low[1]..=high[1]).map(|y| [x, y]));
            }
        }
        Self(squares)
    }

    fn has(&self, at: [i32; 2]) -> bool {
        self.0.contains(&Self::square(at))
    }
}

/// Points by number. Nearly all those asked for are elsewhere in England, so
/// a table of bits turns most away before the search.
struct Points {
    sorted: Vec<Point>,
    bits: Vec<u64>,
}

impl Points {
    const BITS: usize = 1 << 27;

    fn new(mut points: Vec<Point>) -> Self {
        points.sort_unstable_by_key(|p| p.0);
        let mut bits = vec![0; Self::BITS / 64];
        for (id, _) in &points {
            let bit = *id as usize % Self::BITS;
            bits[bit / 64] |= 1 << (bit % 64);
        }
        Self {
            sorted: points,
            bits,
        }
    }

    fn get(&self, id: i64) -> Option<[i32; 2]> {
        let bit = id as usize % Self::BITS;
        if self.bits[bit / 64] & (1 << (bit % 64)) == 0 {
            return None;
        }
        let at = self.sorted.binary_search_by_key(&id, |p| p.0).ok()?;
        Some(self.sorted[at].1)
    }
}

/// The parts of the file, by what they hold.
struct Blobs<'a> {
    file: &'a Path,
    points: Vec<ByteOffset>,
    ways: Vec<ByteOffset>,
    relations: Vec<ByteOffset>,
}

impl<'a> Blobs<'a> {
    fn open(file: &'a Path) -> osmpbf::Result<Self> {
        let mut reader = BlobReader::seekable_from_path(file)?;
        let mut all = Vec::new();
        while let Some(next) = reader.next_header_skip_blob() {
            if let (header, Some(at)) = next?
                && header.blob_type() == BlobType::OsmData
            {
                all.push(at);
            }
        }
        // They come in this order, so where each kind starts can be searched for.
        let mut kind = |at: ByteOffset| -> osmpbf::Result<u8> {
            let block = reader.blob_from_offset(at)?.to_primitiveblock()?;
            Ok(match block.elements().next() {
                Some(Element::Way(_)) => 1,
                Some(Element::Relation(_)) => 2,
                _ => 0,
            })
        };
        let mut first = |of: u8| -> osmpbf::Result<usize> {
            let (mut low, mut high) = (0, all.len());
            while low < high {
                let middle = (low + high) / 2;
                if kind(all[middle])? < of {
                    low = middle + 1;
                } else {
                    high = middle;
                }
            }
            Ok(low)
        };
        let (ways, relations) = (first(1)?, first(2)?);
        let relations = all.split_off(relations);
        let ways = all.split_off(ways);
        Ok(Self {
            file,
            points: all,
            ways,
            relations,
        })
    }

    /// `read` every one of `blobs`, on half the processor so that a ride goes
    /// on smoothly meanwhile. Results are in the order of the file.
    fn each<T: Send>(
        &self,
        blobs: &[ByteOffset],
        read: impl Fn(&PrimitiveBlock) -> T + Sync,
    ) -> osmpbf::Result<Vec<T>> {
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get().div_ceil(2));
        let next = AtomicUsize::new(0);
        let work = || -> osmpbf::Result<Vec<(usize, T)>> {
            let mut reader = BlobReader::seekable_from_path(self.file)?;
            let mut done = Vec::new();
            loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(&at) = blobs.get(i) else {
                    return Ok(done);
                };
                let blob = reader.blob_from_offset(at)?;
                if let BlobDecode::OsmData(block) = blob.decode()? {
                    done.push((i, read(&block)));
                }
            }
        };
        let mut all = Vec::with_capacity(blobs.len());
        std::thread::scope(|scope| {
            let workers: Vec<_> = (0..threads).map(|_| scope.spawn(work)).collect();
            for worker in workers {
                all.extend(worker.join().expect("reading a map does not panic")?);
            }
            osmpbf::Result::Ok(())
        })?;
        all.sort_unstable_by_key(|(i, _)| *i);
        Ok(all.into_iter().map(|(_, t)| t).collect())
    }
}

fn owned<'a>(tags: impl Iterator<Item = (&'a str, &'a str)>) -> Tags {
    tags.map(|(k, v)| (k.to_owned(), v.to_owned())).collect()
}

/// Whether anything is ever made of an element with this tag.
fn of_use(key: &str) -> bool {
    matches!(
        key,
        "highway"
            | "building"
            | "natural"
            | "landuse"
            | "leisure"
            | "railway"
            | "place"
            | "amenity"
            | "tourism"
            | "historic"
            | "man_made"
            | "shop"
    )
}

fn cut(file: &Path, tiles: &BTreeSet<TileId>) -> Result<BTreeMap<TileId, Cut>, DataError> {
    let mut boxes = Vec::new();
    let mut wide = Vec::new();
    for &tile in tiles {
        boxes.push((tile, tile.bbox().to_wgs84_latlon()?));
        wide.push(tile.bbox().expanded(MARGIN_M).to_wgs84_latlon()?);
    }
    let near = Near::to(wide.into_iter());
    let (ways, landmarks) = read(file, &near).map_err(|e| DataError::MapDamaged {
        file: file.display().to_string(),
        message: e.to_string(),
    })?;

    let mut places: BTreeMap<TileId, Vec<Landmark>> = BTreeMap::new();
    for l in osm::once_each(landmarks) {
        if let Ok((e, n)) = wgs84_to_bng(l.at[1], l.at[0]) {
            places.entry(TileId::from_bng(e, n)).or_default().push(l);
        }
    }
    let round: Vec<Degrees> = ways.iter().map(|w| box_round(&w.geometry)).collect();
    let mut out = BTreeMap::new();
    for (tile, area) in boxes {
        let inside = || {
            let ways = ways.iter().zip(&round);
            ways.filter(|(w, round)| overlap(round, &area) && enters(&w.geometry, &area))
                .map(|(w, _)| w)
        };
        let bridges: Vec<Line> = inside()
            .filter(|w| osm::is_rail_bridge(&w.tags) && w.geometry.len() > 1)
            .filter_map(|w| {
                let bng = |&[lon, lat]: &[f64; 2]| wgs84_to_bng(lat, lon).ok();
                let line = w.geometry.iter().map(|p| bng(p).map(|(e, n)| [e, n]));
                line.collect()
            })
            .collect();
        let shapes: Vec<Value> = inside().filter_map(osm::overlay).collect();
        let found = Cut {
            roads: inside()
                .filter(|w| w.tags.contains_key("highway"))
                .cloned()
                .collect(),
            overlays: json!({ "type": "FeatureCollection", "features": shapes }),
            rail_bridges: touching(&bridges, tile),
            landmarks: places.remove(&tile).unwrap_or_default(),
        };
        out.insert(tile, found);
    }
    Ok(out)
}

/// The ways with a point near, and the landmarks there.
fn read(file: &Path, near: &Near) -> osmpbf::Result<(Vec<RoadWay>, Vec<Landmark>)> {
    let blobs = Blobs::open(file)?;

    // Some castles and stations are several outlines.
    let groups: Vec<(Tags, Vec<i64>)> = blobs
        .each(&blobs.relations, |block| {
            let mut found = Vec::new();
            for element in block.elements() {
                if let Element::Relation(r) = element
                    && r.tags().any(|(k, _)| of_use(k))
                {
                    let tags = owned(r.tags());
                    if osm::landmark_kind(&tags, false).is_some() {
                        let ways = r.members().filter(|m| m.member_type == RelMemberType::Way);
                        found.push((tags, ways.map(|m| m.member_id).collect()));
                    }
                }
            }
            found
        })?
        .into_iter()
        .flatten()
        .collect();
    let grouped: HashSet<i64> = groups.iter().flat_map(|g| &g.1).copied().collect();

    let mut landmarks = Vec::new();
    let mut points = Vec::new();
    // The first and last number in each blob, to find a point again.
    let mut spans = Vec::new();
    for (span, close, places) in blobs.each(&blobs.points, |block| {
        let (mut span, mut close, mut places) = ((i64::MAX, i64::MIN), Vec::new(), Vec::new());
        each_point(block, |id, at, tags| {
            span = (span.0.min(id), span.1.max(id));
            if near.has(at) {
                close.push((id, at));
                places.extend(osm::landmark(&tags(), lonlat(at), true));
            }
        });
        (span, close, places)
    })? {
        spans.push(span);
        points.extend(close);
        landmarks.extend(places);
    }
    let points = Points::new(points);

    let found: Vec<(i64, Tags, Vec<i64>)> = blobs
        .each(&blobs.ways, |block| {
            let mut found = Vec::new();
            for element in block.elements() {
                let Element::Way(way) = element else {
                    continue;
                };
                let grouped = grouped.contains(&way.id());
                if !(grouped || way.tags().any(|(k, _)| of_use(k)))
                    || !way.refs().any(|id| points.get(id).is_some())
                {
                    continue;
                }
                let tags = owned(way.tags());
                if grouped
                    || tags.contains_key("highway")
                    || osm::overlay_kind(&tags).is_some()
                    || osm::is_rail_bridge(&tags)
                    || osm::landmark_kind(&tags, false).is_some()
                {
                    found.push((way.id(), tags, way.refs().collect()));
                }
            }
            found
        })?
        .into_iter()
        .flatten()
        .collect();

    // Ways come whole, so fetch their points further off as well.
    let mut far: Vec<i64> = found
        .iter()
        .flat_map(|w| &w.2)
        .copied()
        .filter(|&id| points.get(id).is_none())
        .collect();
    far.sort_unstable();
    far.dedup();
    let holding: Vec<ByteOffset> = blobs
        .points
        .iter()
        .zip(spans)
        .filter(|(_, (first, last))| {
            far.get(far.partition_point(|id| id < first))
                .is_some_and(|id| id <= last)
        })
        .map(|(&at, _)| at)
        .collect();
    let far = blobs.each(&holding, |block| {
        let mut found = Vec::new();
        each_point(block, |id, at, _| {
            if far.binary_search(&id).is_ok() {
                found.push((id, at));
            }
        });
        found
    })?;
    let far = Points::new(far.into_iter().flatten().collect());

    let mut ways: Vec<RoadWay> = found
        .into_iter()
        .map(|(id, tags, refs)| RoadWay {
            id,
            geometry: refs
                .into_iter()
                .filter_map(|id| points.get(id).or_else(|| far.get(id)).map(lonlat))
                .collect(),
            tags,
        })
        .collect();
    ways.sort_unstable_by_key(|w| w.id);

    for way in &ways {
        landmarks.extend(osm::landmark(&way.tags, middle(&way.geometry), false));
    }
    for (tags, members) in &groups {
        let outline: Vec<[f64; 2]> = members
            .iter()
            .filter_map(|id| ways.binary_search_by_key(id, |w| w.id).ok())
            .flat_map(|i| ways[i].geometry.iter().copied())
            .collect();
        if !outline.is_empty() {
            landmarks.extend(osm::landmark(tags, middle(&outline), false));
        }
    }
    Ok((ways, landmarks))
}

/// Call `each` with every point's number, place and a way to get its tags.
fn each_point(block: &PrimitiveBlock, mut each: impl FnMut(i64, [i32; 2], &dyn Fn() -> Tags)) {
    for element in block.elements() {
        match element {
            Element::DenseNode(p) => {
                let at = [p.decimicro_lon(), p.decimicro_lat()];
                each(p.id(), at, &|| owned(p.tags()));
            }
            Element::Node(p) => {
                let at = [p.decimicro_lon(), p.decimicro_lat()];
                each(p.id(), at, &|| owned(p.tags()));
            }
            _ => {}
        }
    }
}

fn box_round(line: &[[f64; 2]]) -> Degrees {
    let mut b = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for &[lon, lat] in line {
        b = (b.0.min(lon), b.1.min(lat), b.2.max(lon), b.3.max(lat));
    }
    b
}

/// The middle of the box round it.
fn middle(line: &[[f64; 2]]) -> [f64; 2] {
    let (west, south, east, north) = box_round(line);
    [(west + east) / 2.0, (south + north) / 2.0]
}

fn overlap(a: &Degrees, b: &Degrees) -> bool {
    a.0 <= b.2 && b.0 <= a.2 && a.1 <= b.3 && b.1 <= a.3
}

/// Whether any of a line is in the box, if only between two points.
fn enters(line: &[[f64; 2]], &(west, south, east, north): &Degrees) -> bool {
    let within = |p: &[f64; 2]| (west..=east).contains(&p[0]) && (south..=north).contains(&p[1]);
    line.iter().any(within)
        || line.windows(2).any(|w| {
            // The stretch of the step, 0 to 1, that is inside on both axes.
            let (mut from, mut to) = (0.0_f64, 1.0_f64);
            for (axis, low, high) in [(0, west, east), (1, south, north)] {
                let (start, step) = (w[0][axis], w[1][axis] - w[0][axis]);
                if step == 0.0 {
                    if start < low || start > high {
                        return false;
                    }
                    continue;
                }
                let (a, b) = ((low - start) / step, (high - start) / step);
                from = from.max(a.min(b));
                to = to.min(a.max(b));
            }
            from <= to
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::coords::bng_to_wgs84;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    // Just enough protocol buffers to write a map.
    fn varint(mut v: u64) -> Vec<u8> {
        let mut out = Vec::new();
        while v > 127 {
            out.push(v as u8 | 128);
            v >>= 7;
        }
        out.push(v as u8);
        out
    }

    fn number(field: u64, v: u64) -> Vec<u8> {
        [varint(field << 3), varint(v)].concat()
    }

    fn bytes(field: u64, v: &[u8]) -> Vec<u8> {
        [varint(field << 3 | 2), varint(v.len() as u64), v.to_vec()].concat()
    }

    fn zigzag(v: i64) -> u64 {
        ((v << 1) ^ (v >> 63)) as u64
    }

    fn packed(field: u64, all: impl Iterator<Item = u64>) -> Vec<u8> {
        bytes(field, &all.flat_map(varint).collect::<Vec<_>>())
    }

    /// Each number as the step from the one before.
    fn steps(all: &[i64]) -> impl Iterator<Item = u64> {
        let before = std::iter::once(&0).chain(all);
        all.iter().zip(before).map(|(v, b)| zigzag(v - b))
    }

    fn blob(kind: &str, content: &[u8]) -> Vec<u8> {
        let body = [bytes(1, content), number(2, content.len() as u64)].concat();
        let head = [bytes(1, kind.as_bytes()), number(3, body.len() as u64)].concat();
        [(head.len() as u32).to_be_bytes().to_vec(), head, body].concat()
    }

    /// Texts are kept once per block and used by number.
    #[derive(Default)]
    struct Texts(Vec<String>);

    impl Texts {
        fn of(&mut self, text: &str) -> u64 {
            if self.0.is_empty() {
                self.0.push(String::new());
            }
            let at = self.0.iter().position(|t| t == text);
            at.unwrap_or_else(|| {
                self.0.push(text.into());
                self.0.len() - 1
            }) as u64
        }

        fn tags(&mut self, tags: &[(&str, &str)]) -> Vec<u8> {
            let (keys, values): (Vec<_>, Vec<_>) =
                tags.iter().map(|(k, v)| (self.of(k), self.of(v))).unzip();
            [packed(2, keys.into_iter()), packed(3, values.into_iter())].concat()
        }

        fn block(&mut self, group: &[u8]) -> Vec<u8> {
            self.of("");
            let table: Vec<u8> = self.0.iter().flat_map(|t| bytes(1, t.as_bytes())).collect();
            blob("OSMData", &[bytes(1, &table), bytes(2, group)].concat())
        }
    }

    type Tagged<'a> = &'a [(&'a str, &'a str)];

    fn points(all: &[(i64, (f64, f64), Tagged)]) -> Vec<u8> {
        let mut texts = Texts::default();
        let mut tags = Vec::new();
        for (_, _, own) in all {
            for (k, v) in *own {
                tags.extend([texts.of(k), texts.of(v)]);
            }
            tags.push(0);
        }
        let place = |(e, n): (f64, f64)| bng_to_wgs84(e, n).unwrap();
        let units = |v: f64| (v * 1e7).round() as i64;
        let ids: Vec<i64> = all.iter().map(|p| p.0).collect();
        let lats: Vec<i64> = all.iter().map(|p| units(place(p.1).0)).collect();
        let lons: Vec<i64> = all.iter().map(|p| units(place(p.1).1)).collect();
        let dense = [
            packed(1, steps(&ids)),
            packed(8, steps(&lats)),
            packed(9, steps(&lons)),
            packed(10, tags.into_iter()),
        ];
        texts.block(&bytes(2, &dense.concat()))
    }

    fn ways(all: &[(i64, &[i64], Tagged)]) -> Vec<u8> {
        let mut texts = Texts::default();
        let mut group = Vec::new();
        for (id, refs, tags) in all {
            let way = [
                number(1, *id as u64),
                texts.tags(tags),
                packed(8, steps(refs)),
            ];
            group.extend(bytes(3, &way.concat()));
        }
        texts.block(&group)
    }

    /// Relations of ways alone.
    fn relations(all: &[(i64, &[i64], Tagged)]) -> Vec<u8> {
        let mut texts = Texts::default();
        let mut group = Vec::new();
        for (id, ways, tags) in all {
            let relation = [
                number(1, *id as u64),
                texts.tags(tags),
                packed(8, ways.iter().map(|_| 0)),
                packed(9, steps(ways)),
                packed(10, ways.iter().map(|_| 1)),
            ];
            group.extend(bytes(4, &relation.concat()));
        }
        texts.block(&group)
    }

    const TILE: TileId = TileId::new(64, 100);

    /// Round the tile from 320, 500 to 325, 505 km.
    fn small_map() -> Vec<u8> {
        let at = |e: f64, n: f64| (320_000.0 + e, 500_000.0 + n);
        [
            blob("OSMHeader", &[]),
            points(&[
                (1, at(1000.0, 1000.0), &[]),
                (
                    2,
                    at(1100.0, 1000.0),
                    &[("place", "hamlet"), ("name", "Nook")],
                ),
                (3, at(1100.0, 1100.0), &[]),
                (4, at(1000.0, 1100.0), &[]),
                // Either side of the south-west corner, and neither inside.
                (5, at(-300.0, 250.0), &[]),
                (6, at(250.0, -300.0), &[]),
            ]),
            points(&[
                // Far off, but on a road that comes in.
                (
                    100,
                    at(60_000.0, 1000.0),
                    &[("place", "town"), ("name", "Away")],
                ),
                (101, at(61_000.0, 1000.0), &[]),
            ]),
            ways(&[
                (
                    10,
                    &[1, 2, 100],
                    &[("highway", "tertiary"), ("name", "Long Road")],
                ),
                (11, &[5, 6], &[("highway", "track")]),
                (12, &[100, 101], &[("highway", "primary")]),
                (13, &[1, 2, 3, 4, 1], &[("building", "yes")]),
                (14, &[1, 3], &[("railway", "rail"), ("bridge", "yes")]),
                (15, &[1, 2, 3, 4, 1], &[]),
                (16, &[1, 2], &[("power", "line")]),
            ]),
            relations(&[(20, &[15], &[("historic", "castle"), ("name", "Keep")])]),
        ]
        .concat()
    }

    #[test]
    fn a_tile_gets_its_own_roads_shapes_bridges_and_landmarks() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(FILE);
        std::fs::write(&file, small_map()).unwrap();
        let further = TileId::new(TILE.tx + 3, TILE.ty);
        let found = cut(&file, &[TILE, further].into()).unwrap();

        let tile = &found[&TILE];
        let roads: Vec<_> = tile.roads.iter().map(|w| w.id).collect();
        assert_eq!(
            roads,
            [10, 11],
            "one passes through, one crosses the corner"
        );
        assert_eq!(tile.roads[0].geometry.len(), 3, "a road comes whole");
        assert_eq!(tile.roads[0].tags["name"], "Long Road");
        let [lon, lat] = tile.roads[0].geometry[0];
        let (e, n) = wgs84_to_bng(lat, lon).unwrap();
        assert!((e - 321_000.0).abs() < 0.1 && (n - 501_000.0).abs() < 0.1);

        assert_eq!(tile.overlays["features"].as_array().unwrap().len(), 1);
        assert_eq!(tile.rail_bridges.len(), 1);
        let said: Vec<_> = tile
            .landmarks
            .iter()
            .map(|l| (&*l.name, &*l.kind))
            .collect();
        assert_eq!(said, [("Nook", "village"), ("Keep", "sight")]);

        let roads: Vec<_> = found[&further].roads.iter().map(|w| w.id).collect();
        assert_eq!(roads, [10], "with no point of its own there");
        assert!(found[&further].landmarks.is_empty());
    }

    #[tokio::test]
    async fn only_what_a_tile_lacks_is_filled_in() {
        let dir = tempfile::tempdir().unwrap();
        let cache = AreaCache::open(dir.path()).unwrap();
        let tiles = BTreeSet::from([TILE]);
        assert!(needs_download(&cache, &tiles));
        std::fs::write(dir.path().join(FILE), small_map()).unwrap();
        assert!(!needs_download(&cache, &tiles));

        cache.put_roads(TILE, &[]).unwrap();
        fill(&cache, &tiles, false, &mut |_| {}).await.unwrap();
        assert!(cache.cached_roads(TILE).unwrap().unwrap().is_empty());
        assert_eq!(cache.cached_landmarks(TILE).unwrap().unwrap().len(), 2);
        // The file is new, so asking again cuts afresh and downloads nothing.
        fill(&cache, &tiles, true, &mut |_| {}).await.unwrap();
        assert_eq!(cache.cached_roads(TILE).unwrap().unwrap().len(), 2);
        // With nothing lacking the map is not even needed.
        assert!(kept(&cache).unwrap().whole);
        remove(&cache).await.unwrap();
        assert_eq!(kept(&cache), None);
        fill(&cache, &tiles, false, &mut |_| {}).await.unwrap();
    }

    #[test]
    fn a_damaged_map_says_which_file_to_delete() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(FILE);
        let map = small_map();
        std::fs::write(&file, &map[..map.len() - 20]).unwrap();
        let err = cut(&file, &[TILE].into()).err().unwrap();
        assert!(err.to_string().contains(FILE), "{err}");
    }

    /// A server of `map` that hangs up after `most` bytes of each answer, and
    /// the ranges it was asked for.
    async fn server(
        map: &'static [u8],
        most: usize,
    ) -> (String, std::sync::Arc<std::sync::Mutex<Vec<Option<usize>>>>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/map", listener.local_addr().unwrap());
        let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let log = asked.clone();
        tokio::spawn(async move {
            while let Ok((mut conn, _)) = listener.accept().await {
                let mut request = Vec::new();
                while !request.ends_with(b"\r\n\r\n") {
                    if conn.read_buf(&mut request).await.unwrap_or(0) == 0 {
                        break;
                    }
                }
                let request = String::from_utf8_lossy(&request).to_lowercase();
                let from = request
                    .split_once("range: bytes=")
                    .and_then(|(_, r)| r.split_once('-')?.0.parse().ok());
                log.lock().unwrap().push(from);
                let rest = &map[from.unwrap_or(0)..];
                let head = match from {
                    None => "HTTP/1.1 200 OK\r\n".to_owned(),
                    Some(from) => format!(
                        "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {from}-{}/{}\r\n",
                        map.len() - 1,
                        map.len()
                    ),
                };
                let head = format!("{head}Content-Length: {}\r\n\r\n", rest.len());
                let _ = conn.write_all(head.as_bytes()).await;
                let _ = conn.write_all(&rest[..rest.len().min(most)]).await;
            }
        });
        (url, asked)
    }

    #[tokio::test]
    async fn a_download_cut_off_carries_on_from_there() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(FILE);
        let map: &'static [u8] = (0..=255).cycle().take(2500).collect::<Vec<u8>>().leak();
        let (url, asked) = server(map, 1000).await;
        let mut last = None;
        download(&url, &file, &[0], &mut |p| last = Some(p.stage))
            .await
            .unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), map);
        assert_eq!(*asked.lock().unwrap(), [None, Some(1000), Some(2000)]);
        assert_eq!(last, Some("england"));
        // Nothing half done is left lying about.
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[tokio::test]
    async fn gives_up_plainly_when_nothing_comes() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(FILE);
        let (url, asked) = server(b"map", 0).await;
        let err = download(&url, &file, &[0, 0], &mut |_| {}).await;
        assert!(matches!(err, Err(DataError::MapUnreachable)), "{err:?}");
        assert_eq!(asked.lock().unwrap().len(), 3);
        assert!(!file.exists());
    }
}
