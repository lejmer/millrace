use chrono::{Datelike, NaiveDate};
use millrace_diagnostics::IssueKind;
use millrace_expression_ir::routine::Data;
use millrace_frontend::Workspace;
use millrace_numerics::Number;
use millrace_source::{SourceRevision, SourceSnapshot};
use millrace_vm::procedure::{Limits, Machine};

fn evaluate(expression: &str, ty: &str) -> Result<String, IssueKind> {
    let program = format!(
        r#"
        module m;

        using std.time;
        using std.time.calendar;
        using std.time.civil;
        using std.time.zones;
        using std.time.business;

        using std.finance.accrual;
        using std.finance.coupons;

        const answer: {ty} = {expression};
        "#
    );

    let source = SourceSnapshot::new(SourceRevision { file: 1, revision: 0 }, "m.mr", program).unwrap();
    let w = Workspace::standard().update(source).unwrap();

    w.evaluate("m", "answer").map(|v| v.to_string()).map_err(|e| e.kind)
}

#[test]
fn gregorian_conversion_matches_independent_dates() {
    let source = SourceSnapshot::new(
        SourceRevision { file: 1, revision: 0 },
        "check.mr",
        r#"
        module m;

        using std.time.calendar;

        func roundtrip(pos n: int) -> int = ordinal(from_ordinal(n));
        "#,
    )
    .unwrap();

    let w = Workspace::standard().update(source).unwrap();
    let module = w.procedures("m", &|| false).unwrap().unwrap();
    let plan = &module.as_ref().as_ref().unwrap().plan;
    let entry = |name: &str| plan.routines.iter().position(|f| f.name.as_ref() == name).unwrap();
    let to_date = entry("std.time.calendar.from_ordinal");
    let serial = entry("m.roundtrip");
    let mut vm = Machine::prepare(plan, Limits::default()).unwrap();

    for year in [
        1, 4, 100, 400, 1582, 1600, 1700, 1800, 1899, 1900, 1969, 1970, 1999, 2000, 2024, 2100, 2400, 9999,
    ] {
        for month in 1..=12 {
            for day in [1, 2, 27, 28, 29, 30, 31] {
                let Some(d) = NaiveDate::from_ymd_opt(year, month, day) else {
                    continue;
                };

                let n = i64::from(d.num_days_from_ce()) - 1;
                let date = vm.evaluate(to_date, &[Data::Num(Number::Int(n))]).unwrap();

                assert_eq!(date.to_string(), format!("({year}, {month}, {day})"));

                let value = vm.evaluate(serial, &[Data::Num(Number::Int(n))]).unwrap();

                assert_eq!(value.to_string(), n.to_string());
            }
        }
    }
}

#[test]
fn calendar_components_and_accrual_endpoints_require_labels() {
    assert_eq!(
        evaluate("date(day = 5, year = 2026, month = 3)", "Date").unwrap(),
        "(2026, 3, 5)"
    );

    assert!(evaluate("date(2026, 3, 5)", "Date").is_err());

    let period = r#"{
        let first = date(year = 2024, month = 1, day = 1);
        let last = add_days(first, calendar_days(180));
        yield act_360(end = last, start = first);
    }"#;

    assert_eq!(evaluate(period, "YearFraction<Act360>").unwrap(), "1/2");

    assert!(
        evaluate(
            &period.replace("end = last, start = first", "last, first"),
            "YearFraction<Act360>"
        )
        .is_err()
    );
}

#[test]
fn civil_periods_cannot_silently_affect_elapsed_time() {
    let shift = "add_months(date(year = 2025, month = 1, day = 31), months(1)";
    let date = |s: &str| evaluate(s, "Date");

    assert_eq!(date(&format!("{shift})")), Err(IssueKind::Contract));

    for (policy, expected) in [("Clamp", "(2025, 2, 28)"), ("Carry", "(2025, 3, 3)")] {
        assert_eq!(date(&format!("{shift}, overflow = MonthOverflow.{policy})")).unwrap(), expected);
    }

    assert_eq!(
        date("add_days(date(year = 2000, month = 3, day = 1), calendar_days(-1))").unwrap(),
        "(2000, 2, 29)"
    );

    assert_eq!(
        date("add_months(date(year = 2026, month = 1, day = 1), months(-1))").unwrap(),
        "(2025, 12, 1)"
    );

    assert_eq!(date("date(year = 1900, month = 2, day = 29)"), Err(IssueKind::Contract));

    assert_eq!(
        evaluate("time(hour = 24, minute = 0, second = 0)", "TimeOfDay"),
        Err(IssueKind::Contract)
    );

    assert_eq!(
        evaluate("weekday(date(year = 1970, month = 1, day = 1)) == Weekday.Thursday", "bool").unwrap(),
        "true"
    );

    assert_eq!(evaluate("1 day + 2 days == 72 hours", "bool").unwrap(), "true");
    assert!(evaluate("origin<Instant> + months(1)", "Instant").is_err());
}

