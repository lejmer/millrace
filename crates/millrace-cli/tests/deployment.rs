//! Compile a two-module economy without a job, then replay its resolved inputs.
use serde_json::Value;
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

const LEDGER: &str = r#"module ledger;

using std.finance;

export unit Coin: Currency(3);

actor Firm
{
    res cash: Account<Coin> = account(opening = 12.345);
}

export scenario Town
{
    actor buyer: Firm;
    actor seller: Firm;
}
"#;
const TRIAL: &str = r#"module trial;

using ledger;

expt Year
{
    using Town;

    bind calendar =
        Calendar(
            year = 2024,
            currency = Coin,
            granularity = 1 millisecond,
            period = 24 hours,
            closed = [Holiday(month = 2, day = 29)],
        );

    bind buyer.cash = Grant(serial = 1, opening = 12.345);
    bind seller.cash = Grant(serial = 2, opening = 12.345);
    bind facility = CreditLine(lender = seller.cash, borrower = buyer.cash, ceiling = 1.234);

    record cash = Balance(buyer.cash);
}

expt Extended
{
    using Year;
    intervene facility.ceiling = 2.507;
}
"#;

fn project() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();

    fs::write(dir.path().join("ledger.mr"), LEDGER).unwrap();
    fs::write(dir.path().join("trial.mr"), TRIAL).unwrap();

    // Discovery follows imports, not every file next to the entry point.
    fs::write(dir.path().join("other.mr"), "broken").unwrap();

    dir
}

fn invoke(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_millrace"))
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap()
}

fn run(dir: &Path, args: &[&str]) -> Value {
    let result = invoke(dir, args);

    assert!(result.status.success(), "{result:?}");

    serde_json::from_slice(&result.stdout).unwrap()
}

#[test]
fn calendar_lengths_follow_the_deployment_and_share_the_comparison_endpoint() {
    let dir = project();
    let path = dir.path();

    let simulate = |duration| {
        run(
            path,
            &[
                "simulate", "trial.mr", "--for", duration, "--format", "json",
            ],
        )
    };

    let annual = run(path, &["simulate", "trial.mr", "--format", "json"]);

    assert_eq!(simulate("1 year"), annual);
    assert_eq!(simulate("12mo"), annual);
    assert_eq!(simulate("366d"), annual);
    assert_eq!(simulate("5 hours")["metadata"]["through"], 17_999_999);
    assert_eq!(simulate("1.5h"), simulate("90 minutes"));
    assert_eq!(simulate("1ms")["metadata"]["through"], 0);

    let human = invoke(path, &["simulate", "trial.mr", "--for", "1.5h", "--locale", "en"]);

    assert!(human.status.success());

    assert!(
        String::from_utf8_lossy(&human.stdout)
            .lines()
            .any(|row| row.contains("Planned duration") && row.ends_with("1h 30m"))
    );

    let paired = run(
        path,
        &[
            "compare", "trial.mr", "Extended", "--for", "2mo", "--format", "json",
        ],
    );

    assert_eq!(paired["comparison"]["periods"], 60);
    assert_eq!(paired["comparison"]["through"], simulate("2 months")["metadata"]["through"]);

    let ordinary = TRIAL.replace("2024", "2025").replace("day = 29", "day = 28");

    fs::write(path.join("trial.mr"), ordinary).unwrap();
    assert_eq!(simulate("1y"), simulate("365 days"));
    assert_eq!(simulate("2mo"), simulate("59d"));
}

#[test]
fn invalid_durations_never_publish_outputs() {
    let dir = project();

    for (duration, code) in [
        ("0s", 2),
        ("1", 2),
        ("1.5mo", 2),
        ("five hours", 2),
        ("1us", 1),
        ("367d", 1),
        ("13mo", 1),
        ("2 years", 1),
        ("9223372036854775807s", 1),
    ] {
        let result = invoke(
            dir.path(),
            &[
                "simulate",
                "trial.mr",
                "--for",
                duration,
                "--emit-job",
                "job.json",
                "-o",
                "output",
                "--diagnostic-format",
                "json",
            ],
        );

        assert_eq!(result.status.code(), Some(code), "{duration}");
        assert!(!dir.path().join("job.json").exists());
        assert!(!dir.path().join("output").exists());

        if code == 1 {
            let diagnostic: Value = serde_json::from_slice(&result.stderr).unwrap();

            assert_eq!(diagnostic["code"], "MR-CLI004");
            assert!(diagnostic["primary"].is_null());
        }
    }

    let conflict = invoke(dir.path(), &["simulate", "trial.mr", "--through", "42", "--for", "5h"]);

    assert_eq!(conflict.status.code(), Some(2));
}

