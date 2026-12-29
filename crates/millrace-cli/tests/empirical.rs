use serde_json::{Value, json};
use std::fs;
use std::process::Command;

const STUDY: &str = include_str!("../../../examples/empirical/payoff.mr");
const CSV: &str = include_str!("../../../examples/empirical/data/prices.csv");

#[test]
fn study_reopens_the_feed_and_enforces_the_requested_vintage() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("payoff.mr");
    let feed = dir.path().join("data/prices.csv");

    fs::create_dir(dir.path().join("data")).unwrap();
    fs::write(&file, STUDY).unwrap();

    let invoke = |name: &str| {
        Command::new(env!("CARGO_BIN_EXE_millrace"))
            .args(["study"])
            .arg(&file)
            .args([name, "--format", "json"])
            .output()
            .unwrap()
    };

    let read = |name: &str| {
        let out = invoke(name);

        assert!(out.status.success(), "{out:?}");

        serde_json::from_slice::<Value>(&out.stdout).unwrap()
    };

    assert!(!invoke("Initial").status.success());
    fs::write(&feed, CSV).unwrap();

    let initial = read("Initial");
    let projected = read("Projected");
    let revised = read("Revised");
    let amount = "/items/0/baseline/outputs/intrinsic/ratio";
    let revision = "/metadata/inputs/spot/producer/reading/revision";
    let digest = "/metadata/inputs/spot/producer/reading/fingerprint";

    assert_eq!(initial.pointer(amount).unwrap(), &json!([450, 1]));
    assert_eq!(revised.pointer(amount).unwrap(), &json!([100, 1]));
    assert_eq!(initial.pointer(revision).unwrap(), 0);
    assert_eq!(projected.pointer(amount), initial.pointer(amount));
    assert_eq!(projected.pointer(digest), initial.pointer(digest));

    assert_eq!(
        projected
            .pointer("/metadata/inputs/spot/producer/reading/observations/0/revision")
            .unwrap(),
        0
    );

    assert_eq!(revised.pointer(revision).unwrap(), 1);
    assert_eq!(initial.pointer(digest), revised.pointer(digest));

    fs::write(&feed, CSV.replace("101.00", "106.00")).unwrap();

    let again = read("Initial");

    assert_eq!(again.pointer(amount), initial.pointer(amount));
    assert_ne!(again.pointer(digest), initial.pointer(digest));
    assert_eq!(read("Revised").pointer(amount).unwrap(), &json!([600, 1]));

    let pair = STUDY
        .replace(
            "= source.map(closing_price).asof(at_time);",
            "= (source.known_at(first_release).asof(at_time)?.price + source.asof(at_time)?.price) / 2;",
        )
        .replace("quotes.known_at(first_release),", "quotes.known_at(correction),");

    fs::write(&feed, CSV).unwrap();
    fs::write(&file, pair).unwrap();

    let two = read("Projected");

    let rows = two
        .pointer("/metadata/inputs/spot/producer/reading/observations")
        .unwrap()
        .as_array()
        .unwrap();

    assert_eq!(two.pointer(amount).unwrap(), &json!([275, 1]));
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["revision"], 0);
    assert_eq!(rows[1]["revision"], 1);

    fs::write(&file, STUDY).unwrap();
    fs::write(&feed, CSV.replace("101.00", "-2.00")).unwrap();
    assert!(invoke("Projected").status.success());
    assert!(!invoke("Revised").status.success());

    fs::write(&file, STUDY.replace("known_at(first_release)", "known_at(expiry)")).unwrap();

    assert!(!invoke("Initial").status.success());
}

