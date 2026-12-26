#[path = "../../millrace/examples/markets/scenario.rs"]
mod scenario;

use millrace::dynamics::{DynamicPlan, Fault, Progress, Retention, Run, compile_scenario};
use millrace::market::MarketOpIr;
use scenario::{exchange, instruction, order};
use std::fs;

fn plan() -> DynamicPlan {
    let mut s = exchange();

    s.retention = Retention::Required { archive: vec![], trace: false };

    s.market.problems.push(scenario::system());
    instruction(&mut s, 2, 3, MarketOpIr::Solve { problem: 0 });

    for tick in [1, 5, 9] {
        instruction(&mut s, tick, 1, order(1, 0, 1, 100));
        instruction(&mut s, tick, 2, order(2, 1, 1, 100));
        instruction(&mut s, tick, 0, order(0, 2, 2, 100));
    }

    compile_scenario(s).unwrap()
}

fn rows(run: &Run<'_>) -> Vec<millrace::market::Trade> {
    run.trades().unwrap().collect::<std::io::Result<_>>().unwrap()
}

#[test]
fn old_cuts_replay_without_rewriting_later_rows_or_blocking_readers() {
    let plan = plan();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("archive");
    let mut full = Run::new(&plan).unwrap();
    let mut run = Run::new(&plan).unwrap();

    run.archive_trades(&root).unwrap();

    let mut cuts = Vec::new();
    let mut reader = None;

    for tick in [0, 1, 3, 5, 7, 9, 11] {
        full.advance(tick, &mut ()).unwrap();
        run.advance(tick, &mut ()).unwrap();

        assert_eq!(rows(&run), full.market().trades);
        assert_eq!(run.balances(), full.balances());
        assert_eq!(run.resources().locked, full.resources().locked);
        assert!(run.market().valid(&plan.market, run.resources()));
        assert_eq!(run.market().resident_count(), full.market().unsettled(0).count());

        for (i, &t) in full.market().trades.iter().enumerate() {
            assert_eq!(run.trade(i).unwrap(), Some(t));
        }

        if tick == 3 {
            reader = run.archived_settlements().unwrap();
        }

        cuts.push(run.checkpoint().unwrap());
    }

    let final_image = run.checkpoint().unwrap();
    let segment = root.join("venue-0.mrt");
    let saved = fs::read(&segment).unwrap();

    assert_eq!(full.market().trades.len(), 6);
    assert_eq!(reader.unwrap().collect::<std::io::Result<Vec<_>>>().unwrap().len(), 2);
    assert!(Run::restore_archived(&plan, &final_image, &root).is_err());
    drop(run);

    for cut in cuts {
        assert!(Run::restore(&plan, &cut).is_err());

        let mut replay = Run::restore_archived(&plan, &cut, &root).unwrap();

        assert_eq!(replay.checkpoint().unwrap(), cut);
        replay.advance(11, &mut ()).unwrap();
        assert_eq!(replay.checkpoint().unwrap(), final_image);
        assert_eq!(rows(&replay), full.market().trades);
        assert_eq!(fs::read(&segment).unwrap(), saved);
    }

    let mut corrupt = saved.clone();

    corrupt[45] ^= 1;
    fs::write(&segment, &corrupt).unwrap();

    let damaged = Run::restore_archived(&plan, &final_image, &root).unwrap();

    assert!(damaged.trade(0).is_err());
    assert!(damaged.trades().is_err());
    drop(damaged);

    fs::write(&segment, &saved[..saved.len() - 1]).unwrap();
    assert!(Run::restore_archived(&plan, &final_image, &root).is_err());
    fs::remove_file(&segment).unwrap();
    assert!(Run::restore_archived(&plan, &final_image, &root).is_err());
}

