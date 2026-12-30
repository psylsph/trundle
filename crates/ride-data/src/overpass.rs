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

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use serde::Deserialize;

use crate::source::{DataError, ElevationRaster, RoadWay, Source};
use crate::tiles::Bbox;

/// The public Overpass endpoint, then a backup run by someone else, used only
/// when the first cannot be reached. A busy reply is not a reason to switch.
const SERVERS: [&str; 2] = [
    "https://overpass-api.de/api/interpreter",
    "https://overpass.private.coffee/api/interpreter",
];

/// How long to wait for a server to pick up before trying the next.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// User-Agent the server requires (406 without it).
const USER_AGENT: &str = concat!("Trundle/", env!("CARGO_PKG_VERSION"));

/// Build the Overpass QL query for a WGS84 box `(min_lon, min_lat, max_lon,
/// max_lat)`. Overpass orders its bbox arguments south, west, north, east.
pub fn query_for_bbox(box_: (f64, f64, f64, f64)) -> String {
    let (min_lon, min_lat, max_lon, max_lat) = box_;
    format!(
        "[out:json][timeout:60];\nway[\"highway\"]({min_lat},{min_lon},{max_lat},{max_lon});\nout geom;\n"
    )
}

#[derive(Deserialize)]
struct Response {
    elements: Vec<Element>,
}

