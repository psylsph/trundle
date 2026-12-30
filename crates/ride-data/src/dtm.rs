//! Digital Terrain Model sampling — spike B, and the seed of the §5.4
//! elevation pipeline.
//!
//! Reads a GeoTIFF DTM tile (Environment Agency LIDAR DTM or similar),
//! samples elevation along a WGS84 line, and produces a gradient profile.
//! All geometry happens in the metric frame (BNG), per implementation-plan
//! §3.2; WGS84 only appears at the edges.
//!
//! The pipeline (spike B and §5.4 step-for-step):
//!
//! 1. Resample the line every `step_m` metres.
//! 2. At each sample take the centre elevation plus two cross-samples at
//!    ±`offset_m` perpendicular to the line, and keep the median (kills
//!    bridges, buildings and stray tree returns).
//! 3. Smooth the median series with a moving average of `smooth_m`.
//! 4. Grade with a central difference over a `window_m` baseline.

use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use georaster::geotiff::{GeoTiffReader, RasterValue};
use thiserror::Error;

use crate::coords;

#[derive(Debug, Error)]
pub enum DtmError {
    #[error("cannot open DTM tile {path}: {source}")]
    Open {
        path: String,
        source: std::io::Error,
    },
    #[error("cannot decode DTM tile: {message}")]
    Decode { message: String },
    #[error("tile contains no readable image")]
    NoImage,
    #[error("tile is missing georeferencing (need origin + pixel size)")]
    MissingGeo,
    #[error("tile is not north-up (pixel size [{0}, {1}]); expected east-positive, north-negative")]
    NotNorthUp(f64, f64),
    #[error("line needs at least two points, got {0}")]
    BadLine(usize),
    #[error("coordinate conversion failed: {0}")]
    Coord(#[from] coords::CoordError),
}

/// Pixels are read and cached in square blocks of this side: decoding a TIFF
/// chunk per sample is thousands of times too slow for an area build. It is the
/// side of the chunks in the Environment Agency's files, which can only be read
/// whole: with blocks half as big, everything was read four times.
const CACHE_PX: u32 = 512;
/// Blocks kept per grid (12 MB of `f32`): two rows of a file and a little more.
const CACHE_BLOCKS: usize = 12;

/// A GeoTIFF DTM tile, ready for sampling.
pub struct DtmGrid {
    reader: GeoTiffReader<BufReader<File>>,
    width: u32,
    height: u32,
    /// Easting of the top-left pixel corner, metres (BNG).
    origin_e: f64,
    /// Northing of the top-left pixel corner, metres (BNG).
    origin_n: f64,
    /// Metres per pixel, eastward (positive).
    pixel_e: f64,
    /// Metres per pixel, southward (positive; rows run north → south).
    pixel_n: f64,
    /// Decoded blocks, `NaN` for no-data, evicted oldest first.
    blocks: HashMap<(u32, u32), Vec<f32>>,
    order: VecDeque<(u32, u32)>,
}

impl DtmGrid {
    /// Open a GeoTIFF DTM tile. Only the first image in the file is read.
    pub fn open(path: &Path) -> Result<Self, DtmError> {
        let file = File::open(path).map_err(|e| DtmError::Open {
            path: path.display().to_string(),
            source: e,
        })?;
        let reader = GeoTiffReader::open(BufReader::new(file)).map_err(|e| DtmError::Decode {
            message: e.to_string(),
        })?;
        let image = reader.images().first().ok_or(DtmError::NoImage)?;
        let (width, height) = image.dimensions.ok_or(DtmError::NoImage)?;
        let [origin_x, origin_y] = reader.origin().ok_or(DtmError::MissingGeo)?;
        let [pixel_x, pixel_y] = reader.pixel_size().ok_or(DtmError::MissingGeo)?;
        if pixel_x <= 0.0 || pixel_y >= 0.0 {
            return Err(DtmError::NotNorthUp(pixel_x, pixel_y));
        }
        Ok(Self {
            reader,
            width,
            height,
            origin_e: origin_x,
            origin_n: origin_y,
            pixel_e: pixel_x,
            pixel_n: -pixel_y,
            blocks: HashMap::new(),
            order: VecDeque::new(),
        })
    }

