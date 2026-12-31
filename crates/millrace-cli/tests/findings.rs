use std::process::Command;

fn run(args: &[&str]) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_millrace"))
        .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
        .args(args)
        .output()
        .unwrap();

    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));

    String::from_utf8(output.stdout).unwrap()
}

const CREDIT: &str = "examples/research/credit.mr";

#[test]
fn matching_counterexamples_do_not_erase_a_changed_population() {
    let dir = tempfile::tempdir().unwrap();
    let changed = dir.path().join("traffic.mr");
    let source = include_str!("../../../examples/tour/traffic.mr");

    std::fs::write(&changed, source.replace("2000, 3000, 4000", "3000, 4000")).unwrap();

    let result = run(&[
        "compare",
        "examples/tour/traffic.mr",
        changed.to_str().unwrap(),
        "AddingCapacityNeverHurts",
        "--format",
        "json",
    ]);

    let doc: serde_json::Value = serde_json::from_str(&result).unwrap();
    let comparison = &doc["comparison"];

    assert_eq!(comparison["changed"], 0);
    assert_eq!(comparison["left_eligible"], 3);
    assert_eq!(comparison["right_eligible"], 2);
    assert_eq!(comparison["verdict"], "different");
}

#[test]
fn discovery_distinguishes_model_fit_and_prediction() {
    let text = run(&["research", CREDIT]);

    for label in [
        "lend = funds >= 3",
        "11 / 12",
        "7 / 12",
        "+33.33 pp",
        "Insufficient evidence",
        "Untracked",
        "funds = 4",
        "no causal claim",
    ] {
        assert!(text.contains(label), "{text}");
    }

    assert!(run(&["research", CREDIT, "--locale", "sv", "--width", "46"]).contains("Upptäckt samband"));

    let lines = run(&["research", CREDIT, "--format", "jsonl"]);

    let events = lines
        .lines()
        .map(|l| serde_json::from_str::<serde_json::Value>(l).unwrap())
        .collect::<Vec<_>>();

    assert_eq!(events.last().unwrap()["event"], "finished");

    assert_eq!(
        events.iter().find(|e| e["event"] == "summary").unwrap()["summary"]["model"],
        "Credit"
    );
}

#[test]
fn study_revisions_compare_storage_exactly_in_display_units() {
    let fund = "docs/language/examples/rebalancing.mr";
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("other.mr");

    std::fs::write(
        &path,
        include_str!("../../../docs/language/examples/rebalancing.mr").replace("100_000", "50_000"),
    )
    .unwrap();

    let text = run(&["compare", fund, path.to_str().unwrap(), "LotSizeEffect"]);

    for s in [
        "First changed case",
        "-50000.00",
        "-24.00",
        "Treatment outputs",
        "MR-W001",
    ] {
        assert!(text.contains(s), "{text}");
    }

    let result = run(&["compare", fund, fund, "LotSizeEffect", "--format", "json"]);
    let doc: serde_json::Value = serde_json::from_str(&result).unwrap();

    assert_eq!(doc["comparison"]["verdict"], "identical");
    assert!(doc["comparison"]["first"].is_null());

    let file = tmp.path().join("comparison.json");

    assert!(
        run(&[
            "compare",
            fund,
            fund,
            "LotSizeEffect",
            "--export",
            file.to_str().unwrap()
        ])
        .is_empty()
    );

    assert_eq!(std::fs::read_to_string(file).unwrap(), result);
}

const SECTORS: &str = "examples/dynamics/sectors.mr";
const TIGHT: &str = "examples/dynamics/tight.json";

fn metric<'a>(doc: &'a serde_json::Value, name: &str) -> &'a serde_json::Value {
    doc["comparison"]["metrics"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["name"] == name)
        .unwrap()
}

#[test]
fn paired_changes_use_complete_periods_and_common_addresses() {
    let tmp = tempfile::tempdir().unwrap();
    let dest = tmp.path().join("tables");

    let single = run(&[
        "compare",
        SECTORS,
        "--against",
        TIGHT,
        "--format",
        "json",
        "-o",
        dest.to_str().unwrap(),
    ]);

    let doc: serde_json::Value = serde_json::from_str(&single).unwrap();

    let daily = run(&[
        "compare",
        SECTORS,
        "--against",
        TIGHT,
        "--for",
        "1 day",
        "--format",
        "json",
    ]);

    assert_eq!(serde_json::from_str::<serde_json::Value>(&daily).unwrap(), doc);

    assert!(dest.join("effects.parquet").exists());
    assert_eq!(doc["comparison"]["through"], 86399);
    assert_eq!(metric(&doc, "output")["effect"]["difference"], -4.0);
    assert!(metric(&doc, "output")["effect"]["standard_error"].is_null());
    assert_eq!(metric(&doc, "savings")["aggregation"], "close");

    let multi = run(&[
        "compare",
        SECTORS,
        "--against",
        TIGHT,
        "--replicates",
        "3",
        "--through",
        "172799",
        "--format",
        "json",
    ]);

    let doc: serde_json::Value = serde_json::from_str(&multi).unwrap();

    assert_eq!(doc["comparison"]["periods"], 2);
    assert_eq!(metric(&doc, "shocks")["effect"]["unchanged"], 3);
    assert!(metric(&doc, "output")["effect"]["standard_error"].is_number());
}

