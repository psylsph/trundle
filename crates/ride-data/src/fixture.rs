//! Fixture source for tests — serves committed fixture data, never touches the
//! network.
//!
//! Roads come from `fixtures/overpass/hardknott-pass.json` (the spike B
//! capture: 5 ways on Hardknott Pass). It returns the whole fixture regardless
//! of the bbox asked for — it's a stub, not a spatial index. Elevation returns
//! [`DataError::NoData`]; tests that need DTM bytes write them straight into
//! the [`crate::cache::AreaCache`] or use a mock source, so no test depends on
//! a large TIF being present.

use std::path::{Path, PathBuf};

use async_trait::async_trait;

use crate::overpass::parse_overpass;
use crate::source::{DataError, ElevationRaster, RoadWay, Source};
use crate::tiles::Bbox;

/// Resolves a path under the repo's `fixtures/` directory.
///
/// `CARGO_MANIFEST_DIR` is `crates/ride-data` at compile time, so
/// `../../fixtures` lands on the repo-root `fixtures/`.
fn fixture_path(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(rel)
}

/// A [`Source`] backed by committed fixtures.
pub struct FixtureSource {
    ways: Vec<RoadWay>,
}

impl FixtureSource {
    /// Loads the committed Overpass fixture.
    pub fn new() -> Result<Self, DataError> {
        let path = fixture_path("overpass/hardknott-pass.json");
        let json = std::fs::read_to_string(&path).map_err(|e| DataError::Cache {
            message: format!("cannot read fixture {}: {e}", path.display()),
        })?;
        let ways = parse_overpass(&json)?;
        Ok(Self { ways })
    }
}

impl Default for FixtureSource {
    fn default() -> Self {
        Self::new().expect("overpass fixture is committed and parseable")
    }
}

#[async_trait]
impl Source for FixtureSource {
    fn name(&self) -> &'static str {
        "fixture"
    }

    async fn roads(&self, _bbox: &Bbox) -> Result<Vec<RoadWay>, DataError> {
        // The whole fixture, whatever the bbox — a stub, not a spatial index.
        Ok(self.ways.clone())
    }

    async fn elevation(&self, _bbox: &Bbox) -> Result<ElevationRaster, DataError> {
        Err(DataError::NoData {
            service: "fixture".into(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixture_path_resolves_to_the_repo_fixtures_dir() {
        let path = fixture_path("overpass/hardknott-pass.json");
        assert!(path.exists(), "{}", path.display());
        assert!(path.ends_with("fixtures/overpass/hardknott-pass.json"));
    }

    #[test]
    fn loads_the_hardknott_ways() {
        let src = FixtureSource::new().unwrap();
        assert_eq!(src.ways.len(), 5);
        assert!(src.ways.iter().all(|w| !w.geometry.is_empty()));
        assert!(src.ways.iter().any(|w| w.tags.contains_key("highway")));
    }
}
