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
