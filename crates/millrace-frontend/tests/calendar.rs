use chrono::{Datelike, NaiveDate};
use millrace_diagnostics::IssueKind;
use millrace_expression_ir::routine::Data;
use millrace_frontend::Workspace;
use millrace_numerics::Number;
use millrace_source::{SourceRevision, SourceSnapshot};
use millrace_vm::procedure::{Limits, Machine};

fn evaluate(expression: &str, ty: &str) -> Result<String, IssueKind> {
    let program = format!("module m; using std.calendar; using std.time; const answer:{ty} = {expression};");
    let source = SourceSnapshot::new(SourceRevision { file: 1, revision: 0 }, "m.mr", program).unwrap();
    let w = Workspace::standard().update(source).unwrap();

    w.evaluate("m", "answer").map(|v| v.to_string()).map_err(|e| e.kind)
}

#[test]
fn gregorian_conversion_matches_independent_dates() {
    let source = SourceSnapshot::new(
        SourceRevision { file: 1, revision: 0 },
        "check.mr",
        "module m; using std.calendar;
        func roundtrip(pos n:int)->int = ordinal(from_ordinal(n));",
    )
    .unwrap();

    let w = Workspace::standard().update(source).unwrap();
    let module = w.procedures("m", &|| false).unwrap().unwrap();
    let plan = &module.as_ref().as_ref().unwrap().plan;
    let entry = |name: &str| plan.routines.iter().position(|f| f.name.as_ref() == name).unwrap();
    let to_date = entry("std.calendar.from_ordinal");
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
fn civil_periods_cannot_silently_affect_elapsed_time() {
    let shift = "add_months(date(2025,1,31),months(1)";
    let date = |s: &str| evaluate(s, "Date");

    assert_eq!(date(&format!("{shift})")), Err(IssueKind::Contract));

    for (policy, expected) in [("Clamp", "(2025, 2, 28)"), ("Carry", "(2025, 3, 3)")] {
        assert_eq!(date(&format!("{shift},overflow=MonthOverflow.{policy})")).unwrap(), expected);
    }

    assert_eq!(date("add_days(date(2000,3,1),calendar_days(-1))").unwrap(), "(2000, 2, 29)");
    assert_eq!(date("add_months(date(2026,1,1),months(-1))").unwrap(), "(2025, 12, 1)");
    assert_eq!(date("date(1900,2,29)"), Err(IssueKind::Contract));
    assert_eq!(evaluate("time(24,0,0)", "TimeOfDay"), Err(IssueKind::Contract));
    assert_eq!(evaluate("weekday(date(1970,1,1))==Weekday.Thursday", "bool").unwrap(), "true");
    assert_eq!(evaluate("1 day + 2 days == 72 hours", "bool").unwrap(), "true");
    assert!(evaluate("origin<Instant> + months(1)", "Instant").is_err());
}
