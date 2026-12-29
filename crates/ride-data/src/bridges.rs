//! Railway bridges over roads, for the 3D map. The ground model has the bank on
//! either side and nothing between, so the bridge is built from the two: brick
//! walls beside the road, a deck at the height of the bank, and parapets.

use ride_core::area::AreaPack;
use serde_json::{Value, json};

use crate::cache::AreaCache;
use crate::coords::bng_to_wgs84;
use crate::dem;
use crate::source::DataError;

/// Width of the deck, one track, metres.
const DECK_M: f64 = 5.0;
const DECK_THICK_M: f64 = 1.2;
const PARAPET_M: f64 = 1.1;
/// Verge between the tarmac and the wall.
const CLEAR_M: f64 = 1.5;
/// How far the walls run on into the bank: past where the drawn ground was
/// levelled for the road.
const INTO_BANK_M: f64 = 20.0;
/// The least room for a road under a railway, and the most that is believable.
const RISE_M: std::ops::RangeInclusive<f64> = 3.5..=25.0;

const BRICK: &str = "#9a5a45";
const COPING: &str = "#84503f";
const DECK: &str = "#6d6863";

type Xy = [f64; 2];

/// Bridges for railway `lines` (BNG) as GeoJSON features of kind `bridge`.
pub fn features(
    cache: &AreaCache,
    lines: &[Vec<Xy>],
    area: &AreaPack,
) -> Result<Vec<Value>, DataError> {
    let mut ground = dem::Ground::open(cache)?;
    Ok(lines
        .iter()
        .flat_map(|line| build(line, area, &mut |p| ground.at(p[0], p[1])))
        .collect())
}

/// Where a straight piece of railway crosses roads: distances along it from
/// `a`, the half width to keep open, and the height of the road.
fn crossings(a: Xy, dir: Xy, len: f64, area: &AreaPack) -> Vec<(f64, f64, f64)> {
    let mid = [a[0] + dir[0] * len / 2.0, a[1] + dir[1] * len / 2.0];
    let mut found: Vec<(f64, f64, f64)> = Vec::new();
    for (id, _, _) in area.graph.within(mid, len / 2.0 + 1.0) {
        let Some(seg) = area.graph.segment(id) else {
            continue;
        };
        // The road is the one on top there, or out of sight.
        if seg.tags.bridge || seg.tags.tunnel {
            continue;
        }
        let half = match seg.tags.highway.as_deref().unwrap_or("") {
            "trunk" | "primary" => 4.0,
            "secondary" => 3.5,
            "track" | "bridleway" | "service" => 2.0,
            "path" | "cycleway" | "footway" => 1.5,
            _ => 3.0,
        };
        let mut along = 0.0;
        for leg in seg.points.windows(2) {
            let (p, d) = (leg[0], [leg[1][0] - leg[0][0], leg[1][1] - leg[0][1]]);
            let road_len = d[0].hypot(d[1]);
            let cross = dir[0] * d[1] - dir[1] * d[0];
            let from = [p[0] - a[0], p[1] - a[1]];
            if road_len > 0.0 && cross.abs() > 1e-9 {
                let s = (from[0] * d[1] - from[1] * d[0]) / cross;
                let t = (from[0] * dir[1] - from[1] * dir[0]) / cross;
                if (0.0..=len).contains(&s)
                    && (0.0..=1.0).contains(&t)
                    && let Some(height) = area.elev_at(id, along + t * road_len)
                {
                    // A railway at a slant needs a longer opening.
                    let slant = (cross.abs() / road_len).max(0.35);
                    found.push((s, (half + CLEAR_M) / slant, height));
                }
            }
            along += road_len;
        }
    }
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    // The same road twice, where two pieces of it meet under the bridge.
    found.dedup_by(|b, a| (b.0 - a.0).abs() < 1.0);
    found
}

