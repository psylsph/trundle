//! The village script must run green headless and deterministically (§10):
//! same seed ⇒ identical traces.

use ride_cli::script::{self, Script};

fn script_and_base() -> (Script, std::path::PathBuf) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/village/hill-loop.toml");
    let text = std::fs::read_to_string(&path).expect("village script fixture");
    let script: Script = toml::from_str(&text).expect("village script parses");
    let base = path
        .parent()
        .expect("script has a parent dir")
        .to_path_buf();
    (script, base)
}

#[tokio::test]
async fn hill_loop_runs_green_and_deterministic() {
    let (script, base) = script_and_base();
    let a = script::run(&script, &base).await.expect("script passes");
    let b = script::run(&script, &base).await.expect("script passes");
    assert_eq!(a, b, "same seed must give identical summaries");
    assert_eq!(
        a.steps_fired.len(),
        5,
        "all script steps fired: {:?}",
        a.steps_fired
    );
    assert!(
        (1500.0..=12_000.0).contains(&a.distance_m),
        "distance {} m outside the expect window",
        a.distance_m
    );
    // The roundabout turn must have been taken: a chosen exit appears.
    assert!(
        a.trace.iter().any(|p| p.chosen.is_some()),
        "no exit was ever chosen"
    );
}

#[tokio::test]
async fn bad_fault_name_is_an_error_not_a_panic() {
    let (mut script, base) = script_and_base();
    script.steps[2].fault = Some("explode".to_string());
    let err = script::run(&script, &base).await.unwrap_err();
    assert!(err.contains("unknown fault"), "{err}");
}
