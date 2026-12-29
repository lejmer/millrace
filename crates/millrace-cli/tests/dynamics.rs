use serde_json::{Value, json};
use std::process::{Command, Output};

const FILE: &str = include_str!("../../../examples/dynamics/funding.mr");
const JOB: &str = include_str!("../../../examples/dynamics/funding.json");

fn run(source: &str, job: &str, args: &[&str]) -> Output {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("funding.mr");
    let manifest = dir.path().join("manifest.json");

    std::fs::write(&file, source).unwrap();
    std::fs::write(&manifest, job).unwrap();

    Command::new(env!("CARGO_BIN_EXE_millrace"))
        .args(["simulate", "--format=json"])
        .arg(file)
        .arg("--manifest")
        .arg(manifest)
        .args(args)
        .output()
        .unwrap()
}

fn successful(output: Output) -> Value {
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));

    let mut doc: Value = serde_json::from_slice(&output.stdout).unwrap();
    let mut snapshot = doc["summary"].take();

    snapshot["manifest"] = doc["metadata"]["manifest"].take();

    snapshot["trace"] = Value::Array(
        doc["items"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .map(|i| i["record"].take())
            .collect(),
    );

    snapshot
}

fn failure(output: Output, code: &str) {
    assert!(!output.status.success());

    let message = String::from_utf8_lossy(&output.stderr);

    assert!(message.contains(code), "{message}");
}

#[test]
fn duration_always_counts_from_the_original_scenario_start() {
    // Funding starts at tick 57,300. Include exactly 421 one-second ticks.
    let full = successful(run(FILE, JOB, &["--through", "57720"]));

    assert_eq!(successful(run(FILE, JOB, &["--for", "421 seconds"])), full);

    let dir = tempfile::tempdir().unwrap();
    let checkpoint = dir.path().join("paused");
    let path = checkpoint.to_str().unwrap();

    successful(run(
        FILE,
        JOB,
        &[
            "--for",
            "421s",
            "--pause-after",
            "57540",
            "0",
            "--save",
            path,
        ],
    ));

    assert_eq!(successful(run(FILE, JOB, &["--for", "421s", "--resume", path])), full);

    for duration in ["1 year", "1mo", "0.5s"] {
        failure(run(FILE, JOB, &["--for", duration]), "MR-CLI004");
    }
}

#[test]
fn continuous_funding_recovers_in_another_process() {
    let dir = tempfile::tempdir().unwrap();
    let full = successful(run(FILE, JOB, &["--through", "57720"]));

    assert_eq!(full["balances"], json!([3000, 15000, 6000]));
    assert_eq!(full["state"], json!([{"Int":1}]));
    assert_eq!(full["posted"], json!([true, true]));

    for tick in ["57479", "57480", "57540", "57660"] {
        let checkpoint = dir.path().join(tick);
        let path = checkpoint.to_str().unwrap();
        let mut args = vec!["--through", tick, "--save", path];

        if tick == "57540" {
            args[1] = "57720";
            args.extend(["--pause-after", tick, "0"]);
        }

        let mid = successful(run(FILE, JOB, &args));

        if tick == "57540" {
            assert_eq!(mid["posted"], json!([false, false]));
            assert_eq!(mid["pending"], 3);
        }

        if tick == "57660" {
            assert_eq!(mid["state"], json!([{"Int":0}]));
            assert_eq!(mid["posted"], json!([true, true]));
        }

        let resume = ["--through", "57720", "--resume", path];
        let resumed = successful(run(FILE, JOB, &resume));

        // A horizon inside an open interval inserts a real solver boundary.
        // Compare every economic field independently of numerical work counters.
        let economic = |mut doc: Value| {
            doc.as_object_mut().unwrap().remove("evidence");

            for record in doc["trace"].as_array_mut().unwrap() {
                record.as_object_mut().unwrap().remove("sequence");
            }

            doc
        };

        assert_eq!(economic(resumed.clone()), economic(full.clone()));

        if tick == "57540" || tick == "57660" {
            assert_eq!(resumed, full);
        }

        failure(run(&FILE.replace("count + 1", "count + 2"), JOB, &resume), "MR-D002");
    }
}

#[test]
fn text_authority_and_payload_scope() {
    let end = ["--through", "57720"];
    let mut job: Value = serde_json::from_str(JOB).unwrap();

    job["bindings"][1]["inputs"]["cash"] = json!({"Balance":2});
    failure(run(FILE, &job.to_string(), &end), "MR-D001");
    failure(run(&FILE.replace("cash >= 100", "notice.accepted"), JOB, &end), "MR-B010");
    failure(run(&FILE.replace("to = payment", "from = payment"), JOB, &end), "MR-B001");
    failure(run(&FILE.replace("next count", "next cash"), JOB, &end), "MR-B010");

    let source = FILE.replace("state count: int = 0;", "param start: int = 2; state count: int = start;");
    let result = successful(run(&source, JOB, &end));

    assert_eq!(result["state"], json!([{"Int":3}]));
}

