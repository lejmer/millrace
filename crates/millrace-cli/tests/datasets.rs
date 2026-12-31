use serde_json::Value;
use std::{fs, path::Path, process::Command};

fn run(path: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_millrace"));

    cmd.current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
        .args([
            "simulate",
            "examples/dynamics/circulation.mr",
            "--through",
            "259199",
            "-o",
        ])
        .arg(path);

    cmd
}

#[test]
fn default_parquet_and_explicit_csv_are_exclusive() {
    let tmp = tempfile::tempdir().unwrap();
    let dest = tmp.path().join("experiment/results");
    let result = run(&dest).output().unwrap();

    assert!(result.status.success(), "{:?}", result.stderr);

    assert_eq!(
        String::from_utf8_lossy(&result.stdout)
            .lines()
            .filter(|line| Path::new(line.trim()) == dest)
            .count(),
        1
    );

    let read = || fs::read(dest.join("manifest.json")).unwrap();
    let bytes = read();
    let data: Value = serde_json::from_slice(&bytes).unwrap();

    assert_eq!(data["format"], "parquet");

    let payments = fs::read(dest.join("payments.parquet")).unwrap();

    assert!(payments.starts_with(b"PAR1") && payments.ends_with(b"PAR1"));
    assert!(!run(&dest).output().unwrap().status.success());
    assert_eq!(read(), bytes);

    let csv = tmp.path().join("csv");

    assert!(
        run(&csv)
            .args(["--output-format=csv", "--tables=payments", "--batch-rows=1"])
            .output()
            .unwrap()
            .status
            .success()
    );

    assert_eq!(fs::read_to_string(csv.join("payments.csv")).unwrap().lines().count(), 7);
    assert!(csv.join("actors.csv").exists());
    assert!(!csv.join("observations.csv").exists());
}

#[test]
fn batch_size_is_a_positive_request_without_an_admission_ceiling() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("batches");

    assert!(!run(&path).arg("--batch-rows=0").output().unwrap().status.success());
    assert!(run(&path).arg("--batch-rows=1048577").output().unwrap().status.success());
}

#[test]
fn failed_pause_leaves_no_dataset() {
    let tmp = tempfile::tempdir().unwrap();
    let dest = tmp.path().join("results");
    let checkpoint = tmp.path().join("cut");

    let result = run(&dest)
        .args(["--pause-after", "1", "0", "--save"])
        .arg(&checkpoint)
        .output()
        .unwrap();

    assert!(!result.status.success());
    assert!(!dest.exists() && !checkpoint.exists());
}

const FUND: &str = "docs/language/examples/rebalancing.mr";
const CREDIT: &str = "examples/research/credit.mr";

#[test]
fn relative_output_is_reported_from_the_working_directory_only_after_publication() {
    let tmp = tempfile::tempdir().unwrap();
    let source = tmp.path().join("models/credit.mr");

    fs::create_dir(source.parent().unwrap()).unwrap();
    fs::write(&source, include_str!("../../../examples/research/credit.mr")).unwrap();

    let inspect = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_millrace"))
            .current_dir(tmp.path())
            .args(["inspect", "models/credit.mr", "Credit", "--width", "24"])
            .args(args)
            .output()
            .unwrap()
    };

    let destination = "results with spaces";
    let path = tmp.path().join(destination);

    let args = [
        "--locale",
        "en",
        "--output",
        destination,
        "--progress",
        "always",
    ];

    let first = inspect(&args);

    assert!(first.status.success());
    assert!(path.join("manifest.json").is_file());

    let report = String::from_utf8(first.stdout).unwrap();

    assert!(report.contains("\n\n  Dataset\n"));
    assert_eq!(report.lines().last().unwrap().trim(), path.to_str().unwrap());

    let duplicate = inspect(&args);

    assert!(!duplicate.status.success());
    assert!(!String::from_utf8_lossy(&duplicate.stdout).contains("Dataset"));
    assert!(String::from_utf8_lossy(&duplicate.stderr).contains(path.to_str().unwrap()));

    let quiet = inspect(&[
        "--locale",
        "sv",
        "-q",
        "-o",
        "test",
        "--output-format",
        "csv",
    ]);

    let report = String::from_utf8(quiet.stdout).unwrap();

    assert!(quiet.status.success());
    assert!(report.contains("Datamängd"));
    assert!(report.contains(tmp.path().join("test").to_str().unwrap()));

    let json = inspect(&["--format", "json", "-o", "machine"]);

    assert!(json.status.success());
    assert!(serde_json::from_slice::<Value>(&json.stdout).is_ok());
    assert!(json.stderr.is_empty());
}

