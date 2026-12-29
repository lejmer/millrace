//! Exercise the text a learner actually sees, including copyable commands.
use serde_json::Value;
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
const CREDIT: &str = "examples/research/credit.mr";
const STUDY: &str = "docs/language/examples/rebalancing.mr";
const ALGEBRA: &str = "docs/language/examples/algebra.mr";
const NORTH: &str = "examples/north/north.mr";

fn invoke(cwd: impl AsRef<Path>, args: &[&str], code: i32) -> Output {
    let result = Command::new(env!("CARGO_BIN_EXE_millrace"))
        .current_dir(cwd)
        .args(["--locale", "en"])
        .args(args)
        .output()
        .unwrap();

    assert_eq!(result.status.code(), Some(code), "{args:?} {result:?}");

    result
}

fn text(bytes: &[u8]) -> &str {
    std::str::from_utf8(bytes).unwrap()
}

fn examples(output: &Output) -> impl Iterator<Item = &str> {
    text(&output.stdout).lines().filter_map(|line| line.strip_prefix("  millrace "))
}

fn copy_modules(source: &Path, destination: &Path) {
    fs::create_dir_all(destination).unwrap();

    for entry in fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let kind = entry.file_type().unwrap();
        let path = entry.path();
        let target = destination.join(entry.file_name());

        if kind.is_dir() {
            copy_modules(&path, &target);
        } else if kind.is_file() && path.extension().is_some_and(|ext| ext == "mr") {
            fs::copy(path, target).unwrap();
        }
    }
}

#[test]
fn sundvik_can_be_imported_without_studies_and_its_sector_rules_checked_separately() {
    let checked = invoke(ROOT, &["check", "examples/sundvik/sundvik.mr", "--format", "json"], 0);
    let report: Value = serde_json::from_slice(&checked.stdout).unwrap();
    let modules = report["items"].as_array().unwrap();

    assert!(!modules.is_empty());
    assert!(modules.iter().all(|module| module["studies"] == 0));

    for (name, cases) in [
        ("RentComesFirst", 6),
        ("NoOverproduction", 2),
        ("NoSecondDraw", 6),
        ("PositiveSpread", 6),
    ] {
        let result = invoke(
            ROOT,
            &[
                "study",
                "examples/sundvik/hypotheses.mr",
                name,
                "--format",
                "json",
            ],
            0,
        );

        let study: Value = serde_json::from_slice(&result.stdout).unwrap();

        assert_eq!(study["summary"]["finding"], "entailed", "{name}");
        assert_eq!(study["summary"]["cases"], cases, "{name}");
    }
}

#[test]
fn help_examples_run_in_a_clean_checkout() {
    let dir = tempfile::tempdir().unwrap();

    for path in [
        CREDIT,
        STUDY,
        ALGEBRA,
        "examples/numerics/volatility.mr",
        "examples/research/credit.json",
        "examples/dynamics/sectors.mr",
        "examples/dynamics/sectors.json",
        "examples/dynamics/tight.json",
    ] {
        let file = dir.path().join(path);

        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::copy(Path::new(ROOT).join(path), file).unwrap();
    }

    let project = "examples/sundvik";

    copy_modules(&Path::new(ROOT).join(project), &dir.path().join(project));

    let top = invoke(ROOT, &["--help"], 0);
    let help = text(&top.stdout);

    assert!(help.find("  check ").unwrap() < help.find("  host ").unwrap());
    assert!(examples(&top).count() >= 3);

    for command in [
        "", "check", "inspect", "run", "eval", "study", "simulate", "research", "compare", "fmt", "emit", "package",
        "verify",
    ] {
        let page = if command.is_empty() {
            top.clone()
        } else {
            invoke(ROOT, &["help", command], 0)
        };

        assert!(examples(&page).next().is_some(), "{command}");

        for line in examples(&page) {
            let args = line.split_whitespace().collect::<Vec<_>>();

            invoke(dir.path(), &args, 0);
        }
    }

    assert!(dir.path().join("week").is_dir());
    assert!(dir.path().join("selected.mr").is_file());
    assert!(text(&invoke(ROOT, &["host", "--help"], 0).stdout).contains("private stdin"));
    assert!(examples(&invoke(ROOT, &["run", "-h"], 0)).next().is_none());
    assert!(text(&invoke(ROOT, &["chek"], 2).stderr).contains("'check'"));
}