#[test]
fn authorised_delayed_projection_only_arrives_on_its_own_route() {
    let mut job: Value = serde_json::from_str(JOB).unwrap();
    let mut route = job["scenario"]["routes"][4].clone();

    route["recipient"] = json!(1);
    route["name"] = json!("Audit");
    job["scenario"]["routes"].as_array_mut().unwrap().push(route);
    job["bindings"][1]["observations"] = json!({"settlement":7});

    let source = FILE
        .replace("in cash:", "obs settlement: Payment from Settlement delay 1 minutes; in cash:")
        .replace("out receipts: int = count;", "out receipts: Money<SEK> = settlement.amount;");

    let result = successful(run(&source, &job.to_string(), &["--through", "57720"]));

    assert!(
        result["trace"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["route"] == 5 && e["outcome"]["Record"]["Money"]["minor"] == 5000)
    );

    failure(
        run(
            &source.replace("1 minutes", "2 minutes"),
            &job.to_string(),
            &["--through", "57720"],
        ),
        "MR-D002",
    );
}

#[test]
fn postconditions_use_proposed_state_and_entry_guards() {
    let end = ["--through", "57720"];
    let triggered = FILE.replace("mechanism Fund", "mechanism Fund when(count == 0) { ensures(count == 0) }");

    failure(run(&triggered, JOB, &end), "MR-D002");

    let dormant = FILE.replace("mechanism Fund", "mechanism Fund when(count == 1) { ensures(count == 0) }");

    successful(run(&dormant, JOB, &end));
}

#[test]
fn authorised_output_waits_for_release_regardless_of_binding_order() {
    let mut job: Value = serde_json::from_str(JOB).unwrap();

    job["scenario"]["routes"]
        .as_array_mut()
        .unwrap()
        .push(json!({"name":"ResearchFeed","source":3,"recipient":1,"event":"Signal","fields":["Real"]}));

    job["bindings"][1]["observations"] = json!({"signal":7});

    let source = FILE
        .replace("in cash:", "obs signal: real from Shock.centred delay 6 minutes; in cash:")
        .replace("out receipts: int = count;", "out receipts: real = signal;");

    let result = successful(run(&source, &job.to_string(), &["--through", "57720"]));

    let samples: Vec<_> = result["trace"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["outcome"]["Record"]["Real"].as_f64())
        .collect();

    assert_eq!(samples, [samples[0], samples[0]]);
    job["bindings"].as_array_mut().unwrap().reverse();

    let reversed = successful(run(&source, &job.to_string(), &["--through", "57720"]));

    assert_eq!(result["trace"], reversed["trace"]);
    job["scenario"]["events"].as_array_mut().unwrap().push(json!({"id":11,"route":7,"at":{"tick":57300},"occurred":57300,"occurrence":11,"revision":0,"fields":[{"Real":0.0}]}));
    failure(run(&source, &job.to_string(), &["--through", "57720"]), "MR-D001");
}

#[test]
fn original_fund_controls_the_trade_and_restarts_inside_the_loan() {
    let source = include_str!("../../../docs/language/examples/rebalancing.mr");
    let manifest = include_str!("../../../examples/markets/fund.json");
    let end = ["--through", "12"];
    let full = successful(run(source, manifest, &end));
    let trade = &full["market"]["trades"][0];

    assert_eq!(trade["quantity"], 2);
    assert_eq!(trade["price"], 2400);
    assert_eq!(trade["fee"], 10);
    assert_eq!(trade["settled"]["tick"], 7);
    assert_eq!(full["balances"], json!([2995190, 800, 10, 10000, 4000]));
    assert_eq!(full["resources"]["debts"][0]["phase"], "Closed");

    let dir = tempfile::tempdir().unwrap();

    for tick in ["2", "5", "7"] {
        let file = dir.path().join(tick);
        let path = file.to_str().unwrap();

        let mid = successful(run(
            source,
            manifest,
            &[
                "--through",
                "12",
                "--pause-after",
                tick,
                "0",
                "--save",
                path,
            ],
        ));

        assert_eq!(mid["resources"]["positions"][0]["units"], 1202);

        if tick == "5" {
            assert_eq!(mid["resources"]["debts"][0]["balance"], 4000);
            assert_eq!(mid["resources"]["locked"][0], 200);
            assert!(mid["market"]["trades"][0]["settled"].is_null());
        }

        if tick == "7" {
            assert_eq!(mid["balances"][1], 4800);
            assert_eq!(mid["resources"]["locked"][0], 0);
            assert!(!mid["trace"].as_array().unwrap().iter().any(|e| e["route"] == 10));
        }

        assert_eq!(successful(run(source, manifest, &["--through", "12", "--resume", path])), full);
    }

    let mut job: Value = serde_json::from_str(manifest).unwrap();

    job["scenario"]["market"]["venues"][0]["settlement_delay"] = json!(0);

    let quick = successful(run(source, &job.to_string(), &end));

    assert_eq!(quick["balances"], full["balances"]);
    assert_eq!(quick["posted"], json!([false]));
    assert_eq!(quick["market"]["trades"][0]["settled"], json!({"tick":2,"batch":1}));
    job["scenario"]["events"][0]["fields"][0]["Ratio"]["denominator"] = json!(400);

    let smaller = successful(run(source, &job.to_string(), &end));

    assert_eq!(smaller["market"]["trades"][0]["quantity"], 1);
    job["scenario"]["market"]["provider"]["version"] = json!(2);
    failure(run(source, &job.to_string(), &end), "MR-D001");
}

