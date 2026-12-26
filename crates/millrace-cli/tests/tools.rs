//! End-to-end contracts for compiler reports. Run against real source snapshots.
use serde_json::{Value, json};
use std::process::{Command, Output};

const FUND: &str = "docs/language/examples/rebalancing.mr";
const ALGEBRA: &str = "docs/language/examples/algebra.mr";
const EXAMPLE: &str = "docs/language/examples/algorithms.mr";

fn cli() -> Command {
    let mut cli = Command::new(env!("CARGO_BIN_EXE_millrace"));

    cli.current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
        .env("LC_ALL", "en")
        .env_remove("CLICOLOR_FORCE");

    cli
}

fn ok(args: &[&str], options: &[&str]) -> Output {
    let result = cli().args(args).args(options).output().unwrap();

    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));

    result
}

fn human(args: &[&str]) -> String {
    String::from_utf8(ok(args, &["--color=never"]).stdout).unwrap()
}

fn frames(bytes: &[u8]) -> Vec<Value> {
    std::str::from_utf8(bytes)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn document(args: &[&str]) -> Value {
    serde_json::from_slice(&ok(args, &["--format=json"]).stdout).unwrap()
}

#[test]
fn check_separates_the_heading_only_when_details_follow() {
    assert!(human(&["check", FUND]).starts_with("Checked\n\n    Files"));
    assert_eq!(human(&["check", FUND, "-q"]), "Checked\n");
}

#[test]
fn same_observations_in_documents_and_live_events() {
    for args in [
        &["check", FUND, ALGEBRA][..],
        &["run", EXAMPLE, "Example"],
        &["eval", ALGEBRA, "estimate"],
        &["inspect", FUND, "RebalancingFund", "--out=buy_shares"],
        &["inspect", EXAMPLE, "Example"],
    ] {
        let doc = document(args);

        let stream = ok(
            args,
            &[
                "--format=jsonl",
                "--width=24",
                "--locale=sv",
                "--color=always",
                "-v",
            ],
        );

        let records = frames(&stream.stdout);

        assert!(records.iter().all(|v| v["v"] == 1));
        assert_eq!(doc["command"], args[0]);
        assert_eq!(records[0]["event"], "started");
        assert_eq!(records[1]["phase"], "compiling");

        assert_eq!(
            records.iter().find(|r| r["event"] == args[0]).unwrap()["metadata"],
            doc["metadata"]
        );

        let items: Vec<_> = records.iter().filter(|r| r["event"] == "result").map(|r| &r["item"]).collect();

        assert_eq!(json!(items), doc["items"]);
        assert_eq!(records[records.len() - 2]["summary"], doc["summary"]);
        assert_eq!(records.last().unwrap()["event"], "finished");
        assert_eq!(records.last().unwrap()["success"], true);
        assert_eq!(document(&[args, &["--quiet"]].concat()), doc);
    }
}

#[test]
fn check_counts_authored_modules_and_separates_warnings() {
    use std::io::{Read, Seek};

    let args = ["check", FUND, ALGEBRA];
    let doc = document(&args);
    let modules = doc["items"].as_array().unwrap();

    assert_eq!(modules.len(), 2);
    assert_eq!(modules[0]["name"], "research.rebalancing");
    assert_eq!(modules[0]["studies"], 4);
    assert_eq!(doc["summary"]["warnings"], 2);

    let mut transcript = tempfile::tempfile().unwrap();

    let status = cli()
        .args(args)
        .args(["--progress=always", "--color=never"])
        .stdout(transcript.try_clone().unwrap())
        .stderr(transcript.try_clone().unwrap())
        .status()
        .unwrap();

    assert!(status.success());
    transcript.rewind().unwrap();

    let mut text = String::new();

    transcript.read_to_string(&mut text).unwrap();

    let mut rest = text.as_str();

    for token in [
        "Compiling",
        "Checking",
        "Finished",
        "\n\n── Report",
        "research.rebalancing",
        "\n\n── Warnings",
        "MR-W001",
        "MR-W003",
    ] {
        rest = rest.split_once(token).unwrap_or_else(|| panic!("{token}: {text}")).1;
    }
}

#[test]
fn diagnostics_survive_failures_without_partial_results() {
    for args in [
        &["check", "missing-file.mr"][..],
        &["run", EXAMPLE, "Example", "limit=0"],
        &["eval", ALGEBRA, "not_here"],
        &["inspect", FUND, "RebalancingFund", "--out=missing"],
    ] {
        for format in ["json", "jsonl"] {
            let output = cli()
                .args(args)
                .args(["--format", format, "--quiet", "--diagnostic-format=json"])
                .output()
                .unwrap();

            assert_eq!(output.status.code(), Some(1));
            assert!(!frames(&output.stderr).is_empty());

            if format == "json" {
                assert!(output.stdout.is_empty());
            } else {
                let stream = frames(&output.stdout);

                assert_eq!(stream.len(), 2);
                assert_eq!(stream[0]["event"], "started");
                assert_eq!(stream[1]["event"], "finished");
                assert_eq!(stream[1]["success"], false);
            }
        }
    }
}

#[test]
fn declarations_defaults_and_plan_references() {
    let model = human(&["inspect", FUND, "RebalancingFund", "--out=buy_shares"]);

    for token in [
        "Inputs",
        "Parameters",
        "Observations",
        "Outputs",
        "Shares<EquityB>",
        "Execution plan",
    ] {
        assert!(model.contains(token), "{token}: {model}");
    }

    assert!(!model.contains("adjustment_b"));
    assert!(model.ends_with("\n\n    Show plan details with -v\n"));

    let verbose = human(&["inspect", FUND, "RebalancingFund", "--out=buy_shares", "-v"]);

    assert!(verbose.contains("→  buy_shares") && verbose.contains("multiply  wealth  weight_a"));

    let doc = document(&["inspect", EXAMPLE, "Example"]);

    assert_eq!(doc["summary"]["plan"], "procedure");

    let limit = &doc["items"][0];

    assert_eq!(limit["kind"], "parameter");
    assert_eq!(limit["value"], json!({"int":12}));
    assert_eq!(limit["defaulted"], true);

    let value = document(&["run", EXAMPLE, "Example", "limit=3"]);

    assert_eq!(value["items"][0]["defaulted"], false);
    assert_eq!(value["items"][0]["value"], json!({"int":3}));
}

#[test]
fn report_exact_unit_powers_and_scales() {
    let source = "docs/language/examples/diffusion.mr";
    let args = ["eval", source, "sigma"];
    let result = document(&args);
    let ty = &result["items"][0]["type"];

    assert_eq!(ty["basis"][0]["power"], json!({"numerator":-1, "denominator":2}));
    assert_eq!(ty["scale"], 0);
    assert!(human(&args).contains("1/Year^(1/2)"));
    assert!(human(&["eval", source, "dw"]).contains("Year^(1/2)"));
    assert_eq!(document(&["eval", source, "dt"])["items"][0]["type"]["basis"][0]["power"], 1);
    assert_eq!(document(&["eval", source, "shock"])["items"][0]["type"]["basis"], json!([]));

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("scaled.mr");

    std::fs::write(
        &path,
        "module scaled; dim Cash; unit A: Cash(1);
        const x: real[A] = 0.4; const y: real[A ^ (1 / 2)] = sqrt(x);",
    )
    .unwrap();

    let args = ["eval", path.to_str().unwrap(), "y"];
    let result = document(&args);

    assert_eq!(result["items"][0]["type"]["scale"], json!({"numerator":1,"denominator":2}));
    assert!(human(&args).contains("(A^(1/2))"));
}

#[test]
fn exact_results_and_evidence_point_at_distinct_sources() {
    let args = ["eval", ALGEBRA, "estimate"];
    let result = document(&args);
    let item = &result["items"][0];

    assert_eq!(item["value"]["array"]["values"], json!([{"ratio":[7,10]},{"ratio":[7,10]}]));
    assert_eq!(item["type"]["element"]["domain"], "rational");

    let solve = &result["items"][1];
    let source = include_str!("../../../docs/language/examples/algebra.mr");

    for (record, expected) in [(item, "estimate"), (solve, "\\")] {
        let offset = |i: usize| record["source"]["bytes"][i].as_u64().unwrap() as usize;

        assert_eq!(&source[offset(0)..offset(1)], expected);
    }

    assert_eq!(solve["rank"], 1);
    assert_eq!(solve["residual_squared"], json!(["1/5"]));
    assert_eq!(solve["certificate"]["kind"], "algebraic");
    assert!(human(&args).ends_with("\n\n    Show solve details with --evidence\n"));

    let sv = human(&["eval", ALGEBRA, "estimate", "--locale=sv", "--evidence"]);

    assert!(sv.contains("Effektiv rang") && sv.contains("Rangbrist"));
}

#[test]
fn structured_values_follow_logical_strides_and_ignore_preview_limits() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("matrix.mr");

    std::fs::write(
        &path,
        "module test; model M {in a:matrix<rational,?,?>; out b:matrix<rational,?,?> = a';}",
    )
    .unwrap();

    let args = [
        "run",
        path.to_str().unwrap(),
        "M",
        "a=[[1,2,3,4,5,6,7,8,9],[10,11,12,13,14,15,16,17,18]]",
    ];

    let doc = document(&args);
    let matrix = &doc["items"][1]["value"]["array"];

    assert_eq!(matrix["rows"], 9);
    assert_eq!(matrix["columns"], 2);
    assert_eq!(matrix["values"].as_array().unwrap().len(), 18);
    assert_eq!(matrix["values"][1], json!({"ratio":[10,1]}));

    let report = human(&args);

    assert!(report.contains("\n\n    Preview · use -v for all values\n\n  Outputs"));
    assert!(report.ends_with("\n\n    Preview · use -v for all values\n"));
    assert!(human(&[&args[..], &["-v"]].concat()).contains("[9, 18]"));
}

