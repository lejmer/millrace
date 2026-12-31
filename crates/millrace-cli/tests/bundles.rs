use serde_json::Value;
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

fn run(root: &Path, file: &str, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_millrace"))
        .current_dir(root)
        .args(["study", file, "Valuation", "--format", "json"])
        .args(args)
        .output()
        .unwrap()
}

fn report(output: Output) -> Value {
    assert!(output.status.success(), "{output:?}");

    let mut json: Value = serde_json::from_slice(&output.stdout).unwrap();

    // An archive uses virtual source paths so it can move between machines.
    if let Some(path) = json.pointer_mut("/metadata/source/path") {
        assert!(path == "north.mr" || path == "bundle-0.mr");
        *path = Value::Null;
    }

    json
}

fn setup() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/north");

    fs::create_dir(dir.path().join("data")).unwrap();

    for file in [
        "contracts.mr",
        "markets.mr",
        "payoffs.mr",
        "processes.mr",
        "north.mr",
        "data/closes.csv",
        "data/chain.csv",
        "data/forwards.csv",
    ] {
        fs::copy(source.join(file), dir.path().join(file)).unwrap();
    }

    dir
}

#[test]
fn offline_archive_pins_job_sources_and_only_selected_feeds() {
    let dir = setup();
    let root = dir.path();
    let dest = tempfile::tempdir().unwrap();

    for (index, args) in [
        &[][..],
        &["--estimate", "forecast.history.price", "--as-of", "1036801"],
        &[
            "--estimate",
            "development.seed_history.price",
            "--score",
            "tuning",
            "--schedule",
            "trailing",
        ],
        &[
            "--calibrate",
            "surface.chain",
            "--paths",
            "32",
            "--seed",
            "187",
        ],
        &[
            "--estimate",
            "forecast.history.price",
            "--objective",
            "downside",
        ],
    ]
    .into_iter()
    .enumerate()
    {
        let path = format!("saved-{index}.mrb");
        let archive = root.join(&path);
        let mut create = args.to_vec();

        create.extend(["--bundle", &path, "--embed-inputs"]);

        let original = report(run(root, "north.mr", args));

        assert_eq!(report(run(root, "north.mr", &create)), original);

        let bytes = fs::read(&archive).unwrap();

        let wanted = if index == 3 {
            "data/chain.csv"
        } else {
            "data/closes.csv"
        };

        assert!(bytes.ends_with(&fs::read(root.join(wanted)).unwrap()));
        assert!(!run(root, "north.mr", &create).status.success());
        assert_eq!(fs::read(&archive).unwrap(), bytes);
        fs::copy(archive, dest.path().join(&path)).unwrap();
        assert_eq!(report(run(dest.path(), &path, &[])), original);
        assert!(!run(dest.path(), &path, &["--input-root", "."]).status.success());
    }
}

#[test]
fn reference_requires_explicit_access_and_names_the_changed_declaration() {
    let dir = setup();
    let root = dir.path();

    fs::remove_file(root.join("data/chain.csv")).unwrap();

    let original = report(run(root, "north.mr", &["--bundle", "local.mrb"]));
    let raw = fs::read(root.join("local.mrb")).unwrap();
    let prices = root.join("data/closes.csv");
    let csv = fs::read(&prices).unwrap();

    assert!(!raw.windows(csv.len()).any(|w| w == csv));
    assert!(!run(root, "local.mrb", &[]).status.success());

    let args = ["--input-root", "."];

    assert_eq!(report(run(root, "local.mrb", &args)), original);
    fs::write(prices, [csv.as_slice(), b"\n"].concat()).unwrap();

    let error = run(root, "local.mrb", &args);

    assert!(!error.status.success());

    let message = String::from_utf8_lossy(&error.stderr);

    assert!(message.contains("MR-D003") && message.contains("closes"), "{message}");
    assert!(error.stdout.is_empty());
}