#[test]
fn accrual_uses_the_declared_basis_and_handles_year_and_month_boundaries() {
    for (function, basis, start, end, expected) in [
        ("act_360", "Act360", (2024, 2, 28), (2024, 3, 1), "1/180"),
        ("act_365_fixed", "Act365Fixed", (2024, 2, 28), (2024, 3, 1), "2/365"),
        ("act_act_isda", "ActActISDA", (2023, 12, 31), (2024, 1, 2), "731/133590"),
        ("act_act_isda", "ActActISDA", (2019, 1, 1), (2021, 1, 1), "2"),
        ("thirty_360_us", "Thirty360US", (2024, 2, 29), (2024, 3, 31), "1/12"),
        ("thirty_e_360", "ThirtyE360", (2024, 2, 29), (2024, 3, 31), "31/360"),
        ("thirty_360_us", "Thirty360US", (2024, 2, 29), (2025, 2, 28), "1"),
    ] {
        let ty = format!("YearFraction<{basis}>");
        let civil = |(year, month, day)| format!("date(year = {year}, month = {month}, day = {day})");
        let call = |a, b| evaluate(&format!("{function}(start = {}, end = {})", civil(a), civil(b)), &ty);

        assert_eq!(call(start, end).unwrap(), expected);
        assert_eq!(call(end, start).unwrap(), format!("-{expected}"));
        assert_eq!(call(start, start).unwrap(), "0");
    }
}

#[test]
fn qualified_volatilities_keep_distinct_time_bases() {
    let source = r#"module clocks;

using std.finance;
using std.finance.accrual;
using std.evolution;

unit Activity: Clock;

const annual: std.finance.accrual.Volatility<Act360> = 0.2;
const active: std.evolution.Volatility<Activity> = 0.2;
"#;

    let check = |text: &str| {
        let doc = SourceSnapshot::new(SourceRevision { file: 1, revision: 0 }, "clocks.mr", text).unwrap();
        let workspace = Workspace::standard().update(doc).unwrap();

        workspace.diagnostics(1, &|| false).unwrap()
    };

    let valid = check(source);

    assert!(!valid.has_errors(), "{valid:?}");
    assert!(check(&source.replace("std.finance.accrual.Volatility", "Volatility")).has_errors());
    assert!(check(&source.replace("Volatility<Activity> = 0.2", "Volatility<Activity> = annual")).has_errors());
}

#[test]
fn rates_cancel_only_their_own_accrual_basis() {
    let valid = r#"
    {
        let rate: AnnualRate<Act360> = 0.05;
        let accrual = act_360(
            start = date(year = 2024, month = 1, day = 1),
            end = date(year = 2024, month = 12, day = 26),
        );

        yield rate * to_real(accrual);
    }"#;

    assert_eq!(evaluate(valid, "real").unwrap(), "0.05");
    assert!(evaluate(&valid.replace("Act360", "Act365Fixed"), "real").is_err());
    assert!(evaluate(&valid.replace("to_real(accrual)", "to_real(1 second)"), "real").is_err());
}