#[test]
fn expiry_between_fill_and_posting_still_discharges_the_fund_trade() {
    let source = include_str!("../../../docs/language/examples/rebalancing.mr");
    let mut job: Value = serde_json::from_str(include_str!("../../../examples/markets/fund.json")).unwrap();

    job["scenario"]["market"]["provider"]["issues"][0]["until"] = json!(6);

    let result = successful(run(source, &job.to_string(), &["--through", "12"]));

    assert_eq!(result["market"]["trades"][0]["settled"]["tick"], 7);
    assert_eq!(result["balances"], json!([2995190, 800, 10, 10000, 4000]));
}

#[test]
fn source_kernel_result_crosses_a_checked_network_port_and_replays() {
    let text = include_str!("../../../examples/dynamics/network.json");
    let mut job: Value = serde_json::from_str(text).unwrap();
    let full = successful(run(FILE, text, &["--through", "57720"]));
    let records = full["trace"].as_array().unwrap();

    let output = |route: u32| {
        records
            .iter()
            .find(|r| r["route"] == route && r["outcome"]["Record"]["Real"].is_number())
            .unwrap()
    };

    assert_eq!(output(0)["outcome"], output(1)["outcome"]);
    assert_eq!(output(1)["at"]["tick"], 57301);

    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("active.mrc");
    let path = file.to_str().unwrap();

    successful(run(
        FILE,
        text,
        &[
            "--through",
            "57720",
            "--pause-after",
            "57300",
            "0",
            "--save",
            path,
        ],
    ));

    assert_eq!(full, successful(run(FILE, text, &["--through", "57720", "--resume", path])));
    job["scenario"]["network"]["definitions"][0]["output"]["delay"] = json!(2);

    assert!(
        !run(FILE, &job.to_string(), &["--through", "57720", "--resume", path])
            .status
            .success()
    );
}

#[test]
fn external_settlement_evidence_preserves_the_fund_report_and_late_notices() {
    let source = include_str!("../../../docs/language/examples/rebalancing.mr");
    let mut manifest: Value = serde_json::from_str(include_str!("../../../examples/markets/fund.json")).unwrap();

    manifest["scenario"]["retention"] = json!({"Required":{"archive":[],"trace":false}});

    let job = manifest.to_string();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("history");
    let archive = root.to_str().unwrap();
    let image = dir.path().join("paid.mrc");
    let save = image.to_str().unwrap();

    let args = [
        "--through",
        "12",
        "--trade-archive",
        archive,
        "--pause-after",
        "7",
        "0",
        "--save",
        save,
    ];

    let mid = successful(run(source, &job, &args));

    assert_eq!(mid["market"]["trades"][0]["settled"]["tick"], 7);

    let initial = root.join("start.mrc");

    let from_start = successful(run(
        source,
        &job,
        &[
            "--through",
            "12",
            "--resume",
            initial.to_str().unwrap(),
            "--trade-archive",
            archive,
        ],
    ));

    failure(run(source, &job, &["--through", "12", "--resume", save]), "MR-D002");

    let resumed = run(
        source,
        &job,
        &[
            "--through",
            "12",
            "--resume",
            save,
            "--trade-archive",
            archive,
        ],
    );

    let full = run(source, &job, &["--through", "12"]);

    assert_eq!(successful(resumed), from_start);
    assert_eq!(from_start, successful(full));
}