#[test]
fn broken_header_payload_and_failed_runs_do_not_publish() {
    let dir = setup();
    let root = dir.path();
    let args = ["--bundle", "replay.mrb", "--embed-inputs"];

    report(run(root, "north.mr", &args));

    let mut bytes = fs::read(root.join("replay.mrb")).unwrap();
    let len = bytes.len();
    let broken = root.join("broken.mrb");

    for i in [0, 13, 16, len - 1] {
        bytes[i] ^= 7;
        fs::write(&broken, &bytes).unwrap();
        assert!(!run(root, "broken.mrb", &[]).status.success());
        bytes[i] ^= 7;
    }

    for end in [0, 16, len - 4] {
        fs::write(&broken, &bytes[..end]).unwrap();
        assert!(!run(root, "broken.mrb", &[]).status.success());
    }

    bytes.push(0);
    fs::write(&broken, bytes).unwrap();
    assert!(!run(root, "broken.mrb", &[]).status.success());
    fs::write(root.join("data/closes.csv"), b"bad").unwrap();
    assert!(!run(root, "north.mr", &["--bundle", "failed.mrb"]).status.success());
    assert!(!root.join("failed.mrb").exists());
}

#[test]
fn downside_expectile_matches_two_independent_weighted_means() {
    let dir = setup();
    let root = dir.path();

    let mut args = vec![
        "--estimate",
        "forecast.history.price",
        "--objective",
        "downside",
    ];

    let result = report(run(root, "north.mr", &args));

    // The four lowest prices receive weight three. At the optimum the
    // weighted mean lies strictly between the fourth and fifth closes.
    assert!((result["parameter"].as_f64().unwrap() - 1.0048).abs() < 2e-9);
    assert!((result["loss"].as_f64().unwrap() - 0.0027922).abs() < 1e-14);
    assert!(result["bracket_width"].as_f64().unwrap() <= 1e-9);
    assert_eq!(result["observations"], 10);
    args.extend(["--as-of", "1036801", "--output-format", "csv", "-o", "fit"]);

    let after = report(run(root, "north.mr", &args));

    assert!((after["parameter"].as_f64().unwrap() - 90257. / 90000.).abs() < 2e-9);
    assert_eq!(fs::read_to_string(root.join("fit/members.csv")).unwrap().lines().count(), 11);
    assert!(fs::read_to_string(root.join("fit/estimates.csv")).unwrap().contains("interior"));
}

#[test]
fn reject_flat_loss_failed_contract_and_work_exhaustion_before_export() {
    let dir = setup();
    let root = dir.path();
    let file = root.join("north.mr");
    let original = fs::read_to_string(&file).unwrap();

    let args = [
        "--estimate",
        "forecast.history.price",
        "--objective",
        "downside",
        "-o",
        "fit",
    ];

    for (before, after, code) in [
        (
            "return if deviation > 0.0 then 3.0 * deviation ^ 2 else deviation ^ 2;",
            "return 0.0;",
            "MR-B013",
        ),
        ("requires(elapsed >= 0 seconds)", "requires(elapsed > 0 seconds)", "MR-B008"),
        ("evaluations = 64", "evaluations = 4", "MR-B012"),
    ] {
        assert!(original.contains(before));
        fs::write(&file, original.replace(before, after)).unwrap();

        let out = run(root, "north.mr", &args);

        assert!(!out.status.success());

        let message = String::from_utf8_lossy(&out.stderr);

        assert!(message.contains(code), "{message}");
        assert!(!root.join("fit").exists());
    }
}