#[derive(Deserialize)]
struct Element {
    #[serde(rename = "type")]
    kind: String,
    #[allow(dead_code)]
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

/// Parse an Overpass JSON response into road ways.
///
/// Only `way` elements with inline `geometry` (from `out geom;`) are kept;
/// nodes and relations are ignored — the graph is built from way polylines.
pub fn parse_overpass(json: &str) -> Result<Vec<RoadWay>, DataError> {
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

/// Query for the 3D overlay (§8 Stage B): building footprints and woodland.
pub fn overlays_query_for_bbox(box_: (f64, f64, f64, f64)) -> String {
    let (min_lon, min_lat, max_lon, max_lat) = box_;
    format!(
        "[out:json][timeout:60];\n(\n  way[\"building\"]({min_lat},{min_lon},{max_lat},{max_lon});\n  way[\"natural\"=\"wood\"]({min_lat},{min_lon},{max_lat},{max_lon});\n  way[\"natural\"=\"water\"]({min_lat},{min_lon},{max_lat},{max_lon});\n  way[\"landuse\"=\"forest\"]({min_lat},{min_lon},{max_lat},{max_lon});\n  way[\"landuse\"~\"^(grass|meadow|farmland|residential)$\"]({min_lat},{min_lon},{max_lat},{max_lon});\n  way[\"leisure\"=\"park\"]({min_lat},{min_lon},{max_lat},{max_lon});\n);\nout geom;\n"
    )
}

/// Query for bridges that carry a railway, in use or not.
fn rail_bridges_query((min_lon, min_lat, max_lon, max_lat): (f64, f64, f64, f64)) -> String {
    format!(
        "[out:json][timeout:60];\nway[\"railway\"~\"^(rail|light_rail|narrow_gauge|preserved|subway|disused)$\"][\"bridge\"][\"bridge\"!=\"no\"]({min_lat},{min_lon},{max_lat},{max_lon});\nout geom;\n"
    )
}

/// Railway bridges as lines of `[lon, lat]`.
fn parse_rail_bridges(json: &str) -> Result<Vec<Vec<[f64; 2]>>, DataError> {
    let resp: Response = serde_json::from_str(json).map_err(|e| DataError::Parse {
        service: "overpass".into(),
        message: e.to_string(),
    })?;
    Ok(resp
        .elements
        .iter()
        .filter(|el| el.kind == "way" && el.geometry.len() > 1)
        .map(|el| el.geometry.iter().map(|p| [p.lon, p.lat]).collect())
        .collect())
}

/// Somewhere to head for, or to know the way by.
#[derive(Debug, Clone, PartialEq, serde::Serialize, Deserialize)]
pub struct Landmark {
    pub name: String,
    /// `town`, `village`, `sight`, `view`, `cafe`, `pub`, `station` or `bikes`.
    pub kind: String,
    /// `[lon, lat]`.
    pub at: [f64; 2],
}

/// Query for named places, sights, viewpoints and somewhere to stop.
fn landmarks_query((min_lon, min_lat, max_lon, max_lat): (f64, f64, f64, f64)) -> String {
    let kinds = [
        r#"node["place"~"^(city|town|suburb|village|hamlet)$"]["name"]"#,
        r#"nwr["amenity"~"^(cafe|pub)$"]["name"]"#,
        r#"nwr["tourism"~"^(attraction|museum|viewpoint)$"]"#,
        r#"nwr["historic"~"^(castle|manor|monument|ruins)$"]["name"]"#,
        r#"nwr["man_made"~"^(windmill|watermill|lighthouse|obelisk)$"]["name"]"#,
        r#"node["natural"="peak"]["name"]"#,
        r#"nwr["railway"="station"]["name"]"#,
        r#"nwr["shop"="bicycle"]["name"]"#,
    ];
    format!(
        "[out:json][timeout:60][bbox:{min_lat},{min_lon},{max_lat},{max_lon}];\n(\n  {};\n);\nout tags center;\n",
        kinds.join(";\n  ")
    )
}

fn landmark_kind(tags: &std::collections::BTreeMap<String, String>) -> Option<&'static str> {
    let tag = |key: &str| tags.get(key).map(String::as_str);
    Some(match (tag("place"), tag("amenity"), tag("tourism")) {
        (Some("city" | "town"), ..) => "town",
        (Some("suburb" | "village" | "hamlet"), ..) => "village",
        (_, Some("cafe"), _) => "cafe",
        (_, Some("pub"), _) => "pub",
        (.., Some("viewpoint")) => "view",
        _ if tag("natural") == Some("peak") => "view",
        _ if tag("railway") == Some("station") => "station",
        _ if tag("shop") == Some("bicycle") => "bikes",
        (.., Some("attraction" | "museum")) => "sight",
        _ if tags.contains_key("historic") || tags.contains_key("man_made") => "sight",
        _ => return None,
    })
}

fn parse_landmarks(json: &str) -> Result<Vec<Landmark>, DataError> {
    #[derive(Deserialize)]
    struct Found {
        elements: Vec<Spot>,
    }
    #[derive(Deserialize)]
    struct Spot {
        #[serde(flatten)]
        at: Option<GeoPoint>,
        center: Option<GeoPoint>,
        #[serde(default)]
        tags: std::collections::BTreeMap<String, String>,
    }
    let found: Found = serde_json::from_str(json).map_err(|e| DataError::Parse {
        service: "overpass".into(),
        message: e.to_string(),
    })?;
    let mut landmarks: Vec<Landmark> = found
        .elements
        .into_iter()
        .filter_map(|spot| {
            let kind = landmark_kind(&spot.tags)?;
            let at = spot.at.or(spot.center)?;
            let name = match spot.tags.get("name") {
                Some(name) => name.clone(),
                // Many a viewpoint has none, and is worth the ride.
                None if kind == "view" => "Viewpoint".into(),
                None => return None,
            };
            Some(Landmark {
                name,
                kind: kind.into(),
                at: [at.lon, at.lat],
            })
        })
        .collect();
    // One place can be mapped as both a point and an outline.
    let mut kept: Vec<Landmark> = Vec::new();
    landmarks.retain(|l| {
        let again = kept.iter().any(|k| {
            k.name == l.name
                && k.kind == l.kind
                && (k.at[0] - l.at[0]).abs() < 0.003
                && (k.at[1] - l.at[1]).abs() < 0.002
        });
        if !again {
            kept.push(l.clone());
        }
        !again
    });
    Ok(landmarks)
}

/// A house of two storeys, for buildings of unknown height.
pub const HOUSE_HEIGHT_M: f64 = 8.0;

/// Height in metres of a building way: the `height` tag, else storeys times
/// 3 m, else a default two-storey house.
fn building_height(tags: &std::collections::BTreeMap<String, String>) -> f64 {
    if let Some(h) = tags.get("height").and_then(|h| h.parse::<f64>().ok()) {
        return h.clamp(2.0, 300.0);
    }
    if let Some(l) = tags
        .get("building:levels")
        .and_then(|l| l.parse::<f64>().ok())
    {
        return (l * 3.0).clamp(2.0, 300.0);
    }
    HOUSE_HEIGHT_M
}

/// Parse the overlay query into a WGS84 GeoJSON FeatureCollection: one
/// Polygon per building (with `height_m`) or woodland (`kind: wood`).
pub fn parse_overlays(json: &str) -> Result<serde_json::Value, DataError> {
    let resp: Response = serde_json::from_str(json).map_err(|e| DataError::Parse {
        service: "overpass".into(),
        message: e.to_string(),
    })?;
    let mut features = Vec::new();
    for el in resp.elements {
        if el.kind != "way" || el.geometry.len() < 4 {
            continue;
        }
        let kind = if el.tags.contains_key("building") {
            "building"
        } else if el.tags.get("natural").is_some_and(|v| v == "wood")
            || el.tags.get("landuse").is_some_and(|v| v == "forest")
        {
            "wood"
        } else if el.tags.get("natural").is_some_and(|v| v == "water") {
            "water"
        } else if el.tags.get("leisure").is_some_and(|v| v == "park")
            || el
                .tags
                .get("landuse")
                .is_some_and(|v| v == "grass" || v == "meadow")
        {
            "green"
        } else if el.tags.get("landuse").is_some_and(|v| v == "farmland") {
            "farm"
        } else if el.tags.get("landuse").is_some_and(|v| v == "residential") {
            "urban"
        } else {
            continue;
        };
        let mut ring: Vec<[f64; 2]> = el.geometry.iter().map(|p| [p.lon, p.lat]).collect();
        if ring.first() != ring.last() {
            ring.push(ring[0]);
        }
        let mut props = serde_json::Map::new();
        props.insert("kind".into(), serde_json::Value::String(kind.into()));
        if kind == "building" {
            props.insert(
                "height_m".into(),
                serde_json::json!(building_height(&el.tags)),
            );
        }
        features.push(serde_json::json!({
            "type": "Feature",
            "properties": props,
            "geometry": { "type": "Polygon", "coordinates": [ring] },
        }));
    }
    Ok(serde_json::json!({ "type": "FeatureCollection", "features": features }))
}

/// Live Overpass source. Wrap in [`crate::cache::CachedSource`] before use.
pub struct OverpassSource {
    client: reqwest::Client,
    servers: Vec<String>,
    /// The server that last answered, so a download with many tiles does not
    /// wait for a dead one each time.
    current: AtomicUsize,
}

impl OverpassSource {
    pub fn new() -> Result<Self, DataError> {
        Self::with_servers(SERVERS.map(String::from).into())
    }