#[test]
fn asof_cannot_fall_back_to_a_quote_outside_the_partition() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("payoff.mr");
    let feed = dir.path().join("data/prices.csv");

    fs::create_dir(dir.path().join("data")).unwrap();
    fs::write(&feed, CSV).unwrap();

    let study = STUDY.replace(
        "bind option.strike",
        r#"
        sample forecast
            ensures(disjoint(history, unseen))
        {
            history: training = quotes.window(start = origin<Instant>, end = expiry);
            unseen: holdout = quotes.window(start = expiry, end = correction);
        }

        bind option.strike"#,
    );

    let run = |partition: &str| {
        let code = study.replace("quotes.known_at", &format!("forecast.{partition}.known_at"));

        fs::write(&file, code).unwrap();

        Command::new(env!("CARGO_BIN_EXE_millrace"))
            .arg("study")
            .arg(&file)
            .args(["Initial", "--format", "json"])
            .output()
            .unwrap()
    };

    let selected = run("unseen");

    assert!(selected.status.success(), "{selected:?}");

    let result: Value = serde_json::from_slice(&selected.stdout).unwrap();

    assert_eq!(
        result.pointer("/metadata/inputs/spot/producer/partition/name").unwrap(),
        "unseen"
    );

    assert!(!run("history").status.success());
}

#[test]
fn guarded_dependency_is_rechecked_for_each_vintage() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("payoff.mr");
    let feed = dir.path().join("data/prices.csv");

    fs::create_dir(dir.path().join("data")).unwrap();
    fs::write(&feed, CSV).unwrap();

    let code = STUDY
        .replace("param strike:", "param bonus: Price<SEK, North>; param strike:")
        .replace("then spot - strike", "then bonus")
        .replace("bind option.strike = 100;", "bind option.bonus = 5; bind option.strike = 103;")
        .replace(
            "expt Initial",
            "expt Initial ensures(!depends_on(option.intrinsic, option.bonus))",
        )
        .replace(
            "expt Revised",
            "expt Revised ensures(!depends_on(option.intrinsic, option.bonus))",
        );

    fs::write(&file, code).unwrap();

    let run = |name: &str| {
        Command::new(env!("CARGO_BIN_EXE_millrace"))
            .arg("study")
            .arg(&file)
            .args([name, "--format", "json"])
            .output()
            .unwrap()
    };

    // The correction takes the observation below the threshold.
    assert!(!run("Initial").status.success());

    let revised = run("Revised");

    assert!(revised.status.success(), "{revised:?}");
}

