//! Exercise composition through both standalone and scheduled selections.
use super::{TRIAL, fs, invoke, project, run};

const COMPOSITION: &str = r#"module nested;

func twice(pos x: int) -> int = x * 2;

model Scale
{
    in x: int;
    param gain: int = 2;

    out product: int = x * gain;
    out unused: int requires(x < 0) = twice(x);
}

model Pair
{
    in x: int;

    model second: Scale(x = first.product, gain = 3);
    model first: Scale(x = x);

    out total: int = twice(first.product) + second.product;
}

hyp Positive
{
    model subject: Pair;
    domain subject.x in { 1, 2, 3 };
    expect subject.total >= 10;
    find counterexample;
}
"#;

#[test]
fn nested_models_bind_in_dependency_order_and_only_demand_used_outputs() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();

    fs::write(path.join("nested.mr"), COMPOSITION).unwrap();

    let result = run(path, &["run", "nested.mr", "Pair", "x=5", "--format", "json"]);

    assert_eq!(result["items"][1]["value"]["int"], 50);

    let checked = invoke(path, &["study", "nested.mr", "Positive"]);

    assert!(checked.status.success(), "{checked:?}");

    let contract = COMPOSITION.replace("twice(first.product)", "twice(first.unused)");

    fs::write(path.join("nested.mr"), contract).unwrap();

    let failed = invoke(path, &["run", "nested.mr", "Pair", "x=5"]);

    assert_eq!(failed.status.code(), Some(1), "{failed:?}");
}

const CLOCKS: &str = r#"module clocks;

using std.finance;

unit Coin: Currency(2);

model Counter
{
    in step: int;
    state count: int = 0;
    next count = count + step;
    out value: int = count;
}

model Wrapped
{
    model counter: Counter(step = 2);
    out value: int = counter.value;
}

model Offset
{
    in x: int;
    out adjusted: int = x + 1;
}

mechanism Tick
{
    model fast: Wrapped;
    model slow: Counter(step = 1);
    state seen: int = 0;

    every 1 seconds
    {
        model snapshot: Offset(x = fast.value + fast.value);
        advance fast;
        when (fast.value > 0)
        {
            advance slow;
        }
        next seen = snapshot.adjusted;
    }
}

actor Home
{
    role ticker: Tick;
}

scenario Town
{
    actor single: Home;
}

expt Daily
{
    using Town;
    bind calendar = Calendar(year = 2025, currency = Coin, granularity = 1 second, period = 24 hours);
}
"#;

#[test]
fn nested_state_advances_on_the_selected_clock_and_reads_the_committed_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();

    fs::write(path.join("clocks.mr"), CLOCKS).unwrap();

    let check = invoke(path, &["check", "clocks.mr"]);

    assert!(check.status.success(), "{check:?}");

    let simulate = |tick: &str| {
        run(
            path,
            &[
                "simulate",
                "clocks.mr",
                "--through",
                tick,
                "--format",
                "json",
            ],
        )
    };

    let first = simulate("1");

    assert_eq!(first["summary"]["state"], serde_json::json!([{"Int":2},{"Int":1},{"Int":0}]));

    let third = simulate("3");

    assert_eq!(third["summary"]["state"], serde_json::json!([{"Int":6},{"Int":9},{"Int":2}]));
}

#[test]
fn invalid_compositions_are_diagnostics() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();

    for (source, from, to) in [
        (COMPOSITION, "Scale(x = x)", "Scale()"),
        (COMPOSITION, "Scale(x = x)", "Scale(x = true)"),
        (COMPOSITION, "Scale(x = x)", "Scale(x = x, x = x)"),
        (COMPOSITION, "Scale(x = x)", "Scale(x = x, gain = x)"),
        (COMPOSITION, "Scale(x = x)", "Scale(x = second.product)"),
        (COMPOSITION, "Scale(x = x)", "Pair(x = x)"),
        (COMPOSITION, "twice(first.product)", "twice(first.x)"),
        (CLOCKS, "advance fast;", "advance fast; advance fast;"),
        (CLOCKS, "advance fast;", "advance snapshot;"),
        (
            CLOCKS,
            "model snapshot: Offset(x = fast.value + fast.value);",
            "model snapshot: Counter(step = 2);",
        ),
        (CLOCKS, "state count: int = 0;", "state count: int = step;"),
        (CLOCKS, "next count = count + step;", "next step = count + step;"),
    ] {
        let changed = source.replace(from, to);

        assert_ne!(source, changed);
        fs::write(path.join("test.mr"), changed).unwrap();

        let result = invoke(path, &["check", "test.mr"]);

        assert_eq!(result.status.code(), Some(1), "{to}: {result:?}");
        assert!(String::from_utf8_lossy(&result.stderr).contains("MR-"));
    }
}