#[test]
fn numerical_commands_preserve_method_selection() {
    let file = "examples/numerics/volatility.mr";
    let check = invoke(ROOT, &["check", file, "-v"], 0);
    let output = text(&check.stdout);

    assert!(output.lines().any(|line| line.ends_with("volatility.mr quote")));
    assert!(output.lines().any(|line| line.ends_with("volatility.mr reduced --solve")));

    let dir = tempfile::tempdir().unwrap();

    fs::write(
        dir.path().join("local.mr"),
        "module local; type Root { value: real; } const zero: Root = Root { value = 0.0, };",
    )
    .unwrap();

    let check = invoke(dir.path(), &["check", "local.mr"], 0);

    assert!(!text(&check.stdout).contains("--solve"));
}

#[test]
fn discovery_uses_the_entry_module_and_prints_reusable_commands() {
    let check = invoke(ROOT, &["check", STUDY], 0);

    assert!(text(&check.stdout).contains("check -v"));

    for file in [STUDY, ALGEBRA] {
        let checked = invoke(ROOT, &["check", file, "-v"], 0);
        let report = text(&checked.stdout);

        assert!(report.contains(if file == STUDY {
            "LotSizeEffect"
        } else {
            "variance"
        }));

        assert!(!report.contains(" project\n"));

        for command in report.lines().filter_map(|s| s.strip_prefix("    millrace ")) {
            invoke(ROOT, &command.split_whitespace().collect::<Vec<_>>(), 0);
        }
    }

    let libraries = invoke(ROOT, &["check", CREDIT, ALGEBRA, "-v"], 0);
    let report = text(&libraries.stdout);

    assert!(report.contains(&format!("millrace inspect {CREDIT} Credit --lib {ALGEBRA}")));
    assert!(!report.contains("millrace eval"));

    for flags in [&["-q"][..], &["--format", "json"], &["--format", "jsonl"]] {
        let checked = invoke(ROOT, &[&["check", CREDIT][..], flags].concat(), 0);

        assert!(!text(&checked.stdout).contains("millrace inspect"));
    }
}

#[test]
fn suggestions_handle_paths_and_locales() {
    let dir = tempfile::tempdir().unwrap();

    for file in ["two words.mr", "unsafe;name.mr"] {
        fs::copy(Path::new(ROOT).join(CREDIT), dir.path().join(file)).unwrap();
    }

    let spaced = Command::new(env!("CARGO_BIN_EXE_millrace"))
        .current_dir(dir.path())
        .args(["--locale", "sv", "check", "two words.mr"])
        .output()
        .unwrap();

    assert!(spaced.status.success());
    assert!(text(&spaced.stdout).contains("Nästa steg"));
    assert!(text(&spaced.stdout).contains("millrace inspect 'two words.mr' Credit"));

    let unsafe_path = invoke(dir.path(), &["check", "unsafe;name.mr"], 0);

    assert!(text(&unsafe_path.stdout).contains("millrace help inspect"));
    assert!(!text(&unsafe_path.stdout).contains("unsafe;name.mr"));
}

