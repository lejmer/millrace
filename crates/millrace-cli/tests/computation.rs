use serde_json::Value;
use std::process::{Command, Output};

const SOURCE: &str = include_str!("../../../examples/numerics/methods.mr");

fn run(source: &str, name: &str, export: bool) -> Output {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("methods.mr");
    let path = dir.path().join("results");

    std::fs::write(&file, source).unwrap();

    let mut cmd = Command::new(env!("CARGO_BIN_EXE_millrace"));

    cmd.arg("eval").arg(file).args([name, "--solve", "--format", "json"]);

    if export {
        cmd.arg("-o").arg(&path).args(["--output-format", "csv"]);
    }

    let out = cmd.output().unwrap();

    if export && out.status.success() {
        let rows = std::fs::read_to_string(path.join("values.csv")).unwrap();

        assert!(rows.contains(",/8,"));
    } else {
        assert!(!path.exists());
    }

    out
}

fn result(source: &str, name: &str) -> Value {
    let out = run(source, name, name == "heat");

    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));

    let report: Value = serde_json::from_slice(&out.stdout).unwrap();

    assert!(report["metadata"]["problem"].as_str().unwrap().starts_with("std.numerics."));

    let mut values = serde_json::json!({});

    for item in report["items"].as_array().unwrap() {
        values[item["name"].as_str().unwrap()] = item["value"].clone();
    }

    values
}

#[test]
fn written_problems_use_the_checked_functions() {
    for (name, field, want) in [
        ("area", "value", 1. / 3.),
        ("zero", "value", 2f64.sqrt()),
        ("minimum", "parameter", 1.25),
        ("slope", "derivative", 6.),
    ] {
        let got = result(SOURCE, name);

        assert!((got[field]["real"].as_f64().unwrap() - want).abs() < 1e-8);
    }

    let heat = result(SOURCE, "heat");

    assert!((heat["values"]["list"][4]["real"].as_f64().unwrap() - 0.25).abs() < 1e-12);

    let gaussian = result(SOURCE, "density");
    let peak = gaussian["values"]["list"][0]["real"].as_f64().unwrap();

    assert!((peak - 1. / std::f64::consts::TAU.sqrt()).abs() < 1e-12);
}

#[test]
fn fitted_evidence_replays_and_exhaustion_is_visible() {
    let average = result(SOURCE, "average");

    assert_eq!(average["evaluations"]["int"], 16384);
    assert!((average["mean"]["real"].as_f64().unwrap() - 0.25).abs() < 0.003);

    let fit = result(SOURCE, "fit");

    assert_eq!(fit, result(SOURCE, "fit"));
    assert_eq!(fit["candidate"]["real"], 1.2);
    assert_eq!(fit["resolved"]["bool"], true);
    assert_eq!(fit["verification_units"]["int"], 512);

    let tied = result(&SOURCE.replace("1.0, 1.2, 1.4", "1.2, 1.2"), "fit");

    assert_eq!(tied["resolved"]["bool"], false);
    assert_eq!(tied["training_units"]["int"], 1024);
}

#[test]
fn large_mesh_produces_a_complete_dataset() {
    let source = SOURCE.replace("nodes = 9", "nodes = 400000");
    let out = run(&source, "heat", true);

    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));

    let report: Value = serde_json::from_slice(&out.stdout).unwrap();

    let values = report["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["name"] == "values")
        .unwrap();

    assert_eq!(values["value"]["list"].as_array().unwrap().len(), 400_000);
}

#[test]
fn failed_problems_publish_no_dataset() {
    for (name, old, new, code) in [
        ("area", "evaluations = 128", "evaluations = 2", "MR-N003"),
        ("density", "points = 64", "points = 63", "MR-N004"),
        ("zero", "square(x) - 2.0", "square(x) + 2.0", "MR-N006"),
        ("slope", "x ^ 2", "sqrt(-x)", "MR-B007"),
        ("slope", "x ^ 2", "max(x, 3.0)", "MR-N002"),
        ("heat", "nodes = 9", "nodes = 2", "MR-B008"),
    ] {
        let out = run(&SOURCE.replace(old, new), name, true);

        assert!(!out.status.success(), "{name}");
        assert!(out.stdout.is_empty());

        let message = String::from_utf8_lossy(&out.stderr);

        assert!(message.contains(code), "{name} {message}");
    }
}

#[test]
fn centred_controls_resolve_the_planted_volatility() {
    let source = include_str!("../../../examples/numerics/volatility.mr");
    let plain = result(source, "raw_fit");
    let reduced = result(source, "reduced");

    assert_eq!(plain["resolved"]["bool"], false);
    assert_eq!(plain["evaluations"]["int"], 55296);
    assert_eq!(reduced["candidate"]["real"], 0.2);
    assert_eq!(reduced["resolved"]["bool"], true);
    assert_eq!(reduced["evaluations"]["int"], 6336);
    assert_eq!(plain["verification_units"], reduced["verification_units"]);
    assert!(reduced["verification_error"]["real"].as_f64().unwrap() < 0.01);
}