#[test]
fn inferred_calendar_and_explicit_replay_are_identical() {
    let dir = project();
    let path = dir.path();

    // A stale adjacent job must not shadow the source.
    fs::write(path.join("trial.json"), "invalid").unwrap();

    let first = run(
        path,
        &[
            "simulate",
            "trial.mr",
            "--format",
            "json",
            "--seed",
            "19",
            "--replicate",
            "4",
            "--emit-job",
            "inputs.json",
        ],
    );

    assert_eq!(first["metadata"]["through"], 31_622_399_999u64);
    assert_eq!(first["metadata"]["accounts"][0]["opening"], 12345);

    let emitted: Value = serde_json::from_slice(&fs::read(path.join("inputs.json")).unwrap()).unwrap();
    let random = &emitted["scenario"]["realisation"];

    assert_eq!(random["seed"], 19);
    assert_eq!(random["replicate"], 4);

    let replay = run(
        path,
        &[
            "simulate",
            "trial.mr",
            "--manifest",
            "inputs.json",
            "--through",
            "31622399999",
            "--format",
            "json",
        ],
    );

    assert_eq!(first, replay);
}

#[test]
fn source_intervention_is_scaled_once_and_can_run_on_its_own() {
    let dir = project();
    let path = dir.path();

    let result = run(
        path,
        &[
            "compare",
            "trial.mr",
            "Extended",
            "--replicates",
            "2",
            "--first-replicate",
            "8",
            "--seed",
            "9",
            "--format",
            "json",
        ],
    );

    let comparison = &result["comparison"];

    assert_eq!(comparison["realisation"]["replicate"], 8);
    assert_eq!(comparison["realisation"]["seed"], 9);
    assert_eq!(comparison["periods"], 366);
    assert_eq!(comparison["pairs"], 2);
    assert_eq!(comparison["changes"][0]["baseline"], 1234);
    assert_eq!(comparison["changes"][0]["alternative"], 2507);

    run(
        path,
        &[
            "simulate",
            "trial.mr",
            "--experiment",
            "Extended",
            "--format",
            "json",
            "--emit-job",
            "extended.json",
        ],
    );

    let emitted: Value = serde_json::from_slice(&fs::read(path.join("extended.json")).unwrap()).unwrap();

    assert_eq!(emitted["economy"]["services"]["desks"]["facility"]["ceiling"], 2507);
    assert_eq!(emitted["economy"]["metrics"]["arm"], "Extended");
}

#[test]
fn malformed_terms_are_diagnostics_before_execution() {
    let dir = project();

    for (from, to) in [
        ("day = 29", "day = 30"),
        ("year = 2024", "year = 2025"),
        ("granularity = 1 millisecond", "granularity = 0 seconds"),
        ("2.507", "2.5071"),
        ("facility.ceiling", "facility.unknown"),
        ("serial = 2", "serial = 1"),
        ("ceiling = 1.234", "ceiling = 1.234, typo = 1"),
        (
            "using Town;",
            "using Town; bind x = TradingDays(time = 00:00, interval = 1 millisecond, until = 23:00);",
        ),
        ("period = 24 hours", "period = 1 microsecond"),
        (
            "granularity = 1 millisecond,\n            period = 24 hours",
            "granularity = 1 nanosecond, period = 18446744073709551615 hours",
        ),
        ("Balance(buyer.cash)", "Balance(someone.cash)"),
    ] {
        let changed = TRIAL.replace(from, to);

        assert_ne!(changed, TRIAL);
        fs::write(dir.path().join("trial.mr"), changed).unwrap();

        let result = invoke(dir.path(), &["check", "trial.mr"]);

        assert_eq!(result.status.code(), Some(1), "{to}: {result:?}");
        assert!(String::from_utf8_lossy(&result.stderr).contains("MR-"), "{to}: {result:?}");
    }
}

#[path = "deployment/composition.rs"]
mod composition;

#[test]
fn infer_exact_grid_from_named_period_and_reject_lossy_overrides() {
    let dir = project();
    let path = dir.path();

    let code = TRIAL
        .replace(
            "using ledger;",
            "using ledger; using std.time; const step: Duration = 24 hours / 7;",
        )
        .replace("period = 24 hours", "period = step");

    let file = path.join("trial.mr");

    fs::write(&file, code.replace("granularity = 1 millisecond,", "")).unwrap();

    let args = ["simulate", "trial.mr", "--format", "json"];
    let result = run(path, &args);

    assert_eq!(result["metadata"]["through"], 366 * 86_400 * 7 - 1);

    fs::write(&file, &code).unwrap();

    assert!(!invoke(path, &args).status.success());

    fs::write(&file, code.replace("1 millisecond", "1 second / 7")).unwrap();

    assert_eq!(run(path, &args)["metadata"]["through"], result["metadata"]["through"]);
}
