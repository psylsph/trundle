//! Terrain tiles for the pitched 3D map — Stage B of implementation-plan §8.
//!
//! Renders the DTM rasters already in the [`AreaCache`] into Mapbox
//! "terrarium" PNG tiles, the format MapLibre's `raster-dem` terrain source
//! reads. Everything stays local: no cloud service, no extra download — the
//! same EA LIDAR blocks the road elevations come from.
//!
//! Tiles are 256 px squares. A tile's elevation grid is sampled from whichever
//! cached DTM blocks cover it; gaps (outside LIDAR coverage) take the height of
//! the nearest ground that is known, and a tile with no data at all is left
//! out — MapLibre renders missing tiles as flat ground.
//!
//! The ground is then levelled to each road (see [`level_roads`]): a tile has a
//! height every few metres, too coarse for the gap where a road goes under a
//! railway, which would leave the bank standing across it.

use std::collections::VecDeque;
use std::path::PathBuf;

use ride_core::area::AreaPack;

use image::{ImageBuffer, ImageEncoder, codecs::png::PngEncoder};

use crate::cache::AreaCache;
use crate::coords::{bng_to_wgs84, wgs84_to_bng};
use crate::dtm::DtmGrid;
use crate::graphbuild::ElevationSource;
use crate::source::DataError;
use crate::tiles::Bbox;

/// One rendered tile: zoom, x, y and terrarium PNG bytes.
#[derive(Debug, Clone)]
pub struct DemTile {
    pub zoom: u8,
    pub x: u32,
    pub y: u32,
    pub png: Vec<u8>,
}

/// A tile pyramid ready to write out.
#[derive(Debug)]
pub struct DemTileset {
    /// Lowest zoom rendered; MapLibre upsamples from here.
    pub min_zoom: u8,
    /// Highest zoom rendered.
    pub max_zoom: u8,
    pub tiles: Vec<DemTile>,
}

/// Deepest zoom worth rendering for an area of this span: small areas get
/// sharper terrain, big ones stay a sane tile count.
pub fn max_zoom_for(span_m: f64) -> u8 {
    // 16 is ~1.5 m/px at English latitudes: the DTM's own resolution, so the
    // pitched map and first-person view show real relief instead of a blur.
    if span_m <= 12_000.0 { 16 } else { 14 }
}

/// Terrarium ("mapbox") encoding: `elev = (r * 256 + g + b / 256) - 32768`.
fn terrarium(elev: f64) -> [u8; 3] {
    let v = (elev + 32_768.0).clamp(0.0, 65_535.99);
    let r = (v / 256.0).floor().clamp(0.0, 255.0);
    let g = (v.floor() - r * 256.0).clamp(0.0, 255.0);
    let b = ((v - v.floor()) * 256.0).floor().clamp(0.0, 255.0);
    [r as u8, g as u8, b as u8]
}

/// Decode a terrarium triple back to metres (tests and sanity checks).
#[allow(dead_code)]
pub fn from_terrarium(rgb: [u8; 3]) -> f64 {
    f64::from(rgb[0]) * 256.0 + f64::from(rgb[1]) + f64::from(rgb[2]) / 256.0 - 32_768.0
}

/// How tiles are drawn. Goes up whenever that changes, so that a set drawn by
/// an earlier version is not used again.
pub const REVISION: u32 = 4;

/// Latitude of a (fractional) Web Mercator tile row, degrees.
fn row_to_lat(row: f64, zoom: u8) -> f64 {
    let lambda = std::f64::consts::PI * (1.0 - 2.0 * row / f64::from(1u32 << zoom));
    lambda.sinh().atan().to_degrees()
}

/// WGS84 bounds of one Web Mercator tile, degrees.
fn tile_bounds(zoom: u8, x: u32, y: u32) -> (f64, f64, f64, f64) {
    let n = (1u32 << zoom) as f64;
    let west = f64::from(x) / n * 360.0 - 180.0;
    let east = f64::from(x + 1) / n * 360.0 - 180.0;
    let lat = |row: u32| row_to_lat(f64::from(row), zoom);
    (west, lat(y + 1), east, lat(y))
}

fn lng_to_x(lon: f64, zoom: u8) -> u32 {
    let n = (1u32 << zoom) as f64;
    (((lon + 180.0) / 360.0) * n).floor().clamp(0.0, n - 1.0) as u32
}