#[test]
fn historical_fit_replays_vintages_and_exports_the_same_numeric_evidence() {
    use parquet::file::reader::{FileReader, SerializedFileReader};
    use parquet::record::Field;

    let dir = tempfile::tempdir().unwrap();

    let run = |target: &str, extra: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_millrace"))
            .current_dir(dir.path())
            .arg("study")
            .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/north/north.mr"))
            .args(["Valuation", "--estimate", target, "--format", "json"])
            .args(extra)
            .output()
            .unwrap()
    };

    let fit = |args: &[&str]| {
        let output = run("forecast.history.price", args);

        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));

        serde_json::from_slice::<Value>(&output.stdout).unwrap()
    };

    let first = fit(&["-o", "columnar", "--batch-rows", "3"]);

    assert_eq!(first, fit(&["-o", "text", "--output-format", "csv"]));
    assert_eq!(first["known_at"], 1036799);
    assert_eq!(first["observations"], 10);
    assert_eq!(first["increments"], 9);
    assert!((first["log_drift_per_second"].as_f64().unwrap() - 1.045f64.ln() / 950400.).abs() < 1e-20);

    for table in ["estimates", "covariance", "members", "innovations"] {
        let file = fs::File::open(dir.path().join(format!("columnar/{table}.parquet"))).unwrap();
        let parquet = SerializedFileReader::new(file).unwrap();
        let text = fs::read_to_string(dir.path().join(format!("text/{table}.csv"))).unwrap();
        let mut lines = text.lines().skip(1);

        for row in parquet.get_row_iter(None).unwrap() {
            let row = row.unwrap();
            let mut cells = lines.next().unwrap().split(',');

            for (_, field) in row.get_column_iter() {
                let v = cells.next().unwrap();

                match field {
                    Field::Long(x) => assert_eq!(v.parse::<i64>(), Ok(*x)),
                    Field::ULong(x) => assert_eq!(v.parse::<u64>(), Ok(*x)),
                    Field::Double(x) => assert_eq!(v.parse::<f64>(), Ok(*x)),
                    other => panic!("Unexpected column {other:?}"),
                }
            }

            assert!(cells.next().is_none());
        }

        assert!(lines.next().is_none());
    }

    // Exported keys and times use unsigned Parquet storage. Reopen
    // both tables through an independent written mapping and refit.
    let audit = include_str!("../../../examples/north/audit.mr");
    let path = dir.path().join("audit.mr");

    let replay = || {
        Command::new(env!("CARGO_BIN_EXE_millrace"))
            .arg("study")
            .arg(&path)
            .args([
                "Replay",
                "--estimate",
                "recorded.history.numerator",
                "--format",
                "json",
            ])
            .output()
            .unwrap()
    };

    for (provider, file) in [
        ("Csv", "text/members.csv"),
        ("Parquet", "columnar/members.parquet"),
    ] {
        fs::write(
            &path,
            audit.replace("Parquet", provider).replace("before/members.parquet", file),
        )
        .unwrap();

        let out = replay();

        assert!(out.status.success(), "{provider}: {}", String::from_utf8_lossy(&out.stderr));

        let other: Value = serde_json::from_slice(&out.stdout).unwrap();

        for key in [
            "observations",
            "increments",
            "log_drift_per_second",
            "volatility_per_sqrt_second",
        ] {
            assert!(first[key].is_number(), "{key}");
            assert_eq!(first[key], other[key]);
        }
    }

    fs::write(
        &path,
        audit
            .replace("before/members.parquet", "columnar/members.parquet")
            .replace("denominator == 1", "denominator == 2"),
    )
    .unwrap();

    assert!(!replay().status.success());

    let updated = fit(&[
        "--as-of",
        "1036801",
        "-o",
        "later",
        "--output-format",
        "csv",
    ]);

    assert_eq!(first["snapshot_sha256"], updated["snapshot_sha256"]);
    assert!((updated["log_drift_per_second"].as_f64().unwrap() - 1.01f64.ln() / 950400.).abs() < 1e-20);

    assert!(
        fs::read_to_string(dir.path().join("later/members.csv"))
            .unwrap()
            .contains("950400,10,1,1036801,10100,1")
    );

    assert_eq!(fit(&[]), first);

    for invalid in [
        "forecast.future.price",
        "forecast.history.timestamp",
        "forecast.price",
    ] {
        let output = run(invalid, &["-o", "failed"]);

        assert!(!output.status.success());
        assert!(!dir.path().join("failed").exists());
    }
}

