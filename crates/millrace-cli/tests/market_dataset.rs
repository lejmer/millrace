#[path = "../../millrace/examples/markets/scenario.rs"]
mod scenario;

use millrace::{
    dynamics::{Progress, Retention, Run, compile_scenario},
    market::MarketOpIr,
    results,
};
use millrace_export::{Publication, Selection};
use scenario::{exchange, instruction, order, system};
use std::fs;

#[test]
fn auction_settlement_and_solution_are_independent_of_trace_retention() {
    let mut baseline = None;

    for (compact, archived) in [(false, false), (true, false), (true, true)] {
        let mut s = exchange();

        s.market.problems.push(system());
        s.market.venues[0].auction = Some(0);
        instruction(&mut s, 1, 1, order(1, 1, 5, 96));
        instruction(&mut s, 1, 2, order(2, 0, 4, 96));
        instruction(&mut s, 1, 0, order(0, 2, 8, 98));
        instruction(&mut s, 1, 3, MarketOpIr::Solve { problem: 0 });

        if compact {
            s.retention = Retention::Required { archive: vec![], trace: false };
        }

        let plan = compile_scenario(s).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("auction");

        let selection = Selection {
            tables: results::defaults(&plan),
            rows: 1,
            ..Default::default()
        };

        let mut p =
            Publication::create(&path, Box::new(millrace_export_csv::Csv), results::schemas(), &selection).unwrap();

        let mut commit = results::capture(&p.data);
        let mut run = Run::new_with_commit(&plan, &mut commit).unwrap();

        if archived {
            run.archive_trades(&dir.path().join("archive")).unwrap();
        }

        loop {
            results::committed(&mut p.data, &run, &commit).unwrap();

            if run.step_into(3, &mut (), &mut commit).unwrap() == Progress::Complete {
                break;
            }
        }

        assert_eq!(run.balances(), [9412, 194, 388, 6, 10000]);
        results::snapshot(&mut p.data, &run, &["SEK".into()], &[Some(2)], &[]).unwrap();

        let manifest = p.finish("simulate", "completed", serde_json::json!({})).unwrap();

        let counts: std::collections::BTreeMap<_, _> =
            manifest.tables.iter().map(|t| (t.schema.name, t.rows)).collect();

        assert_eq!(counts["orders"], 3);
        assert_eq!(counts["trades"], 2);
        assert_eq!(counts["trade_events"], 4);
        assert_eq!(counts["solutions"], 2);

        let solutions = fs::read_to_string(path.join("solutions.csv")).unwrap();
        let values: Vec<_> = solutions.lines().skip(1).map(|s| s.split(',').nth(9).unwrap()).collect();

        assert_eq!(values, ["97", "6"]);

        let events = fs::read_to_string(path.join("trade_events.csv")).unwrap();

        assert_eq!(events.matches("9223372036854775808").count(), 2);

        let inventory = serde_json::to_value(manifest.tables).unwrap();

        assert_eq!(&inventory, baseline.get_or_insert_with(|| inventory.clone()));
    }
}