#[test]
fn forward_path_checkpoint_and_offline_risk_comparison() {
    let dir = setup();
    let root = dir.path();

    let args = [
        "--calibrate",
        "surface.chain",
        "--paths",
        "128",
        "--rates",
        "curve.strip",
        "--rate-model",
        "rate_risk",
    ];

    let invoke = |extra: &[&str]| run(root, "north.mr", &[args.as_slice(), extra].concat());
    let full = report(invoke(&["--bundle", "rates.mrb", "--embed-inputs"]));
    let paused = report(invoke(&["--pause-after", "19", "--save", "first.bin"]));

    assert_eq!(paused["completed"], 19);
    assert_eq!(paused["status"], "paused");
    assert_eq!(full["forwards"]["segments"], 4);
    assert_eq!(full["paired"].as_array().unwrap().len(), 6);

    for pair in full["paired"].as_array().unwrap() {
        assert_eq!(pair["zero_rate"], 0.03);
        assert_eq!(pair["law_identity"], "unverified");

        let expected = pair["alternative"].as_f64().unwrap() - pair["analytic_alternative"].as_f64().unwrap();

        assert!((pair["alternative_residual"].as_f64().unwrap() - expected).abs() < 1e-10);
        assert!(pair["analytic_alternative"].as_f64().unwrap() > pair["analytic_control"].as_f64().unwrap());
    }

    let resume = ["--resume", "first.bin"];

    let result = report(invoke(&[
        "--resume",
        "first.bin",
        "-o",
        "check",
        "--output-format",
        "csv",
    ]));

    assert_eq!(result, full);

    let nodes = fs::read_to_string(root.join("check/forwards.csv")).unwrap();

    assert_eq!(nodes.lines().count(), 5);
    assert!(nodes.lines().last().unwrap().ends_with(",275"));

    assert!(!invoke(&["--resume", "first.bin", "--seed", "2"]).status.success());

    assert!(
        !invoke(&[
            "--resume",
            "first.bin",
            "--pause-after",
            "3",
            "--save",
            "wrong.bin"
        ])
        .status
        .success()
    );

    assert!(!root.join("wrong.bin").exists());

    let rates = root.join("data/forwards.csv");
    let source = fs::read_to_string(&rates).unwrap();

    // A changed but still invisible correction must also invalidate the checkpoint.
    fs::write(&rates, source.replace(",300", ",301")).unwrap();
    assert!(!invoke(&resume).status.success());
    assert_eq!(report(invoke(&[]))["paired"], full["paired"]);

    fs::write(&rates, source.replace(",275", ",175")).unwrap();

    let changed = report(invoke(&[]));

    assert_ne!(changed["models"], full["models"]);

    fs::write(&rates, source.replace("8920800,16804800", "8920801,16804800")).unwrap();
    assert!(!invoke(&[]).status.success());

    fs::remove_dir_all(root.join("data")).unwrap();
    assert_eq!(report(run(root, "rates.mrb", &[])), full);
}

#[test]
fn validate_only_selected_records_in_fits_objectives_and_forecasts() {
    let dir = setup();
    let root = dir.path();
    let module = root.join("markets.mr");
    let feed = root.join("data/closes.csv");

    let source = fs::read_to_string(&module)
        .unwrap()
        .replace("export type Close", "export type Close requires(approved)")
        .replace("    price: Price", "    approved: bool;\n    price: Price");

    fs::write(module, source).unwrap();

    let tape = fs::read_to_string(&feed).unwrap();

    let reject = |bad: &str| {
        let mut data = String::new();

        for (i, line) in tape.lines().enumerate() {
            let approved = if i == 0 {
                "approved"
            } else if line.ends_with(bad) {
                "false"
            } else {
                "true"
            };

            data.push_str(&format!("{line},{approved}\n"));
        }

        fs::write(&feed, data).unwrap();
    };

    let fit = |args: &[&str]| {
        let mut input = vec!["--estimate", "forecast.history.price"];

        input.extend_from_slice(args);

        run(root, "north.mr", &input)
    };

    // An invalid, unpublished correction cannot veto the original fit.
    reject(",101.00");

    let original = fit(&[]);

    assert!(original.status.success(), "{original:?}");
    assert!(!fit(&["--as-of", "1036801"]).status.success());

    // A held-out row becomes relevant only at scoring.
    reject(",102.25");
    assert!(fit(&[]).status.success());
    assert!(!fit(&["--score", "future"]).status.success());

    reject(",104.50");

    for out in [
        fit(&[]),
        fit(&["--objective", "downside"]),
        run(root, "north.mr", &[]),
    ] {
        assert!(!out.status.success());
        assert!(String::from_utf8_lossy(&out.stderr).contains("markets.mr"), "{out:?}");
    }

    assert!(fit(&["--as-of", "1036801"]).status.success());
}