fn export(dir: &Path, args: &[&str], success: bool) -> Value {
    let output = Command::new(env!("CARGO_BIN_EXE_millrace"))
        .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
        .args(args)
        .arg("-o")
        .arg(dir)
        .output()
        .unwrap();

    assert_eq!(
        output.status.success(),
        success,
        "{:?} {}",
        args,
        String::from_utf8_lossy(&output.stderr)
    );

    let notice = if success {
        &output.stdout
    } else {
        &output.stderr
    };

    assert!(String::from_utf8_lossy(notice).contains(dir.to_str().unwrap()), "{args:?}");

    let manifest: Value = serde_json::from_slice(&fs::read(dir.join("manifest.json")).unwrap()).unwrap();

    assert_eq!(manifest["command"], args[0]);
    assert_eq!(manifest["format"], "parquet");

    manifest
}

fn rows(m: &Value, name: &str) -> u64 {
    m["tables"].as_array().unwrap().iter().find(|t| t["name"] == name).unwrap()["rows"]
        .as_u64()
        .unwrap()
}

#[test]
fn analytical_commands_share_defaults_and_preserve_selection() {
    let tmp = tempfile::tempdir().unwrap();
    let save = |name: &str, args: &[&str]| export(&tmp.path().join(name), args, true);
    let r = save("run", &["run", CREDIT, "Credit", "funds=5", "reserve=1", "-q"]);

    assert_eq!(rows(&r, "bindings"), 3);
    assert_eq!(rows(&r, "values"), 3);

    let i = save("inspect", &["inspect", FUND, "RebalancingFund", "--out", "buy_shares"]);

    assert_eq!(rows(&i, "roots"), 1);
    assert!(rows(&i, "operands") > 1);

    let e = save("eval", &["eval", "docs/language/examples/algebra.mr", "estimate"]);

    assert_eq!(rows(&e, "solves"), 1);
    assert_eq!(rows(&e, "values"), 3);
    assert_eq!(rows(&e, "residuals"), 1);

    let cases = save("cases", &["study", FUND, "LotSizeEffect"]);

    assert!(rows(&cases, "bindings") > rows(&cases, "cases"));

    let proofs = save("proofs", &["study", FUND, "SufficientConditions"]);

    assert_eq!(rows(&proofs, "supports"), 2);
    assert_eq!(rows(&proofs, "removals"), 5);
    assert!(rows(&proofs, "witnesses") > 5);
    assert!(rows(&save("steps", &["study", FUND, "FirstBuyLot"]), "derivation") > 0);

    let research = save("research", &["research", CREDIT]);

    assert!(rows(&research, "candidates") > 0);
    assert!(rows(&research, "holdout") > 0);
    assert!(rows(&save("rules", &["research", CREDIT, "--assumptions"]), "assumptions") > 0);

    let other = tmp.path().join("other.mr");

    fs::write(
        &other,
        include_str!("../../../docs/language/examples/rebalancing.mr").replace("100_000", "50_000"),
    )
    .unwrap();

    let comparison = save("compare", &["compare", FUND, other.to_str().unwrap(), "LotSizeEffect"]);

    assert!(rows(&comparison, "differences") > 0);
}

#[test]
fn failed_checks_preserve_the_exit_code_and_diagnostics() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("broken.mr");

    fs::write(&src, "module broken; model Bad { in x: ; }").unwrap();

    let m = export(&tmp.path().join("diagnostics"), &["check", src.to_str().unwrap()], false);

    assert_eq!(m["status"], "failed");
    assert_eq!(rows(&m, "files"), 1);
    assert!(rows(&m, "diagnostics") > 0);
}

