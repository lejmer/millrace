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
        .arg("simulate")
        .arg(file)
        .arg("--manifest")
        .arg(manifest)
        .args(args)
        .output()
        .unwrap()
}

fn successful(output: Output) -> Value {
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));

    serde_json::from_slice(&output.stdout).unwrap()
}

fn failure(output: Output, code: &str) {
    assert!(!output.status.success());

    let message = String::from_utf8_lossy(&output.stderr);

    assert!(message.contains(code), "{message}");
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