#[test]
fn authored_family_beyond_the_reference_set() {
    let dir = setup();
    let root = dir.path();
    let file = root.join("processes.mr");
    let text = fs::read_to_string(&file).unwrap().replace("\r\n", "\n");

    let extra = r#"
            ValuationSpec
            {
                bounds = [range_of(lower = 0.01, upper = 1.5)],
                starts = [[0.20], [0.08]],
                tolerance = 0.000001,
                evaluations = 128,
                density = risk_neutral,
                discount = cash_discount,
                expectation = flat_variance,
                realization = variance_path,
            },"#;

    let src = text.replace(
        "realization = jump_path,\n            },",
        &format!("realization = jump_path,\n            }},{extra}"),
    );

    let src = src
        + r#"
func flat_variance(parameters: [real], inputs: PricingInputs) -> real
    = branch(inputs = inputs, factor = 1.0, variance = parameters[0] * inputs.years);

func variance_path(
    parameters: [real],
    inputs: PricingInputs,
    uniform: real,
    shock: real,
    rate_shock: real,
) -> real
    = terminal(
        inputs = inputs,
        factor = 1.0,
        variance = parameters[0] * inputs.years,
        shock = shock,
        rate_shock = rate_shock,
    );
"#;

    let args = ["--calibrate", "surface.chain", "--paths", "64"];

    fs::write(&file, &src).unwrap();

    let result = report(run(root, "north.mr", &args));
    let models = &result["models"];

    assert_eq!(models[3]["family"], "processes.flat_variance");

    let sigma = models[0]["selected"]["parameters"][0].as_f64().unwrap();
    let variance = models[3]["selected"]["parameters"][0].as_f64().unwrap();

    assert!((sigma.powi(2) - variance).abs() < 1e-7);
    assert_eq!(result["paired"].as_array().unwrap().len(), 6);

    for bad in [
        src.replace("parameters[0] * inputs.years", "parameters[9] * inputs.years"),
        src.replace("= 1.0;", "= -1.0;"),
    ] {
        fs::write(&file, bad).unwrap();
        assert!(!run(root, "north.mr", &args).status.success());
    }
}

#[test]
fn recompute_frozen_forecast_losses_from_the_first_publication() {
    let dir = setup();
    let dest = tempfile::tempdir().unwrap();
    let path = dest.path().join("frozen.mrb");

    let live = report(run(
        dir.path(),
        "north.mr",
        &[
            "--estimate",
            "forecast.history.price",
            "--score",
            "future",
            "--bundle",
            path.to_str().unwrap(),
            "--embed-inputs",
        ],
    ));

    drop(dir);

    let offline = report(run(dest.path(), "frozen.mrb", &[]));

    assert_eq!(live, offline);

    // Independent calculation in days. Day eleven's correction to 101
    // arrived one second after the forecast decision.
    let daily = (104.50_f64 / 100.).ln() / 11.;

    let intervals: [(f64, f64, f64); 3] = [
        (104.50, 102.25, 3.),
        (102.25, 103.05, 1.),
        (103.05, 101.32, 1.),
    ];

    let mut model = 0.;
    let mut baseline = 0.;
    let mut misses = 0;

    for (open, close, days) in intervals {
        let movement = (close / open).ln();
        let error = (movement - daily * days).powi(2);
        let persistence = movement.powi(2);

        model += error;
        baseline += persistence;
        misses += usize::from(error > persistence);
    }

    assert_eq!(offline["scored"], intervals.len());
    assert_eq!(offline["misses"], misses);
    assert_eq!(misses, 2);

    for (field, sum) in [
        ("mean_squared_error", model),
        ("persistence_mean_squared_error", baseline),
    ] {
        let expected = sum / intervals.len() as f64;

        assert!((offline[field].as_f64().unwrap() - expected).abs() < 1e-15);
    }
}

#[test]
fn paired_replay_needs_no_original_files_and_refuses_new_settings() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/dynamics");
    let dest = tempfile::tempdir().unwrap();

    let compare = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_millrace"))
            .current_dir(dest.path())
            .args(["compare", "--format", "json"])
            .args(args)
            .output()
            .unwrap()
    };

    let captured = report(compare(&[
        source.join("sectors.mr").to_str().unwrap(),
        "--against",
        source.join("tight.json").to_str().unwrap(),
        "--replicates",
        "2",
        "--seed",
        "44",
        "--explain",
        "--bundle",
        "pair.mrb",
    ]));

    assert_eq!(report(compare(&["pair.mrb", "tight"])), captured);

    for args in [
        &["pair.mrb", "other"][..],
        &["pair.mrb", "tight", "--seed", "44"],
        &["pair.mrb", "tight", "--replicates", "1"],
        &["pair.mrb", "tight", "--for", "1h"],
    ] {
        let rejected = compare(args);

        assert!(!rejected.status.success());
        assert!(rejected.stdout.is_empty());
    }

    let path = dest.path().join("pair.mrb");
    let mut bytes = fs::read(&path).unwrap();

    bytes.push(0);
    fs::write(&path, bytes).unwrap();

    let damaged = compare(&["pair.mrb", "tight"]);

    assert!(!damaged.status.success());
    assert!(damaged.stdout.is_empty());
}
