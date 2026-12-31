//! Mutate a single detail in each working example. A nonzero exit alone
//! would also accept missing files, clap errors or compiler crashes.
use super::{example, invoke, report, slab};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use std::process::Output;

fn diagnostic(output: &Output, code: &str, severity: &str, source: &Path, focus: &str) -> Value {
    let stderr = std::str::from_utf8(&output.stderr).unwrap();

    let issue = stderr
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .find(|row| row["code"] == code)
        .unwrap_or_else(|| panic!("expected {code} at {focus}, got {stderr}"));

    assert_eq!(issue["severity"], severity);
    assert!(!issue["message"].as_str().unwrap().trim().is_empty());

    let primary = &issue["primary"];
    let file = Path::new(primary["path"].as_str().unwrap());

    assert_eq!(file.file_name(), source.file_name());

    let text = fs::read_to_string(source).unwrap();
    let start = primary["bytes"][0].as_u64().unwrap() as usize;
    let end = primary["bytes"][1].as_u64().unwrap() as usize;

    assert!(text[start..end].starts_with(focus), "{issue}");
    assert_eq!(primary["line"], text[..start].bytes().filter(|b| *b == b'\n').count() + 1);

    issue
}

fn rejected(output: &Output, source: &Path, code: &str, focus: &str) -> Value {
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stdout.is_empty(), "unexpected result after rejection");

    diagnostic(output, code, "error", source, focus)
}

fn change(name: &str, before: &str, after: &str) -> (tempfile::TempDir, std::path::PathBuf) {
    change_all(name, &[(before, after)])
}

fn change_all(name: &str, edits: &[(&str, &str)]) -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let original = example(name);
    let path = dir.path().join(original.file_name().unwrap());
    let mut text = fs::read_to_string(original).unwrap().replace("\r\n", "\n");

    for &(before, after) in edits {
        assert_eq!(text.matches(before).count(), 1, "{name} needs one occurrence of {before}");

        text = text.replace(before, after);
    }

    fs::write(&path, text).unwrap();

    (dir, path)
}

fn invalid(name: &str, before: &str, after: &str, code: &str, focus: &str) -> Value {
    let (_dir, path) = change(name, before, after);

    rejected(&invoke(&path, "check", &[]), &path, code, focus)
}

#[test]
fn syntax_names_units_dependencies_and_assumptions() {
    invalid("storage", "grid.shortfall = 6;", "grid.shortfall = 6", "MR-S002", "bind");

    invalid(
        "storage",
        "lull_hours * shortfall",
        "shortfall",
        "MR-B004",
        "stored * efficiency",
    );

    invalid("storage", "stored * efficiency", "margin * efficiency", "MR-B003", "margin");
    invalid("storage", "efficiency = 0.8", "efficiency = 1.1", "MR-C005", "Physical");
    invalid("factory", "packing: int = 10", "packing: int = 0", "MR-C005", "ValidLine");

    invalid(
        "traffic",
        "param shortcut: bool;",
        "param shortcut: bool;\n    param shortcut: bool;",
        "MR-B001",
        "shortcut",
    );
}

