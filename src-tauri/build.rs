use std::path::PathBuf;

fn main() {
    google_client();
    tauri_build::build()
}

/// Build in what Google knows Trundle by, for backing up to Google Drive. It is never
/// in the repo: a release gets it from `TRUNDLE_GOOGLE_CLIENT`, a build at home
/// from `~/.config/trundle/google-client.json`, both as Google's console gives it.
/// A build with neither has no backup.
fn google_client() {
    println!("cargo:rerun-if-env-changed=TRUNDLE_GOOGLE_CLIENT");
    let given = std::env::var("TRUNDLE_GOOGLE_CLIENT").unwrap_or_default();
    let json = if given.trim().is_empty() {
        let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));
        let path =
            PathBuf::from(home.unwrap_or_default()).join(".config/trundle/google-client.json");
        let Ok(json) = std::fs::read_to_string(&path) else {
            return;
        };
        println!("cargo:rerun-if-changed={}", path.display());
        json
    } else {
        given
    };
    // Nothing of the file in these messages: they end up in build logs.
    let json: serde_json::Value =
        serde_json::from_str(&json).unwrap_or_else(|_| panic!("the Google client is not JSON"));
    for (name, key) in [
        ("TRUNDLE_GOOGLE_ID", "client_id"),
        ("TRUNDLE_GOOGLE_SECRET", "client_secret"),
    ] {
        let value = json["installed"][key]
            .as_str()
            .unwrap_or_else(|| panic!("the Google client has no installed.{key}"));
        println!("cargo:rustc-env={name}={value}");
    }
}
