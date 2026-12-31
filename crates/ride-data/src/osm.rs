//! What OpenStreetMap's tags mean to the ride: which ways are drawn on the 3D
//! map and as what, which railways are on bridges, and which places are worth
//! naming. [`crate::extract`] reads the map itself.

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::source::{DataError, RoadWay};

type Tags = BTreeMap<String, String>;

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
    tags: Tags,
}

#[derive(Deserialize)]
struct GeoPoint {
    lat: f64,
    lon: f64,
}

/// Parse an Overpass JSON response, which is what the fixtures are, into road ways.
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

/// Whether a railway, in use or not, crosses a bridge here.
pub(crate) fn is_rail_bridge(tags: &Tags) -> bool {
    let tag = |key: &str| tags.get(key).map(String::as_str);
    matches!(
        tag("railway"),
        Some("rail" | "light_rail" | "narrow_gauge" | "preserved" | "subway" | "disused")
    ) && tag("bridge").is_some_and(|b| b != "no")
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

/// What a place is, if it is one to show. Settlements and peaks are points;
/// the rest can be outlines too.
pub(crate) fn landmark_kind(tags: &Tags, point: bool) -> Option<&'static str> {
    let tag = |key: &str| tags.get(key).map(String::as_str);
    let kind = match (tag("place"), tag("amenity"), tag("tourism")) {
        (Some("city" | "town"), ..) if point => "town",
        (Some("suburb" | "village" | "hamlet"), ..) if point => "village",
        (_, Some("cafe"), _) => "cafe",
        (_, Some("pub"), _) => "pub",
        (.., Some("viewpoint")) => "view",
        _ if point && tag("natural") == Some("peak") && tags.contains_key("name") => "view",
        _ if tag("railway") == Some("station") => "station",
        _ if tag("shop") == Some("bicycle") => "bikes",
        (.., Some("attraction" | "museum")) => "sight",
        _ if matches!(
            tag("historic"),
            Some("castle" | "manor" | "monument" | "ruins")
        ) || matches!(
            tag("man_made"),
            Some("windmill" | "watermill" | "lighthouse" | "obelisk")
        ) =>
        {
            "sight"
        }
        _ => return None,
    };
    // Many a viewpoint has no name, and is worth the ride.
    (kind == "view" || tags.contains_key("name")).then_some(kind)
}

/// The landmark with these tags, if it is one.
pub(crate) fn landmark(tags: &Tags, at: [f64; 2], point: bool) -> Option<Landmark> {
    let kind = landmark_kind(tags, point)?;
    let name = tags.get("name").map_or("Viewpoint", String::as_str);
    Some(Landmark {
        name: name.into(),
        kind: kind.into(),
        at,
    })
}

/// One place can be mapped as both a point and an outline: keep the first.
pub(crate) fn once_each(landmarks: Vec<Landmark>) -> Vec<Landmark> {
    let mut kept: Vec<Landmark> = Vec::new();
    for l in landmarks {
        let again = kept.iter().any(|k| {
            k.name == l.name
                && k.kind == l.kind
                && (k.at[0] - l.at[0]).abs() < 0.003
                && (k.at[1] - l.at[1]).abs() < 0.002
        });
        if !again {
            kept.push(l);
        }
    }
    kept
}

/// A house of two storeys, for buildings of unknown height.
pub const HOUSE_HEIGHT_M: f64 = 8.0;

/// Height in metres of a building way: the `height` tag, else storeys times
/// 3 m, else a default two-storey house.
fn building_height(tags: &Tags) -> f64 {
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

/// What a way is drawn as on the 3D map, if at all.
pub(crate) fn overlay_kind(tags: &Tags) -> Option<&'static str> {
    let tag = |key: &str| tags.get(key).map(String::as_str);
    if tags.contains_key("building") {
        return Some("building");
    }
    Some(match (tag("natural"), tag("landuse"), tag("leisure")) {
        (Some("wood"), ..) | (_, Some("forest"), _) => "wood",
        (Some("water"), ..) => "water",
        (.., Some("park")) | (_, Some("grass" | "meadow"), _) => "green",
        (_, Some("farmland"), _) => "farm",
        (_, Some("residential"), _) => "urban",
        _ => return None,
    })
}

