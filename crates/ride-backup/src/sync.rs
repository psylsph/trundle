//! What to send and what to fetch. Files are known by their contents, so one
//! already there is never sent twice, whatever it is called.

use std::collections::HashSet;
use std::path::PathBuf;

use crate::{BackupError, Cloud, Kind, Remote, sha256};

/// A file here that should have a copy in the cloud.
#[derive(Debug, Clone)]
pub struct Item {
    pub kind: Kind,
    pub name: String,
    pub held: Held,
}

/// Files are read one at a time, when their turn comes.
#[derive(Debug, Clone)]
pub enum Held {
    File(PathBuf),
    Bytes(Vec<u8>),
}

impl Item {
    fn read(&self) -> Result<Vec<u8>, BackupError> {
        match &self.held {
            Held::Bytes(b) => Ok(b.clone()),
            Held::File(path) => std::fs::read(path).map_err(|e| BackupError::Io(e.to_string())),
        }
    }

    /// Deleted since it was listed, which is no failure.
    fn is_gone(&self) -> bool {
        matches!(&self.held, Held::File(path) if !path.exists())
    }
}

/// Files as they are known: by kind and [`sha256`].
pub type Sums = HashSet<(Kind, String)>;

pub fn sums(items: &[Item]) -> Sums {
    items
        .iter()
        .filter_map(|i| Some((i.kind, sha256(&i.read().ok()?))))
        .collect()
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Report {
    pub rides: usize,
    pub routes: usize,
    /// The names of files that did not go through, each with why.
    pub failed: Vec<String>,
}

impl Report {
    fn count(&mut self, kind: Kind) {
        match kind {
            Kind::Ride => self.rides += 1,
            Kind::Route => self.routes += 1,
            // Only who made it knows how many rides are in it.
            Kind::Settings | Kind::History => {}
        }
    }

    /// Carry on past a file that alone is at fault; stop for anything else.
    pub fn fail(&mut self, name: &str, e: BackupError) -> Result<(), BackupError> {
        if !e.is_one_file() {
            return Err(e);
        }
        self.failed.push(format!("{name}: {e}"));
        Ok(())
    }
}

/// How far it has got: done, and how many in all.
pub type Progress<'a> = &'a (dyn Fn(usize, usize) + Send + Sync);

/// Send what the cloud lacks. A settings file replaces the one of its name,
/// which only this computer writes.
pub async fn back_up(
    cloud: &dyn Cloud,
    items: &[Item],
    progress: Progress<'_>,
) -> Result<Report, BackupError> {
    let there = cloud.list().await?;
    let mut held: Sums = there.iter().map(|r| (r.kind, r.sha256.clone())).collect();
    let mut report = Report::default();
    for (i, item) in items.iter().enumerate() {
        progress(i, items.len());
        let bytes = match item.read() {
            Ok(bytes) => bytes,
            Err(_) if item.is_gone() => continue,
            Err(e) => {
                report.fail(&item.name, e)?;
                continue;
            }
        };
        let sum = sha256(&bytes);
        let sent = if item.kind == Kind::Settings {
            let ours = |r: &&Remote| r.kind == Kind::Settings && r.name == item.name;
            match there.iter().find(ours) {
                Some(r) if r.sha256 == sum => continue,
                Some(r) => cloud.replace(&r.id, &bytes).await,
                None => cloud.add(item.kind, &item.name, &bytes).await,
            }
        } else if held.contains(&(item.kind, sum.clone())) {
            continue;
        } else {
            cloud.add(item.kind, &item.name, &bytes).await
        };
        match sent {
            Ok(()) => {
                held.insert((item.kind, sum));
                report.count(item.kind);
            }
            Err(e) => report.fail(&item.name, e)?,
        }
    }
    progress(items.len(), items.len());
    Ok(report)
}

/// Keeps a fetched file, or says why not.
pub type Keep<'a> = &'a mut (dyn FnMut(&Remote, Vec<u8>) -> Result<(), String> + Send);

/// Fetch files of these kinds that are not in `held`, and hand them to `keep`: rides, then
/// routes, then settings from the newest back, then the large bundles.
pub async fn restore(
    cloud: &dyn Cloud,
    kinds: &[Kind],
    mut held: Sums,
    keep: Keep<'_>,
    progress: Progress<'_>,
) -> Result<Report, BackupError> {
    let mut there = cloud.list().await?;
    there.sort_by(|a, b| a.kind.cmp(&b.kind).then(b.modified.cmp(&a.modified)));
    there.retain(|r| kinds.contains(&r.kind) && held.insert((r.kind, r.sha256.clone())));
    let mut report = Report::default();
    for (i, remote) in there.iter().enumerate() {
        progress(i, there.len());
        let bytes = match cloud.get(&remote.id).await {
            Ok(bytes) => bytes,
            Err(e) => {
                report.fail(&remote.name, e)?;
                continue;
            }
        };
        let kept = if sha256(&bytes) == remote.sha256 {
            keep(remote, bytes)
        } else {
            Err("it did not arrive whole".into())
        };
        match kept {
            Ok(()) => report.count(remote.kind),
            Err(why) => report.failed.push(format!("{}: {why}", remote.name)),
        }
    }
    progress(there.len(), there.len());
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pretend::PretendCloud;

    fn item(kind: Kind, name: &str, bytes: &str) -> Item {
        Item {
            kind,
            name: name.into(),
            held: Held::Bytes(bytes.into()),
        }
    }

    fn quiet(_: usize, _: usize) {}

    #[tokio::test]
    async fn only_what_is_new_is_sent() {
        let cloud = PretendCloud::default();
        let mut items = vec![
            item(Kind::Ride, "1.ride", "one"),
            item(Kind::Route, "Loop.gpx", "loop"),
            item(Kind::Settings, "settings-a.json", "{}"),
        ];
        let first = back_up(&cloud, &items, &quiet).await.unwrap();
        assert_eq!((first.rides, first.routes), (1, 1));
        let again = back_up(&cloud, &items, &quiet).await.unwrap();
        assert_eq!(again, Report::default());
        items.push(item(Kind::Ride, "2.ride", "two"));
        // The same route under another name is the same route.
        items.push(item(Kind::Route, "Loop 2.gpx", "loop"));
        let third = back_up(&cloud, &items, &quiet).await.unwrap();
        assert_eq!((third.rides, third.routes), (1, 0));
        assert_eq!(cloud.names().len(), 4);
    }

    #[tokio::test]
    async fn changed_settings_replace_only_this_computers_own() {
        let cloud = PretendCloud::default();
        for (name, text) in [("a", "1"), ("b", "1"), ("a", "2")] {
            let items = [item(Kind::Settings, name, text)];
            back_up(&cloud, &items, &quiet).await.unwrap();
        }
        assert_eq!(cloud.names(), ["a", "b"]);
        let there = cloud.list().await.unwrap();
        assert_eq!(there[0].sha256, sha256(b"2"));
        assert_eq!(there[1].sha256, sha256(b"1"));
    }

    #[tokio::test]
    async fn one_bad_file_does_not_stop_the_rest_but_a_full_drive_does() {
        let cloud = PretendCloud::default();
        let file = |path: std::path::PathBuf| Item {
            held: Held::File(path),
            ..item(Kind::Ride, "0.ride", "")
        };
        let items = [
            // Deleted meanwhile, and one that cannot be read.
            file("/nowhere/0.ride".into()),
            file(std::env::temp_dir()),
            item(Kind::Ride, "1.ride", "one"),
            item(Kind::Ride, "2.ride", "two"),
        ];
        *cloud.trouble.lock().unwrap() = Some(("1.ride".into(), BackupError::Refused("no".into())));
        let report = back_up(&cloud, &items, &quiet).await.unwrap();
        assert_eq!((report.rides, report.failed.len()), (1, 2));
        *cloud.trouble.lock().unwrap() = Some(("1.ride".into(), BackupError::Full));
        let stopped = back_up(&cloud, &items, &quiet).await;
        assert_eq!(stopped, Err(BackupError::Full));
    }

    #[tokio::test]
    async fn restoring_brings_back_what_is_missing_once() {
        let cloud = PretendCloud::default();
        let all = [
            item(Kind::Settings, "old", "old"),
            item(Kind::Settings, "new", "new"),
            item(Kind::Ride, "1.ride", "one"),
            item(Kind::Ride, "2.ride", "two"),
            item(Kind::Ride, "3.ride", "three"),
        ];
        back_up(&cloud, &all, &quiet).await.unwrap();
        // Two computers can have sent the same ride at the same moment.
        cloud.add(Kind::Ride, "2.ride", b"two").await.unwrap();
        cloud.damage("3.ride");
        let mut got = Vec::new();
        let mut keep = |r: &Remote, _: Vec<u8>| {
            got.push(r.name.clone());
            Ok(())
        };
        let report = restore(&cloud, &Kind::ALL, sums(&all[2..3]), &mut keep, &quiet)
            .await
            .unwrap();
        assert_eq!(got, ["2.ride", "new", "old"]);
        assert_eq!(report.rides, 1);
        assert_eq!(report.failed, ["3.ride: it did not arrive whole"]);
    }
}
