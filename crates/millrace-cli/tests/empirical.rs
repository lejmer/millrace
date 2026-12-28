use serde_json::{Value, json};
use std::fs;
use std::process::Command;

const STUDY: &str = include_str!("../../../examples/empirical/payoff.mr");
const CSV: &str = include_str!("../../../examples/empirical/data/prices.csv");

#[test]
fn study_reopens_the_feed_and_enforces_the_requested_vintage() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("payoff.mr");
    let feed = dir.path().join("data/prices.csv");

    fs::create_dir(dir.path().join("data")).unwrap();
    fs::write(&file, STUDY).unwrap();

    let invoke = |name: &str| {
        Command::new(env!("CARGO_BIN_EXE_millrace"))
            .args(["study"])
            .arg(&file)
            .args([name, "--format", "json"])
            .output()
            .unwrap()
    };

    let read = |name: &str| {
        let out = invoke(name);

        assert!(out.status.success(), "{out:?}");

        serde_json::from_slice::<Value>(&out.stdout).unwrap()
    };

    assert!(!invoke("Initial").status.success());
    fs::write(&feed, CSV).unwrap();

    let initial = read("Initial");
    let revised = read("Revised");
    let amount = "/items/0/baseline/outputs/intrinsic/ratio";
    let revision = "/metadata/inputs/spot/producer/reading/revision";
    let digest = "/metadata/inputs/spot/producer/reading/fingerprint";

    assert_eq!(initial.pointer(amount).unwrap(), &json!([450, 1]));
    assert_eq!(revised.pointer(amount).unwrap(), &json!([100, 1]));
    assert_eq!(initial.pointer(revision).unwrap(), 0);
    assert_eq!(revised.pointer(revision).unwrap(), 1);
    assert_eq!(initial.pointer(digest), revised.pointer(digest));

    fs::write(&feed, CSV.replace("101.00", "106.00")).unwrap();

    let again = read("Initial");

    assert_eq!(again.pointer(amount), initial.pointer(amount));
    assert_ne!(again.pointer(digest), initial.pointer(digest));
    assert_eq!(read("Revised").pointer(amount).unwrap(), &json!([600, 1]));

    fs::write(&file, STUDY.replace("known_at(first_release)", "known_at(expiry)")).unwrap();

    assert!(!invoke("Initial").status.success());
}