/// A way as a GeoJSON polygon of its [`overlay_kind`], buildings with their
/// `height_m`.
pub(crate) fn overlay(way: &RoadWay) -> Option<serde_json::Value> {
    let kind = overlay_kind(&way.tags)?;
    if way.geometry.len() < 4 {
        return None;
    }
    let mut ring = way.geometry.clone();
    if ring.first() != ring.last() {
        ring.push(ring[0]);
    }
    let mut props = serde_json::json!({ "kind": kind });
    if kind == "building" {
        props["height_m"] = building_height(&way.tags).into();
    }
    Some(serde_json::json!({
        "type": "Feature",
        "properties": props,
        "geometry": { "type": "Polygon", "coordinates": [ring] },
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tags(pairs: &[(&str, &str)]) -> Tags {
        let own = |(k, v): &(&str, &str)| (k.to_string(), v.to_string());
        pairs.iter().map(own).collect()
    }

    #[test]
    fn landmarks_are_sorted_into_kinds_and_named_once() {
        let places = [
            (
                tags(&[("amenity", "cafe"), ("name", "Tea Pot")]),
                51.1,
                true,
            ),
            (
                tags(&[("amenity", "cafe"), ("name", "Tea Pot")]),
                51.1001,
                false,
            ),
            (
                tags(&[("historic", "castle"), ("name", "Keep")]),
                51.2,
                false,
            ),
            (
                tags(&[("historic", "milestone"), ("name", "7 Miles")]),
                51.2,
                true,
            ),
            (tags(&[("tourism", "viewpoint")]), 51.3, true),
            (tags(&[("tourism", "attraction")]), 51.3, true),
            (tags(&[("place", "hamlet"), ("name", "Nook")]), 51.3, true),
            (tags(&[("place", "village"), ("name", "Edge")]), 51.3, false),
            (tags(&[("shop", "bakery"), ("name", "Bun")]), 51.3, true),
        ];
        let found = places
            .iter()
            .filter_map(|(tags, lat, point)| landmark(tags, [-1.0, *lat], *point));
        let found = once_each(found.collect());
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
        assert_eq!(found[1].at, [-1.0, 51.2]);
    }

    #[test]
    fn overlays_close_rings_and_estimate_heights() {
        let way = |pairs: &[(&str, &str)], points: usize| RoadWay {
            id: 1,
            geometry: [
                [-3.2, 54.4],
                [-3.2, 54.401],
                [-3.201, 54.401],
                [-3.2005, 54.4005],
            ][..points]
                .to_vec(),
            tags: tags(pairs),
        };
        let house = overlay(&way(&[("building", "yes"), ("building:levels", "2")], 4)).unwrap();
        assert_eq!(house["properties"]["kind"], "building");
        assert_eq!(house["properties"]["height_m"], 6.0);
        let ring = house["geometry"]["coordinates"][0].as_array().unwrap();
        assert_eq!(ring.len(), 5, "the open way is closed into a ring");
        let kind = |pairs: &[(&str, &str)]| {
            overlay(&way(pairs, 4)).map(|f| f["properties"]["kind"].as_str().unwrap().to_owned())
        };
        assert_eq!(kind(&[("natural", "water")]).unwrap(), "water");
        assert_eq!(kind(&[("leisure", "park")]).unwrap(), "green");
        assert_eq!(kind(&[("highway", "residential")]), None);
        assert_eq!(overlay(&way(&[("natural", "wood")], 3)), None);
    }

    #[test]
    fn only_a_bridge_with_a_railway_on_it_is_a_rail_bridge() {
        assert!(is_rail_bridge(&tags(&[
            ("railway", "rail"),
            ("bridge", "yes")
        ])));
        assert!(!is_rail_bridge(&tags(&[
            ("railway", "rail"),
            ("bridge", "no")
        ])));
        assert!(!is_rail_bridge(&tags(&[("railway", "rail")])));
        assert!(!is_rail_bridge(&tags(&[
            ("railway", "tram"),
            ("bridge", "yes")
        ])));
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
