//! Fixed two-message opportunity stream, with one unsettled fill at each cut.
use super::{ALLOCATOR, Region, Run, compile_scenario, exchange, instruction, measure, order};
use millrace::dynamics::{EffectIr, Retention};

pub(super) fn measure_history() {
    let mut s = exchange();

    s.retention = Retention::Required { archive: vec![], trace: false };
    s.work_limit = 1_000_000;
    s.accounts[0].opening = 30_000_000;
    s.market.positions[1].opening = 11_000;
    s.market.venues[0].sessions = vec![(0, 200_000)];

    for (actor, ticket) in [(1, 1), (0, 0)] {
        let route = s.routes.len() as u32;

        instruction(&mut s, 1, actor, order(ticket, actor, 1, 100));

        s.routes[route as usize]
            .actions
            .push(EffectIr::Send { route, delay: 10, fields: vec![] }.into());
    }

    let plan = measure("history_compile", 0, || compile_scenario(s).unwrap());

    for n in [1, 100, 10_000] {
        let mut baseline: Option<Vec<millrace::market::Trade>> = None;

        for mode in ["full", "archive"] {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path().join("archive");
            let phase = |name| format!("{mode}_{name}");
            let all = Region::new(ALLOCATOR);

            let mut run = measure(&phase("new"), n, || {
                let mut run = Run::new(&plan).unwrap();

                if mode == "archive" {
                    run.archive_trades(&root).unwrap();
                }

                run
            });

            measure(&phase("run"), n, || run.advance(n * 10 + 1, &mut ()).unwrap());

            let cost = all.change();
            let live = cost.bytes_allocated as i64 - cost.bytes_deallocated as i64;

            assert_eq!(run.market().unsettled(0).count(), 1);
            assert_eq!(run.market().trade_count(), n as usize + 1);
            assert_eq!(run.balances()[0], 30_000_000 - 101 * n as i64);
            assert_eq!(run.resources().locked[0], 10);
            assert_eq!(run.pending(), 3);

            let cut = measure(&phase("save"), n, || run.checkpoint().unwrap());
            let bytes = cut.len();

            println!("{mode}_cut,{n},0,0,0,{bytes},{live}");
            measure(&phase("drop"), n, || drop(run));

            let mut restored = measure(&phase("restore"), n, || {
                if mode == "archive" {
                    Run::restore_archived(&plan, &cut, &root).unwrap()
                } else {
                    Run::restore(&plan, &cut).unwrap()
                }
            });

            assert_eq!(restored.checkpoint().unwrap(), cut);
            restored.advance(n * 10 + 3, &mut ()).unwrap();
            assert_eq!(restored.resources().locked[0], 0);
            assert_eq!(restored.balances()[0], 30_000_000 - 101 * (n + 1) as i64);

            measure(&phase("scan"), n, || {
                for (id, trade) in restored.trades().unwrap().enumerate() {
                    let t = trade.unwrap();

                    assert_eq!(t.filled.tick, id as u64 * 10 + 1);
                    assert_eq!(t.settled.unwrap().tick, t.filled.tick + 2);

                    if let Some(full) = &baseline {
                        assert_eq!(full[id], t);
                    }
                }
            });

            if mode == "full" {
                baseline = Some(restored.market().trades.clone());
            }
        }
    }
}