    fn with_servers(servers: Vec<String>) -> Result<Self, DataError> {
        let client = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .connect_timeout(CONNECT_TIMEOUT)
            .build()
            .map_err(|e| DataError::Request {
                service: "overpass".into(),
                message: e.to_string(),
            })?;
        Ok(Self {
            client,
            servers,
            current: AtomicUsize::new(0),
        })
    }

    async fn ask(&self, server: &str, query: String) -> Result<String, DataError> {
        let resp = self
            .client
            .post(server)
            .header(reqwest::header::ACCEPT, "application/json")
            .body(query)
            .send()
            .await
            .map_err(|e| DataError::req("overpass", e))?;
        let status = resp.status();
        if matches!(status.as_u16(), 429 | 502..=504) {
            return Err(DataError::RoadsBusy);
        }
        if !status.is_success() {
            return Err(DataError::Status {
                service: "overpass".into(),
                status: status.as_u16(),
            });
        }
        resp.text().await.map_err(|e| DataError::req("overpass", e))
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
        let first = self.current.load(Ordering::Relaxed);
        for i in 0..self.servers.len() {
            let at = (first + i) % self.servers.len();
            match self.ask(&self.servers[at], query.clone()).await {
                Err(DataError::Request { .. }) => {}
                Err(DataError::RoadsBusy) => {
                    // Next time, see whether the main server is back.
                    self.current.store(0, Ordering::Relaxed);
                    return Err(DataError::RoadsBusy);
                }
                answer => {
                    self.current.store(at, Ordering::Relaxed);
                    return parse_overpass(&answer?);
                }
            }
        }
        Err(DataError::RoadsUnreachable)
    }

    async fn elevation(&self, _bbox: &Bbox) -> Result<ElevationRaster, DataError> {
        // Overpass is road-only; elevation comes from the LIDAR source.
        Err(DataError::NoData {
            service: "overpass".into(),
        })
    }
}

impl OverpassSource {
    /// Buildings and woodland for a WGS84 box, for the 3D map (§8 Stage B).
    /// Best effort: setup treats a failure as "no overlays".
    pub async fn overlays(
        &self,
        box_: (f64, f64, f64, f64),
    ) -> Result<serde_json::Value, DataError> {
        parse_overlays(&self.answer(overlays_query_for_bbox(box_)).await?)
    }

