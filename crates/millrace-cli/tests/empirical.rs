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
    let projected = read("Projected");
    let revised = read("Revised");
    let amount = "/items/0/baseline/outputs/intrinsic/ratio";
    let revision = "/metadata/inputs/spot/producer/reading/revision";
    let digest = "/metadata/inputs/spot/producer/reading/fingerprint";

    assert_eq!(initial.pointer(amount).unwrap(), &json!([450, 1]));
    assert_eq!(revised.pointer(amount).unwrap(), &json!([100, 1]));
    assert_eq!(initial.pointer(revision).unwrap(), 0);
    assert_eq!(projected.pointer(amount), initial.pointer(amount));
    assert_eq!(projected.pointer(digest), initial.pointer(digest));

    assert_eq!(
        projected
            .pointer("/metadata/inputs/spot/producer/reading/observations/0/revision")
            .unwrap(),
        0
    );

    assert_eq!(revised.pointer(revision).unwrap(), 1);
    assert_eq!(initial.pointer(digest), revised.pointer(digest));

    fs::write(&feed, CSV.replace("101.00", "106.00")).unwrap();

    let again = read("Initial");

    assert_eq!(again.pointer(amount), initial.pointer(amount));
    assert_ne!(again.pointer(digest), initial.pointer(digest));
    assert_eq!(read("Revised").pointer(amount).unwrap(), &json!([600, 1]));

    let pair = STUDY
        .replace(
            "= source.map(closing_price).asof(at_time);",
            "= (source.known_at(first_release).asof(at_time)?.price + source.asof(at_time)?.price) / 2;",
        )
        .replace("quotes.known_at(first_release),", "quotes.known_at(correction),");

    fs::write(&feed, CSV).unwrap();
    fs::write(&file, pair).unwrap();

    let two = read("Projected");

    let rows = two
        .pointer("/metadata/inputs/spot/producer/reading/observations")
        .unwrap()
        .as_array()
        .unwrap();

    assert_eq!(two.pointer(amount).unwrap(), &json!([275, 1]));
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["revision"], 0);
    assert_eq!(rows[1]["revision"], 1);

    fs::write(&file, STUDY).unwrap();
    fs::write(&feed, CSV.replace("101.00", "-2.00")).unwrap();
    assert!(invoke("Projected").status.success());
    assert!(!invoke("Revised").status.success());

    fs::write(&file, STUDY.replace("known_at(first_release)", "known_at(expiry)")).unwrap();

    assert!(!invoke("Initial").status.success());
}

#[test]
fn asof_cannot_fall_back_to_a_quote_outside_the_partition() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("payoff.mr");
    let feed = dir.path().join("data/prices.csv");

    fs::create_dir(dir.path().join("data")).unwrap();
    fs::write(&feed, CSV).unwrap();

    let study = STUDY.replace(
        "bind option.strike",
        r#"
        sample forecast
            ensures(disjoint(history, unseen))
        {
            history: training = quotes.window(start = origin<Instant>, end = expiry);
            unseen: holdout = quotes.window(start = expiry, end = correction);
        }

        bind option.strike"#,
    );

    let run = |partition: &str| {
        let code = study.replace("quotes.known_at", &format!("forecast.{partition}.known_at"));

        fs::write(&file, code).unwrap();

        Command::new(env!("CARGO_BIN_EXE_millrace"))
            .arg("study")
            .arg(&file)
            .args(["Initial", "--format", "json"])
            .output()
            .unwrap()
    };

    let selected = run("unseen");

    assert!(selected.status.success(), "{selected:?}");

    let result: Value = serde_json::from_slice(&selected.stdout).unwrap();

    assert_eq!(
        result.pointer("/metadata/inputs/spot/producer/partition/name").unwrap(),
        "unseen"
    );

    assert!(!run("history").status.success());
}

#[test]
fn guarded_dependency_is_rechecked_for_each_vintage() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("payoff.mr");
    let feed = dir.path().join("data/prices.csv");

    fs::create_dir(dir.path().join("data")).unwrap();
    fs::write(&feed, CSV).unwrap();

    let code = STUDY
        .replace("param strike:", "param bonus: Price<SEK, North>; param strike:")
        .replace("then spot - strike", "then bonus")
        .replace("bind option.strike = 100;", "bind option.bonus = 5; bind option.strike = 103;")
        .replace(
            "expt Initial",
            "expt Initial ensures(!depends_on(option.intrinsic, option.bonus))",
        )
        .replace(
            "expt Revised",
            "expt Revised ensures(!depends_on(option.intrinsic, option.bonus))",
        );

    fs::write(&file, code).unwrap();

    let run = |name: &str| {
        Command::new(env!("CARGO_BIN_EXE_millrace"))
            .arg("study")
            .arg(&file)
            .args([name, "--format", "json"])
            .output()
            .unwrap()
    };

    // The correction takes the observation below the threshold.
    assert!(!run("Initial").status.success());

    let revised = run("Revised");

    assert!(revised.status.success(), "{revised:?}");
}
