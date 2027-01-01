//! Which sides of a road have a pavement. OpenStreetMap says for about a third
//! of streets; for the rest, street lights and the houses along it are a good
//! guide. The 1 m heights are not: averaged along a street they hint at a
//! kerb, but tell its side no better than a coin (tried 2026-12-29).

use std::collections::{BTreeMap, HashMap, HashSet};

use ride_core::area::AreaPack;
use ride_core::graph::{Graph, Segment};
use ride_core::surface::Surface;

use crate::cache::AreaCache;
use crate::coords::wgs84_to_bng;
use crate::source::DataError;
use crate::tiles::Bbox;

type Xy = [f64; 2];
/// Left and right, going the way the road's points run.
pub type Sides = [bool; 2];

/// The rider's own corrections, in the cache folder: road names, each with
/// `north`, `east`, `south`, `west`, `both` or `none`.
pub const CORRECTIONS: &str = "pavements.json";
/// A house this near counts, metres.
const NEAR_M: f64 = 30.0;
/// This many near each point of a street, on average, and it has pavements: so
/// it was for 72 of the 85 tagged streets round home.
const HOUSES: f64 = 2.5;
/// Less street than this is too little to go by, metres.
const SHORT_M: f64 = 40.0;
/// How far a built road may lie from the way it was built from, metres.
const SAME_M: f64 = 4.0;

struct Way {
    bbox: Bbox,
    line: Vec<Xy>,
    class: String,
    sides: Sides,
}

pub struct Pavements {
    ways: Vec<Way>,
    corrections: BTreeMap<String, String>,
    houses: HashMap<(i64, i64), Vec<Xy>>,
    named: HashMap<String, Vec<u32>>,
    known: HashMap<u32, Sides>,
}

fn is_street(class: &str) -> bool {
    matches!(
        class,
        "residential" | "living_street" | "unclassified" | "tertiary"
    )
}

/// What the tags say; `None` if nothing.
fn tagged(tags: &BTreeMap<String, String>) -> Option<Sides> {
    let get = |key: &str| tags.get(key).map(String::as_str);
    let is = |v: &str| !matches!(v, "no" | "none");
    let all = match get("sidewalk") {
        Some("left") => Some([true, false]),
        Some("right") => Some([false, true]),
        other => other.map(|v| [is(v); 2]),
    };
    let all = get("sidewalk:both").map(|v| [is(v); 2]).or(all);
    let [left, right] = ["sidewalk:left", "sidewalk:right"].map(|k| get(k).map(is));
    if all.is_some() || left.is_some() || right.is_some() {
        let [l, r] = all.unwrap_or_default();
        return Some([left.unwrap_or(l), right.unwrap_or(r)]);
    }
    let lit = get("lit") == Some("yes") && get("highway").is_some_and(is_street);
    lit.then_some([true; 2])
}

/// The side of `road` that a correction means.
fn corrected(said: &str, road: &Segment) -> Option<Sides> {
    let [x, y] = match said {
        "both" => return Some([true; 2]),
        "none" => return Some([false; 2]),
        "north" => [0.0, 1.0],
        "east" => [1.0, 0.0],
        "south" => [0.0, -1.0],
        "west" => [-1.0, 0.0],
        _ => return None,
    };
    let (a, b) = (road.points.first()?, road.points.last()?);
    // Left of the road is its direction turned a quarter anticlockwise.
    let left = (a[1] - b[1]) * x + (b[0] - a[0]) * y > 0.0;
    Some([left, !left])
}

fn cell([e, n]: Xy) -> (i64, i64) {
    ((e / NEAR_M).floor() as i64, (n / NEAR_M).floor() as i64)
}

