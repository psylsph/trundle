//! WGS84 ↔ British National Grid (OSTN15) conversion.
//!
//! A thin wrapper over `lonlat_bng` so the rest of the code deals in
//! `(lat, lon)` pairs and this module owns the projection details
//! (implementation-plan §5.2). The plan named an `ostn15` crate; no crate by
//! that name exists, and `lonlat_bng` — by the same author as the OSTN15 grid
//! data — is the maintained crate that does exactly this conversion.

use thiserror::Error;

#[derive(Debug, Error)]
pub enum CoordError {
    /// The coordinate fell outside the area the OSTN15 transformation covers,
    /// or the reverse transform did not converge.
    #[error("coordinate transformation failed: {0}")]
    Transform(#[source] Box<lonlat_bng::TransformError>),
    /// The input was not a valid latitude/longitude pair.
    #[error("invalid coordinate: {0}")]
    Invalid(String),
}

impl From<lonlat_bng::TransformError> for CoordError {
    fn from(e: lonlat_bng::TransformError) -> Self {
        CoordError::Transform(Box::new(e))
    }
}

/// WGS84 (lat, lon) in degrees → BNG (easting, northing) in metres, OSTN15.
pub fn wgs84_to_bng(lat: f64, lon: f64) -> Result<(f64, f64), CoordError> {
    if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
        return Err(CoordError::Invalid(format!("lat {lat}, lon {lon}")));
    }
    let (easting, northing) = lonlat_bng::convert_osgb36(lon, lat)?;
    Ok((easting, northing))
}

/// BNG (easting, northing) in metres → WGS84 (lat, lon) in degrees, OSTN15.
pub fn bng_to_wgs84(easting: f64, northing: f64) -> Result<(f64, f64), CoordError> {
    let (lon, lat) = lonlat_bng::convert_osgb36_to_ll(easting, northing)?;
    Ok((lat, lon))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_through_bng() {
        // Central London.
        let (lat, lon) = (51.5074, -0.1278);
        let (easting, northing) = wgs84_to_bng(lat, lon).unwrap();
        let (lat2, lon2) = bng_to_wgs84(easting, northing).unwrap();
        assert!((lat2 - lat).abs() < 1e-5, "lat round trip: {lat2} vs {lat}");
        assert!((lon2 - lon).abs() < 1e-5, "lon round trip: {lon2} vs {lon}");
    }

    #[test]
    fn land_points_land_inside_the_uk_grid() {
        // A swap of lat/lon arguments would push these out of the grid box.
        for (lat, lon) in [(51.5074, -0.1278), (55.9533, -3.1883), (50.7184, -1.8793)] {
            let (easting, northing) = wgs84_to_bng(lat, lon).unwrap();
            assert!(
                (0.0..700_000.0).contains(&easting),
                "easting {easting} out of range for {lat},{lon}"
            );
            assert!(
                (0.0..1_250_000.0).contains(&northing),
                "northing {northing} out of range for {lat},{lon}"
            );
        }
    }

    #[test]
    fn matches_the_crate_documented_point() {
        // lonlat_bng's own worked example (ETRS89 input, OSTN15-corrected
        // output); the WGS84 input differs by a metre or two, hence 10 m.
        let (easting, northing) = wgs84_to_bng(52.658007833, 1.716073973).unwrap();
        assert!((easting - 651_409.792).abs() < 10.0, "easting {easting}");
        assert!((northing - 313_177.448).abs() < 10.0, "northing {northing}");
    }

    #[test]
    fn out_of_area_is_an_error_not_a_panic() {
        // Offshore / outside OSTN15 coverage.
        let err = wgs84_to_bng(65.0, -130.0).unwrap_err();
        assert!(matches!(err, CoordError::Transform(_)), "got {err}");
        let err = bng_to_wgs84(-500_000.0, 0.0).unwrap_err();
        assert!(matches!(err, CoordError::Transform(_)), "got {err}");
    }

    #[test]
    fn garbage_input_is_rejected() {
        assert!(matches!(
            wgs84_to_bng(95.0, 0.0),
            Err(CoordError::Invalid(_))
        ));
    }
}