fn lat_to_y(lat: f64, zoom: u8) -> u32 {
    let n = (1u32 << zoom) as f64;
    let rad = lat.to_radians();
    let y = (1.0 - rad.tan().asinh() / std::f64::consts::PI) / 2.0 * n;
    y.floor().clamp(0.0, n - 1.0) as u32
}

/// Give every gap (NaN) the height of the nearest known cell, working outwards,
/// so that no gap ends in a cliff. `grid` has rows of `across` cells.
pub(crate) fn fill_gaps(grid: &mut [f64], across: usize) {
    let mut edge: VecDeque<usize> = (0..grid.len()).filter(|&i| grid[i].is_finite()).collect();
    if edge.len() == grid.len() {
        return;
    }
    while let Some(i) = edge.pop_front() {
        let (x, y) = (i % across, i / across);
        let next = [
            (x > 0).then(|| i - 1),
            (x + 1 < across).then(|| i + 1),
            (y > 0).then(|| i - across),
            (i + across < grid.len()).then(|| i + across),
        ];
        for n in next.into_iter().flatten() {
            if !grid[n].is_finite() {
                grid[n] = grid[i];
                edge.push_back(n);
            }
        }
    }
}

/// `grid` is 256 × 256 elevations in metres, row 0 north, with no gaps.
fn png_of(grid: &[f64]) -> Vec<u8> {
    let img = ImageBuffer::from_fn(256, 256, |x, y| {
        let [r, g, b] = terrarium(grid[y as usize * 256 + x as usize]);
        image::Rgba([r, g, b, 255])
    });
    let mut out = Vec::new();
    PngEncoder::new(&mut out)
        .write_image(img.as_raw(), 256, 256, image::ExtendedColorType::Rgba8)
        .expect("PNG encoding cannot fail into a Vec");
    out
}

/// The cached DTM file a catalogue row points at.
pub(crate) fn dtm_file(cache: &AreaCache, entry: &crate::cache::CatalogEntry) -> PathBuf {
    let name = format!(
        "dtm_{:.0}_{:.0}_{:.0}.tif",
        entry.bbox.min_e,
        entry.bbox.min_n,
        entry.bbox.width()
    );
    cache.root().join(entry.tile.to_string()).join(name)
}

/// The raster closest to a place outside all of them, and the place just
/// inside it that is nearest. `None` where a raster covers the place.
fn nearest_edge(rasters: &[(PathBuf, Bbox)], e: f64, n: f64) -> Option<(usize, [f64; 2])> {
    let inside = |v: f64, lo: f64, hi: f64| v.clamp(lo + 1.0, hi - 1.0);
    let (d, i, place) = rasters
        .iter()
        .enumerate()
        .map(|(i, (_, b))| {
            let place = [inside(e, b.min_e, b.max_e), inside(n, b.min_n, b.max_n)];
            ((place[0] - e).hypot(place[1] - n), i, place)
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))?;
    (d > 0.0).then_some((i, place))
}

/// Heights from every cached raster, for a few places at a time.
pub struct Ground {
    rasters: Vec<(PathBuf, Bbox)>,
    grids: Vec<Option<Option<DtmGrid>>>,
    /// Those open, the last used first.
    open: VecDeque<usize>,
}

/// Rasters [`Ground`] keeps open: each holds many megabytes, and a long ride
/// crosses dozens.
const KEPT_OPEN: usize = 9;

impl ElevationSource for Ground {
    fn sample(&mut self, e: f64, n: f64) -> Option<f64> {
        self.at(e, n)
    }
}

impl Ground {
    pub fn open(cache: &AreaCache) -> Result<Self, DataError> {
        let rasters: Vec<_> = cache
            .catalogue()?
            .into_iter()
            .map(|entry| (dtm_file(cache, &entry), entry.bbox))
            .collect();
        let grids = rasters.iter().map(|_| None).collect();
        Ok(Ground {
            rasters,
            grids,
            open: VecDeque::new(),
        })
    }

    /// `None` where there is no raster, or no reading.
    pub fn at(&mut self, e: f64, n: f64) -> Option<f64> {
        for i in 0..self.rasters.len() {
            if self.rasters[i].1.contains(e, n)
                && let Some(grid) = self.grid(i)
                && let Ok(Some(height)) = grid.sample_bng(e, n)
            {
                return Some(height);
            }
        }
        None
    }