    /// Elevation at a BNG point, metres; `None` outside the tile or over
    /// no-data.
    pub fn sample_bng(&mut self, easting: f64, northing: f64) -> Result<Option<f64>, DtmError> {
        let col = (easting - self.origin_e) / self.pixel_e;
        let row = (self.origin_n - northing) / self.pixel_n;
        if !(0.0..self.width as f64).contains(&col) || !(0.0..self.height as f64).contains(&row) {
            return Ok(None);
        }
        let (col, row) = (col as u32, row as u32);
        let key = (col / CACHE_PX, row / CACHE_PX);
        if !self.blocks.contains_key(&key) {
            let block = self.read_block(key)?;
            if self.order.len() >= CACHE_BLOCKS
                && let Some(old) = self.order.pop_front()
            {
                self.blocks.remove(&old);
            }
            self.order.push_back(key);
            self.blocks.insert(key, block);
        }
        let at = (row % CACHE_PX) * CACHE_PX + col % CACHE_PX;
        let v = self.blocks[&key][at as usize];
        Ok((!v.is_nan()).then_some(f64::from(v)))
    }

    fn read_block(&mut self, (bx, by): (u32, u32)) -> Result<Vec<f32>, DtmError> {
        self.reader.seek_to_image(0).map_err(|e| DtmError::Decode {
            message: e.to_string(),
        })?;
        let (x0, y0) = (bx * CACHE_PX, by * CACHE_PX);
        let w = CACHE_PX.min(self.width - x0);
        let h = CACHE_PX.min(self.height - y0);
        let mut block = vec![f32::NAN; (CACHE_PX * CACHE_PX) as usize];
        for (x, y, value) in self.reader.pixels(x0, y0, w, h) {
            let v = match value {
                RasterValue::NoData => continue,
                RasterValue::U8(v) => f32::from(v),
                RasterValue::U16(v) => f32::from(v),
                RasterValue::U32(v) => v as f32,
                RasterValue::U64(v) => v as f32,
                RasterValue::I8(v) => f32::from(v),
                RasterValue::I16(v) => f32::from(v),
                RasterValue::I32(v) => v as f32,
                RasterValue::I64(v) => v as f32,
                RasterValue::F32(v) => v,
                RasterValue::F64(v) => v as f32,
                other => {
                    return Err(DtmError::Decode {
                        message: format!("unsupported pixel type: {other}"),
                    });
                }
            };
            // The EA no-data marker is -3.4e38; no ground is that low.
            if v > -1000.0 && v < 10_000.0 {
                block[((y - y0) * CACHE_PX + (x - x0)) as usize] = v;
            }
        }
        Ok(block)
    }

    /// Elevation at a WGS84 point (lat, lon), metres.
    pub fn sample_wgs84(&mut self, lat: f64, lon: f64) -> Result<Option<f64>, DtmError> {
        let (easting, northing) = coords::wgs84_to_bng(lat, lon)?;
        self.sample_bng(easting, northing)
    }
}

/// One row of the gradient profile.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProfilePoint {
    /// Distance along the line, metres.
    pub dist_m: f64,
    /// Raw centre-line elevation, metres.
    pub elev_m: Option<f64>,
    /// Median of centre + ±offset cross-samples, metres.
    pub median_m: Option<f64>,
    /// Gradient over the window, percent.
    pub grade_pct: Option<f64>,
}

/// A sample position: distance along the line, BNG position, and the unit
/// direction of travel at that point.
type Sample = (f64, f64, f64, f64, f64);

