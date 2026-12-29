//! Tauri names the app's folders after its identifier, which has changed since
//! the first rides. Carry the rider's home, rides, maps and screen settings
//! over. Earlier folders are recognised by their ending, so that no old
//! identifier has to be written down here.

use std::path::{Path, PathBuf};

/// What earlier identifiers ended in, newest first.
const OLD_ENDINGS: [&str; 2] = [".trundle", ".local-ride"];

fn has_settings(dir: &Path) -> bool {
    dir.join("settings.sqlite").exists()
}

/// The folder in `base` left by an earlier identifier: one with saved settings
/// if there is one, then the newest kind of name.
fn old_dir(base: &Path, identifier: &str) -> Option<PathBuf> {
    std::fs::read_dir(base)
        .ok()?
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let age = OLD_ENDINGS.iter().position(|end| name.ends_with(end))?;
            let dir = entry.path();
            (name != identifier && dir.is_dir()).then(|| ((!has_settings(&dir), age, name), dir))
        })
        .min_by(|a, b| a.0.cmp(&b.0))
        .map(|(_, dir)| dir)
}

/// Rename the old folder in `base` to `identifier`, unless that already
/// exists. Must run before the webview, which creates the new folder.
pub fn adopt_old_dir(base: &Path, identifier: &str) {
    let new = base.join(identifier);
    if !new.exists()
        && let Some(old) = old_dir(base, identifier)
        && let Err(e) = std::fs::rename(&old, &new)
    {
        eprintln!("could not move {} to {}: {e}", old.display(), new.display());
    }
}

/// Where to keep data: `dir`, or an old folder if it still holds the only
/// saved settings (the rename failed).
pub fn data_dir(dir: PathBuf) -> PathBuf {
    if has_settings(&dir) {
        return dir;
    }
    dir.parent()
        .zip(dir.file_name().and_then(|n| n.to_str()))
        .and_then(|(base, name)| old_dir(base, name))
        .filter(|d| has_settings(d))
        .unwrap_or(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn saved(dir: &Path, what: &str) {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join("settings.sqlite"), what).unwrap();
    }

    fn settings(dir: &Path) -> String {
        std::fs::read_to_string(dir.join("settings.sqlite")).unwrap()
    }

    #[test]
    fn old_folder_moves_to_the_new_name() {
        let base = tempfile::tempdir().unwrap();
        saved(&base.path().join("x.y.local-ride"), "home");
        adopt_old_dir(base.path(), "local.trundle");
        assert_eq!(settings(&base.path().join("local.trundle")), "home");
        assert!(!base.path().join("x.y.local-ride").exists());
    }

    #[test]
    fn the_newest_old_folder_with_settings_wins() {
        let base = tempfile::tempdir().unwrap();
        saved(&base.path().join("x.y.local-ride"), "older");
        saved(&base.path().join("x.y.trundle"), "newer");
        std::fs::create_dir_all(base.path().join("a.empty.trundle")).unwrap();
        saved(&base.path().join("some.other-app"), "not ours");
        adopt_old_dir(base.path(), "local.trundle");
        assert_eq!(settings(&base.path().join("local.trundle")), "newer");
        assert!(base.path().join("some.other-app").exists());
    }

    #[test]
    fn an_existing_new_folder_is_not_replaced_and_old_settings_still_load() {
        let base = tempfile::tempdir().unwrap();
        let (old, new) = (
            base.path().join("x.y.trundle"),
            base.path().join("local.trundle"),
        );
        saved(&old, "old");
        std::fs::create_dir_all(&new).unwrap();
        adopt_old_dir(base.path(), "local.trundle");
        assert!(old.join("settings.sqlite").exists());
        assert_eq!(data_dir(new.clone()), old);
        saved(&new, "new");
        assert_eq!(data_dir(new.clone()), new);
    }
}
