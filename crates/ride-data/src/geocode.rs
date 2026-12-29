//! Postcode / place search through Nominatim (implementation-plan §5.1).
//! Personal use only: at most one request a second, answers cached for good.
//! Nominatim sees the query (build plan §10).

use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;
use tokio::time::Instant;

use crate::source::DataError;
use crate::store::Store;

const URL: &str = "https://nominatim.openstreetmap.org/search";
const USER_AGENT: &str = concat!("local-ride/", env!("CARGO_PKG_VERSION"));
const MIN_GAP: Duration = Duration::from_secs(1);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Place {
    pub name: String,
    pub lat: f64,
    pub lon: f64,
}

pub fn parse(json: &str) -> Result<Vec<Place>, DataError> {
    #[derive(Deserialize)]
    struct Hit {
        display_name: String,
        lat: String,
        lon: String,
    }
    let bad = |message: String| DataError::Parse {
        service: "nominatim".into(),
        message,
    };
    let hits: Vec<Hit> = serde_json::from_str(json).map_err(|e| bad(e.to_string()))?;
    hits.into_iter()
        .map(|h| {
            Ok(Place {
                name: h.display_name,
                lat: h.lat.parse().map_err(|_| bad("bad latitude".into()))?,
                lon: h.lon.parse().map_err(|_| bad("bad longitude".into()))?,
            })
        })
        .collect()
}

#[derive(Default)]
pub struct Geocoder {
    last: Mutex<Option<Instant>>,
}

impl Geocoder {
    /// Search Great Britain for `query`, from the cache when possible.
    pub async fn search(&self, store: &Store, query: &str) -> Result<Vec<Place>, DataError> {
        let query = query.trim().to_lowercase();
        let key = format!("geocode:{query}");
        if let Some(json) = store.get(&key)? {
            return parse(&json);
        }
        let mut last = self.last.lock().await;
        if let Some(at) = *last {
            tokio::time::sleep_until(at + MIN_GAP).await;
        }
        *last = Some(Instant::now());
        let req = |e| DataError::req("nominatim", e);
        let client = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(req)?;
        let resp = client
            .get(URL)
            .query(&[
                ("q", query.as_str()),
                ("format", "jsonv2"),
                ("limit", "5"),
                ("countrycodes", "gb"),
            ])
            .send()
            .await
            .map_err(req)?;
        if !resp.status().is_success() {
            return Err(DataError::Status {
                service: "nominatim".into(),
                status: resp.status().as_u16(),
            });
        }
        let text = resp.text().await.map_err(req)?;
        let places = parse(&text)?;
        if !places.is_empty() {
            store.put(&key, &text)?;
        }
        Ok(places)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn cached_queries_never_touch_the_network() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("s.sqlite")).unwrap();
        store
            .put(
                "geocode:ca20 1ex",
                r#"[{"display_name":"Boot","lat":"54.39","lon":"-3.27"}]"#,
            )
            .unwrap();
        let hits = Geocoder::default()
            .search(&store, " CA20 1EX ")
            .await
            .unwrap();
        assert_eq!(hits[0].name, "Boot");
        assert_eq!(hits[0].lat, 54.39);
    }
}
