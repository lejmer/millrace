//! Public simulation workflow, exercised across process boundaries.
use serde_json::{Value, json};
use std::process::{Command, Output};

const FUND: &[&str] = &[
    "docs/language/examples/rebalancing.mr",
    "--manifest",
    "examples/markets/fund.json",
    "--through",
    "12",
];
const FUNDING: &[&str] = &[
    "examples/dynamics/funding.mr",
    "--manifest",
    "examples/dynamics/funding.json",
    "--through",
    "57720",
];

fn command(args: &[&str]) -> Command {
    let mut cli = Command::new(env!("CARGO_BIN_EXE_millrace"));

    cli.current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
        .env("LC_ALL", "en")
        .env_remove("CLICOLOR_FORCE")
        .arg("simulate")
        .args(args);

    cli
}

fn ok(job: &[&str], options: &[&str]) -> Output {
    let output = command(job).args(options).output().unwrap();

    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));

    output
}

fn human(job: &[&str], options: &[&str]) -> String {
    String::from_utf8(ok(job, options).stdout).unwrap()
}

fn lines(bytes: &[u8]) -> Vec<Value> {
    std::str::from_utf8(bytes)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

#[test]
fn selected_activity_hint_has_one_blank_line_on_each_side() {
    let report = human(FUNDING, &["--width=100", "--color=never"]);

    assert!(report.contains("  Activity\n\n    Selected activity · use -v for the full trace\n\n    Route "));
    assert!(!human(FUNDING, &["-v"]).contains("Selected activity"));
}

#[test]
fn report_separates_the_title_and_consecutive_trace_tables() {
    let report = human(FUNDING, &["-v", "--width=100", "--color=never"]);

    assert!(report.starts_with("Simulation  funding  ·  Completed\n\n    Manifest"));

    let (_, activity) = report.split_once("  Committed trace\n").unwrap();

    let (trace, balances) = activity.split_once("\n\n  Account balances\n").unwrap();

    let (first, last) = trace.split_once("\n\n").unwrap();

    for (table, records) in [(first, 16), (last, 3)] {
        assert!(table.starts_with("    Route "));
        assert_eq!(table.lines().count(), records + 2);
        assert!(!table.ends_with('\n'));
    }

    assert!(balances.starts_with("    Account "));
}

#[test]
fn report_explains_delivery_origin_time_and_money() {
    let text = human(FUND, &["--width=90", "--color=never"]);

    for fact in [
        "Tick 2  Batch 0",
        "Tick 7  Batch 0",
        "48.00 SEK",
        "0.10 SEK",
        "29951.90 SEK",
        "Trade #0  Filled",
        "Trade #0  Settled",
    ] {
        assert!(text.contains(fact), "{fact} in {text}");
    }

    assert!(
        text.lines()
            .any(|line| line.contains("Rebalance") && line.contains("Input #6") && line.contains("Filled"))
    );

    assert!(
        text.lines()
            .any(|line| line.contains("Clear") && line.contains("Generated #2") && line.contains("Settled"))
    );

    assert!(!text.contains("92233720368547758"));

    let verbose = human(FUND, &["-v", "--width=120"]);

    assert!(verbose.contains("Queued → Generated #2") && verbose.contains("Sequence"));
    assert!(verbose.contains("Accepted steps"));

    let narrow = human(FUNDING, &["--width=32"]);

    assert!(narrow.contains("Calendar #0") && narrow.contains("Generated #0") && narrow.contains("100.00 SEK"));

    let sv = human(FUND, &["--locale=sv", "--color=always"]);

    for part in [
        "\x1b[1;94mKontosaldon",
        "\x1b[36mRebalance",
        "\x1b[35m48.00 SEK",
        "Genererad #2",
        "Avvecklad",
    ] {
        assert!(sv.contains(part), "{sv}");
    }
}

#[test]
fn events_preserve_the_snapshot_and_exact_ids() {
    for job in [FUND, FUNDING] {
        let full = ok(job, &["--format=json"]);

        assert!(full.stderr.is_empty());

        let doc: Value = serde_json::from_slice(&full.stdout).unwrap();

        assert_eq!(doc["command"], "simulate");
        assert_eq!(doc["v"], 1);
        assert_eq!(doc["metadata"]["scales"][0], 2);

        let stream = ok(
            job,
            &[
                "--format=jsonl",
                "--width=24",
                "--locale=sv",
                "--color=always",
                "-v",
            ],
        );

        assert!(stream.stderr.is_empty());

        let frames = lines(&stream.stdout);

        assert!(frames.iter().all(|v| v["v"] == 1));
        assert_eq!(frames[0]["event"], "started");
        assert_eq!(frames[1]["phase"], "compiling");

        assert_eq!(
            frames.iter().find(|f| f["event"] == "simulate").unwrap()["metadata"],
            doc["metadata"]
        );

        let items: Vec<_> = frames.iter().filter(|e| e["event"] == "result").map(|e| &e["item"]).collect();

        assert_eq!(json!(items), doc["items"]);
        assert_eq!(doc["summary"]["records"], items.len());
        assert_eq!(frames[frames.len() - 2]["summary"], doc["summary"]);

        let last = frames.last().unwrap();

        assert_eq!(last["event"], "finished");
        assert_eq!(last["success"], true);

        for item in &items {
            assert_eq!(item["identity"]["id"], item["record"]["delivery"].to_string());
        }

        if job == FUND {
            let at = |decision: &str| *items.iter().find(|e| e["market"]["decision"][decision] == 0).unwrap();

            assert_eq!(at("Fill")["identity"], json!({"origin":"input","number":6,"id":"6"}));

            let generated = &at("Settled")["identity"];

            assert_eq!(*generated, json!({"origin":"generated","number":2,"id":"9223372036854775810"}));
            assert!(items.iter().any(|e| e["identity"]["id"] == "6" && e["related"] == *generated));
            assert_eq!(doc["summary"]["market"]["trades"][0]["settled"]["tick"], 7);
        } else {
            assert!(
                items
                    .iter()
                    .any(|e| e["identity"] == json!({"origin":"calendar","number":0,"id":"4611686018427387904"}))
            );
        }
    }
}

#[test]
fn checkpoint_pause_resume_is_byte_exact_and_never_overwrites() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("loan.mrc");
    let file = path.to_str().unwrap();
    let paused = human(FUND, &["--pause-after", "5", "0", "--save", file]);

    for label in [
        "Paused",
        "Tick 5  Batch 0",
        "Unsettled",
        "2.00 SEK",
        "29998.00 SEK",
        "Checkpoint",
    ] {
        assert!(paused.contains(label), "{paused}");
    }

    assert!(
        paused
            .lines()
            .any(|line| line.contains("Loan #1") && line.contains("Active") && line.contains("40.00 SEK"))
    );

    let after = human(FUND, &["--resume", file, "--quiet"]);

    assert!(
        after
            .lines()
            .any(|line| line.contains("Resumed after") && line.contains("Tick 5  Batch 0"))
    );

    assert!(
        after
            .lines()
            .any(|line| line.contains("Loan #1") && line.contains("Closed") && line.contains("0.00 SEK"))
    );

    let before = std::fs::read(&path).unwrap();
    let full = ok(FUND, &["--format=json"]);
    let resumed = ok(FUND, &["--resume", file, "--quiet", "--locale=sv", "--format=json"]);

    assert_eq!(full.stdout, resumed.stdout);

    let fail = command(FUND)
        .args(["--save", file, "--format=jsonl", "--diagnostic-format=json"])
        .output()
        .unwrap();

    assert_eq!(fail.status.code(), Some(1));

    let events = lines(&fail.stdout);

    assert_eq!(events.last().unwrap()["success"], false);
    assert!(!events.iter().any(|e| e["event"] == "result" || e["event"] == "summary"));
    assert!(!lines(&fail.stderr).is_empty());
    assert_eq!(before, std::fs::read(&path).unwrap());

    let missing = dir.path().join("absent.mrc");

    let result = command(FUND)
        .args(["--pause-after", "5", "99", "--save"])
        .arg(&missing)
        .arg("--format=json")
        .output()
        .unwrap();

    assert_eq!(result.status.code(), Some(1));
    assert!(result.stdout.is_empty() && !missing.exists());
}

