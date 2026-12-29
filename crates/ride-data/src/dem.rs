//! Terrain tiles for the pitched 3D map — Stage B of implementation-plan §8.
//!
//! Renders the DTM rasters already in the [`AreaCache`] into Mapbox
//! "terrarium" PNG tiles, the format MapLibre's `raster-dem` terrain source
//! reads. Everything stays local: no cloud service, no extra download — the
//! same EA LIDAR blocks the road elevations come from.
//!
//! Tiles are 256 px squares. A tile's elevation grid is sampled from whichever
//! cached DTM blocks cover it; gaps (outside LIDAR coverage) are filled with
//! the tile's mean, and a tile with no data at all is left out — MapLibre
//! renders missing tiles as flat ground.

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

/// WGS84 bounds of one Web Mercator tile, degrees.
fn tile_bounds(zoom: u8, x: u32, y: u32) -> (f64, f64, f64, f64) {
    let n = (1u32 << zoom) as f64;
    let west = f64::from(x) / n * 360.0 - 180.0;
    let east = f64::from(x + 1) / n * 360.0 - 180.0;
    let lat = |row: f64| {
        let lambda = std::f64::consts::PI - 2.0 * std::f64::consts::PI * row / n;
        lambda.sinh().atan().to_degrees()
    };
    (west, lat(y as f64 + 1.0), east, lat(y as f64))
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

fn png_of(grid: &[f64]) -> Vec<u8> {
    // `grid` is 256 × 256 (elevation metres, NaN for no data), row 0 north.
    let mean = {
        let vals: Vec<f64> = grid.iter().copied().filter(|v| v.is_finite()).collect();
        if vals.is_empty() {
            0.0
        } else {
            vals.iter().sum::<f64>() / vals.len() as f64
        }
    };
    let img = ImageBuffer::from_fn(256, 256, |x, y| {
        let elev = grid[y as usize * 256 + x as usize].max(mean);
        let [r, g, b] = terrarium(elev);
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
                let step_e = (max_e - min_e) / 256.0;
                let step_n = (max_n - min_n) / 256.0;

                let tile_box = Bbox::new(min_e, min_n, max_e, max_n);
                let here: Vec<usize> = (0..rasters.len())
                    .filter(|&i| rasters[i].1.intersects(&tile_box))
                    .collect();
                let mut grid = vec![f64::NAN; 256 * 256];
                for (py, row) in grid.chunks_mut(256).enumerate() {
                    let northing = max_n - (py as f64 + 0.5) * step_n;
                    for (px, cell) in row.iter_mut().enumerate() {
                        let easting = min_e + (px as f64 + 0.5) * step_e;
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
                    }
                }
                if grid.iter().all(|v| !v.is_finite()) {
                    continue; // No DTM here at all; MapLibre keeps it flat.
                }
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

    /// A 4 m GeoTIFF of `bbox` (512 px covers 2048 m), rising 5 m per 100 m
    /// eastward from 500 m.
    fn slope_tiff(bbox: &Bbox) -> Vec<u8> {
        let side = 512u32;
        let data: Vec<f32> = (0..side * side)
            .map(|i| (500.0 + f64::from(i % side) * 0.2) as f32)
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

    #[test]
    fn renders_terrarium_tiles_from_a_cached_raster() {
        let tmp = tempfile::tempdir().unwrap();
        let cache = AreaCache::open(tmp.path()).unwrap();
        let bbox = Bbox::new(320_000.0, 500_500.0, 322_000.0, 502_000.0);
        cache
            .put_dtm(
                &ElevationRaster {
                    bbox,
                    tiff: slope_tiff(&bbox),
                },
                "test",
            )
            .unwrap();

        let set = render(&cache, &bbox, 13).unwrap();
        assert!(!set.tiles.is_empty(), "expected tiles over the DTM");
        for t in &set.tiles {
            assert_eq!(&t.png[0..4], b"\x89PNG", "tile must be a PNG");
        }

        // The tile holding the bbox centre must read close to the synthetic
        // slope: 500 m rising 0.05 m per metre east. Sample the pixel that
        // corresponds to the bbox centre — the tile can be wider than the
        // DTM block, and the rest is mean-filled.
        let (lat, lon) = bng_to_wgs84(321_000.0, 501_250.0).unwrap();
        let x = lng_to_x(lon, 13);
        let y = lat_to_y(lat, 13);
        let tile = set
            .tiles
            .iter()
            .find(|t| t.zoom == 13 && t.x == x && t.y == y)
            .expect("a tile over the centre");
        let (tw, ts, te, tn) = tile_bounds(13, x, y);
        let corners = [
            wgs84_to_bng(ts, tw),
            wgs84_to_bng(tn, tw),
            wgs84_to_bng(ts, te),
            wgs84_to_bng(tn, te),
        ]
        .into_iter()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
        let (min_e, min_n) = corners.iter().fold((f64::INFINITY, f64::INFINITY), |a, p| {
            (a.0.min(p.0), a.1.min(p.1))
        });
        let (max_e, max_n) = corners
            .iter()
            .fold((f64::NEG_INFINITY, f64::NEG_INFINITY), |a, p| {
                (a.0.max(p.0), a.1.max(p.1))
            });
        let px = ((321_000.0 - min_e) / (max_e - min_e) * 256.0).clamp(0.0, 255.0) as u32;
        let py = ((max_n - 501_250.0) / (max_n - min_n) * 256.0).clamp(0.0, 255.0) as u32;
        let img = image::load(Cursor::new(&tile.png), image::ImageFormat::Png)
            .unwrap()
            .to_rgba8();
        let pxel = img.get_pixel(px, py);
        let elev = from_terrarium([pxel[0], pxel[1], pxel[2]]);
        assert!((elev - 550.0).abs() < 12.0, "centre read {elev} m");
    }
}
