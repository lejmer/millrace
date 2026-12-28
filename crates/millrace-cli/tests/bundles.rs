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
        "north.mr",
        "data/closes.csv",
        "data/chain.csv",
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