#[test]
fn no_trace_does_not_imply_no_activity() {
    let dir = tempfile::tempdir().unwrap();
    let mut job: Value = serde_json::from_str(include_str!("../../../examples/markets/fund.json")).unwrap();

    job["scenario"]["retention"] = json!({"Required":{"archive":[],"trace":false}});

    let path = dir.path().join("sparse.json");

    std::fs::write(&path, job.to_string()).unwrap();

    let args = [
        FUND[0],
        "--manifest",
        path.to_str().unwrap(),
        "--through",
        "12",
    ];

    let result = human(&args, &[]);

    assert!(result.contains("Trace recording disabled") && result.contains("Settled"));

    let doc: Value = serde_json::from_slice(&ok(&args, &["--format=json"]).stdout).unwrap();

    assert_eq!(doc["items"], json!([]));
    assert_eq!(doc["metadata"]["trace_retained"], false);
    assert_eq!(doc["summary"]["balances"], json!([2995190, 800, 10, 10000, 4000]));
}

#[test]
fn work_budget_and_clock_are_independent_of_report_limits() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("events.json");
    let n = 512;

    let mut job = json!({"scenario":{
        "revision":1,"ticks_per_second":1,"start":0,"batch_limit":10,"work_limit":n*2,"actors":["Desk"],
        "accounts":[{"unit":0,"owner":0,"opening":199}],
        "market":{"provider":{
            "name":"std.finance.Account","version":1,"scope":7,
            "issues":[{"serial":10,"owner":0,"unit":0,"scope":7,"from":0,"until":1000}]
        }},
        "routes":[{"name":"Sample","source":0,"recipient":0,"event":"Reading","fields":[]}],
        "events":(1..=n).map(|id|json!({"id":id,"occurrence":id,"revision":0,"route":0,"occurred":id,"at":{"tick":id}})).collect::<Vec<_>>()
    }});

    let args = [
        FUND[0],
        "--manifest",
        file.to_str().unwrap(),
        "--through",
        "512",
    ];

    std::fs::write(&file, job.to_string()).unwrap();

    let preview = human(&args, &["--width=100"]);

    assert_eq!(preview.matches("Delivered").count(), 16);
    assert!(preview.contains("199 Unit #0 (storage units)"));

    let full = human(&args, &["-v", "--width=100"]);

    assert_eq!(full.matches("Delivered").count(), 512);

    let doc: Value = serde_json::from_slice(&ok(&args, &["--quiet", "--format=json"]).stdout).unwrap();

    assert_eq!(doc["items"].as_array().unwrap().len(), 512);
    assert_eq!(doc["summary"]["last_batch"], json!({"tick":512,"batch":0}));
    job["scenario"]["work_limit"] = json!(n * 2 - 1);
    std::fs::write(&file, job.to_string()).unwrap();

    let failed = command(&args)
        .args(["--format=json", "--diagnostic-format=json"])
        .output()
        .unwrap();

    assert_eq!(failed.status.code(), Some(1));
    assert!(failed.stdout.is_empty());
    assert!(String::from_utf8_lossy(&failed.stderr).contains("t=(512, 0)"));
}
