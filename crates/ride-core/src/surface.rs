//! `surface` — what a road is made of, and how much harder it rolls.

use serde::Serialize;

use crate::graph::SegmentTags;

/// Ground by how it rolls.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Surface {
    Paved,
    /// Fine or rolled stone: a good towpath.
    FineGravel,
    /// Loose stone, or only known to be unpaved.
    Gravel,
    /// Earth, grass, sand and mud.
    Ground,
}

impl Surface {
    /// From the map's `surface`, else what a way of its class is usually like.
    pub fn of(tags: &SegmentTags) -> Self {
        let said = tags.surface.as_deref().and_then(|s| {
            // "gravel;dirt" and "concrete:plates": the first word decides.
            Some(match s.split([';', ':']).next()?.trim() {
                "asphalt" | "paved" | "concrete" | "chipseal" | "paving_stones" | "sett"
                | "cobblestone" | "unhewn_cobblestone" | "bricks" | "brick" | "metal" | "wood"
                | "tartan" | "acrylic" => Self::Paved,
                "compacted" | "fine_gravel" => Self::FineGravel,
                "gravel" | "unpaved" | "pebblestone" | "rock" | "stone" | "grass_paver" => {
                    Self::Gravel
                }
                "ground" | "dirt" | "earth" | "grass" | "mud" | "sand" | "woodchips" | "clay" => {
                    Self::Ground
                }
                _ => return None,
            })
        });
        said.unwrap_or(match tags.highway.as_deref() {
            Some("bridleway") => Self::Ground,
            Some("track" | "path") => Self::Gravel,
            _ => Self::Paved,
        })
    }

    pub fn is_paved(self) -> bool {
        self == Self::Paved
    }

    /// Rolling resistance on top of the bike's own on tarmac (0.005).
    pub fn extra_crr(self) -> f64 {
        match self {
            Self::Paved => 0.0,
            Self::FineGravel => 0.001,
            Self::Gravel => 0.004,
            Self::Ground => 0.005,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::physics::{RiderParams, steady_state_speed};

    fn of(highway: &str, surface: Option<&str>) -> Surface {
        Surface::of(&SegmentTags {
            highway: Some(highway.into()),
            surface: surface.map(Into::into),
            ..SegmentTags::default()
        })
    }

    #[test]
    fn rougher_ground_is_slower() {
        let p = RiderParams::default();
        let speed = |s| steady_state_speed(&p.on(s), 150.0, 0.0, 30.0) * 3.6;
        let [road, fine, gravel, ground] = [
            Surface::Paved,
            Surface::FineGravel,
            Surface::Gravel,
            Surface::Ground,
        ]
        .map(speed);
        assert!(road > fine && fine > gravel && gravel > ground);
        assert!((2.0..5.0).contains(&(road - ground)), "{road} {ground}");
    }

    #[test]
    fn the_map_decides_before_the_kind_of_way() {
        assert_eq!(of("track", Some("asphalt")), Surface::Paved);
        assert_eq!(of("cycleway", Some("fine_gravel")), Surface::FineGravel);
        assert_eq!(of("unclassified", Some("unpaved")), Surface::Gravel);
        assert_eq!(of("track", Some("dirt;gravel")), Surface::Ground);
        assert_eq!(of("service", Some("concrete:plates")), Surface::Paved);
    }

    #[test]
    fn untagged_and_unknown_surfaces_go_by_the_kind_of_way() {
        for surface in [None, Some("bad")] {
            assert_eq!(of("bridleway", surface), Surface::Ground);
            assert_eq!(of("track", surface), Surface::Gravel);
            assert_eq!(of("tertiary", surface), Surface::Paved);
            assert_eq!(of("footway", surface), Surface::Paved);
        }
        assert!(Surface::of(&SegmentTags::default()).is_paved());
    }
}