#[test]
fn quiet_inspection_keeps_one_preview_hint_below_the_whole_group() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preview.mr");
    let values = "[1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17]";

    let source = format!(
        "module test;
         model M {{
             param a: vector<int,17> = {values};
             param b: vector<int,17> = {values};
             out c: vector<int,17> = a;
         }}"
    );

    std::fs::write(&path, source).unwrap();

    let report = human(&["inspect", path.to_str().unwrap(), "M", "-q"]);

    assert_eq!(report.matches("Preview").count(), 1);
    assert!(report.contains("\nparam b:"));
    assert!(report.ends_with("\n\n    Preview · use -v for all values\n\nout c: vector<int,17>\n"));
}

#[test]
fn human_interface_and_scaled_results_keep_their_roles() {
    let declaration = human(&["inspect", EXAMPLE, "Example", "--quiet"]);

    assert_eq!(declaration, "param limit: int = 12\nout answer: int\n");

    let args = [
        "run",
        FUND,
        "RebalancingFund",
        "wealth=10000000",
        "net_flow=0",
        "weight_a=0.4",
        "weight_b=0.3",
        "return_a=0.004",
        "return_b=0",
        "price_b=2500",
        "lot_size=1",
        "venue_open=true",
    ];

    let text = human(&args);

    assert!(text.contains("adjustment_b  48.00 SEK\n    buy_lots      1 lot\n    buy_shares    1 share"));

    let painted = String::from_utf8(ok(&args, &["--color=always"]).stdout).unwrap();

    for token in [
        "\x1b[1;94mOutputs",
        "\x1b[36madjustment_b",
        "\x1b[35m48.00 SEK",
        "\x1b[2m·",
    ] {
        assert!(painted.contains(token), "{token:?} in {painted:?}");
    }

    let narrow = human(&[&args[..], &["--width=24"]].concat());

    assert!(narrow.contains('…') && narrow.contains("48.00 SEK"));

    let doc = document(&args);

    let adjustment = doc["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["name"] == "adjustment_b")
        .unwrap();

    assert_eq!(adjustment["type"]["scale"], 2);
    assert_eq!(adjustment["value"], json!({"ratio":[4800,1]}));
}
