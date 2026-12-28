//! Overpass API source — all `highway` ways in a bounding box.
//!
//! The public Overpass service suits personal use, but its guidance for regular
//! use is under 100 queries and 10 MB a day summed across an app's users
//! (build plan §7). So this source is only ever reached through
//! [`crate::cache::CachedSource`], which caches permanently and refreshes
//! manually; ride code never hits it directly.
//!
//! Two quirks that cost an afternoon to find (see SPIKES.md):
//! - the server returns **406** unless a `User-Agent` and
//!   `Accept: application/json` header are sent;
//! - the bbox argument order is **south, west, north, east** (lat, lon pairs),
//!   not lon/lat boxes.

use async_trait::async_trait;
use serde::Deserialize;

use crate::source::{DataError, ElevationRaster, RoadWay, Source};
use crate::tiles::Bbox;

/// The public Overpass endpoint.
pub const OVERPASS_URL: &str = "https://overpass-api.de/api/interpreter";

/// User-Agent the server requires (406 without it).
const USER_AGENT: &str = concat!("local-ride/", env!("CARGO_PKG_VERSION"));

/// Build the Overpass QL query for a WGS84 box `(min_lon, min_lat, max_lon,
/// max_lat)`. Overpass orders its bbox arguments south, west, north, east.
pub fn query_for_bbox(box_: (f64, f64, f64, f64)) -> String {
    let (min_lon, min_lat, max_lon, max_lat) = box_;
    format!(
        "[out:json][timeout:60];\nway[\"highway\"]({min_lat},{min_lon},{max_lat},{max_lon});\nout geom;\n"
    )
}

/// Parse an Overpass JSON response into road ways.
///
/// Only `way` elements with inline `geometry` (from `out geom;`) are kept;
/// nodes and relations are ignored — the graph is built from way polylines.
pub fn parse_overpass(json: &str) -> Result<Vec<RoadWay>, DataError> {
    #[derive(Deserialize)]
    struct Response {
        elements: Vec<Element>,
    }

    #[derive(Deserialize)]
    struct Element {
        #[serde(rename = "type")]
        kind: String,
        id: i64,
        #[serde(default)]
        geometry: Vec<GeoPoint>,
        #[serde(default)]
        tags: std::collections::BTreeMap<String, String>,
    }

    #[derive(Deserialize)]
    struct GeoPoint {
        lat: f64,
        lon: f64,
    }

    let resp: Response = serde_json::from_str(json).map_err(|e| DataError::Parse {
        service: "overpass".into(),
        message: e.to_string(),
    })?;

    let mut ways = Vec::new();
    for el in resp.elements {
        if el.kind != "way" || el.geometry.is_empty() {
            continue;
        }
        ways.push(RoadWay {
            id: el.id,
            geometry: el.geometry.iter().map(|p| [p.lon, p.lat]).collect(),
            tags: el.tags,
        });
    }
    Ok(ways)
}

/// Live Overpass source. Wrap in [`crate::cache::CachedSource`] before use.
pub struct OverpassSource {
    client: reqwest::Client,
}

impl OverpassSource {
    pub fn new() -> Result<Self, DataError> {
        let client = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .build()
            .map_err(|e| DataError::Request {
                service: "overpass".into(),
                message: e.to_string(),
            })?;
        Ok(Self { client })
    }
}

impl Default for OverpassSource {
    fn default() -> Self {
        Self::new().expect("reqwest client builds with rustls")
    }
}

#[async_trait]
impl Source for OverpassSource {
    fn name(&self) -> &'static str {
        "overpass"
    }

    async fn roads(&self, bbox: &Bbox) -> Result<Vec<RoadWay>, DataError> {
        let (min_lon, min_lat, max_lon, max_lat) = bbox.to_wgs84_latlon()?;
        let query = query_for_bbox((min_lon, min_lat, max_lon, max_lat));
        let resp = self
            .client
            .post(OVERPASS_URL)
            .header(reqwest::header::ACCEPT, "application/json")
            .body(query)
            .send()
            .await
            .map_err(|e| DataError::req("overpass", e))?;
        let status = resp.status();
        if !status.is_success() {
            return Err(DataError::Status {
                service: "overpass".into(),
                status: status.as_u16(),
            });
        }
        let text = resp
            .text()
            .await
            .map_err(|e| DataError::req("overpass", e))?;
        parse_overpass(&text)
    }

    async fn elevation(&self, _bbox: &Bbox) -> Result<ElevationRaster, DataError> {
        // Overpass is road-only; elevation comes from the LIDAR source.
        Err(DataError::NoData {
            service: "overpass".into(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_uses_south_west_north_east_order() {
        let q = query_for_bbox((-3.3, 54.4, -3.2, 54.5));
        // bbox args are (south, west, north, east) = (min_lat, min_lon, max_lat, max_lon)
        assert!(q.contains("way[\"highway\"](54.4,-3.3,54.5,-3.2)"), "{q}");
        assert!(q.starts_with("[out:json]"));
        assert!(q.contains("out geom;"));
    }

    #[test]
    fn parses_the_hardknott_fixture() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/overpass/hardknott-pass.json"
        );
        let json = std::fs::read_to_string(path).expect("fixture present");
        let ways = parse_overpass(&json).unwrap();
        // The fixture has 5 ways, all with geometry.
        assert_eq!(ways.len(), 5);
        // Way 160456411 is Hardknott Pass, a tertiary road with 38 vertices.
        let hardknott = ways.iter().find(|w| w.id == 160456411).unwrap();
        assert_eq!(hardknott.geometry.len(), 38);
        assert_eq!(hardknott.tags.get("highway").unwrap(), "tertiary");
        assert_eq!(
            hardknott.tags.get("name").map(String::as_str),
            Some("Hardknott Pass")
        );
        // Vertices are [lon, lat] in WGS84.
        let [lon, lat] = hardknott.geometry[0];
        assert!(lon > -4.0 && lon < -3.0, "lon {lon}");
        assert!(lat > 54.0 && lat < 55.0, "lat {lat}");
    }

    #[test]
    fn parser_skips_nodes_and_empty_ways() {
        let json = r#"{
            "elements": [
                {"type": "node", "id": 1, "lat": 54.4, "lon": -3.2},
                {"type": "way", "id": 2, "geometry": [], "tags": {"highway": "residential"}},
                {"type": "way", "id": 3, "geometry": [{"lat": 54.4, "lon": -3.2}], "tags": {"highway": "residential"}}
            ]
        }"#;
        let ways = parse_overpass(json).unwrap();
        assert_eq!(ways.len(), 1);
        assert_eq!(ways[0].id, 3);
    }

    #[test]
    fn parser_reports_bad_json() {
        let err = parse_overpass("not json").unwrap_err();
        assert!(matches!(err, DataError::Parse { .. }), "{err:?}");
    }
}
