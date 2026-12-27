use std::process::Command;

fn run(args: &[&str]) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_millrace"))
        .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
        .args(args)
        .output()
        .unwrap();

    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));

    String::from_utf8(output.stdout).unwrap()
}

const CREDIT: &str = "examples/research/credit.mr";

#[test]
fn discovery_distinguishes_model_fit_and_prediction() {
    let text = run(&["research", CREDIT]);

    for label in [
        "lend = funds >= 3",
        "11 / 12",
        "7 / 12",
        "+33.33 pp",
        "Insufficient evidence",
        "funds = 4",
        "no causal claim",
    ] {
        assert!(text.contains(label), "{text}");
    }

    assert!(run(&["research", CREDIT, "--locale", "sv", "--width", "46"]).contains("Upptäckt samband"));

    let lines = run(&["research", CREDIT, "--format", "jsonl"]);

    let events = lines
        .lines()
        .map(|l| serde_json::from_str::<serde_json::Value>(l).unwrap())
        .collect::<Vec<_>>();

    assert_eq!(events.last().unwrap()["event"], "finished");

    assert_eq!(
        events.iter().find(|e| e["event"] == "summary").unwrap()["summary"]["model"],
        "Credit"
    );
}

#[test]
fn study_revisions_compare_storage_exactly_in_display_units() {
    let fund = "docs/language/examples/rebalancing.mr";
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("other.mr");

    std::fs::write(
        &path,
        include_str!("../../../docs/language/examples/rebalancing.mr").replace("100_000", "50_000"),
    )
    .unwrap();

    let text = run(&["compare", fund, path.to_str().unwrap(), "LotSizeEffect"]);

    for s in [
        "First changed case",
        "-50000.00",
        "-24.00",
        "Treatment outputs",
        "MR-W001",
    ] {
        assert!(text.contains(s), "{text}");
    }

    let result = run(&["compare", fund, fund, "LotSizeEffect", "--format", "json"]);
    let doc: serde_json::Value = serde_json::from_str(&result).unwrap();

    assert_eq!(doc["comparison"]["verdict"], "identical");
    assert!(doc["comparison"]["first"].is_null());

    let file = tmp.path().join("comparison.json");

    assert!(
        run(&[
            "compare",
            fund,
            fund,
            "LotSizeEffect",
            "--export",
            file.to_str().unwrap()
        ])
        .is_empty()
    );

    assert_eq!(std::fs::read_to_string(file).unwrap(), result);
}