/// Resample a BNG polyline at `step_m` intervals.
///
/// Pure geometry — no IO — so it can be tested without a tile.
fn resample(line: &[(f64, f64)], step_m: f64) -> Vec<Sample> {
    let mut cumulative = vec![0.0f64];
    for pair in line.windows(2) {
        let d = ((pair[1].0 - pair[0].0).powi(2) + (pair[1].1 - pair[0].1).powi(2)).sqrt();
        cumulative.push(cumulative.last().copied().unwrap_or(0.0) + d);
    }
    let total = *cumulative.last().unwrap_or(&0.0);

    let mut samples = Vec::new();
    let mut seg = 0usize;
    let mut dist = 0.0;
    while dist <= total + 1e-9 {
        while seg + 2 < cumulative.len() && dist > cumulative[seg + 1] + 1e-12 {
            seg += 1;
        }
        let (x0, y0) = line[seg];
        let (x1, y1) = line[seg + 1];
        let span = cumulative[seg + 1] - cumulative[seg];
        let t = if span > 0.0 {
            ((dist - cumulative[seg]) / span).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let easting = x0 + (x1 - x0) * t;
        let northing = y0 + (y1 - y0) * t;
        let length = span.max(1e-12);
        let dir_e = (x1 - x0) / length;
        let dir_n = (y1 - y0) / length;
        samples.push((dist, easting, northing, dir_e, dir_n));
        dist += step_m;
    }
    samples
}

/// Median of up to three values, ignoring `None`s.
fn median3(values: &[Option<f64>; 3]) -> Option<f64> {
    let mut present: Vec<f64> = values.iter().flatten().copied().collect();
    if present.is_empty() {
        return None;
    }
    present.sort_by(f64::total_cmp);
    let mid = present.len() / 2;
    Some(if present.len() % 2 == 1 {
        present[mid]
    } else {
        (present[mid - 1] + present[mid]) / 2.0
    })
}

/// Moving average over ±`k` samples, ignoring `None`s.
fn smooth(series: &[Option<f64>], k: usize) -> Vec<Option<f64>> {
    series
        .iter()
        .enumerate()
        .map(|(i, _)| {
            let lo = i.saturating_sub(k);
            let hi = (i + k + 1).min(series.len());
            let window = &series[lo..hi];
            let present: Vec<f64> = window.iter().flatten().copied().collect();
            if present.is_empty() {
                None
            } else {
                Some(present.iter().sum::<f64>() / present.len() as f64)
            }
        })
        .collect()
}

/// Central-difference gradient in percent over a ±`half` sample baseline.
fn grades_from(series: &[Option<f64>], step_m: f64, half: usize) -> Vec<Option<f64>> {
    series
        .iter()
        .enumerate()
        .map(|(i, _)| {
            if i < half || i + half >= series.len() {
                return None;
            }
            match (series[i - half], series[i + half]) {
                (Some(lo), Some(hi)) => Some((hi - lo) / (2.0 * half as f64 * step_m) * 100.0),
                _ => None,
            }
        })
        .collect()
}

/// Sample a WGS84 polyline into a gradient profile.
///
/// `line` is `(lat, lon)` pairs, bottom of the hill first. See the module
/// docs for the pipeline the parameters map onto.
pub fn profile_line(
    grid: &mut DtmGrid,
    line: &[(f64, f64)],
    step_m: f64,
    window_m: f64,
    offset_m: f64,
    smooth_m: f64,
) -> Result<Vec<ProfilePoint>, DtmError> {
    if step_m <= 0.0 {
        return Err(DtmError::BadLine(line.len()));
    }
    if line.len() < 2 {
        return Err(DtmError::BadLine(line.len()));
    }

    // 1. WGS84 → BNG; all geometry below happens in the metric frame.
    let mut bng = Vec::with_capacity(line.len());
    for &(lat, lon) in line {
        bng.push(coords::wgs84_to_bng(lat, lon)?);
    }
    let samples = resample(&bng, step_m);

    // 2. Centre + cross-samples, median.
    let mut centres = Vec::with_capacity(samples.len());
    let mut medians = Vec::with_capacity(samples.len());
    for &(_, easting, northing, dir_e, dir_n) in &samples {
        let px = -dir_n * offset_m;
        let py = dir_e * offset_m;
        let centre = grid.sample_bng(easting, northing)?;
        let left = grid.sample_bng(easting + px, northing + py)?;
        let right = grid.sample_bng(easting - px, northing - py)?;
        centres.push(centre);
        medians.push(median3(&[centre, left, right]));
    }

    // 3. Smoothing, 4. grading.
    let smooth_k = if smooth_m > 0.0 {
        (smooth_m / step_m / 2.0).round().max(1.0) as usize
    } else {
        0
    };
    let smoothed = smooth(&medians, smooth_k);
    let half = (window_m / step_m / 2.0).round().max(1.0) as usize;
    let grades = grades_from(&smoothed, step_m, half);

    Ok(samples
        .iter()
        .enumerate()
        .map(|(i, s)| ProfilePoint {
            dist_m: s.0,
            elev_m: centres[i],
            median_m: medians[i],
            grade_pct: grades[i],
        })
        .collect())
}

/// Render a profile as CSV (for plotting with anything, per the plan).
pub fn profile_csv(points: &[ProfilePoint]) -> String {
    use std::fmt::Write;
    let mut out = String::from("dist_m,elev_m,median_m,grade_pct\n");
    for p in points {
        let _ = writeln!(
            out,
            "{:.1},{},{},{}",
            p.dist_m,
            fmt_opt(p.elev_m),
            fmt_opt(p.median_m),
            fmt_opt(p.grade_pct)
        );
    }
    out
}

fn fmt_opt(v: Option<f64>) -> String {
    v.map(|v| format!("{v:.3}")).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resample_walks_a_straight_line() {
        let line = [(0.0, 0.0), (10.0, 0.0)];
        let samples = resample(&line, 2.0);
        let dists: Vec<f64> = samples.iter().map(|s| s.0).collect();
        assert_eq!(dists, vec![0.0, 2.0, 4.0, 6.0, 8.0, 10.0]);
        for s in &samples {
            assert!((s.3 - 1.0).abs() < 1e-9, "direction east: {}", s.3);
            assert!(s.4.abs() < 1e-9, "direction north: {}", s.4);
        }
    }

    #[test]
    fn resample_handles_a_corner() {
        let line = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)];
        let samples = resample(&line, 5.0);
        // 0, 5, 10 (corner), 15, 20
        assert_eq!(samples.len(), 5);
        assert_eq!(samples[2].1, 10.0);
        assert_eq!(samples[2].2, 0.0);
        assert!((samples[3].3 - 0.0).abs() < 1e-9);
        assert!((samples[3].4 - 1.0).abs() < 1e-9);
    }

    #[test]
    fn flat_line_has_zero_grade() {
        let series = vec![Some(10.0); 50];
        let grades = grades_from(&series, 1.0, 10);
        assert!(grades.iter().take(10).all(|g| g.is_none()));
        assert!(grades.iter().skip(10).take(30).all(|g| *g == Some(0.0)));
        assert!(grades.iter().skip(40).all(|g| g.is_none()));
    }

    #[test]
    fn ramp_gives_the_expected_grade() {
        // 1 m steps rising 0.01 m per metre → +1 %.
        let series: Vec<Option<f64>> = (0..100).map(|i| Some(i as f64 * 0.01)).collect();
        let grades = grades_from(&series, 1.0, 10);
        for g in grades.iter().skip(10).take(80) {
            assert!((g.unwrap() - 1.0).abs() < 1e-9);
        }
    }

    #[test]
    fn gaps_propagate_into_grades() {
        let series = vec![
            Some(0.0),
            Some(1.0),
            None,
            Some(3.0),
            Some(4.0),
            Some(5.0),
            Some(6.0),
        ];
        let grades = grades_from(&series, 1.0, 2);
        assert_eq!(grades[0], None); // edge
        assert_eq!(grades[2], Some(100.0)); // (4 − 0) / 4 m
        assert_eq!(grades[4], None); // window straddles the gap
    }

    #[test]
    fn median_picks_the_middle_of_three() {
        assert_eq!(median3(&[Some(1.0), Some(3.0), Some(2.0)]), Some(2.0));
        assert_eq!(median3(&[None, Some(3.0), Some(2.0)]), Some(2.5));
        assert_eq!(median3(&[Some(5.0), None, None]), Some(5.0));
        assert_eq!(median3(&[None, None, None]), None);
    }

    #[test]
    fn smoothing_averages_the_window() {
        let series = vec![Some(0.0), Some(10.0), Some(10.0), Some(10.0), Some(10.0)];
        let out = smooth(&series, 1);
        assert_eq!(out[0], Some(5.0));
        assert_eq!(out[2], Some(10.0));
    }

    #[test]
    fn csv_has_a_header_and_one_row_per_point() {
        let points = vec![
            ProfilePoint {
                dist_m: 0.0,
                elev_m: Some(10.0),
                median_m: Some(10.0),
                grade_pct: None,
            },
            ProfilePoint {
                dist_m: 1.0,
                elev_m: None,
                median_m: None,
                grade_pct: Some(2.5),
            },
        ];
        let csv = profile_csv(&points);
        let lines: Vec<&str> = csv.lines().collect();
        assert_eq!(lines[0], "dist_m,elev_m,median_m,grade_pct");
        assert_eq!(lines[1], "0.0,10.000,10.000,");
        assert_eq!(lines[2], "1.0,,,2.500");
    }
}