#[test]
fn calibrated_holdouts_are_scored_before_paired_sampling_and_can_be_replayed() {
    let dir = tempfile::tempdir().unwrap();

    let run = |extra: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_millrace"))
            .current_dir(dir.path())
            .arg("study")
            .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/north/north.mr"))
            .args(["Valuation", "--calibrate", "surface.chain", "--paths", "64"])
            .args(extra)
            .output()
            .unwrap()
    };

    let report = |args: &[&str]| {
        let output = run(args);

        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));

        serde_json::from_slice::<Value>(&output.stdout).unwrap()
    };

    let first = report(&["--format", "json", "-o", "first"]);

    assert_eq!(
        first,
        report(&[
            "--format",
            "json",
            "--as-of",
            "1036800",
            "-o",
            "csv",
            "--output-format",
            "csv"
        ])
    );

    assert_eq!(first["status"], "calibrated");
    assert_eq!(first["withheld"], json!([2, 9]));
    assert_eq!(first["paired"].as_array().unwrap().len(), 4);

    let alternative = &first["models"][1]["selected"];

    assert_eq!(alternative["inside"], 2);
    assert!(alternative["max_validation_local_scale"].as_f64().unwrap() > 0.);
    assert_eq!(alternative["training"], 8);
    assert_eq!(first["models"][0]["selected"]["inside"], 1);

    let changed = report(&["--format", "json", "--seed", "7"]);

    assert_eq!(changed["models"], first["models"]);
    assert_ne!(changed["paired"], first["paired"]);

    for (table, count) in [
        ("starts", 9),
        ("residuals", 30),
        ("parameters", 15),
        ("paired", 4),
    ] {
        let text = fs::read_to_string(dir.path().join(format!("csv/{table}.csv"))).unwrap();

        assert_eq!(text.lines().count(), count + 1);
        assert!(dir.path().join(format!("first/{table}.parquet")).is_file());
    }

    let lines = run(&["--format", "jsonl"]);

    assert!(lines.status.success());

    let summary = String::from_utf8(lines.stdout)
        .unwrap()
        .lines()
        .map(|s| serde_json::from_str::<Value>(s).unwrap())
        .find(|v| v.get("event") == Some(&json!("summary")))
        .unwrap();

    assert_eq!(summary["summary"], first);

    for args in [
        ["--estimate", "forecast.history.price"],
        ["--terms", "decision"],
        ["--as-of", "1"],
    ] {
        assert!(!run(&args).status.success());
    }
}

#[test]
fn written_forecasts_preserve_first_vintage_and_expose_a_miss() {
    let dir = tempfile::tempdir().unwrap();

    let run = |extra: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_millrace"))
            .current_dir(dir.path())
            .arg("study")
            .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/north/north.mr"))
            .args([
                "Valuation",
                "--estimate",
                "forecast.history.price",
                "--score",
                "future",
                "--format",
                "json",
            ])
            .args(extra)
            .output()
            .unwrap()
    };

    let result = run(&["-o", "predictions", "--output-format", "csv"]);

    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));

    let report: Value = serde_json::from_slice(&result.stdout).unwrap();

    assert_eq!(report["scored"], 3);
    assert_eq!(report["misses"], 2);
    assert_eq!(report["purpose"], "holdout");

    assert!(
        report["mean_squared_error"].as_f64().unwrap() > report["persistence_mean_squared_error"].as_f64().unwrap()
    );

    let scores = fs::read_to_string(dir.path().join("predictions/scores.csv")).unwrap();
    let first: f64 = scores.lines().nth(1).unwrap().split(',').nth(4).unwrap().parse().unwrap();

    assert!((first - (102.25f64 / 104.50).ln()).abs() < 1e-14);
    assert!(!run(&["--as-of", "1036801"]).status.success());
    assert!(!run(&["--schedule", "terms"]).status.success());
}

#[test]
fn corrections_one_nanosecond_apart_retain_their_own_cutoffs() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("payoff.mr");

    let source = STUDY
        .replace(r#"Csv("data/prices.csv")"#, r#"Csv("prices.csv", granularity = 1 nanosecond)"#)
        .replace(" second", " nanosecond");

    fs::write(&file, source).unwrap();
    fs::write(dir.path().join("prices.csv"), CSV).unwrap();

    for (name, amount, tick) in [
        ("Initial", 450, 11),
        ("Projected", 450, 11),
        ("Revised", 100, 12),
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_millrace"))
            .arg("study")
            .arg(&file)
            .args([name, "--format", "json"])
            .output()
            .unwrap();

        assert!(out.status.success(), "{out:?}");

        let report: Value = serde_json::from_slice(&out.stdout).unwrap();
        let data = &report["metadata"]["inputs"]["spot"]["producer"];

        assert_eq!(
            report.pointer("/items/0/baseline/outputs/intrinsic/ratio"),
            Some(&json!([amount, 1]))
        );

        assert_eq!(data["ticks_per_second"], 1_000_000_000);
        assert_eq!(data["known_at"], tick);
        assert_eq!(data["reading"]["observations"][0]["revision"], tick - 11);
    }
}

