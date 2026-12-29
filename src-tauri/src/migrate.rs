//! The app was called local-ride, and Tauri names its folders after the
//! identifier. Carry the rider's home, rides, maps and screen settings over.

use std::path::{Path, PathBuf};

pub const OLD_IDENTIFIER: &str = "dev.psylsph.local-ride";

/// Rename the old folder in `base` to `identifier`, unless that already
/// exists. Must run before the webview, which creates the new folder.
pub fn adopt_old_dir(base: &Path, identifier: &str) {
    let (old, new) = (base.join(OLD_IDENTIFIER), base.join(identifier));
    if old.is_dir()
        && !new.exists()
        && let Err(e) = std::fs::rename(&old, &new)
    {
        eprintln!("could not move {} to {}: {e}", old.display(), new.display());
    }
}

/// Where to keep data: `dir`, or the old folder if it still holds the only
/// saved settings (the rename failed).
pub fn data_dir(dir: PathBuf) -> PathBuf {
    let old = dir.with_file_name(OLD_IDENTIFIER);
    let has_settings = |d: &Path| d.join("settings.sqlite").exists();
    if !has_settings(&dir) && has_settings(&old) {
        old
    } else {
        dir
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn saved(dir: &Path) {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join("settings.sqlite"), "home").unwrap();
    }

    #[test]
    fn old_folder_moves_to_the_new_name() {
        let base = tempfile::tempdir().unwrap();
        saved(&base.path().join(OLD_IDENTIFIER));
        adopt_old_dir(base.path(), "new");
        assert!(base.path().join("new/settings.sqlite").exists());
        assert!(!base.path().join(OLD_IDENTIFIER).exists());
    }

    #[test]
    fn an_existing_new_folder_is_not_replaced_and_old_settings_still_load() {
        let base = tempfile::tempdir().unwrap();
        let (old, new) = (base.path().join(OLD_IDENTIFIER), base.path().join("new"));
        saved(&old);
        std::fs::create_dir_all(&new).unwrap();
        adopt_old_dir(base.path(), "new");
        assert!(old.join("settings.sqlite").exists());
        assert_eq!(data_dir(new.clone()), old);
        saved(&new);
        assert_eq!(data_dir(new.clone()), new);
    }
}