/// How far `p` is from a line, and which way the line runs there.
fn beside(line: &[Xy], p: Xy) -> Option<(f64, Xy)> {
    line.windows(2)
        .map(|w| {
            let d = [w[1][0] - w[0][0], w[1][1] - w[0][1]];
            let len2 = (d[0] * d[0] + d[1] * d[1]).max(1e-9);
            let t = ((p[0] - w[0][0]) * d[0] + (p[1] - w[0][1]) * d[1]) / len2;
            let t = t.clamp(0.0, 1.0);
            let off = (p[0] - w[0][0] - t * d[0]).hypot(p[1] - w[0][1] - t * d[1]);
            (off, d)
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
}

impl Pavements {
    /// `houses`: the middle of every building on the map.
    pub fn read(
        cache: &AreaCache,
        area: &AreaPack,
        houses: impl Iterator<Item = Xy>,
    ) -> Result<Self, DataError> {
        let mut ways = BTreeMap::new();
        for tile in cache.tile_sizes()?.into_keys() {
            for way in cache.cached_roads(tile)?.unwrap_or_default() {
                let Some(sides) = tagged(&way.tags) else {
                    continue;
                };
                let line: Vec<Xy> = way
                    .geometry
                    .iter()
                    .filter_map(|&[lon, lat]| wgs84_to_bng(lat, lon).ok())
                    .map(|(e, n)| [e, n])
                    .collect();
                let boxes = line.iter().map(|&[e, n]| Bbox::new(e, n, e, n));
                let Some(bbox) = boxes.reduce(|a, b| a.union(&b)) else {
                    continue;
                };
                let class = way.tags.get("highway").cloned().unwrap_or_default();
                // A way crossing tiles comes whole from each of them.
                ways.insert(
                    way.id,
                    Way {
                        bbox: bbox.expanded(SAME_M),
                        line,
                        class,
                        sides,
                    },
                );
            }
        }
        let corrections = std::fs::read(cache.root().join(CORRECTIONS)).ok();
        let corrections = corrections.and_then(|b| serde_json::from_slice(&b).ok());
        let mut found = Self {
            ways: ways.into_values().collect(),
            corrections: corrections.unwrap_or_default(),
            houses: HashMap::new(),
            named: HashMap::new(),
            known: HashMap::new(),
        };
        for house in houses {
            found.houses.entry(cell(house)).or_default().push(house);
        }
        for id in 0..area.graph.segment_count() as u32 {
            if let Some(name) = area.graph.segment(id).and_then(|s| s.tags.name.clone()) {
                found.named.entry(name).or_default().push(id);
            }
        }
        Ok(found)
    }

    pub fn of(&mut self, graph: &Graph, id: u32) -> Sides {
        if let Some(&sides) = self.known.get(&id) {
            return sides;
        }
        let Some(road) = graph.segment(id) else {
            return [false; 2];
        };
        let name = road.tags.name.as_ref();
        let said = name.and_then(|n| corrected(self.corrections.get(n)?, road));
        if let Some(sides) = said.or_else(|| self.by_tags(road)) {
            self.known.insert(id, sides);
            return sides;
        }
        // The whole street at once, so that it does not change at each junction.
        let street = self.street(graph, road);
        let sides = [self.has_houses(graph, &street); 2];
        for &id in &street {
            if graph.segment(id).is_some_and(|s| self.by_tags(s).is_none()) {
                self.known.insert(id, sides);
            }
        }
        sides
    }

    fn by_tags(&self, road: &Segment) -> Option<Sides> {
        let class = road.tags.highway.as_deref()?;
        let (middle, heading) = road.point_at(road.length_m() / 2.0);
        let near = self
            .ways
            .iter()
            .filter(|w| w.class == class && w.bbox.contains(middle[0], middle[1]));
        let (off, way, d) = near
            .filter_map(|w| beside(&w.line, middle).map(|(off, d)| (off, w, d)))
            .min_by(|a, b| a.0.total_cmp(&b.0))?;
        let same_way = d[0] * heading.cos() + d[1] * heading.sin() >= 0.0;
        let [left, right] = way.sides;
        (off < SAME_M).then_some(if same_way {
            [left, right]
        } else {
            [right, left]
        })
    }

    /// The pieces of the same name that join up with this one.
    fn street(&self, graph: &Graph, road: &Segment) -> Vec<u32> {
        let mut street = vec![road.id];
        let name = road.tags.name.as_ref();
        let Some(all) = name.and_then(|n| self.named.get(n)) else {
            return street;
        };
        let mut nodes = HashSet::from([road.from, road.to]);
        let mut left: Vec<u32> = all.iter().copied().filter(|&id| id != road.id).collect();
        loop {
            let had = street.len();
            left.retain(|&id| {
                let joins = graph.segment(id).filter(|s| {
                    s.tags.highway == road.tags.highway
                        && (nodes.contains(&s.from) || nodes.contains(&s.to))
                });
                if let Some(s) = joins {
                    nodes.extend([s.from, s.to]);
                    street.push(id);
                }
                joins.is_none()
            });
            if street.len() == had {
                return street;
            }
        }
    }

    fn has_houses(&self, graph: &Graph, street: &[u32]) -> bool {
        let pieces = || street.iter().filter_map(|&id| graph.segment(id));
        let fits = |s: &Segment| {
            s.tags.highway.as_deref().is_some_and(is_street) && Surface::of(&s.tags).is_paved()
        };
        pieces().all(fits)
            && pieces().map(Segment::length_m).sum::<f64>() >= SHORT_M
            && self.houses_near(pieces().flat_map(|s| &s.points)) >= HOUSES
    }

    /// How many houses are near each of these places, on average.
    fn houses_near<'a>(&self, places: impl Iterator<Item = &'a Xy>) -> f64 {
        let (mut count, mut total) = (0, 0);
        for &p in places {
            let (i, j) = cell(p);
            total += 1;
            count += (i - 1..=i + 1)
                .flat_map(|i| (j - 1..=j + 1).map(move |j| (i, j)))
                .filter_map(|c| self.houses.get(&c))
                .flatten()
                .filter(|h| (h[0] - p[0]).hypot(h[1] - p[1]) < NEAR_M)
                .count();
        }
        f64::from(count as u32) / f64::from(total.max(1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::RoadWay;
    use crate::tiles::TileId;
    use ride_core::area::SegmentProfile;
    use ride_core::graph::SegmentTags;

    fn tags(list: &[(&str, &str)]) -> BTreeMap<String, String> {
        list.iter().map(|&(k, v)| (k.into(), v.into())).collect()
    }

    /// Two pieces of High Street, 100 m each, running east then on east.
    fn street() -> AreaPack {
        let mut g = Graph::new();
        let nodes = [0.0, 100.0, 200.0].map(|x| g.add_node([480_000.0 + x, 240_100.0]));
        for (id, from) in [(0, 0.0), (1, 100.0)] {
            g.add_segment(Segment {
                id,
                from: nodes[id as usize],
                to: nodes[id as usize + 1],
                points: (0..=20)
                    .map(|i| [480_000.0 + from + 5.0 * f64::from(i), 240_100.0])
                    .collect(),
                tags: SegmentTags {
                    name: Some("High Street".into()),
                    highway: Some("residential".into()),
                    ..SegmentTags::default()
                },
            });
        }
        g.finish();
        let profile = SegmentProfile {
            elev_m: vec![50.0; 21],
            grade_pct: vec![0.0; 21],
        };
        AreaPack::new(g, vec![profile.clone(), profile], None).unwrap()
    }

    /// A house every 10 m on both sides, for the first `length` metres.
    fn houses(length: i32) -> impl Iterator<Item = Xy> {
        (0..length / 10)
            .flat_map(|i| [-15.0, 15.0].map(|y| [480_000.0 + 10.0 * f64::from(i), 240_100.0 + y]))
    }

    #[test]
    fn tags_say_which_side() {
        let of = |list| tagged(&tags(list));
        assert_eq!(of(&[("sidewalk", "left")]), Some([true, false]));
        assert_eq!(of(&[("sidewalk", "no")]), Some([false; 2]));
        assert_eq!(of(&[("sidewalk", "separate")]), Some([true; 2]));
        assert_eq!(
            of(&[("sidewalk:both", "yes"), ("sidewalk:left", "no")]),
            Some([false, true])
        );
        assert_eq!(of(&[("sidewalk:right", "separate")]), Some([false, true]));
        assert_eq!(of(&[("sidewalk:both:surface", "asphalt")]), None);
        let lit = |class| tagged(&tags(&[("lit", "yes"), ("highway", class)]));
        assert_eq!(
            (lit("residential"), lit("primary")),
            (Some([true; 2]), None)
        );
    }

    #[test]
    fn the_way_and_the_road_may_run_opposite_ways() {
        let tmp = tempfile::tempdir().unwrap();
        let cache = AreaCache::open(tmp.path()).unwrap();
        // Drawn from east to west beside the first piece, pavement on its left: south.
        let geometry = [480_100.0, 480_000.0].map(|e| {
            let (lat, lon) = crate::coords::bng_to_wgs84(e, 240_100.0).unwrap();
            [lon, lat]
        });
        let way = RoadWay {
            id: 7,
            geometry: geometry.to_vec(),
            tags: tags(&[("highway", "residential"), ("sidewalk", "left")]),
        };
        cache
            .put_roads(TileId::from_bng(480_000.0, 240_100.0), &[way])
            .unwrap();
        let area = street();
        let mut p = Pavements::read(&cache, &area, houses(200)).unwrap();
        assert_eq!(p.of(&area.graph, 0), [false, true]);
        // No tag on the second: by its houses, whichever is asked first.
        assert_eq!(p.of(&area.graph, 1), [true; 2]);
        assert_eq!(p.of(&area.graph, 0), [false, true]);
    }

    #[test]
    fn a_street_is_judged_whole_by_its_houses() {
        let tmp = tempfile::tempdir().unwrap();
        let cache = AreaCache::open(tmp.path()).unwrap();
        let area = street();
        let both = |length| {
            let mut p = Pavements::read(&cache, &area, houses(length)).unwrap();
            [p.of(&area.graph, 0), p.of(&area.graph, 1)]
        };
        assert_eq!(both(200), [[true; 2]; 2]);
        assert_eq!(both(140), [[true; 2]; 2]);
        assert_eq!(both(20), [[false; 2]; 2]);
    }

    #[test]
    fn the_rider_knows_best() {
        let tmp = tempfile::tempdir().unwrap();
        let cache = AreaCache::open(tmp.path()).unwrap();
        let area = street();
        let with = |text: &str| {
            std::fs::write(tmp.path().join(CORRECTIONS), text).unwrap();
            let mut p = Pavements::read(&cache, &area, houses(200)).unwrap();
            p.of(&area.graph, 0)
        };
        assert_eq!(with(r#"{ "High Street": "north" }"#), [true, false]);
        assert_eq!(with(r#"{ "High Street": "south" }"#), [false, true]);
        assert_eq!(with(r#"{ "High Street": "none" }"#), [false; 2]);
        assert_eq!(with("not json"), [true; 2]);
    }
}