#[test]
fn inspect_accepts_models_and_all_three_kinds_of_study() {
    let missing = invoke(ROOT, &["inspect", NORTH], 2);
    let help = invoke(ROOT, &["inspect", "--help"], 0);

    assert!(text(&missing.stderr).contains("inspect <FILE> <TARGET>"));
    assert!(text(&help.stdout).contains("model, experiment, query or hypothesis"));

    let typo = invoke(ROOT, &["inspect", STUDY, "Unknown"], 1);
    let run = invoke(ROOT, &["run", STUDY, "Unknown"], 1);

    assert!(text(&run.stderr).contains("Available models  RebalancingFund"));
    assert!(!text(&run.stderr).contains("LotSizeEffect"));

    for name in [
        "RebalancingFund",
        "FirstBuyLot",
        "LotSizeEffect",
        "LargerLotsReduceDemand",
    ] {
        assert!(text(&typo.stderr).contains(name), "{name}");
        invoke(ROOT, &["inspect", STUDY, name], 0);
    }
}

#[test]
fn inspect_distinguishes_a_missing_name_from_an_unsupported_declaration() {
    let missing = invoke(ROOT, &["inspect", NORTH, "Tapef"], 1);
    let unsupported = invoke(ROOT, &["inspect", NORTH, "Tape"], 1);

    for result in [&missing, &unsupported] {
        let error = text(&result.stderr);

        assert!(error.contains("model, experiment, query or hypothesis"), "{error}");
        assert!(error.contains("Available inspection targets  Valuation"), "{error}");
        assert!(!error.contains("module north;"));
    }

    assert!(text(&missing.stderr).contains("Tapef"));
    assert!(text(&unsupported.stderr).contains("export scenario Tape"));

    for (name, code) in [("Tapef", "MR-CLI001"), ("Tape", "MR-CLI002")] {
        let output = invoke(ROOT, &["inspect", NORTH, name, "--diagnostic-format=json"], 1);
        let diagnostic: Value = serde_json::from_slice(&output.stderr).unwrap();

        assert_eq!(diagnostic["code"], code);
        assert!(!text(&output.stderr).contains("Valuation"));

        if name == "Tape" {
            assert!(diagnostic["message"].as_str().unwrap().contains("scenario"));

            let range = &diagnostic["primary"]["bytes"];
            let start = range[0].as_u64().unwrap() as usize;
            let end = range[1].as_u64().unwrap() as usize;
            let source = fs::read_to_string(Path::new(ROOT).join(NORTH)).unwrap();

            assert_eq!(&source[start..end], name);
        } else {
            assert!(diagnostic["primary"].is_null());
        }
    }

    let output = invoke(ROOT, &["inspect", NORTH, "Valuation", "--out", "price"], 1);

    assert!(text(&output.stderr).contains("Omit --out"));
}

#[test]
fn diagnostic_notes_are_for_humans() {
    let typo = invoke(ROOT, &["study", STUDY, "LotSizeEfect"], 1);

    assert!(text(&typo.stderr).contains("LotSizeEffect"));

    let missing = invoke(ROOT, &["run", CREDIT, "Credit"], 1);

    assert!(text(&missing.stderr).contains(&format!("millrace inspect {CREDIT} Credit")));

    let structured = invoke(ROOT, &["run", CREDIT, "Credit", "--diagnostic-format", "json"], 1);
    let diagnostic: Value = serde_json::from_slice(&structured.stderr).unwrap();

    assert_eq!(diagnostic["code"], "MR-B005");
    assert!(!text(&structured.stderr).contains("millrace inspect"));
}

#[test]
fn source_stdout_is_independent_of_feedback() {
    for args in [&["fmt", CREDIT][..], &["emit", STUDY, "LotSizeEffect"]] {
        let plain = invoke(ROOT, args, 0);

        assert!(!plain.stdout.is_empty());

        let human = invoke(ROOT, &[args, &["--color", "always", "--progress", "always"]].concat(), 0);

        assert_eq!(plain.stdout, human.stdout);
        assert!(text(&human.stderr).contains("Finished"));
        assert!(!text(&human.stderr).contains("Report"));

        let machine = invoke(
            ROOT,
            &[
                args,
                &["--progress", "always", "--diagnostic-format", "json"],
            ]
            .concat(),
            0,
        );

        assert_eq!(plain.stdout, machine.stdout);

        let frames = text(&machine.stderr)
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .collect::<Vec<_>>();

        assert_eq!(frames.first().unwrap()["event"], "started");
        assert_eq!(frames.last().unwrap()["success"], true);
    }
}