    /// Bridges that carry a railway, as lines of `[lon, lat]`.
    pub async fn rail_bridges(
        &self,
        box_: (f64, f64, f64, f64),
    ) -> Result<Vec<Vec<[f64; 2]>>, DataError> {
        parse_rail_bridges(&self.answer(rail_bridges_query(box_)).await?)
    }

    pub async fn landmarks(&self, box_: (f64, f64, f64, f64)) -> Result<Vec<Landmark>, DataError> {
        parse_landmarks(&self.answer(landmarks_query(box_)).await?)
    }

    /// Ask each server in turn until one can be reached.
    async fn answer(&self, query: String) -> Result<String, DataError> {
        let first = self.current.load(Ordering::Relaxed);
        for i in 0..self.servers.len() {
            let at = (first + i) % self.servers.len();
            match self.ask(&self.servers[at], query.clone()).await {
                Err(DataError::Request { .. }) => {}
                Err(DataError::RoadsBusy) => {
                    self.current.store(0, Ordering::Relaxed);
                    return Err(DataError::RoadsBusy);
                }
                answer => {
                    self.current.store(at, Ordering::Relaxed);
                    return answer;
                }
            }
        }
        Err(DataError::RoadsUnreachable)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn landmarks_are_sorted_into_kinds_and_named_once() {
        let json = r#"{"elements":[
            {"type":"node","id":1,"lat":51.1,"lon":-1.0,"tags":{"amenity":"cafe","name":"Tea Pot"}},
            {"type":"way","id":2,"center":{"lat":51.1001,"lon":-1.0},"tags":{"amenity":"cafe","name":"Tea Pot"}},
            {"type":"way","id":3,"center":{"lat":51.2,"lon":-1.1},"tags":{"historic":"castle","name":"Keep"}},
            {"type":"node","id":4,"lat":51.3,"lon":-1.0,"tags":{"tourism":"viewpoint"}},
            {"type":"node","id":5,"lat":51.3,"lon":-1.0,"tags":{"tourism":"attraction"}},
            {"type":"node","id":6,"lat":51.3,"lon":-1.0,"tags":{"place":"hamlet","name":"Nook"}},
            {"type":"node","id":7,"lat":51.3,"lon":-1.0,"tags":{"shop":"bakery","name":"Bun"}}
        ]}"#;
        let found = parse_landmarks(json).unwrap();
        let said: Vec<_> = found.iter().map(|l| (&*l.name, &*l.kind)).collect();
        assert_eq!(
            said,
            [
                ("Tea Pot", "cafe"),
                ("Keep", "sight"),
                ("Viewpoint", "view"),
                ("Nook", "village")
            ]
        );
        assert_eq!(found[1].at, [-1.1, 51.2]);
        let query = landmarks_query((-1.1, 51.0, -1.0, 51.1));
        assert!(query.contains("[bbox:51,-1.1,51.1,-1]"), "{query}");
    }