fn build(line: &[Xy], area: &AreaPack, ground: &mut dyn FnMut(Xy) -> Option<f64>) -> Vec<Value> {
    let mut out = Vec::new();
    for leg in line.windows(2) {
        let (dx, dy) = (leg[1][0] - leg[0][0], leg[1][1] - leg[0][1]);
        let len = dx.hypot(dy);
        if len < 0.5 {
            continue;
        }
        let (a, dir) = (leg[0], [dx / len, dy / len]);
        let open = crossings(a, dir, len, area);
        let (Some(first), Some(last)) = (open.first(), open.last()) else {
            continue;
        };
        let (from, to) = (first.0 - first.1, last.0 + last.1);
        let point = |s: f64, side: f64| {
            [
                a[0] + dir[0] * s - dir[1] * side,
                a[1] + dir[1] * s + dir[0] * side,
            ]
        };

        // The railway is as high as the bank it comes off.
        let mut bank: Vec<f64> = (1..=5)
            .flat_map(|i| [from - 4.0 * f64::from(i), to + 4.0 * f64::from(i)])
            .filter_map(|s| ground(point(s, 0.0)))
            .collect();
        bank.sort_by(f64::total_cmp);
        let Some(&level) = bank.get(bank.len() / 2) else {
            continue;
        };
        let road = open.iter().map(|o| o.2).fold(f64::INFINITY, f64::min);
        let rise = level - road;
        if !RISE_M.contains(&rise) {
            continue;
        }

        let mut add =
            |s: (f64, f64), side: (f64, f64), lean: f64, height: (f64, f64), part: &str| {
                let color = match part {
                    "wall" => BRICK,
                    "deck" => DECK,
                    _ => COPING,
                };
                // The map stands a shape on the ground at the average of its
                // corners. Extra ones at the road end put that on the road, which
                // is level, rather than part way up the bank.
                let (near, far) = if lean < 0.0 { (s.1, s.0) } else { s };
                let extra = if lean == 0.0 { 1 } else { 12 };
                let mut ring: Vec<Xy> = (0..=extra)
                    .map(|i| side.0 + (side.1 - side.0) * f64::from(i) / f64::from(extra))
                    .map(|w| point(near, w))
                    .collect();
                ring.push(point(far, side.1));
                ring.push(point(far, side.0));
                ring.push(ring[0]);
                let ring: Option<Vec<Xy>> = ring
                    .into_iter()
                    .map(|p| bng_to_wgs84(p[0], p[1]).ok().map(|(lat, lon)| [lon, lat]))
                    .collect();
                out.extend(ring.map(|ring| {
                    json!({
                        "type": "Feature",
                        "properties": {
                            "kind": "bridge", "part": part, "color": color,
                            "base": height.0, "height": height.1,
                            // What those two are measured from.
                            "road": road,
                        },
                        "geometry": { "type": "Polygon", "coordinates": [ring] },
                    })
                }));
            };
        let w = DECK_M / 2.0;
        let under = rise - DECK_THICK_M;
        add(
            (from - INTO_BANK_M, from),
            (-w, w),
            -1.0,
            (0.0, under),
            "wall",
        );
        add((to, to + INTO_BANK_M), (-w, w), 1.0, (0.0, under), "wall");
        // Between two roads, a pier.
        for pair in open.windows(2) {
            let gap = (pair[0].0 + pair[0].1, pair[1].0 - pair[1].1);
            if gap.1 - gap.0 > 0.5 {
                add(gap, (-w, w), 0.0, (0.0, under), "wall");
            }
        }
        let all = (from - INTO_BANK_M, to + INTO_BANK_M);
        add(all, (-w, w), 0.0, (under, rise), "deck");
        for side in [(-w - 0.4, -w), (w, w + 0.4)] {
            add(all, side, 0.0, (under, rise + PARAPET_M), "parapet");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use ride_core::area::SegmentProfile;
    use ride_core::graph::{Graph, Segment, SegmentTags};

    /// A road running north at 100 m, crossed at e = 460 000 by the railway.
    fn road(bridge: bool) -> AreaPack {
        let mut graph = Graph::new();
        let (a, b) = ([460_000.0, 134_900.0], [460_000.0, 135_100.0]);
        let (from, to) = (graph.add_node(a), graph.add_node(b));
        graph.add_segment(Segment {
            id: 0,
            from,
            to,
            points: vec![a, b],
            tags: SegmentTags {
                bridge,
                ..SegmentTags::default()
            },
        });
        graph.finish();
        let profile = SegmentProfile {
            elev_m: vec![100.0; 2],
            grade_pct: vec![0.0; 2],
        };
        AreaPack::new(graph, vec![profile], None).unwrap()
    }

    const RAILWAY: [Xy; 2] = [[459_992.0, 135_000.0], [460_008.0, 135_000.0]];

    fn bank(height: f64) -> impl FnMut(Xy) -> Option<f64> {
        move |p| {
            Some(if (p[0] - 460_000.0).abs() < 5.0 {
                100.0
            } else {
                height
            })
        }
    }

    #[test]
    fn a_railway_on_a_bank_gets_a_bridge_the_road_fits_under() {
        let parts = build(&RAILWAY, &road(false), &mut bank(109.0));
        assert_eq!(parts.len(), 5, "two walls, a deck and two parapets");
        for part in &parts {
            assert_eq!(part["properties"]["road"], 100.0);
            let base = part["properties"]["base"].as_f64().unwrap();
            let top = part["properties"]["height"].as_f64().unwrap();
            let ring = part["geometry"]["coordinates"][0].as_array().unwrap();
            let e: Vec<f64> = ring
                .iter()
                .map(|p| {
                    let (lon, lat) = (p[0].as_f64().unwrap(), p[1].as_f64().unwrap());
                    crate::coords::wgs84_to_bng(lat, lon).unwrap().0 - 460_000.0
                })
                .collect();
            let across = e.iter().any(|&e| e < 0.0) && e.iter().any(|&e| e > 0.0);
            if across {
                assert!(base > 7.0, "clear of the road: {base}");
                assert!((9.0..10.5).contains(&top), "{top}");
            } else {
                assert_eq!(base, 0.0);
                assert!(e.iter().all(|e| e.abs() > 4.0), "off the tarmac: {e:?}");
            }
            // Stands on the level ground by the road, not up the bank.
            let corners = &e[..e.len() - 1];
            let middle = corners.iter().sum::<f64>() / corners.len() as f64;
            assert!(middle.abs() < 10.0, "{middle}");
        }
    }

    #[test]
    fn no_bridge_where_the_road_does_not_go_under() {
        // Level with the road, or below it.
        assert!(build(&RAILWAY, &road(false), &mut bank(100.5)).is_empty());
        assert!(build(&RAILWAY, &road(false), &mut bank(92.0)).is_empty());
        // The road is the bridge.
        assert!(build(&RAILWAY, &road(true), &mut bank(109.0)).is_empty());
        // No road there, or no ground known.
        let away = RAILWAY.map(|p| [p[0], p[1] + 500.0]);
        assert!(build(&away, &road(false), &mut bank(109.0)).is_empty());
        assert!(build(&RAILWAY, &road(false), &mut |_| None).is_empty());
    }
}
