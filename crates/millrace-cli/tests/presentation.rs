use serde_json::{Value, json};
use std::{
    path::Path,
    process::{Command, Output},
};

const FUND: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/language/examples/rebalancing.mr");

fn run(file: &Path, name: &str, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_millrace"))
        .env("LC_ALL", "en")
        .env_remove("CLICOLOR_FORCE")
        .args(["study"])
        .arg(file)
        .arg(name)
        .args(args)
        .output()
        .unwrap()
}

fn success(name: &str, args: &[&str]) -> Output {
    let output = run(Path::new(FUND), name, args);

    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));

    output
}

fn lines(bytes: &[u8]) -> Vec<Value> {
    std::str::from_utf8(bytes)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

#[test]
fn golden_human_reports() {
    for (name, args, expected) in [
        (
            "LotSizeEffect",
            &["--width", "90", "--color", "never"][..],
            include_str!("golden/experiment.txt"),
        ),
        (
            "LotSizeEffect",
            &["--width", "42", "--locale", "sv-SE"],
            include_str!("golden/experiment-sv.txt"),
        ),
        (
            "LargerLotsReduceDemand",
            &["--width", "90"],
            include_str!("golden/refutation.txt"),
        ),
        ("FirstBuyLot", &["--width", "90"], include_str!("golden/threshold.txt")),
        ("SufficientConditions", &["--quiet"], include_str!("golden/supports.txt")),
    ] {
        let output = success(name, args);

        assert_eq!(String::from_utf8(output.stdout).unwrap(), expected.replace("\r\n", "\n"));
        assert!(!output.stderr.contains(&27));
    }
}

// Capture both handles in the same file to test the order seen by a reader.
fn transcript(name: &str, args: &[&str], success: bool) -> String {
    use std::io::{Read, Seek};

    let mut log = tempfile::tempfile().unwrap();

    let status = Command::new(env!("CARGO_BIN_EXE_millrace"))
        .env("LC_ALL", "en")
        .args([
            "study",
            FUND,
            name,
            "--progress",
            "always",
            "--color",
            "never",
            "--width",
            "42",
        ])
        .args(args)
        .stdout(log.try_clone().unwrap())
        .stderr(log.try_clone().unwrap())
        .status()
        .unwrap();

    let mut text = String::new();

    log.rewind().unwrap();
    log.read_to_string(&mut text).unwrap();
    assert_eq!(status.success(), success, "{text}");

    let lines: Vec<_> = text.lines().collect();

    for (i, rule) in lines.iter().enumerate().filter(|(_, s)| s.starts_with("── ")) {
        assert_eq!(rule.chars().count(), 42);
        assert!(lines[i - 1].is_empty() && lines[i + 1].is_empty(), "{text}");
        assert!(!lines[i - 2].is_empty() && !lines[i + 2].is_empty(), "{text}");
    }

    text
}

#[test]
fn terminal_sections_follow_completion() {
    let report = transcript("LotSizeEffect", &["-vv"], true);

    let order = [
        "Running",
        "Finished",
        "── Report ─",
        "Experiment",
        "Cases  1",
        "── Warnings ─",
        "warning[MR-W001]",
    ]
    .map(|s| report.find(s).unwrap());

    assert!(order.windows(2).all(|a| a[0] < a[1]), "{report}");

    let failed = transcript("Missing", &[], false);

    assert!(!failed.contains("── Report"));
    assert!(failed.find("Failed").unwrap() < failed.find("── Errors ─").unwrap());
    assert!(failed.find("── Errors ─").unwrap() < failed.find("error[").unwrap());

    let notes = transcript("FirstBuyLot", &["--steps", "2"], true);

    assert!(notes.find("── Notes ─").unwrap() < notes.find("note[MR-O001]").unwrap());

    let sv = transcript("LotSizeEffect", &["--locale", "sv"], true);

    assert!(sv.contains("── Rapport ─") && sv.contains("── Varningar ─"));

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("checkpoint");
    let search = transcript("SufficientConditions", &["--save", path.to_str().unwrap()], true);

    let order = [
        "Searching",
        "Saving",
        "Finished",
        "── Report ─",
        "Query",
        "minimal supports",
    ]
    .map(|s| search.find(s).unwrap());

    assert!(order.windows(2).all(|a| a[0] < a[1]), "{search}");

    let conflict = transcript("SufficientConditions", &["--save", path.to_str().unwrap()], false);

    assert!(
        conflict.contains("── Errors ─") && !conflict.contains("── Report") && !conflict.contains("minimal supports")
    );
}

#[test]
fn progress_and_diagnostics_are_independent() {
    let result = success("LotSizeEffect", &["--progress", "always", "--color", "never", "-vv"]);
    let err = String::from_utf8(result.stderr).unwrap();

    let actions: Vec<_> = [
        "Compiling",
        "Binding",
        "Preparing",
        "Running",
        "Finished",
        "MR-W001",
    ]
    .map(|s| err.find(s).unwrap())
    .into_iter()
    .collect();

    assert!(actions.windows(2).all(|a| a[0] < a[1]));
    assert!(!result.stdout.contains(&27));
    assert!(!String::from_utf8(result.stdout).unwrap().contains("Compiling"));

    let document = success(
        "LotSizeEffect",
        &[
            "--progress",
            "always",
            "--format",
            "json",
            "--diagnostic-format",
            "json",
        ],
    );

    assert_eq!(serde_json::from_slice::<Value>(&document.stdout).unwrap()["v"], 1);
    assert_eq!(lines(&document.stderr).last().unwrap()["code"], "MR-W001");

    let quiet = success("LotSizeEffect", &["--progress", "always", "-q", "--diagnostic-format", "json"]);
    let diag = lines(&quiet.stderr);

    assert_eq!(diag.len(), 1);
    assert_eq!(diag[0]["code"], "MR-W001");

    let coloured = success("FirstBuyLot", &["--progress", "always", "--color", "always"]);

    assert!(coloured.stdout.contains(&27) && coloured.stderr.contains(&27));

    let plain = success("FirstBuyLot", &["--progress", "never"]);

    assert!(plain.stderr.is_empty() && !plain.stdout.contains(&27));
}

#[test]
fn explanation_resolves_typed_literals_and_full_expressions() {
    let out = success("FirstBuyLot", &["--explain", "--assumptions"]);
    let text = String::from_utf8(out.stdout).unwrap();

    assert!(
        text.contains("0 >= 1  ·  false")
            && text.contains("purchase / lot_cost")
            && text.contains("(wealth + gain_a) >=")
    );

    assert!(text.contains("Fund mandate") && text.contains("25.00 SEK/EquityB"));

    let open = success("FirstBuyLot", &["--steps", "2", "--format", "json"]);
    let json: Value = serde_json::from_slice(&open.stdout).unwrap();

    assert_eq!(json["summary"]["finding"], "open");
    assert_eq!(json["summary"]["diagnostics"], json!(["MR-O001"]));
}

#[test]
fn one_document_and_stream_agree() {
    for (name, finding) in [
        ("FirstBuyLot", "derived"),
        ("LotSizeEffect", "records"),
        ("LargerLotsReduceDemand", "refuted"),
        ("SufficientConditions", "supports"),
    ] {
        let doc = success(name, &["--format", "json", "--color", "always", "--locale", "sv"]);

        assert!(!doc.stdout.contains(&27));

        let result: Value = serde_json::from_slice(&doc.stdout).unwrap();

        assert_eq!(result["v"], 1);
        assert_eq!(result["summary"]["finding"], finding);

        let stream = success(name, &["--format", "jsonl", "--progress", "always"]);
        let events = lines(&stream.stdout);

        assert!(events.iter().all(|e| e["v"] == 1));
        assert_eq!(events[0]["event"], "started");
        assert_eq!(events[1]["phase"], "compiling");
        assert_eq!(events.last().unwrap()["success"], true);

        let metadata = events.iter().find(|e| e["event"] == "study").unwrap();

        assert_eq!(metadata["metadata"], result["metadata"]);

        let items: Vec<_> = events
            .iter()
            .filter(|e| e["event"] == "result")
            .map(|e| e["item"].clone())
            .collect();

        assert_eq!(json!(items), result["items"]);
        assert_eq!(events[events.len() - 2]["summary"], result["summary"]);

        match finding {
            "records" => {
                let amount = &result["metadata"]["outputs"]["adjustment_b"]["type"];

                assert_eq!(amount["scale"], 2);
                assert_eq!(amount["basis"][0]["unit"], "research.rebalancing.SEK");
                assert_eq!(items[0]["baseline"]["outputs"]["adjustment_b"], json!({"ratio":[4800,1]}));
            }
            "refuted" => assert_eq!(items[0]["baseline"]["inputs"]["return_a"], json!({"ratio":[1,200]})),
            "derived" => assert_eq!(items[2]["step"]["literal"], json!({"int":0})),
            "supports" => assert_eq!(items[0]["witnesses"][0]["row"], items[0]["consistency"]),
            _ => unreachable!(),
        }
    }
}

#[test]
fn failure_and_a_resumable_search_have_distinct_endings() {
    let bad = run(
        Path::new(FUND),
        "Missing",
        &["--format", "jsonl", "--diagnostic-format", "json"],
    );

    assert!(!bad.status.success());
    assert_eq!(lines(&bad.stdout).last().unwrap()["success"], false);
    assert!(lines(&bad.stderr)[0]["code"].is_string());

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("checkpoint");
    let path = path.to_str().unwrap();
    let name = "SufficientConditions";
    let args = ["--format", "json", "--save", path, "--branches", "1"];
    let result = success(name, &args);
    let doc: Value = serde_json::from_slice(&result.stdout).unwrap();

    assert_eq!(doc["summary"]["finding"], "partial");
    assert_eq!(doc["summary"]["branches"], 1);
    assert_eq!(doc["summary"]["checkpoint"], path);

    let conflict = run(Path::new(FUND), name, &args);

    assert!(!conflict.status.success() && conflict.stdout.is_empty());

    let resumed = success(name, &["--format", "jsonl", "--resume", path, "--progress", "never"]);
    let events = lines(&resumed.stdout);

    assert_eq!(events[1]["metadata"]["resumed"], true);
    assert_eq!(events[events.len() - 2]["summary"]["finding"], "supports");
    assert_eq!(events.iter().filter(|e| e["event"] == "result").count(), 2);
}

#[test]
fn preview_cap_does_not_change_machine_results() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("many.mr");

    std::fs::write(
        &file,
        "module many; model M {in x: int; out y: int=x;} expt Run { model m: M; domain m.x in 1..=300; record m.y; }",
    )
    .unwrap();

    let human = run(&file, "Run", &["--width", "80"]);

    assert!(human.status.success(), "{}", String::from_utf8_lossy(&human.stderr));

    let preview = String::from_utf8(human.stdout).unwrap();

    assert!(preview.contains("--verbose") && preview.contains("Cases  300") && !preview.contains("Case 17"));

    let full = run(&file, "Run", &["--verbose"]);

    assert!(full.status.success());

    let full = String::from_utf8(full.stdout).unwrap();

    assert!(full.contains("Case 300") && full.contains("→ m.y  300") && full.matches("Results").count() == 1);

    let delayed = run(&file, "Run", &["--verbose", "--progress", "always", "--color", "never"]);

    assert!(delayed.status.success());
    assert_eq!(delayed.stdout, full.as_bytes());

    let doc = run(&file, "Run", &["--format", "json"]);
    let result: Value = serde_json::from_slice(&doc.stdout).unwrap();

    assert_eq!(result["items"].as_array().unwrap().len(), 300);
    assert_eq!(result["items"][299]["baseline"]["outputs"]["y"]["int"], 300);
}