#[test]
fn failed_second_append_rolls_back_the_whole_clearing_then_reuses_the_matching_tail() {
    let plan = plan();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("archive");
    let mut run = Run::new(&plan).unwrap();

    run.archive_trades(&root).unwrap();
    run.advance(2, &mut ()).unwrap();

    assert_eq!(run.step(3, &mut ()).unwrap(), Progress::Prefix(3));

    let pending = run.checkpoint().unwrap();
    let path = root.join("venue-0.mrt");
    let header = fs::metadata(&path).unwrap().len() as usize;

    run.advance(3, &mut ()).unwrap();

    let paid = run.checkpoint().unwrap();
    let complete = fs::read(&path).unwrap();
    let first = header + (complete.len() - header) / 2;

    drop(run);

    // One complete append followed by a divergent second row must never
    // cause a partial economic commit or overwrite another branch.
    let mut divergent = complete[..first + 9].to_vec();

    divergent[first] ^= 1;
    fs::write(&path, &divergent).unwrap();

    let mut retry = Run::restore_archived(&plan, &pending, &root).unwrap();

    assert_eq!(retry.step(3, &mut ()).unwrap_err().fault, Fault::TradeArchive);
    assert_eq!(retry.checkpoint().unwrap(), pending);
    assert_eq!(retry.market().unsettled(0).count(), 2);
    assert_eq!(retry.resources().locked[0], 20);
    assert_eq!(fs::read(&path).unwrap(), divergent);
    drop(retry);

    // A real interrupted write leaves a prefix of the expected row.
    fs::write(&path, &complete[..first + 9]).unwrap();

    let mut recovered = Run::restore_archived(&plan, &pending, &root).unwrap();

    recovered.advance(3, &mut ()).unwrap();
    assert_eq!(recovered.checkpoint().unwrap(), paid);
    assert_eq!(fs::read(path).unwrap(), complete);
    assert_eq!(recovered.balances(), [9798, 100, 100, 2, 10000]);
}

#[test]
fn a_deferred_clearing_stays_live_across_restart() {
    let mut s = exchange();

    s.retention = Retention::Required { archive: vec![], trace: false };
    s.accounts[0].opening = 20;
    instruction(&mut s, 1, 1, order(1, 0, 1, 100));
    instruction(&mut s, 1, 0, order(0, 1, 1, 100));
    instruction(&mut s, 5, 3, MarketOpIr::Clear { venue: 0 });

    let plan = compile_scenario(s).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("archive");
    let mut run = Run::new(&plan).unwrap();

    run.archive_trades(&root).unwrap();
    run.advance(3, &mut ()).unwrap();

    let image = run.checkpoint().unwrap();

    drop(run);

    let mut run = Run::restore_archived(&plan, &image, &root).unwrap();

    run.advance(5, &mut ()).unwrap();
    assert_eq!(run.resources().locked[0], 10);
    assert_eq!(run.market().unsettled(0).count(), 1);
    assert_eq!(run.archived_settlements().unwrap().unwrap().count(), 0);
    assert!(run.trade(0).unwrap().unwrap().settled.is_none());
}

#[test]
fn settlement_order_across_venues_cannot_renumber_fills() {
    let mut s = exchange();

    s.retention = Retention::Required { archive: vec![], trace: false };
    s.market.venues[0].settlement_delay = 8;

    let mut venue = s.market.venues[0].clone();

    venue.clearing_route = 1;
    venue.settlement_delay = 1;
    s.market.venues.push(venue);

    let mut route = s.routes[0].clone();

    route.name = "FastClear".into();
    route.actions[0] = millrace::dynamics::EffectIr::Market(MarketOpIr::Clear { venue: 1 }).into();
    s.routes.push(route);

    for i in [0, 2] {
        let mut ticket = s.market.tickets[i];

        ticket.key += 20;
        ticket.venue = 1;
        s.market.tickets.push(ticket);
    }

    instruction(&mut s, 1, 1, order(1, 0, 1, 100));
    instruction(&mut s, 1, 0, order(0, 1, 1, 100));
    instruction(&mut s, 3, 2, order(6, 0, 1, 99));
    instruction(&mut s, 3, 0, order(5, 1, 1, 99));

    let plan = compile_scenario(s).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("archive");
    let mut run = Run::new(&plan).unwrap();

    run.archive_trades(&root).unwrap();
    run.advance(4, &mut ()).unwrap();
    assert_eq!(run.market().resident_count(), 1);
    assert_eq!(run.market().unsettled(0).next().unwrap().0, 0);
    assert_eq!(rows(&run)[1].settled.unwrap().tick, 4);
    assert_eq!(run.trade(1).unwrap().unwrap().price, 99);

    let cut = run.checkpoint().unwrap();

    drop(run);

    let mut restored = Run::restore_archived(&plan, &cut, &root).unwrap();

    restored.advance(9, &mut ()).unwrap();
    assert_eq!(restored.market().resident_count(), 0);

    let trades = rows(&restored);

    assert_eq!(trades[0].settled.unwrap().tick, 9);
    assert_eq!(trades[1].settled.unwrap().tick, 4);
}
