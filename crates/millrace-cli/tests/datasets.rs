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