#[test]
fn settlement_calendars_compose_exceptions_and_never_search_beyond_coverage() {
    let source = r#"
    {
        let session = Session
        {
            start = time(hour = 9, minute = 0, second = 0),
            end = time(hour = 17, minute = 0, second = 0),
            overnight = false,
        };

        let short = Session
        {
            start = time(hour = 9, minute = 0, second = 0),
            end = time(hour = 13, minute = 0, second = 0),
            overnight = false,
        };

        let weekends = [Weekday.Saturday, Weekday.Sunday];

        let closed = Exception
        {
            date = date(year = 2025, month = 9, day = 1),
            sessions = [],
        };

        let saturday = Exception
        {
            date = date(year = 2025, month = 9, day = 6),
            sessions = [short],
        };

        let first = date(year = 2025, month = 8, day = 1);
        let last = date(year = 2025, month = 9, day = 30);

        let a = business_calendar(
            first = first,
            last = last,
            weekends = weekends,
            normal = [session],
            exceptions = [closed, saturday],
        );

        let b = business_calendar(
            first = first,
            last = last,
            weekends = weekends,
            normal = [session],
        );

        let both = all_open([a, b]);
        let either = any_open([a, b]);
        let friday = date(year = 2025, month = 8, day = 29);

        yield QUERY;
    }"#;

    for (query, expected) in [
        ("next_open(friday, calendar = both)", "(2025, 9, 2)"),
        ("next_open(friday, calendar = either)", "(2025, 9, 1)"),
        ("add_business_days(friday, business_days(2), calendar = both)", "(2025, 9, 3)"),
        (
            "previous_open(date(year = 2025, month = 9, day = 2), calendar = both)",
            "(2025, 8, 29)",
        ),
        (
            "modified_following(date(year = 2025, month = 8, day = 31), calendar = both)",
            "(2025, 8, 29)",
        ),
        (
            "modified_preceding(date(year = 2025, month = 9, day = 1), calendar = both)",
            "(2025, 9, 2)",
        ),
        (
            "following(date(year = 2025, month = 9, day = 6), calendar = either)",
            "(2025, 9, 6)",
        ),
    ] {
        assert_eq!(evaluate(&source.replace("QUERY", query), "Date").unwrap(), expected);
    }

    let short = source.replace(
        "QUERY",
        "sessions(date(year = 2025, month = 9, day = 6), calendar = a)[0].end.hour",
    );

    assert_eq!(evaluate(&short, "int").unwrap(), "13");

    assert_eq!(
        evaluate(&source.replace("QUERY", "next_open(last, calendar = both)"), "Date"),
        Err(IssueKind::Contract)
    );

    assert_eq!(
        evaluate(&short.replace("[closed, saturday]", "[closed, closed]"), "int"),
        Err(IssueKind::Contract)
    );
}

#[test]
fn coupon_dates_keep_their_anchor_and_separate_payment_and_stub_rules() {
    let source = r#"
    {
        let session = Session
        {
            start = time(hour = 9, minute = 0, second = 0),
            end = time(hour = 17, minute = 0, second = 0),
            overnight = false,
        };

        let venue = business_calendar(
            first = date(year = 2025, month = 1, day = 1),
            last = date(year = 2025, month = 12, day = 31),
            weekends = [Weekday.Saturday, Weekday.Sunday],
            normal = [session],
        );

        let coupons = schedule(
            start = date(year = 2025, month = 1, day = 31),
            end = date(year = 2025, month = 5, day = 15),
            period = months(1),
            calendar = all_open([venue]),
            payment_adjustment = following,
            end_of_month = true,
            stub = Stub.ShortLast,
        );

        let mut total = 0;

        for c in coupons
        {
            total = total * 100 + c.end.day;
        }

        yield total;
    }"#;

    for (stub, expected) in [
        ("ShortLast", "28313015"),
        ("LongLast", "283115"),
        ("ShortFirst", "15151515"),
        ("LongFirst", "151515"),
    ] {
        let expression = source.replace("ShortLast", stub);

        assert_eq!(evaluate(&expression, "int").unwrap(), expected);
    }

    let inspect = |stub: &str, field: &str| {
        let expression = source.replace("ShortLast", stub).replace(
            "total = total * 100 + c.end.day;",
            &format!(
                r#"
                if c.stub.is_present()
                {{
                    total = c.{field}.day;
                }}
                "#
            ),
        );

        evaluate(&expression, "int").unwrap()
    };

    assert_eq!(inspect("ShortFirst", "payment"), "17");
    assert_eq!(inspect("ShortFirst", "accrual_end"), "15");
    assert_eq!(inspect("LongLast", "reference_end"), "30");
    assert_eq!(inspect("LongLast", "end"), "15");
    assert!(evaluate(&source.replace("months(1)", "months(0)"), "int").is_err());
}