#[test]
fn delivery_and_sampling_contracts() {
    invalid(
        "charging",
        "link peak: homes.car.start -> grid.meter.connection;",
        "link peak: homes.car.start -> grid.meter.absent;",
        "MR-B002",
        "link peak:",
    );

    invalid("charging", "count 1000", "count 0", "MR-D001", "Electrification");

    invalid(
        "charging",
        "granularity = 1 second",
        "granularity = 1 minute",
        "MR-B007",
        "Calendar(",
    );

    invalid("charging", "p = 0.6", "p = 1.6", "MR-B007", "1.6");
    invalid("charging", "p = 0.6", "p = -0.1", "MR-B007", "-0.1");

    invalid(
        "charging",
        "at 18:00\n    {",
        r#"process arrivals: Intensity(rate = per_second(0.1)) independent;

    on arrival from arrivals
    {
        sample high: bool = bernoulli(p = 1.2) independent;"#,
        "MR-B007",
        "1.2",
    );

    invalid(
        "charging",
        "bernoulli(p = 0.6)",
        "pick(low = false, high = true, p = 2.0)",
        "MR-B007",
        "2.0",
    );

    invalid(
        "charging",
        "actor Home\n{",
        r#"actor Home
{
    sample rapid: bool = bernoulli(p = 1.2) independent;"#,
        "MR-B007",
        "1.2",
    );

    let (_dir, path) = charging_with_wait("8", "2");

    let bounds = rejected(&invoke(&path, "check", &[]), &path, "MR-B007", "2");

    assert_eq!(bounds["related"].as_array().unwrap().len(), 1);
}

#[test]
fn inclusive_probabilities_and_dormant_samples_preserve_laziness() {
    for p in ["0.0", "1.0"] {
        let (_dir, path) = change("charging", "p = 0.6", &format!("p = {p}"));

        let series = report(&invoke(&path, "simulate", &["--for", "1 day"]));

        assert_eq!(
            series["summary"]["series"]["last"][0]["value"]["Int"],
            if p == "0.0" {
                0
            } else {
                1000
            }
        );
    }

    let (_dir, path) = change(
        "charging",
        "when (immediate)\n        {",
        r#"when (false)
        {
            sample unused: bool = bernoulli(p = 1.5) independent;"#,
    );

    report(&invoke(&path, "simulate", &["--for", "1 day"]));
}

#[test]
fn malformed_designs_and_data_leakage_are_rejected_before_io() {
    invalid(
        "traffic",
        "intervene road.shortcut",
        "bind road.shortcut = true;\n    intervene road.shortcut",
        "MR-C008",
        "intervene road.shortcut",
    );

    invalid(
        "inventory",
        ".asof(monday).required().units",
        ".asof(monday).units",
        "MR-B011",
        ".units",
    );

    invalid(
        "inventory",
        "bind shop.opening",
        r#"sample split
    {
        past: training = orders.window(start = monday, end = tuesday);
        future: holdout = orders.window(start = monday, end = tuesday);
    }

    bind shop.opening"#,
        "MR-B008",
        "past: training",
    );
}

#[test]
fn numerical_shapes_and_unsupported_probability_operations() {
    invalid("conductivity", "vector<real, 4>", "vector<real, 3>", "MR-B004", "\\");
    invalid("satellite", "east - west", "east / west", "MR-C005", "Position");
    invalid("satellite", "east - west", "exp(east) - west", "MR-B018", "(east)");

    invalid(
        "satellite",
        "clock: real = normal(mean = 0.0, deviation = 4.0) independent;",
        "clock: real = normal(mean = 0.0, deviation = 4.0);",
        "MR-S002",
        ";",
    );

    invalid("outage", "trip = storm_trip", "trip = true", "MR-B004", "true");
}

#[test]
fn procedural_contracts_names_and_control_flow() {
    invalid("sensors", "budget = budget", "budget", "MR-B011", "budget");
    invalid("climate", "let mut surface", "let surface", "MR-B010", "surface +=");
    invalid("climate", "return surface;", "", "MR-B005", "{");
}

#[test]
fn order_time_is_distinct_from_the_retrospective_cutoff() {
    let (_dir, path) = with_orders("known_at(monday)", "known_at(tuesday)");

    rejected(&invoke(&path, "check", &[]), &path, "MR-C005", "available_at");

    let source = fs::read_to_string(&path).unwrap();
    let retrospective = source.replace("shop.delivery, monday", "shop.delivery, tuesday");

    fs::write(&path, retrospective).unwrap();

    let output = invoke(&path, "study", &["ReorderEarlier"]);
    let case = &report(&output)["items"][0];

    for arm in ["baseline", "treatment"] {
        assert_eq!(case[arm]["inputs"]["first_day"]["int"], 16);
        assert_eq!(case[arm]["outputs"]["missed"]["int"], 0);
    }
}

fn with_orders(before: &str, after: &str) -> (tempfile::TempDir, std::path::PathBuf) {
    let (dir, path) = change("inventory", before, after);

    let data = dir.path().join("data");

    fs::create_dir(&data).unwrap();

    fs::copy(
        example("inventory").with_file_name("data").join("orders.csv"),
        data.join("orders.csv"),
    )
    .unwrap();

    (dir, path)
}

#[test]
fn missing_column_and_unpublished_observation_fail_at_preparation() {
    for (before, after, code, focus) in [
        ("requested", "missing", "MR-B004", "units: \"missing\";"),
        ("known_at(monday)", "known_at(origin<Instant>)", "MR-C005", ".required"),
    ] {
        let (_dir, path) = with_orders(before, after);

        report(&invoke(&path, "check", &[]));
        rejected(&invoke(&path, "study", &["ReorderEarlier"]), &path, code, focus);
    }
}

#[test]
fn dynamic_requirements_reject_invalid_bindings() {
    for (name, args, focus) in [
        ("sensors", ["Design", "budget=1"], "budget >= 2"),
        ("outage", ["Winter", "storm=1.1"], "Probability"),
    ] {
        let path = example(name);

        rejected(&invoke(&path, "run", &args), &path, "MR-R004", focus);
    }

    let path = example("conductivity");

    let inverted = invoke(
        &path,
        "run",
        &[
            "Slab",
            "design=[[1,0],[1,2],[1,4],[1,6]]",
            "temperature_drop=[4,3,2,1]",
        ],
    );

    rejected(&inverted, &path, "MR-R004", "PositiveSlope");
}

fn charging_with_wait(low: &str, high: &str) -> (tempfile::TempDir, std::path::PathBuf) {
    let sample = format!("sample wait: int = uniform_int(low = {low}, high = {high}) independent;");

    change_all(
        "charging",
        &[
            ("using std.finance;", "using std.finance;\nusing std.probability.uniform;"),
            ("when (immediate)", &format!("{sample}\n\n        when (immediate)")),
        ],
    )
}

#[test]
fn live_sample_bounds_fail_only_when_the_invalid_draw_is_demanded() {
    let (_dir, path) = charging_with_wait("1", "if immediate then 0 else 1");

    report(&invoke(&path, "check", &[]));

    rejected(
        &invoke(&path, "simulate", &["--for", "1 day"]),
        &path,
        "MR-D002",
        "sample wait:",
    );
}

#[test]
fn a_strict_postcondition_excludes_the_break_even_point() {
    let (_dir, path) = change(
        "storage",
        "out margin: rational[MWh];",
        "out margin: rational[MWh]\n        ensures(result > 0);",
    );

    let evaluate = |stored| {
        invoke(
            &path,
            "run",
            &[
                "Island",
                stored,
                "efficiency=0.8",
                "shortfall=6",
                "lull_hours=12",
            ],
        )
    };

    report(&evaluate("stored=91"));
    rejected(&evaluate("stored=90"), &path, "MR-R004", "result > 0");
}

#[test]
fn disconnected_intervention_warns_even_when_both_arms_execute() {
    let (_dir, path) = with_orders("remaining <= threshold", "remaining <= 5");

    let output = invoke(&path, "study", &["ReorderEarlier"]);
    let case = &report(&output)["items"][0];

    assert_eq!(case["baseline"]["outputs"], case["treatment"]["outputs"]);
    diagnostic(&output, "MR-W001", "warning", &path, "record shop.");
}

#[test]
fn rank_warning_and_open_proof_preserve_the_valid_evidence() {
    let output = slab("design=[[1,1],[1,1],[1,1],[1,1]]");

    assert_eq!(report(&output)["summary"]["warnings"], 1);
    diagnostic(&output, "MR-W003", "warning", &example("conductivity"), "\\");

    let grid = example("storage");
    let output = invoke(&grid, "study", &["Reserve", "--steps", "1"]);
    let summary = &report(&output)["summary"];

    assert_eq!(summary["finding"], "open");
    assert_eq!(summary["diagnostics"], json!(["MR-O001"]));
    diagnostic(&output, "MR-O001", "note", &grid, "Reserve");
}

#[test]
fn unchanged_truth_table_does_not_authorize_reuse_after_a_feed_edit() {
    let (dir, path) = with_orders("module inventory;", "module inventory;");

    let query = r"
query Delivery
{
    using Replay;

    bind shop.first_day = orders.known_at(monday).asof(monday).required().units;
    bind shop.second_day = orders.known_at(tuesday).asof(tuesday).required().units;
    domain shop.threshold in { 5, 8, 10 };

    premise Early = shop.threshold >= 8;
    premise Earlier = shop.threshold >= 10;

    candidate Early;
    candidate Earlier;

    target shop.delivery > 0;
    find minimal supports;
}
";

    let source = fs::read_to_string(&path).unwrap();

    fs::write(&path, source + query).unwrap();

    let cursor = dir.path().join("search.cursor");
    let checkpoint = cursor.to_str().unwrap();
    let resume = ["Delivery", "--resume", checkpoint];

    report(&invoke(&path, "study", &["Delivery", "--branches", "1", "--save", checkpoint]));
    report(&invoke(&path, "study", &resume));

    let orders = dir.path().join("data/orders.csv");
    let initial = fs::read_to_string(&orders).unwrap();

    fs::write(&orders, initial.replace(",0,13", ",0,14")).unwrap();
    rejected(&invoke(&path, "study", &resume), &path, "MR-C009", "Delivery");

    fs::write(&orders, initial).unwrap();
    report(&invoke(&path, "study", &resume));
}