    #[test]
    fn overlays_close_rings_and_estimate_heights() {
        let ring_json = r#"[{"lat":54.4,"lon":-3.2},{"lat":54.401,"lon":-3.2},{"lat":54.401,"lon":-3.201},{"lat":54.4005,"lon":-3.2005}]"#;
        let json = format!(
            r#"{{"elements":[
            {{"type":"way","id":1,"geometry":{ring_json},"tags":{{"building":"yes","building:levels":"2"}}}},
            {{"type":"way","id":2,"geometry":[],"tags":{{"natural":"wood"}}}},
            {{"type":"way","id":3,"geometry":{ring_json},"tags":{{"natural":"water"}}}},
            {{"type":"way","id":4,"geometry":{ring_json},"tags":{{"leisure":"park"}}}},
            {{"type":"way","id":5,"geometry":{ring_json},"tags":{{"highway":"residential"}}}}
        ]}}"#
        );
        let v = parse_overlays(&json).unwrap();
        let f = v["features"].as_array().unwrap();
        assert_eq!(f.len(), 3, "open ways and non-overlay tags are dropped");
        let kinds: Vec<&str> = f
            .iter()
            .map(|x| x["properties"]["kind"].as_str().unwrap())
            .collect();
        assert_eq!(kinds, ["building", "water", "green"]);
        assert_eq!(f[0]["properties"]["height_m"], 6.0);
        let ring = f[0]["geometry"]["coordinates"][0].as_array().unwrap();
        assert_eq!(ring.len(), 5, "the open way is closed into a ring");
    }

    #[test]
    fn rail_bridges_are_lines_and_ask_for_bridges_only() {
        let q = rail_bridges_query((-3.3, 54.4, -3.2, 54.5));
        assert!(
            q.contains("[\"bridge\"][\"bridge\"!=\"no\"](54.4,-3.3,54.5,-3.2)"),
            "{q}"
        );
        let json = r#"{"elements":[
            {"type":"way","id":1,"geometry":[{"lat":54.4,"lon":-3.2},{"lat":54.401,"lon":-3.2}],"tags":{}},
            {"type":"way","id":2,"geometry":[{"lat":54.4,"lon":-3.2}],"tags":{}}]}"#;
        let lines = parse_rail_bridges(json).unwrap();
        assert_eq!(lines, [vec![[-3.2, 54.4], [-3.2, 54.401]]]);
    }

    #[test]
    fn query_uses_south_west_north_east_order() {
        let q = query_for_bbox((-3.3, 54.4, -3.2, 54.5));
        // bbox args are (south, west, north, east) = (min_lat, min_lon, max_lat, max_lon)
        assert!(q.contains("way[\"highway\"](54.4,-3.3,54.5,-3.2)"), "{q}");
        assert!(q.starts_with("[out:json]"));
        assert!(q.contains("out geom;"));
    }

    /// A local server that gives every request the same reply and counts them.
    async fn server(status: &'static str) -> (String, std::sync::Arc<AtomicUsize>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let hits = std::sync::Arc::new(AtomicUsize::new(0));
        let count = hits.clone();
        tokio::spawn(async move {
            while let Ok((mut conn, _)) = listener.accept().await {
                count.fetch_add(1, Ordering::Relaxed);
                let mut request = Vec::new();
                while !request.ends_with(b"out geom;\n") {
                    if conn.read_buf(&mut request).await.unwrap_or(0) == 0 {
                        break;
                    }
                }
                let body = r#"{"elements":[]}"#;
                let reply = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = conn.write_all(reply.as_bytes()).await;
            }
        });
        (url, hits)
    }

    /// An address nothing listens on.
    async fn dead() -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        format!("http://{}", listener.local_addr().unwrap())
    }

    fn tile() -> Bbox {
        crate::tiles::TileId::from_bng(321_000.0, 501_000.0).bbox()
    }

    #[tokio::test]
    async fn an_unreachable_server_hands_over_to_the_backup_and_stays_there() {
        let (backup, hits) = server("200 OK").await;
        let source = OverpassSource::with_servers(vec![dead().await, backup]).unwrap();
        assert!(source.roads(&tile()).await.unwrap().is_empty());
        assert_eq!(source.current.load(Ordering::Relaxed), 1);
        source.roads(&tile()).await.unwrap();
        assert_eq!(hits.load(Ordering::Relaxed), 2);
    }

    #[tokio::test]
    async fn the_backup_is_left_alone_while_the_main_server_answers() {
        for (status, ok) in [("200 OK", true), ("504 Gateway Timeout", false)] {
            let (main, _) = server(status).await;
            let (backup, hits) = server("200 OK").await;
            let source = OverpassSource::with_servers(vec![main, backup]).unwrap();
            assert_eq!(source.roads(&tile()).await.is_ok(), ok);
            assert_eq!(hits.load(Ordering::Relaxed), 0);
        }
    }

    #[tokio::test]
    async fn a_busy_backup_sends_the_next_try_back_to_the_main_server() {
        let (backup, _) = server("504 Gateway Timeout").await;
        let source = OverpassSource::with_servers(vec![dead().await, backup]).unwrap();
        let err = source.roads(&tile()).await.unwrap_err();
        assert!(matches!(err, DataError::RoadsBusy), "{err:?}");
        assert!(err.to_string().contains("too busy"));
        assert_eq!(source.current.load(Ordering::Relaxed), 0);
    }

    #[tokio::test]
    async fn says_so_plainly_when_no_server_can_be_reached() {
        let source = OverpassSource::with_servers(vec![dead().await, dead().await]).unwrap();
        let err = source.roads(&tile()).await.unwrap_err();
        assert!(err.to_string().contains("can't be reached"), "{err}");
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