    fn grid(&mut self, i: usize) -> Option<&mut DtmGrid> {
        if self.open.front() != Some(&i) {
            self.open.retain(|&k| k != i);
            self.open.push_front(i);
            if self.open.len() > KEPT_OPEN
                && let Some(old) = self.open.pop_back()
            {
                self.grids[old] = None;
            }
        }
        let path = &self.rasters[i].0;
        self.grids[i]
            .get_or_insert_with(|| DtmGrid::open(path).ok())
            .as_mut()
    }

    /// As [`at`](Self::at), and just off the map the height at its edge, so
    /// that the land does not end in a cliff.
    pub fn at_or_beside(&mut self, e: f64, n: f64) -> Option<f64> {
        self.at(e, n).or_else(|| {
            let (_, [x, y]) = nearest_edge(&self.rasters, e, n)?;
            ((x - e).hypot(y - n) < BESIDE_M).then(|| self.at(x, y))?
        })
    }
}

/// How far the edge of the map is carried outwards for [`Ground`].
const BESIDE_M: f64 = 3000.0;

/// Half a road and its verge, metres.
const VERGE_M: f64 = 4.0;
/// From the edge of the levelled strip to untouched ground, metres.
const BLEND_M: f64 = 12.0;
/// A tunnel longer than this goes through a hill, which stays where it is; a
/// shorter one is an underpass.
pub(crate) const UNDERPASS_M: f64 = 60.0;
/// What a bridge counts for against a road beneath it, which must stay open.
const BRIDGE_WEIGHT: f64 = 0.01;

/// A straight piece of road: its ends in BNG metres and in Web Mercator (the
/// whole world being 0..1), their heights, and what it counts for.
struct Span {
    bng: [[f64; 2]; 2],
    world: [[f64; 2]; 2],
    elev: [f64; 2],
    weight: f64,
}

fn road_spans(area: &AreaPack) -> Vec<Span> {
    let mut spans = Vec::new();
    for id in 0..area.graph.segment_count() as u32 {
        let (Some(seg), Some(profile)) = (area.graph.segment(id), area.profile(id)) else {
            continue;
        };
        if seg.tags.tunnel && seg.length_m() > UNDERPASS_M {
            continue;
        }
        let weight = if seg.tags.bridge { BRIDGE_WEIGHT } else { 1.0 };
        let mut before: Option<([f64; 2], [f64; 2], f64)> = None;
        for (&p, &elev) in seg.points.iter().zip(&profile.elev_m) {
            let here = match bng_to_wgs84(p[0], p[1]) {
                Ok((lat, lon)) if elev.is_finite() => Some((p, world(lat, lon), elev)),
                _ => None,
            };
            if let (Some(a), Some(b)) = (before, here) {
                spans.push(Span {
                    bng: [a.0, b.0],
                    world: [a.1, b.1],
                    elev: [a.2, b.2],
                    weight,
                });
            }
            before = here;
        }
    }
    spans
}

/// Web Mercator, the whole world being 0..1 from the north-west corner.
fn world(lat: f64, lon: f64) -> [f64; 2] {
    let y = lat.to_radians().tan().asinh() / std::f64::consts::PI;
    [(lon + 180.0) / 360.0, (1.0 - y) / 2.0]
}