#[test]
fn study_segments_link_the_frontier_and_count_only_new_proofs() {
    let tmp = tempfile::tempdir().unwrap();
    let cursor = tmp.path().join("cursor");
    let path = cursor.to_str().unwrap();

    let first = export(
        &tmp.path().join("first"),
        &[
            "study",
            FUND,
            "SufficientConditions",
            "--branches",
            "1",
            "--save",
            path,
        ],
        true,
    );

    let next = export(
        &tmp.path().join("next"),
        &["study", FUND, "SufficientConditions", "--resume", path],
        true,
    );

    assert_eq!(first["status"], "partial");
    assert_eq!(next["status"], "completed");
    assert_eq!(rows(&first, "supports") + rows(&next, "supports"), 2);
    assert!(first["metadata"]["checkpoint_sha256"].is_string());
    assert_eq!(first["metadata"]["checkpoint_sha256"], next["metadata"]["resumed_from_sha256"]);
}

#[test]
fn period_only_export_restarts_midday_with_actual_contract_provenance() {
    let tmp = tempfile::tempdir().unwrap();
    let dest = tmp.path().join("series");
    let cut = tmp.path().join("day.mrc");

    let command = || {
        let mut c = Command::new(env!("CARGO_BIN_EXE_millrace"));

        c.current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../..")).args([
            "simulate",
            "docs/language/examples/turns.mr",
            "--manifest",
            "examples/dynamics/turns-series.json",
            "--through",
            "172800",
            "--tables",
            "series",
            "--output-format",
            "csv",
            "--batch-rows",
            "1",
        ]);

        c
    };

    for args in [
        command().arg("-o").arg(&dest),
        command()
            .args(["--pause-after", "43200", "0", "--save"])
            .arg(&cut)
            .arg("-o")
            .arg(tmp.path().join("paused")),
        command().arg("--resume").arg(&cut).arg("-o").arg(tmp.path().join("resume")),
    ] {
        let result = args.output().unwrap();

        assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    }

    let file = |s: &str| fs::read(tmp.path().join(s).join("series.csv")).unwrap();

    assert_eq!(file("series"), file("resume"));
    assert_eq!(String::from_utf8(file("paused")).unwrap().lines().count(), 1);
    assert!(!dest.join("deliveries.csv").exists());

    let manifest: Value = serde_json::from_slice(&fs::read(dest.join("manifest.json")).unwrap()).unwrap();
    let data = &manifest["metadata"]["series"];

    assert_eq!(data["coverage"]["next"], 2);
    assert_eq!(data["partial_ticks"], 1);
    assert_eq!(data["contracts"].as_object().unwrap().len(), 2);

    assert_eq!(
        data["activations"]
            .as_object()
            .unwrap()
            .values()
            .map(|n| n.as_u64().unwrap())
            .sum::<u64>(),
        5
    );

    assert_eq!(manifest["metadata"]["trace_retained"], false);
    assert_eq!(rows(&manifest, "series"), 12);
}

#[test]
fn publication_is_part_of_check_and_verify_completion() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("input.mr");
    let package = dir.path().join("input.pkg");

    fs::write(&source, "module input; model M {out x: bool = true;}").unwrap();

    let cli = || Command::new(env!("CARGO_BIN_EXE_millrace"));

    assert!(cli().arg("package").arg(&source).arg(&package).status().unwrap().success());

    for (cmd, input) in [("check", &source), ("verify", &package)] {
        let run = |output: &Path| {
            cli()
                .arg(cmd)
                .arg(input)
                .args(["--format", "jsonl", "--diagnostic-format", "json", "-o"])
                .arg(output)
                .output()
                .unwrap()
        };

        let dest = dir.path().join(cmd);

        for success in [true, false] {
            let result = run(&dest);

            let frames: Vec<Value> = serde_json::Deserializer::from_slice(&result.stdout)
                .into_iter()
                .map(Result::unwrap)
                .collect();

            assert_eq!(result.status.success(), success);
            assert_eq!(frames.last().unwrap()["event"], "finished");
            assert_eq!(frames.last().unwrap()["success"], success);
            assert_eq!(frames.iter().any(|f| f["event"] == "summary"), success);
            assert!(dest.join("manifest.json").is_file());
        }
    }

    fs::write(&source, "module input; model M {out x: bool = ;}").unwrap();

    let result = cli()
        .arg("check")
        .arg(source)
        .args(["--diagnostic-format", "json", "--progress", "never", "-o"])
        .arg(dir.path())
        .output()
        .unwrap();

    let codes: Vec<Value> = serde_json::Deserializer::from_slice(&result.stderr)
        .into_iter::<Value>()
        .map(|v| v.unwrap()["code"].clone())
        .collect();

    assert_eq!(codes, ["MR-S002", "MR-IO001"]);
    assert!(!result.status.success());
}
