//! A name for a ride that followed no route, made up from where it went.

use std::collections::HashMap;

/// A place this near the line was ridden through.
const THROUGH_M: f64 = 700.0;
/// Back this close to the start, a ride is a loop.
const LOOP_M: f64 = 1500.0;
/// The most places a name mentions.
const PLACES: usize = 3;

/// A town or village, in BNG metres.
pub struct Town {
    pub name: String,
    pub at: [f64; 2],
}

/// Up to three of the places ridden through, in the order they came, as
/// "Ashby and Colby Loop"; none if there were none. `line` is in BNG metres.
pub fn by_places(line: &[[f64; 2]], towns: &[Town]) -> Option<String> {
    let (start, end) = (line.first()?, line.last()?);
    // Each place's nearest pass: how near, and when.
    let mut passed: Vec<(f64, usize, &str)> = Vec::new();
    for town in towns {
        let nearest = line
            .iter()
            .enumerate()
            .map(|(i, p)| (apart(p, &town.at), i))
            .min_by(|a, b| a.0.total_cmp(&b.0));
        let Some((d, i)) = nearest.filter(|(d, _)| *d < THROUGH_M) else {
            continue;
        };
        if !passed.iter().any(|(.., name)| *name == town.name) {
            passed.push((d, i, &town.name));
        }
    }
    passed.sort_by(|a, b| a.0.total_cmp(&b.0));
    passed.truncate(PLACES);
    passed.sort_by_key(|(_, i, _)| *i);
    let names: Vec<&str> = passed.iter().map(|(.., name)| *name).collect();
    let round = apart(start, end) < LOOP_M;
    match (names.as_slice(), round) {
        ([], _) => None,
        ([one], false) => Some(format!("Ride through {one}")),
        ([first, .., last], false) => Some(format!("{first} to {last}")),
        (all, true) => Some(format!("{} Loop", listed(all))),
    }
}

/// The roads ridden furthest along, as "High Street and Mill Lane". `ridden`
/// is the metres done on each stretch.
pub fn by_roads<'a>(ridden: impl Iterator<Item = (&'a str, f64)>) -> Option<String> {
    let mut far: HashMap<&str, f64> = HashMap::new();
    for (name, metres) in ridden {
        *far.entry(name).or_default() += metres;
    }
    let mut far: Vec<_> = far.into_iter().collect();
    far.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(b.0)));
    let names: Vec<&str> = far.into_iter().take(2).map(|(name, _)| name).collect();
    (!names.is_empty()).then(|| listed(&names))
}

fn listed(names: &[&str]) -> String {
    match names {
        [rest @ .., last] if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => names.concat(),
    }
}

fn apart(a: &[f64; 2], b: &[f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// A name as part of a file's: nothing any system would object to.
pub fn for_file(name: &str) -> String {
    let plain: String = name
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect();
    let mut out = String::new();
    for word in plain.split_whitespace() {
        if out.chars().count() + word.chars().count() >= 60 {
            break;
        }
        if !out.is_empty() {
            out.push('-');
        }
        out.push_str(word);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn towns() -> Vec<Town> {
        [
            ("Ashby", 0.0, 300.0),
            ("Colby", 5000.0, 100.0),
            ("Derby End", 9000.0, 200.0),
            ("Far Away", 5000.0, 4000.0),
            ("Nearly", 7000.0, 650.0),
        ]
        .map(|(name, e, n)| Town {
            name: name.into(),
            at: [e, n],
        })
        .into()
    }

    #[test]
    fn a_ride_is_named_after_the_places_it_went_through() {
        let out: Vec<[f64; 2]> = (0..=100).map(|i| [f64::from(i) * 100.0, 0.0]).collect();
        let name = |line: &[[f64; 2]]| by_places(line, &towns());
        assert_eq!(name(&out).unwrap(), "Ashby to Derby End");
        assert_eq!(name(&out[40..60]).unwrap(), "Ride through Colby");
        let back: Vec<_> = out.iter().chain(out.iter().rev()).copied().collect();
        assert_eq!(name(&back).unwrap(), "Ashby, Colby and Derby End Loop");
        assert_eq!(name(&out[20..30]), None);
        assert_eq!(name(&[]), None);
    }

    #[test]
    fn or_after_the_roads_it_was_longest_on() {
        let ridden = [
            ("Mill Lane", 50.0),
            ("High Street", 90.0),
            ("Mill Lane", 60.0),
            ("The Cut", 20.0),
        ];
        assert_eq!(
            by_roads(ridden.into_iter()).unwrap(),
            "Mill Lane and High Street"
        );
        assert_eq!(by_roads(std::iter::empty()), None);
    }

    #[test]
    fn a_name_in_a_file_name_is_only_letters_and_figures() {
        assert_eq!(
            for_file("Ashby, Colby/../ & Ötley: Loop?"),
            "Ashby-Colby-Ötley-Loop"
        );
        assert!(for_file(&"word ".repeat(40)).chars().count() <= 60);
        assert_eq!(for_file("***"), "");
    }
}