/// Distance from `p` to the line `a`–`b`, and how far along it, 0..1.
fn to_line(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> (f64, f64) {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0.0 {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    ((a[0] + t * dx - p[0]).hypot(a[1] + t * dy - p[1]), t)
}

/// Give the ground on and beside every road the road's own height, easing back
/// to the ground as it was. `places` are the cells' BNG coordinates.
fn level_roads(grid: &mut [f64], places: &[[f64; 2]], spans: &[Span], tile: (u8, u32, u32)) {
    let (zoom, x, y) = tile;
    let cell_m = (places[1][0] - places[0][0]).hypot(places[1][1] - places[0][1]);
    // Heights are read between cells, so every cell round the road has to be
    // level for the road itself to be.
    let level = VERGE_M + cell_m * std::f64::consts::SQRT_2;
    let reach = level + BLEND_M.max(cell_m);
    let margin = reach / cell_m + 1.0;
    let n = f64::from(1u32 << zoom);
    let pixel = |w: [f64; 2]| {
        [
            (w[0] * n - f64::from(x)) * 256.0,
            (w[1] * n - f64::from(y)) * 256.0,
        ]
    };

    // Per cell: the strongest pull, and the weighted heights.
    let mut pull = vec![(0.0f64, 0.0f64, 0.0f64); grid.len()];
    for span in spans {
        let (a, b) = (pixel(span.world[0]), pixel(span.world[1]));
        let (x_lo, x_hi) = (a[0].min(b[0]) - margin, a[0].max(b[0]) + margin);
        let (y_lo, y_hi) = (a[1].min(b[1]) - margin, a[1].max(b[1]) + margin);
        if x_hi < 0.0 || y_hi < 0.0 || x_lo >= 256.0 || y_lo >= 256.0 {
            continue;
        }
        for row in y_lo.max(0.0) as usize..=y_hi.min(255.0) as usize {
            for col in x_lo.max(0.0) as usize..=x_hi.min(255.0) as usize {
                let i = row * 256 + col;
                let (d, t) = to_line(places[i], span.bng[0], span.bng[1]);
                if d >= reach {
                    continue;
                }
                let s = ((reach - d) / (reach - level)).min(1.0);
                let ease = s * s * (3.0 - 2.0 * s);
                // The nearest road counts most, changing smoothly to the next.
                let w = span.weight * ease / (d * d + 1.0).powi(2);
                let cell = &mut pull[i];
                cell.0 = cell.0.max(ease);
                cell.1 += w;
                cell.2 += w * (span.elev[0] + t * (span.elev[1] - span.elev[0]));
            }
        }
    }
    for (height, (ease, weight, sum)) in grid.iter_mut().zip(pull) {
        if weight > 0.0 {
            *height += ease * (sum / weight - *height);
        }
    }
}

/// Tiles are drawn on this many threads at most; each needs its own copy of
/// the ground it is drawing.
const MAX_PAINTERS: usize = 6;

/// Draws tiles one after another, keeping open the rasters it needs.
struct Painter<'a> {
    rasters: &'a [(PathBuf, Bbox)],
    spans: &'a [Span],
    /// Opened when first needed; `None` inside for one that cannot be read.
    grids: Vec<Option<Option<DtmGrid>>>,
    /// Which were used in this tile.
    used: Vec<bool>,
}

impl<'a> Painter<'a> {
    fn new(rasters: &'a [(PathBuf, Bbox)], spans: &'a [Span]) -> Self {
        Painter {
            rasters,
            spans,
            grids: rasters.iter().map(|_| None).collect(),
            used: vec![false; rasters.len()],
        }
    }

    fn sample(&mut self, i: usize, e: f64, n: f64) -> Option<f64> {
        self.used[i] = true;
        let path = &self.rasters[i].0;
        let grid = self.grids[i].get_or_insert_with(|| DtmGrid::open(path).ok());
        grid.as_mut()?.sample_bng(e, n).ok()?
    }

    /// Each raster holds many megabytes: let go of those now behind us.
    fn next_tile(&mut self) {
        for (grid, used) in self.grids.iter_mut().zip(&mut self.used) {
            if !std::mem::take(used) {
                *grid = None;
            }
        }
    }

    fn draw(&mut self, (zoom, x, y): (u8, u32, u32)) -> Result<Option<DemTile>, DataError> {
        let (west, south, east, north) = tile_bounds(zoom, x, y);
        // The tile box in BNG: corners transformed, then axis-aligned.
        let box_pts = [
            wgs84_to_bng(south, west),
            wgs84_to_bng(north, west),
            wgs84_to_bng(south, east),
            wgs84_to_bng(north, east),
        ]
        .into_iter()
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| DataError::Dem {
            message: e.to_string(),
        })?;
        let box_pts: Vec<(f64, f64)> = box_pts;
        let (min_e, min_n) = box_pts.iter().fold((f64::INFINITY, f64::INFINITY), |a, p| {
            (a.0.min(p.0), a.1.min(p.1))
        });
        let (max_e, max_n) = box_pts
            .iter()
            .fold((f64::NEG_INFINITY, f64::NEG_INFINITY), |a, p| {
                (a.0.max(p.0), a.1.max(p.1))
            });
        let tile_box = Bbox::new(min_e, min_n, max_e, max_n);
        let here: Vec<usize> = (0..self.rasters.len())
            .filter(|&i| self.rasters[i].1.intersects(&tile_box))
            .collect();
        let mut grid = vec![f64::NAN; 256 * 256];
        let mut places = vec![[f64::NAN; 2]; 256 * 256];
        for (py, row) in grid.chunks_mut(256).enumerate() {
            let lat = row_to_lat(f64::from(y) + (py as f64 + 0.5) / 256.0, zoom);
            for (px, cell) in row.iter_mut().enumerate() {
                // Each pixel by itself: tiles lie at an angle to the
                // National Grid, so stepping along it misplaces them.
                let lon = west + (px as f64 + 0.5) / 256.0 * (east - west);
                let Ok((easting, northing)) = wgs84_to_bng(lat, lon) else {
                    continue;
                };
                places[py * 256 + px] = [easting, northing];
                for &i in &here {
                    if !self.rasters[i].1.contains(easting, northing) {
                        continue;
                    }
                    if let Some(elev) = self.sample(i, easting, northing) {
                        *cell = elev;
                        break;
                    }
                }
                if cell.is_finite() {
                    continue;
                }
                // Off the map: carry its edge outwards. Going by place,
                // not by tile, makes neighbouring tiles agree.
                let Some((i, [e, n])) = nearest_edge(self.rasters, easting, northing) else {
                    continue;
                };
                if let Some(elev) = self.sample(i, e, n) {
                    *cell = elev;
                }
            }
        }
        if grid.iter().all(|v| !v.is_finite()) {
            return Ok(None); // No DTM here at all; MapLibre keeps it flat.
        }
        fill_gaps(&mut grid, 256);
        level_roads(&mut grid, &places, self.spans, (zoom, x, y));
        let png = png_of(&grid);
        Ok(Some(DemTile { zoom, x, y, png }))
    }
}

