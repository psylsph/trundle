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

use std::collections::VecDeque;
use std::path::PathBuf;

use image::{ImageBuffer, ImageEncoder, codecs::png::PngEncoder};

use crate::cache::AreaCache;
use crate::coords::{bng_to_wgs84, wgs84_to_bng};
use crate::dtm::DtmGrid;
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
pub const REVISION: u32 = 2;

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
/// so that no gap ends in a cliff. `grid` is 256 × 256.
fn fill_gaps(grid: &mut [f64]) {
    let mut edge: VecDeque<usize> = (0..grid.len()).filter(|&i| grid[i].is_finite()).collect();
    if edge.len() == grid.len() {
        return;
    }
    while let Some(i) = edge.pop_front() {
        let (x, y) = (i % 256, i / 256);
        let next = [
            (x > 0).then(|| i - 1),
            (x < 255).then(|| i + 1),
            (y > 0).then(|| i - 256),
            (y < 255).then(|| i + 256),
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
fn dtm_file(cache: &AreaCache, entry: &crate::cache::CatalogEntry) -> PathBuf {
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

/// Render `bbox` into a terrarium tile pyramid from the cached DTM blocks.
pub fn render(cache: &AreaCache, bbox: &Bbox, max_zoom: u8) -> Result<DemTileset, DataError> {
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

    // Opened when first needed; `None` inside for one that cannot be read.
    let mut grids: Vec<Option<Option<DtmGrid>>> = rasters.iter().map(|_| None).collect();
    let mut tiles = Vec::new();
    for zoom in min_zoom..=max_zoom {
        // Tile indices shrink by two per zoom level down from the top.
        let scale = 1u32 << (max_zoom - zoom);
        for x in (x0 / scale)..=(x1 / scale) {
            for y in (y0 / scale)..=(y1 / scale) {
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
                .map_err(|e| dem_err(e.to_string()))?;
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
                let here: Vec<usize> = (0..rasters.len())
                    .filter(|&i| rasters[i].1.intersects(&tile_box))
                    .collect();
                let mut grid = vec![f64::NAN; 256 * 256];
                for (py, row) in grid.chunks_mut(256).enumerate() {
                    let lat = row_to_lat(f64::from(y) + (py as f64 + 0.5) / 256.0, zoom);
                    for (px, cell) in row.iter_mut().enumerate() {
                        // Each pixel by itself: tiles lie at an angle to the
                        // National Grid, so stepping along it misplaces them.
                        let lon = west + (px as f64 + 0.5) / 256.0 * (east - west);
                        let Ok((easting, northing)) = wgs84_to_bng(lat, lon) else {
                            continue;
                        };
                        for &i in &here {
                            let (path, bbox) = &rasters[i];
                            if !bbox.contains(easting, northing) {
                                continue;
                            }
                            let grid = grids[i].get_or_insert_with(|| DtmGrid::open(path).ok());
                            let Some(dtm) = grid else { continue };
                            if let Ok(Some(elev)) = dtm.sample_bng(easting, northing) {
                                *cell = elev;
                                break;
                            }
                        }
                        if cell.is_finite() {
                            continue;
                        }
                        // Off the map: carry its edge outwards. Going by place,
                        // not by tile, makes neighbouring tiles agree.
                        let Some((i, [e, n])) = nearest_edge(&rasters, easting, northing) else {
                            continue;
                        };
                        let grid =
                            grids[i].get_or_insert_with(|| DtmGrid::open(&rasters[i].0).ok());
                        if let Some(dtm) = grid
                            && let Ok(Some(elev)) = dtm.sample_bng(e, n)
                        {
                            *cell = elev;
                        }
                    }
                }
                if grid.iter().all(|v| !v.is_finite()) {
                    continue; // No DTM here at all; MapLibre keeps it flat.
                }
                fill_gaps(&mut grid);
                let png = png_of(&grid);
                tiles.push(DemTile { zoom, x, y, png });
            }
        }
    }
    Ok(DemTileset {
        min_zoom,
        max_zoom,
        tiles,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::ElevationRaster;
    use std::io::Cursor;
    use tiff::encoder::{TiffEncoder, colortype::Gray32Float};
    use tiff::tags::Tag;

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

        let set = render(&cache, &bbox, 15).unwrap();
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
        let set = render(&cache, &wide, 15).unwrap();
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
        fill_gaps(&mut grid);
        for y in [0, 100, 255] {
            assert_eq!(grid[y * 256 + 127], y as f64);
            assert!((grid[y * 256 + 255] - y as f64).abs() <= 128.0);
            assert!((grid[y * 256 + 128] - y as f64).abs() < 1.5);
        }
        assert!(grid.iter().all(|v| v.is_finite()));
    }
}
