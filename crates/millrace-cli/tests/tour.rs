//! Public commands are the contract. Compare scientific results independently
//! of the renderer and check failure locations against the source we supplied.
#[path = "tour/diagnostics.rs"]
mod diagnostics;

use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn example(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/tour")
        .join(name)
        .with_extension("mr")
}

fn invoke(path: &Path, command: &str, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_millrace"))
        .args(["--locale", "en", "--diagnostic-format", "json", command])
        .arg(path)
        .args(args)
        .args(["--format", "json", "--progress", "never"])
        .output()
        .unwrap()
}

fn report(output: &Output) -> Value {
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));

    serde_json::from_slice(&output.stdout).unwrap()
}

fn run(name: &str, command: &str, args: &[&str]) -> Value {
    let output = invoke(&example(name), command, args);
    let result = report(&output);

    assert!(output.stderr.is_empty(), "{}", String::from_utf8_lossy(&output.stderr));

    result
}

fn value<'a>(report: &'a Value, name: &str) -> &'a Value {
    let item = report["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["kind"] == "output" && row["name"] == name)
        .unwrap_or_else(|| panic!("missing output {name} in {report}"));

    &item["value"]
}

#[test]
fn one_charge_per_household_replays_on_both_routes() {
    let simulate = || run("charging", "simulate", &["--for", "1 day"]);
    let first = simulate();
    let series = &first["summary"]["series"];

    assert_eq!(series, &simulate()["summary"]["series"]);
    assert_eq!(first["summary"]["pending"], 0);
    assert_eq!(series["grid"]["requests"][0]["name"], "evening");
    assert_eq!(series["grid"]["requests"][1]["name"], "night");

    let count = |i: usize| series["last"][i]["value"]["Int"].as_u64().unwrap();

    assert_eq!((count(0), count(1)), (618, 382));
}

#[test]
fn derived_reserve_is_tight() {
    let solution = run("storage", "study", &["Reserve"]);
    let step = &solution["items"].as_array().unwrap().last().unwrap()["step"];

    assert_eq!(solution["summary"]["finding"], "derived");
    assert_eq!(step["relation"], ">=");
    assert_eq!(step["offset"], json!([90, 1]));

    for (stored, margin) in [
        ("stored=89", [-4, 5]),
        ("stored=90", [0, 1]),
        ("stored=91", [4, 5]),
    ] {
        let grid = run(
            "storage",
            "run",
            &[
                "Island",
                stored,
                "efficiency=0.8",
                "shortfall=6",
                "lull_hours=12",
            ],
        );

        assert_eq!(value(&grid, "margin")["ratio"], json!(margin));
    }
}

#[test]
fn traffic_refutation_is_a_successful_study() {
    let study = run("traffic", "study", &["AddingCapacityNeverHurts"]);
    let case = &study["items"][0];

    assert_eq!(study["summary"]["finding"], "refuted");
    assert_eq!(study["summary"]["eligible"], 3);
    assert_eq!(study["summary"]["domain_complete"], true);
    assert_eq!(study["items"].as_array().unwrap().len(), 1);
    assert_eq!(case["baseline"]["inputs"]["drivers"]["ratio"], json!([4000, 1]));
    assert_eq!(case["baseline"]["outputs"]["travel_time"]["ratio"], json!([65, 1]));
    assert_eq!(case["treatment"]["outputs"]["travel_time"]["ratio"], json!([80, 1]));
}

fn slab(design: &str) -> Output {
    invoke(
        &example("conductivity"),
        "run",
        &["Slab", design, "temperature_drop=[1,2,3,4]", "--evidence"],
    )
}

#[test]
fn independent_exposures_identify_the_slope_and_offset() {
    let output = slab("design=[[1,0],[1,2],[1,4],[1,6]]");
    let fit = report(&output);

    assert!(output.stderr.is_empty());
    assert_eq!(value(&fit, "offset")["real"], 1.0);
    assert_eq!(value(&fit, "conductivity")["real"], 2.0);

    let solve = fit["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["kind"] == "solve")
        .unwrap();

    assert_eq!(solve["rank"], 2);
    assert_eq!(solve["residual_squared"], json!(["0"]));
}

#[test]
fn clock_noise_cancels_only_in_the_difference() {
    let result = run("satellite", "run", &["Position"]);

    assert_eq!(value(&result, "position_variance")["real"], 4.5);
    assert_eq!(value(&result, "clock_variance")["real"], 20.5);
}

#[test]
fn paying_for_a_second_precise_sensor_increases_separation() {
    let small = run("sensors", "run", &["Design", "budget=4"]);
    let large = run("sensors", "run", &["Design", "budget=6"]);

    assert_eq!(value(&small, "left")["int"], 0);
    assert_eq!(value(&small, "right")["int"], 5);
    assert_eq!(value(&large, "left")["int"], 1);
    assert_eq!(value(&large, "right")["int"], 5);
    assert!(value(&large, "score")["real"].as_f64().unwrap() > value(&small, "score")["real"].as_f64().unwrap());
}

#[test]
fn exact_outage_risk_includes_the_survivor_tripping() {
    let winter = run("outage", "run", &["Winter", "storm=0.01"]);

    // For independent initial failures p and conditional cascade c,
    // the conditional outage probability is p² + 2p(1-p)c.
    assert_eq!(value(&winter, "storm_risk")["ratio"], json!([27, 6250]));
    assert_eq!(value(&winter, "total_risk")["ratio"], json!([217039401_i64, 5000000000000_i64]));
    assert_eq!(value(&winter, "no_cascade")["ratio"], json!([40099, 10000000000_i64]));
}

#[test]
fn both_inventory_arms_use_the_first_publication() {
    let study = run("inventory", "study", &["ReorderEarlier"]);
    let case = &study["items"][0];

    for arm in ["baseline", "treatment"] {
        assert_eq!(case[arm]["inputs"]["first_day"]["int"], 13);
        assert_eq!(case[arm]["inputs"]["second_day"]["int"], 12);
    }

    assert_eq!(case["baseline"]["outputs"]["missed"]["int"], 5);
    assert_eq!(case["treatment"]["outputs"]["missed"]["int"], 0);
    assert_eq!(case["treatment"]["outputs"]["closing"]["int"], 5);
}

#[test]
fn climate_accuracy_and_decision_agreement_are_separate_questions() {
    for (horizon, limit, close, same) in [
        ("horizon=1", "limit=2.5", true, true),
        ("horizon=20", "limit=2.5", false, false),
        ("horizon=20", "limit=3.0", false, true),
    ] {
        let result = run(
            "climate",
            "run",
            &[
                "Approximation",
                horizon,
                "forcing=3.7",
                "tolerance=0.1",
                limit,
            ],
        );

        assert_eq!(value(&result, "close")["bool"], close);
        assert_eq!(value(&result, "same_decision")["bool"], same);
    }
}

#[test]
fn discovered_factory_rule_has_a_holdout_exception() {
    let result = run("factory", "research", &[]);
    let score = &result["status"]["Evaluated"];

    assert_eq!(result["selected"], json!({"cut": 12, "high": true}));
    assert_eq!(result["family"], 18);
    assert_eq!(score["holdout"].as_array().unwrap().len(), 16);
    assert_eq!(score["misses"], 1);
    assert_eq!(score["beats_null"], false);
}