#[test]
fn packages_are_exclusive_and_verification_is_a_report() {
    let dir = tempfile::tempdir().unwrap();
    let file = "credit #!{test}.pkg";
    let dest = dir.path().join(file);

    fs::copy(Path::new(ROOT).join(CREDIT), dir.path().join("credit.mr")).unwrap();

    let path = dest.to_str().unwrap();
    let saved = invoke(dir.path(), &["package", "credit.mr", file, "--progress", "always"], 0);

    assert!(saved.stdout.is_empty());
    assert!(text(&saved.stderr).contains("Packaging"));
    assert!(text(&saved.stderr).contains("millrace verify 'credit #!{test}.pkg'"));

    let original = fs::read(&dest).unwrap();
    let duplicate = invoke(ROOT, &["package", ALGEBRA, path], 1);

    assert!(text(&duplicate.stderr).contains("Choose a new destination"));
    assert_eq!(original, fs::read(&dest).unwrap());

    let report = invoke(ROOT, &["verify", path], 0);

    assert!(text(&report.stdout).contains("Verified"));
    assert!(!text(&report.stdout).contains("Try next"));

    let tables = dir.path().join("verification");

    let out = invoke(
        ROOT,
        &[
            "verify",
            path,
            "--format",
            "json",
            "-o",
            tables.to_str().unwrap(),
        ],
        0,
    );

    assert!(tables.join("files.parquet").is_file());

    let manifest: Value = serde_json::from_slice(&fs::read(tables.join("manifest.json")).unwrap()).unwrap();

    assert_eq!(manifest["command"], "verify");

    let document: Value = serde_json::from_slice(&out.stdout).unwrap();

    assert_eq!(document["command"], "verify");
    assert_eq!(document["items"][0]["name"], "research.credit");

    let lines = invoke(ROOT, &["verify", path, "--format", "jsonl"], 0);

    let events = text(&lines.stdout)
        .lines()
        .map(|s| serde_json::from_str::<Value>(s).unwrap())
        .collect::<Vec<_>>();

    assert_eq!(events[0]["command"], "verify");
    assert_eq!(events.last().unwrap()["success"], true);

    let invalid = invoke(ROOT, &["verify", CREDIT], 1);

    assert!(text(&invalid.stderr).contains("millrace package"));
}

#[test]
fn dynamic_declarations_offer_simulation_help_and_static_models_remain_inspectable() {
    for source in [
        "examples/dynamics/funding.mr",
        "examples/markets/session.mr",
        "examples/dynamics/sectors.mr",
    ] {
        for args in [vec!["check", source], vec!["check", source, "-v"]] {
            let checked = invoke(ROOT, &args, 0);
            let report = text(&checked.stdout);

            assert!(!report.contains("millrace inspect"), "{report}");
            assert_eq!(report.matches("millrace help simulate").count(), 1);
        }
    }

    let dir = tempfile::tempdir().unwrap();
    let mut source = fs::read_to_string(Path::new(ROOT).join("examples/dynamics/funding.mr")).unwrap();

    source.push_str("\nmodel Static {out total: int = 1;}\n");
    fs::write(dir.path().join("mixed.mr"), source).unwrap();

    let checked = invoke(dir.path(), &["check", "mixed.mr", "-v"], 0);
    let report = text(&checked.stdout);

    assert_eq!(report.matches("millrace inspect").count(), 1);
    assert!(report.contains("millrace inspect mixed.mr Static"));
    invoke(dir.path(), &["inspect", "mixed.mr", "Static"], 0);
}