/// Ground this far from any raster is not drawn: a long route's map is a thin
/// strip in a wide box. The corners of the box round a 10 km circle are nearer.
const DRAWN_M: f64 = 5000.0;

fn any_near(rasters: &[(PathBuf, Bbox)], (zoom, x, y): (u8, u32, u32)) -> bool {
    let (west, south, east, north) = tile_bounds(zoom, x, y);
    let (Ok(a), Ok(b)) = (wgs84_to_bng(south, west), wgs84_to_bng(north, east)) else {
        return true;
    };
    let tile = Bbox::new(a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1));
    let near = tile.expanded(DRAWN_M);
    rasters.iter().any(|(_, r)| r.intersects(&near))
}

/// Render `bbox` into a terrarium tile pyramid from the cached DTM blocks,
/// with the ground levelled to the roads of `area`.
pub fn render(
    cache: &AreaCache,
    bbox: &Bbox,
    max_zoom: u8,
    area: &AreaPack,
) -> Result<DemTileset, DataError> {
    let dem_err = |message: String| DataError::Dem { message };
    let min_zoom = max_zoom.saturating_sub(2);

    // The area in WGS84, to find the tiles that cover it.
    let corners = [
        bng_to_wgs84(bbox.min_e, bbox.min_n),
        bng_to_wgs84(bbox.max_e, bbox.min_n),
        bng_to_wgs84(bbox.min_e, bbox.max_n),
        bng_to_wgs84(bbox.max_e, bbox.max_n),
    ]
    .into_iter()
    .collect::<Result<Vec<_>, _>>()
    .map_err(|e| dem_err(e.to_string()))?;
    let mut w = f64::INFINITY;
    let mut s = f64::INFINITY;
    let mut e = f64::NEG_INFINITY;
    let mut n = f64::NEG_INFINITY;
    for &(lat, lon) in &corners {
        w = w.min(lon);
        e = e.max(lon);
        s = s.min(lat);
        n = n.max(lat);
    }
    let x0 = lng_to_x(w, max_zoom);
    let x1 = lng_to_x(e, max_zoom);
    let y0 = lat_to_y(n, max_zoom);
    let y1 = lat_to_y(s, max_zoom);

    // Cached rasters overlapping the area, biggest first.
    let mut rasters: Vec<(PathBuf, Bbox)> = cache
        .catalogue()
        .map_err(|e| dem_err(e.to_string()))?
        .into_iter()
        .filter(|entry| entry.bbox.intersects(bbox))
        .map(|entry| (dtm_file(cache, &entry), entry.bbox))
        .collect();
    rasters.sort_by(|a, b| {
        let area_a = (a.1.max_e - a.1.min_e) * (a.1.max_n - a.1.min_n);
        let area_b = (b.1.max_e - b.1.min_e) * (b.1.max_n - b.1.min_n);
        area_b.total_cmp(&area_a)
    });

    let spans = road_spans(area);
    // Column by column, so that neighbours share their rasters.
    let mut wanted = Vec::new();
    for zoom in min_zoom..=max_zoom {
        // Tile indices shrink by two per zoom level down from the top.
        let scale = 1u32 << (max_zoom - zoom);
        for x in (x0 / scale)..=(x1 / scale) {
            let column = ((y0 / scale)..=(y1 / scale)).map(|y| (zoom, x, y));
            wanted.extend(column.filter(|&tile| any_near(&rasters, tile)));
        }
    }
    // The rider is waiting, but the ride needs a core or two as well.
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    let share = wanted
        .len()
        .div_ceil((cores / 2).clamp(1, MAX_PAINTERS))
        .max(1);
    let parts = std::thread::scope(|scope| {
        let painters: Vec<_> = wanted
            .chunks(share)
            .map(|part| {
                let mut painter = Painter::new(&rasters, &spans);
                scope.spawn(move || {
                    let mut tiles = Vec::new();
                    for &tile in part {
                        tiles.extend(painter.draw(tile)?);
                        painter.next_tile();
                    }
                    Ok(tiles)
                })
            })
            .collect();
        painters
            .into_iter()
            .map(|p| {
                p.join()
                    .unwrap_or_else(|_| Err(dem_err("drawing the ground failed".into())))
            })
            .collect::<Result<Vec<Vec<DemTile>>, DataError>>()
    })?;
    Ok(DemTileset {
        min_zoom,
        max_zoom,
        tiles: parts.into_iter().flatten().collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::ElevationRaster;
    use ride_core::area::SegmentProfile;
    use ride_core::graph::{Graph, Segment, SegmentTags};
    use std::io::Cursor;
    use tiff::encoder::{TiffEncoder, colortype::Gray32Float};
    use tiff::tags::Tag;

    #[test]
    fn the_ground_keeps_few_rasters_open() {
        let tmp = tempfile::tempdir().unwrap();
        let cache = AreaCache::open(tmp.path()).unwrap();
        let rasters = (0..30)
            .map(|i| {
                let e = 400_000.0 + 100.0 * f64::from(i);
                (PathBuf::from("none"), Bbox::new(e, 0.0, e + 100.0, 100.0))
            })
            .collect::<Vec<_>>();
        let mut ground = Ground::open(&cache).unwrap();
        ground.grids = rasters.iter().map(|_| None).collect();
        ground.rasters = rasters;
        for i in 0..30 {
            ground.at(400_050.0 + 100.0 * f64::from(i), 50.0);
        }
        let open = |g: &Ground| {
            (0..30)
                .filter(|&i| g.grids[i].is_some())
                .collect::<Vec<_>>()
        };
        assert_eq!(open(&ground), (21..30).collect::<Vec<_>>());
        // Going back to one keeps it, not the one opened after it.
        ground.at(402_150.0, 50.0);
        ground.at(400_050.0, 50.0);
        assert!(open(&ground).contains(&21) && !open(&ground).contains(&22));
    }

    #[test]
    fn ground_far_from_any_raster_is_not_drawn() {
        let raster = |e: f64| {
            (
                PathBuf::new(),
                Bbox::new(e, 100_000.0, e + 2500.0, 102_500.0),
            )
        };
        let (lat, lon) = bng_to_wgs84(440_000.0, 101_000.0).unwrap();
        let tile = (14, lng_to_x(lon, 14), lat_to_y(lat, 14));
        assert!(any_near(&[raster(400_000.0), raster(434_000.0)], tile));
        assert!(!any_near(&[raster(400_000.0), raster(460_000.0)], tile));
    }

    #[test]
    fn terrarium_round_trips() {
        for elev in [-12.5, 0.0, 123.45, 500.0, 1_234.99] {
            let rgb = terrarium(elev);
            let back = from_terrarium(rgb);
            assert!((back - elev).abs() < 0.02, "{elev} came back {back}");
        }
    }

    #[test]
    fn zoom_zero_tile_is_the_world() {
        let (w, s, e, n) = tile_bounds(0, 0, 0);
        assert!((w + 180.0).abs() < 1e-9);
        assert!((e - 180.0).abs() < 1e-9);
        assert!(n > 84.0 && s < -84.0);
    }

    /// A 4 m GeoTIFF of `bbox` (512 px covers 2048 m).
    fn tiff(bbox: &Bbox, height: impl Fn(f64, f64) -> f64) -> Vec<u8> {
        let side = 512u32;
        let data: Vec<f32> = (0..side * side)
            .map(|i| {
                let (col, row) = (f64::from(i % side), f64::from(i / side));
                let e = bbox.min_e + (col + 0.5) * 4.0;
                let n = bbox.max_n - (row + 0.5) * 4.0;
                height(e, n) as f32
            })
            .collect();
        let mut out = Cursor::new(Vec::new());
        {
            let mut enc = TiffEncoder::new(&mut out).unwrap();
            let mut img = enc.new_image::<Gray32Float>(side, side).unwrap();
            img.encoder()
                .write_tag(Tag::ModelPixelScaleTag, &[4.0f64, 4.0, 0.0][..])
                .unwrap();
            img.encoder()
                .write_tag(
                    Tag::ModelTiepointTag,
                    &[0.0f64, 0.0, 0.0, bbox.min_e, bbox.max_n, 0.0][..],
                )
                .unwrap();
            img.write_data(&data).unwrap();
        }
        out.into_inner()
    }

    fn heights(tile: &DemTile) -> Vec<f64> {
        image::load(Cursor::new(&tile.png), image::ImageFormat::Png)
            .unwrap()
            .to_rgba8()
            .pixels()
            .map(|p| from_terrarium([p[0], p[1], p[2]]))
            .collect()
    }

    /// A hillside: 5 m of climb per 100 m east, falling to the north.
    fn ground(e: f64, n: f64) -> f64 {
        500.0 + (e - 320_000.0) * 0.05 - (n - 500_000.0) * 0.08
    }

    #[test]
    fn every_pixel_has_the_height_of_its_own_place() {
        let tmp = tempfile::tempdir().unwrap();
        let cache = AreaCache::open(tmp.path()).unwrap();
        let bbox = Bbox::new(320_000.0, 500_000.0, 322_048.0, 502_048.0);
        let raster = ElevationRaster {
            bbox,
            tiff: tiff(&bbox, ground),
        };
        cache.put_dtm(&raster, "test").unwrap();

        let set = render(&cache, &bbox, 15, &no_roads()).unwrap();
        let mut checked = 0;
        for t in &set.tiles {
            let (west, _, east, _) = tile_bounds(t.zoom, t.x, t.y);
            for (i, height) in heights(t).into_iter().enumerate() {
                let (px, py) = ((i % 256) as f64 + 0.5, (i / 256) as f64 + 0.5);
                let lat = row_to_lat(f64::from(t.y) + py / 256.0, t.zoom);
                let (e, n) = wgs84_to_bng(lat, west + px / 256.0 * (east - west)).unwrap();
                // High and low ground alike: valleys used to be filled in up
                // to the tile's average, leaving steps between tiles.
                if bbox.contains(e, n) {
                    checked += 1;
                    let want = ground(e, n);
                    assert!((height - want).abs() < 0.5, "{height} for {want}");
                }
            }
        }
        assert!(checked > 100_000, "{checked}");
    }

    #[test]
    fn tiles_agree_where_they_meet_even_off_the_map() {
        let tmp = tempfile::tempdir().unwrap();
        let cache = AreaCache::open(tmp.path()).unwrap();
        let bbox = Bbox::new(320_000.0, 500_000.0, 322_048.0, 502_048.0);
        let raster = ElevationRaster {
            bbox,
            tiff: tiff(&bbox, ground),
        };
        cache.put_dtm(&raster, "test").unwrap();

        // Asked for more than there is.
        let wide = Bbox::new(318_500.0, 498_500.0, 323_500.0, 503_500.0);
        let set = render(&cache, &wide, 15, &no_roads()).unwrap();
        let of = |x, y| set.tiles.iter().find(|t| (t.zoom, t.x, t.y) == (15, x, y));
        let mut joins = 0;
        for t in set.tiles.iter().filter(|t| t.zoom == 15) {
            let Some(beside) = of(t.x + 1, t.y) else {
                continue;
            };
            joins += 1;
            let (left, right) = (heights(t), heights(beside));
            for row in 0..256 {
                let step = (left[row * 256 + 255] - right[row * 256]).abs();
                assert!(step < 1.0, "{step} m step");
            }
        }
        assert!(joins > 20, "{joins}");
    }

    fn no_roads() -> AreaPack {
        AreaPack::new(Graph::new(), Vec::new(), None).unwrap()
    }

    /// Straight roads given as ends, height and whether it is a bridge.
    fn roads(list: &[([f64; 2], [f64; 2], f64, bool)]) -> AreaPack {
        let mut graph = Graph::new();
        let mut profiles = Vec::new();
        for &(a, b, elev, bridge) in list {
            let (from, to) = (graph.add_node(a), graph.add_node(b));
            graph.add_segment(Segment {
                id: 0,
                from,
                to,
                points: vec![a, b],
                tags: SegmentTags {
                    bridge,
                    ..SegmentTags::default()
                },
            });
            profiles.push(SegmentProfile {
                elev_m: vec![elev; 2],
                grade_pct: vec![0.0; 2],
            });
        }
        graph.finish();
        AreaPack::new(graph, profiles, None).unwrap()
    }

    /// Lowest and highest drawn ground within `r` metres of a place, at the
    /// spacing the app uses for a normal map.
    fn drawn(set: &DemTileset, at: [f64; 2], r: f64) -> (f64, f64) {
        let mut out = (f64::INFINITY, f64::NEG_INFINITY);
        for t in set.tiles.iter().filter(|t| t.zoom == set.max_zoom) {
            let (west, _, east, _) = tile_bounds(t.zoom, t.x, t.y);
            for (i, h) in heights(t).into_iter().enumerate() {
                let lon = west + ((i % 256) as f64 + 0.5) / 256.0 * (east - west);
                let lat = row_to_lat(f64::from(t.y) + ((i / 256) as f64 + 0.5) / 256.0, t.zoom);
                let (e, n) = wgs84_to_bng(lat, lon).unwrap();
                if (e - at[0]).hypot(n - at[1]) < r {
                    out = (out.0.min(h), out.1.max(h));
                }
            }
        }
        assert!(out.0.is_finite(), "nothing drawn there");
        out
    }

    #[test]
    fn roads_pass_under_a_railway_and_over_a_cutting() {
        let tmp = tempfile::tempdir().unwrap();
        let cache = AreaCache::open(tmp.path()).unwrap();
        let bbox = Bbox::new(320_000.0, 500_000.0, 322_048.0, 502_048.0);
        // Level ground with a railway running north: on a bank, and further
        // east in a cutting.
        let railway = |e: f64, _: f64| match e {
            e if (e - 320_600.0).abs() < 15.0 => 108.0,
            e if (e - 321_400.0).abs() < 15.0 => 90.0,
            _ => 100.0,
        };
        let raster = ElevationRaster {
            bbox,
            tiff: tiff(&bbox, railway),
        };
        cache.put_dtm(&raster, "test").unwrap();
        let area = roads(&[
            ([320_300.0, 501_000.0], [320_900.0, 501_000.0], 100.0, false),
            ([321_350.0, 501_000.0], [321_450.0, 501_000.0], 100.0, true),
            // A bridge high above another road.
            ([321_000.0, 501_500.0], [321_200.0, 501_500.0], 100.0, false),
            ([321_100.0, 501_400.0], [321_100.0, 501_600.0], 107.0, true),
        ]);
        let set = render(&cache, &bbox, 14, &area).unwrap();

        // No bank across the road, and no drop under the bridge.
        for at in [[320_600.0, 501_000.0], [321_400.0, 501_000.0]] {
            let (low, high) = drawn(&set, at, 8.0);
            assert!(low > 99.9 && high < 100.1, "{low} to {high}");
        }
        // The road below a bridge stays open.
        assert!(drawn(&set, [321_100.0, 501_500.0], 5.0).1 < 101.0);
        // Away from the roads the railway is as it was.
        assert!(drawn(&set, [320_600.0, 501_060.0], 5.0).0 > 107.9);
        assert!(drawn(&set, [321_400.0, 501_060.0], 5.0).1 < 90.1);
    }

    #[test]
    fn a_gap_takes_the_height_beside_it() {
        // Known on the left half only: low at the top, high at the bottom.
        let mut grid: Vec<f64> = (0..256 * 256)
            .map(|i| {
                if i % 256 < 128 {
                    (i / 256) as f64
                } else {
                    f64::NAN
                }
            })
            .collect();
        fill_gaps(&mut grid, 256);
        for y in [0, 100, 255] {
            assert_eq!(grid[y * 256 + 127], y as f64);
            assert!((grid[y * 256 + 255] - y as f64).abs() <= 128.0);
            assert!((grid[y * 256 + 128] - y as f64).abs() < 1.5);
        }
        assert!(grid.iter().all(|v| v.is_finite()));
    }
}
