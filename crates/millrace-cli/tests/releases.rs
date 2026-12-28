//! A revision changes the March calculation without changing February.
use serde_json::Value;
use std::{fs, process::Command};

const SOURCE: &str = include_str!("../../../examples/empirical/releases.mr");
const INDICATOR: &str = include_str!("../../../examples/empirical/data/indicator.csv");
const POLICY: &str = include_str!("../../../examples/empirical/data/policy.csv");

#[test]
fn respect_publication_and_cutoff_even_when_adverse_rows_are_on_disk() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let file = root.join("releases.mr");
    let macro_data = root.join("data/indicator.csv");

    fs::create_dir(root.join("data")).unwrap();
    fs::write(&file, SOURCE).unwrap();
    fs::write(root.join("data/policy.csv"), POLICY).unwrap();
    fs::write(&macro_data, INDICATOR).unwrap();

    let invoke = |study: &str| {
        Command::new(env!("CARGO_BIN_EXE_millrace"))
            .current_dir(root)
            .args(["study", "releases.mr", study, "--format", "json"])
            .output()
            .unwrap()
    };

    let read = |study: &str| {
        let out = invoke(study);

        assert!(out.status.success(), "{out:?}");

        let doc = serde_json::from_slice::<Value>(&out.stdout).unwrap();
        let vintage = &doc["metadata"]["inputs"]["inflation"]["producer"]["reading"];

        assert_eq!(vintage["event"], 2_592_000);

        (
            doc["items"][0]["baseline"]["outputs"]["spread"]["int"].as_i64().unwrap(),
            vintage["revision"].as_u64().unwrap(),
        )
    };

    assert_eq!(read("February"), (70, 0));
    assert_eq!(read("March"), (115, 1));

    fs::write(&macro_data, INDICATOR.replace(",210", ",450")).unwrap();
    assert_eq!(read("February"), (70, 0));
    assert_eq!(read("March"), (-125, 1));

    // The row exists, but the first publication has not happened yet.
    fs::write(&file, SOURCE.replace("50 days", "30 days")).unwrap();
    assert!(!invoke("February").status.success());

    // A later cutoff on just one input violates the February guarantee.
    fs::write(
        &file,
        SOURCE.replace("releases.known_at(february_review)", "releases.known_at(march_review)"),
    )
    .unwrap();

    fs::remove_file(&macro_data).unwrap();

    let checked = Command::new(env!("CARGO_BIN_EXE_millrace"))
        .current_dir(root)
        .args(["check", "releases.mr"])
        .output()
        .unwrap();

    assert!(!checked.status.success(), "{checked:?}");
    assert!(String::from_utf8_lossy(&checked.stderr).contains("available_at"), "{checked:?}");
}