#[test]
fn substitution_specializes_only_the_selected_owner_and_survives_replay() {
    let dir = project();
    let path = dir.path();

    let ledger = r#"module ledger;

using std.finance;

export unit Coin: Currency(3);

model Rate
{
    in cash: Money<Coin>;
    out charge: Money<Coin> = cash;
}

export model Waiver
{
    in cash: Money<Coin>;
    out charge: Money<Coin> = 0;
}

event Bill
{
    destination: Account<Coin>;
}

mechanism Pay
{
    in wallet: Account<Coin>;
    in funds: Money<Coin>;
    model rate: Rate(cash = funds);

    on bill: Bill
    {
        when (rate.charge > 0)
        {
            transfer(from = wallet, to = bill.destination, amount = rate.charge);
        }
    }
}

export model WrongUnit
{
    in cash: int;
    out charge: Money<Coin> = 0;
}

actor Firm
{
    res cash: Account<Coin> = account(opening = 12.345);

    role pay: Pay(wallet = cash, funds = available(cash));
}

export scenario Town
{
    actor buyer: Firm;
    actor seller: Firm;

    start buyer.pay.bill = Bill { destination = seller.cash };
    start seller.pay.bill = Bill { destination = buyer.cash };
}
"#;

    fs::write(path.join("ledger.mr"), ledger).unwrap();

    let source = format!("{TRIAL}\nexpt Free {{ using Year; substitute buyer.pay.rate = Waiver; }}");

    fs::write(path.join("trial.mr"), &source).unwrap();

    let result = run(path, &["compare", "trial.mr", "Free", "--format", "json"]);
    let comparison = &result["comparison"];

    assert_eq!(comparison["changes"][0]["baseline"], "ledger.Rate");
    assert_eq!(comparison["changes"][0]["alternative"], "ledger.Waiver");

    let single = run(
        path,
        &[
            "simulate",
            "trial.mr",
            "--experiment",
            "Free",
            "--emit-job",
            "free.json",
            "--format",
            "json",
        ],
    );

    assert_eq!(single["summary"]["balances"], serde_json::json!([24690, 0]));

    let replay = run(
        path,
        &[
            "simulate",
            "trial.mr",
            "--manifest",
            "free.json",
            "--through",
            "31622399999",
            "--format",
            "json",
        ],
    );

    assert_eq!(replay, single);

    for invalid in [
        source.replace("buyer.pay.rate", "buyer.pay.unknown"),
        source.replace("= Waiver;", "= Town;"),
        source.replace("= Waiver;", "= WrongUnit;"),
    ] {
        fs::write(path.join("trial.mr"), invalid).unwrap();

        let result = invoke(path, &["check", "trial.mr"]);

        assert_eq!(result.status.code(), Some(1), "{result:?}");
    }
}

#[test]
fn infer_timer_period_and_first_delay_across_roles() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    let source = CLOCKS.replace("every 1 seconds", "every 250 milliseconds after 125 milliseconds");

    fs::write(path.join("clocks.mr"), &source).unwrap();
    assert!(!invoke(path, &["check", "clocks.mr"]).status.success());

    let simulate = |code: &str| {
        fs::write(path.join("clocks.mr"), code).unwrap();

        run(
            path,
            &[
                "simulate",
                "clocks.mr",
                "--through",
                "3",
                "--format",
                "json",
            ],
        )
    };

    let explicit = simulate(&source.replace("1 second,", "125 milliseconds,"));
    let inferred = simulate(&source.replace("granularity = 1 second,", ""));

    assert_eq!(explicit["summary"], inferred["summary"]);
}