#[test]
fn utc_leap_labels_are_distinct_exact_instants() {
    for predicate in [
        r#"tai("1970-01-01T00:00:00") == origin<Instant>"#,
        r#"utc("1972-01-01T00:00:00Z") == tai("1972-01-01T00:00:10")"#,
        r#"utc("2016-12-31T23:59:60Z") == tai("2017-01-01T00:00:36")"#,
        r#"utc("2017-01-01T00:00:00Z") - utc("2016-12-31T23:59:59Z") == 2 seconds"#,
        r#"to_utc(tai("2017-01-01T00:00:36.5")).second == 121 / 2"#,
        r#"utc(to_utc(utc("2016-12-31T23:59:60.000000001Z"))) == utc("2016-12-31T23:59:60Z") + 1 nanosecond"#,
        r#"to_tai(origin<Instant> - 1 second).year == 1969"#,
        r#"posix(1483228800) == utc("2017-01-01T00:00:00Z")"#,
        r#"to_posix(utc("2017-01-01T00:00:00Z")) == 1483228800"#,
    ] {
        assert_eq!(evaluate(predicate, "bool"), Ok("true".into()), "{predicate}");
    }

    for invalid in [
        r#"utc("2015-12-31T23:59:60Z")"#,
        r#"utc("2026-02-29T00:00:00Z")"#,
        r#"utc("1971-12-31T23:59:59Z")"#,
        r#"utc("2027-01-01T00:00:00Z")"#,
        r#"tai("2024-01-01T00:00:00Z")"#,
        r#"utc("2016-12-31T23:59:59")"#,
        r#"tai("1970-01-01T00:00:60")"#,
    ] {
        assert_eq!(evaluate(invalid, "Instant"), Err(IssueKind::Contract), "{invalid}");
    }

    assert!(evaluate(r#"utc("2020-03-01T11:15:00.1234567890Z")"#, "Instant").is_err());
    assert!(evaluate(r#"utc("2018-03-01T11:15:00+01:00")"#, "Instant").is_err());
    assert!(evaluate(r#"to_posix(utc("2016-12-31T23:59:60Z"))"#, "rational").is_err());
}

#[test]
fn zones_resolve_discontinuities_and_preserve_wall_time() {
    let local = |month, day, hour| {
        format!(
            "DateTime
            {{
                date = date(year = 2026, month = {month}, day = {day}),
                time = time(hour = {hour}, minute = 30, second = 1 / 2),
            }}"
        )
    };

    let zone = r#"timezone("Europe/Stockholm")"#;
    let spring = format!("resolve({}, zone = {zone}", local(3, 29, 2));
    let fall = format!("resolve({}, zone = {zone}", local(10, 25, 2));

    for choice in [&spring, &fall] {
        assert_eq!(evaluate(&format!("{choice}).instant"), "Instant"), Err(IssueKind::Contract));
    }

    for (prefix, policy, expected) in [
        (&spring, "missing = MissingTime.ShiftForward", "2026-03-29T01:30:00.5Z"),
        (&spring, "missing = MissingTime.ShiftBackward", "2026-03-29T00:30:00.5Z"),
        (&fall, "ambiguous = AmbiguousTime.Earlier", "2026-10-25T00:30:00.5Z"),
        (&fall, "ambiguous = AmbiguousTime.Later", "2026-10-25T01:30:00.5Z"),
    ] {
        let expression = format!(r#"{prefix}, {policy}).instant == utc("{expected}")"#);

        assert_eq!(evaluate(&expression, "bool"), Ok("true".into()), "{expression}");
    }

    for (month, day, hours) in [(3, 28, 23), (10, 24, 25)] {
        let before = format!("resolve({}, zone = {zone})", local(month, day, 12));

        let check =
            format!("add_calendar_days({before}, calendar_days(1)).instant - {before}.instant == {hours} hours");

        assert_eq!(evaluate(&check, "bool"), Ok("true".into()), "{check}");
    }

    assert!(evaluate(r#"timezone("Europe/Unknown")"#, "TimeZone").is_err());

    assert!(
        evaluate(
            r#"resolve(
                DateTime
                {
                    date = date(year = 1994, month = 1, day = 1),
                    time = time(hour = 12, minute = 0, second = 0),
                },
                zone = timezone("Europe/Berlin"),
            )"#,
            "ZonedDateTime"
        )
        .is_err()
    );
}

#[test]
fn zones_accept_custom_offsets_and_reject_overlapping_changes() {
    let entry = |epoch, total| format!("OffsetChange {{ epoch = {epoch}, after_offset = utc_offset({total}) }}");
    let transition = entry(1704067200, 1800);

    let zone = format!(
        "TimeZone
        {{
            first = 1704000000,
            end = 1704200000,
            initial = utc_offset(0),
            entries = [{transition}],
        }}"
    );

    let local = "DateTime
    {
        date = date(year = 2024, month = 1, day = 1),
        time = time(hour = 0, minute = 10, second = 0),
    }";

    let resolved = format!("resolve({local}, zone = {zone}, missing = MissingTime.ShiftForward)");

    assert_eq!(evaluate(&format!("local_time({resolved}).time.minute"), "int"), Ok("40".into()));

    let invalid = zone.replace(&transition, &format!("{transition}, {}", entry(1704067300, 0)));

    assert_eq!(evaluate(&invalid, "TimeZone"), Err(IssueKind::Contract));
}