#[test]
fn validation_refits_export_the_exact_history_of_each_fold() {
    let dir = tempfile::tempdir().unwrap();

    let run = |schedule: &str, selection: &str, partition: &str| {
        Command::new(env!("CARGO_BIN_EXE_millrace"))
            .current_dir(dir.path())
            .arg("study")
            .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/north/north.mr"))
            .args([
                "Valuation",
                "--estimate",
                selection,
                "--score",
                partition,
                "--schedule",
                schedule,
                "--format",
                "json",
                "-o",
                schedule,
                "--output-format",
                "csv",
            ])
            .output()
            .unwrap()
    };

    for (schedule, counts) in [("trailing", [5, 5, 5]), ("cumulative", [6, 8, 9])] {
        let out = run(schedule, "development.seed_history.price", "tuning");

        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));

        let report: Value = serde_json::from_slice(&out.stdout).unwrap();

        assert_eq!(report["refits"], 3);
        assert_eq!(report["seed_fit"]["observations"], 6);
        assert_eq!(report["purpose"], "validation");

        let text = fs::read_to_string(dir.path().join(schedule).join("folds.csv")).unwrap();

        let actual: Vec<_> = text
            .lines()
            .skip(1)
            .map(|row| row.split(',').nth(4).unwrap().parse::<i32>().unwrap())
            .collect();

        assert_eq!(actual, counts);
    }
}

#[test]
fn verbose_study_inspection_locates_declarations_without_opening_data() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("payoff.mr");

    fs::write(&file, STUDY).unwrap();

    let inspect = |locale: &str, options: &[&str]| {
        let result = Command::new(env!("CARGO_BIN_EXE_millrace"))
            .args([
                "inspect",
                "payoff.mr",
                "Initial",
                "--locale",
                locale,
                "--progress",
                "never",
            ])
            .args(options)
            .current_dir(dir.path())
            .output()
            .unwrap();

        assert!(result.status.success(), "{result:?}");

        String::from_utf8(result.stdout).unwrap()
    };

    let normal = inspect("en", &[]);
    let verbose = inspect("en", &["-v"]);

    for report in [&normal, &verbose] {
        assert!(report.contains("Details") && report.contains("last_price"));
        assert!(!report.contains("Show plan details") && !report.contains("prices.csv"));
    }

    assert!(normal.contains("use -v for declaration sites"));
    assert!(!normal.contains("payoff.mr:"));
    assert!(!verbose.contains("-v"));
    assert!(verbose.contains("Declaration sites") && verbose.contains("quotes.price"));

    let line = STUDY.lines().position(|line| line.contains("last_price")).unwrap() + 1;

    assert!(verbose.contains(&format!("payoff.mr:{line}:5")));

    let swedish = inspect("sv", &["--verbose", "--width", "45"]);

    assert!(swedish.contains("Detaljer") && swedish.contains("Deklarationsplatser"));
    assert!(!swedish.contains("-v"));
    assert_eq!(inspect("en", &["--format", "json"]), inspect("en", &["--format", "json", "-v"]));
}

#[test]
fn inspect_declared_inputs_without_access_to_files() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("payoff.mr");

    fs::write(&file, STUDY).unwrap();

    let result = Command::new(env!("CARGO_BIN_EXE_millrace"))
        .arg("inspect")
        .arg(&file)
        .args([
            "Initial",
            "--format",
            "json",
            "--output-format",
            "csv",
            "-o",
        ])
        .arg(dir.path().join("plan"))
        .output()
        .unwrap();

    assert!(result.status.success(), "{result:?}");

    let plan: Value = serde_json::from_slice(&result.stdout).unwrap();

    assert!(!plan.to_string().contains("prices.csv"));
    assert_eq!(plan["rows"][5]["details"]["type"]["scale"], 2);
    assert_eq!(plan["rows"][6]["details"]["known_at"], 11);

    let table = fs::read_to_string(dir.path().join("plan/observation_plan.csv")).unwrap();

    assert_eq!(table.lines().count(), 8);
    assert!(table.contains("last_price"));
    assert!(!table.contains("prices.csv"));
}