#[test]
fn invalid_pairings_never_publish_estimates() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("seed.json");

    std::fs::write(&path, r#"{"arm":"other","changes":{"/scenario/realisation/seed":18}}"#).unwrap();

    for (policy, option, end) in [
        (TIGHT, "--through", "3600"),
        (TIGHT, "--for", "5h"),
        (TIGHT, "--for", "1y"),
        (path.to_str().unwrap(), "--through", "86399"),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_millrace"))
            .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
            .args([
                "compare",
                SECTORS,
                "--against",
                policy,
                option,
                end,
                "--format",
                "json",
            ])
            .output()
            .unwrap();

        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
    }
}

#[test]
fn explanation_joins_sends_inside_each_run_and_aligns_batches_across_runs() {
    let compare = |policy: &str, explain: bool| {
        let mut args = vec![
            "compare",
            SECTORS,
            "--against",
            policy,
            "--format",
            "json",
            "--replicates",
            "2",
        ];

        if explain {
            args.push("--explain");
        }

        serde_json::from_str::<serde_json::Value>(&run(&args)).unwrap()
    };

    let tight = compare(TIGHT, true);

    assert_eq!(tight["comparison"]["metrics"], compare(TIGHT, false)["comparison"]["metrics"]);

    let rows = &tight["comparison"]["explanation"]["differences"];

    assert_eq!(rows[0]["at"]["tick"], 25500);
    assert_eq!(rows[0]["baseline"]["parent"]["route"], "firm.plan.07:00");
    assert_eq!(rows[0]["baseline"]["action"]["service"]["accepted"], true);
    assert_eq!(rows[0]["alternative"]["action"]["service"]["accepted"], false);
    assert_eq!(rows[1]["route"], "hiring");
    assert!(rows[1]["alternative"].is_null());

    let slow = compare("examples/dynamics/slow.json", true);
    let first = &slow["comparison"]["explanation"]["differences"][0];

    assert_eq!(first["at"]["tick"], 22231);
    assert_eq!(first["baseline"]["action"], "settlement");
    assert_eq!(first["baseline"]["parent"]["route"], "sale");
}

#[test]
fn substitution_measures_four_runs_per_replicate_and_scopes_tolerances() {
    let tmp = tempfile::tempdir().unwrap();
    let dest = tmp.path().join("audit");

    let args = [
        "compare",
        SECTORS,
        "--against",
        TIGHT,
        "--substitute",
        "family.consumer=FixedBasket",
        "--format",
        "json",
    ];

    let result = run(&[
        &args[..],
        &[
            "--replicates",
            "2",
            "--tolerance",
            "output=5%,18.25",
            "-o",
            dest.to_str().unwrap(),
            "--output-format",
            "csv",
        ],
    ]
    .concat());

    let doc: serde_json::Value = serde_json::from_str(&result).unwrap();

    assert_eq!(doc["audit"]["verdict"], "equivalent");

    let checks = doc["audit"]["checks"].as_array().unwrap();
    let output = checks.iter().find(|row| row["name"] == "output").unwrap();

    assert_eq!(output["response"]["pairs"], 2);
    assert_eq!(output["response"]["baseline"], -4.0);
    assert_eq!(output["response"]["difference"], 0.0);
    assert!(doc["audit"]["reference_cost"]["transitions"].as_u64().unwrap() > 0);

    assert!(
        std::fs::read_to_string(dest.join("accuracy.csv"))
            .unwrap()
            .contains("output,response")
    );

    assert!(dest.join("costs.csv").exists());

    let no_bounds: serde_json::Value = serde_json::from_str(&run(&args)).unwrap();

    assert_eq!(no_bounds["audit"]["verdict"], "inconclusive");
}

#[test]
fn reports_keep_localization_out_of_the_evidence() {
    let fund = "docs/language/examples/rebalancing.mr";
    let args = ["compare", fund, fund, "LotSizeEffect"];
    let human = run(&[&args[..], &["--locale", "sv"]].concat());

    assert!(human.contains("Beroende saknas"), "{human}");

    let en = run(&[&args[..], &["--format", "json"]].concat());
    let sv = run(&[&args[..], &["--format", "json", "--locale", "sv"]].concat());

    assert_eq!(en, sv);

    let common = ["compare", SECTORS, "--against", TIGHT, "--explain"];
    let json = run(&[&common[..], &["--format", "json"]].concat());
    let lines = run(&[&common[..], &["--format", "jsonl", "--locale", "sv"]].concat());

    let events = lines
        .lines()
        .map(|s| serde_json::from_str::<serde_json::Value>(s).unwrap())
        .collect::<Vec<_>>();

    assert_eq!(events.last().unwrap()["success"], true);

    assert_eq!(
        events.iter().find(|r| r["event"] == "summary").unwrap()["summary"],
        serde_json::from_str::<serde_json::Value>(&json).unwrap()
    );
}

#[test]
fn malformed_criteria_fail_without_creating_data() {
    for criteria in ["output=-1,2", "output=NaN,2", "output=3,5%", "typo=5%,1"] {
        let tmp = tempfile::tempdir().unwrap();
        let dest = tmp.path().join("audit");

        let o = Command::new(env!("CARGO_BIN_EXE_millrace"))
            .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
            .args([
                "compare",
                SECTORS,
                "--against",
                TIGHT,
                "--substitute",
                "family.consumer=FixedBasket",
                "--tolerance",
                criteria,
                "-o",
                dest.to_str().unwrap(),
            ])
            .output()
            .unwrap();

        assert!(!o.status.success());
        assert!(!dest.exists());

        let err = String::from_utf8_lossy(&o.stderr);

        assert!(err.contains("typo") || err.contains("--tolerance"), "{err}");
    }
}
