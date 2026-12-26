use serde_json::{Value, json};
use std::process::Command;

const SOURCE: &str = include_str!("../../../examples/research/credit.mr");
const JOB: &str = include_str!("../../../examples/research/credit.json");

fn execute(args: &[&str]) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_millrace")).args(args).output().unwrap();

    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));

    String::from_utf8(output.stdout).unwrap()
}

fn run(source: &str, job: &Value) -> Value {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("credit.mr");
    let manifest = dir.path().join("job.json");

    std::fs::write(&file, source).unwrap();
    std::fs::write(&manifest, job.to_string()).unwrap();

    serde_json::from_str(&execute(&[
        "research",
        file.to_str().unwrap(),
        "--manifest",
        manifest.to_str().unwrap(),
    ]))
    .unwrap()
}

#[test]
fn generation_and_replay_bind_source_catalogue_proxy_and_vintage() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("credit.mr");
    let manifest = dir.path().join("job.json");
    let generated = dir.path().join("result.mr");
    let target = generated.to_str().unwrap();

    std::fs::write(&file, SOURCE).unwrap();
    std::fs::write(&manifest, JOB).unwrap();

    let args = [
        "research",
        file.to_str().unwrap(),
        "--manifest",
        manifest.to_str().unwrap(),
        "--emit",
        target,
    ];

    let list: Value = serde_json::from_str(&execute(&[
        "research",
        file.to_str().unwrap(),
        "--manifest",
        manifest.to_str().unwrap(),
        "--assumptions",
        "desk.reserve",
    ]))
    .unwrap();

    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(list[0]["revision"], 1);

    let report: Value = serde_json::from_str(&execute(&args)).unwrap();

    assert_eq!(report["source"], std::fs::read_to_string(target).unwrap());
    assert_eq!(report["selected"]["cut"], 3);
    assert_eq!(report["assumptions"][0]["revision"], 2);
    assert_eq!(report["assumptions"][1]["revision"], 1);
    assert_eq!(report["family"], 12);

    let result = &report["status"]["Evaluated"];

    assert_eq!(result["misses"], 1);
    assert_eq!(result["null_misses"], 5);
    assert_eq!(result["beats_null"], false);
    assert_eq!(result["holdout"][7]["feature"]["revision"], 1);
    assert_eq!(report, run(SOURCE, &serde_json::from_str(JOB).unwrap()));
    execute(&["check", target]);

    for study in ["AboveCut", "BelowCut"] {
        assert!(execute(&["study", target, study]).contains("Entailed"));
    }

    assert!(
        !Command::new(env!("CARGO_BIN_EXE_millrace"))
            .args(args)
            .output()
            .unwrap()
            .status
            .success()
    );
}

#[test]
fn unavailable_evidence_and_failed_searches_do_not_become_positive_claims() {
    let mut job: Value = serde_json::from_str(JOB).unwrap();

    job["budget"] = json!(1);

    let hints = job["hints"].clone();

    job["hints"].as_array_mut().unwrap().push(json!({"cut": 3, "high": true}));

    let partial = run(SOURCE, &job);

    assert_eq!(partial["status"], "Incomplete");
    assert!(partial["selected"].is_null());
    assert_eq!(partial["ranked"].as_array().unwrap().len(), 1);
    job["hints"] = hints;
    job["budget"] = json!(20);
    job["dataset"]["features"][4]["available"] = json!(11);

    let leak = run(SOURCE, &job);

    assert_eq!(leak["status"]["RejectedData"]["Future"], 10);
    job["proxy"] = Value::Null;

    let sim = run(SOURCE, &job);

    assert_eq!(sim["status"], "SimulationOnly");

    let no_match = run(&SOURCE.replace("funds > reserve", "funds > reserve + reserve + reserve"), &job);

    assert_eq!(no_match["status"], "NoMatch");
    assert_eq!(no_match["ranked"].as_array().unwrap().len(), 10);
    assert_ne!(no_match["fingerprint"], sim["fingerprint"]);
    job["context"]["known"] = json!(110);
    assert_eq!(run(SOURCE, &job)["selected"]["cut"], 4);
}

#[test]
fn written_supports_cross_the_original_word_limit() {
    let mut source = String::from(
        "module wide;\nmodel AccountTest { in x: int; def ready = x > 0; out ready: bool; }\nscenario S { model desk: AccountTest; }\nquery Wide { using S; domain desk.x in {0, 1};\n",
    );

    for i in 0..70 {
        source.push_str(&format!("premise P{i} = desk.x > 0;\ncandidate P{i};\n"));
    }

    source.push_str("target desk.ready; find minimal supports; }\n");

    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("wide.mr");

    std::fs::write(&file, source).unwrap();

    let text = execute(&["study", file.to_str().unwrap(), "Wide"]);

    assert!(text.contains("70 minimal supports") && text.contains("{P69}"), "{text}");
}