#[test]
fn historical_reference_rates_use_actual_gaps_and_a_separate_batch_release() {
    let input = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/empirical/fx.mr");

    let run = |tick: &str| {
        Command::new(env!("CARGO_BIN_EXE_millrace"))
            .arg("study")
            .arg(&input)
            .args([
                "Retrospective",
                "--estimate",
                "january.history.rate",
                "--as-of",
                tick,
                "--format",
                "json",
            ])
            .output()
            .unwrap()
    };

    assert!(!run("1705017636").status.success());

    let out = run("1705017637");

    assert!(out.status.success(), "{out:?}");

    let result: Value = serde_json::from_slice(&out.stdout).unwrap();

    assert_eq!(result["observations"], 6);
    assert_eq!(result["increments"], 5);
    assert_eq!(result["elapsed_seconds"].as_f64(), Some(604800.));

    let drift = result["log_drift_per_second"].as_f64().unwrap();
    let volatility = result["volatility_per_sqrt_second"].as_f64().unwrap();

    assert!((drift - 8.427634426059664e-9).abs() < 1e-19);
    assert!((volatility - 7.571648606633967e-6).abs() < 1e-17);
}

#[test]
fn comparing_hypotheses_preserves_the_economic_question_and_changes_only_the_vintage() {
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/north/hypotheses.mr");

    let study = |name| {
        let out = Command::new(env!("CARGO_BIN_EXE_millrace"))
            .arg("study")
            .arg(&source)
            .args([name, "--format", "json"])
            .output()
            .unwrap();

        assert!(out.status.success(), "{out:?}");

        serde_json::from_slice::<Value>(&out.stdout).unwrap()
    };

    let original = study("OriginalFloor");
    let corrected = study("RevisedFloor");
    let path = "/metadata/inputs/spot/producer/reading";
    let first = original.pointer(path).unwrap();
    let last = corrected.pointer(path).unwrap();

    assert_eq!(original["summary"]["finding"], "entailed");
    assert_eq!(corrected["summary"]["finding"], "refuted");
    assert_eq!(first["event"], last["event"]);
    assert_eq!(first["fingerprint"], last["fingerprint"]);
    assert_eq!(first["sequence"], last["sequence"]);
    assert_eq!(first["revision"], 0);
    assert_eq!(last["revision"], 1);
    assert_eq!(last["available"], 1036801);
}

#[test]
fn locate_bad_observations_without_echoing_payloads() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();

    fs::create_dir(root.join("data")).unwrap();
    fs::write(root.join("payoff.mr"), STUDY).unwrap();

    for (field, code, en, sv) in [
        (
            "\"private\"123",
            "MR-D004",
            "Record index 1, column index 4",
            "Postindex 1, kolumnindex 4",
        ),
        ("private123", "MR-D005", "Data row index 0", "Dataindex 0"),
    ] {
        fs::write(root.join("data/prices.csv"), CSV.replace("104.50", field)).unwrap();

        for (locale, expected) in [("en", en), ("sv", sv)] {
            let output = Command::new(env!("CARGO_BIN_EXE_millrace"))
                .current_dir(root)
                .args(["--locale", locale, "study", "payoff.mr", "Initial"])
                .output()
                .unwrap();

            let text = String::from_utf8_lossy(&output.stderr).replace(['\u{2068}', '\u{2069}'], "");

            assert!(!output.status.success());
            assert!(text.contains(code) && text.contains(expected), "{text}");
            assert!(text.contains("payoff.mr") && !text.contains("private"), "{text}");
            assert!(output.stdout.is_empty());
        }
    }
}
