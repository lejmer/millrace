use millrace::dynamics::{Commit, Outcome, Progress, Run};
use millrace::market::{Decision, Endpoint};
use millrace_frontend::{Workspace, dynamics::Job};
use millrace_source::{SourceRevision, SourceSnapshot};

const PROGRAM: &str = include_str!("../../../examples/dynamics/production.mr");
const JOB: &str = include_str!("../../../examples/dynamics/production.json");

#[test]
fn close_each_day_from_flows_and_replay_the_same_source() {
    let source = SourceSnapshot::new(SourceRevision { file: 1, revision: 0 }, "production.mr", PROGRAM).unwrap();
    let site = source.span(0..6).unwrap();
    let w = Workspace::standard().update(source).unwrap();

    for (ceiling, days) in [(200, 1), (300, 1), (600, 30)] {
        let mut job: Job = serde_json::from_str(JOB).unwrap();

        job.scenario.market.institutions.desks[0].ceiling = ceiling;

        for calendar in &mut job.scenario.calendars {
            calendar.dates = (0..days)
                .map(|d| millrace::dynamics::Date { midnight: 86400 * d, offsets: vec![0] })
                .collect();
        }

        let sim = w.simulation("production", job, site).unwrap();
        let p = &sim.plan;
        let mut run = Run::new(p).unwrap();
        let mut vm = sim.prepare().unwrap();
        let mut commit = Commit::new(false);
        let mut balances = [0, 0, 100, 3000];
        let mut principal = 0;
        let mut bread = 0;

        for day in 1..=days {
            let end = day * 86400 - 1;
            let mut replay = Run::restore(p, &run.checkpoint().unwrap()).unwrap();
            let mut issued = 0;
            let mut consumed = 0;

            while run.step_into(end, &mut vm, &mut commit).unwrap() != Progress::Complete {
                for record in commit.records() {
                    let (from, to, amount) = match record.outcome {
                        Outcome::Payment { from, to, amount, accepted: true } => (from as usize, to as usize, amount),
                        Outcome::Market(i) => {
                            let Decision::Institution(r) = commit.event(i).unwrap().decision else {
                                panic!()
                            };

                            if !r.accepted {
                                continue;
                            }

                            match r.endpoint {
                                Endpoint::Borrow(_) => {
                                    principal += r.amount;

                                    (3, 0, r.amount)
                                }
                                Endpoint::RepayAvailable(_) => {
                                    principal -= r.amount;

                                    (0, 3, r.amount)
                                }
                                Endpoint::Hire(_) => {
                                    issued += r.quantity;
                                    bread += r.quantity;

                                    (0, 1, r.amount)
                                }
                                Endpoint::Purchase(_) => {
                                    consumed += r.quantity;
                                    bread -= r.quantity;

                                    (1, 0, r.amount)
                                }
                                _ => panic!(),
                            }
                        }
                        _ => continue,
                    };

                    balances[from] -= amount;
                    balances[to] += amount;
                }

                assert_eq!(balances, run.balances());
                assert_eq!(balances.iter().sum::<i64>(), 3100);
                assert_eq!(run.resources().supply, [bread]);
                assert_eq!(run.market().registers.as_ref().unwrap().lines[0].outstanding, principal);
                assert!(run.market().valid(&p.market, run.resources()));
                assert!(run.resources().valid(p, run.balances(), run.posted()));
            }

            if ceiling == 200 {
                assert_eq!((balances, issued, consumed, principal), ([0, 100, 0, 3000], 0, 0, 0));
            } else {
                assert_eq!((balances, issued, consumed, principal), ([100, 0, 100, 2900], 4, 4, 100));
            }

            let flows = run.stock_flow(0, &[0]).unwrap();

            assert_eq!(flows.produced, i128::from(day) * i128::from(issued));
            assert_eq!(flows.consumed, flows.produced);
            assert_eq!(flows.closing, 0);
            replay.advance(end, &mut sim.prepare().unwrap()).unwrap();
            assert_eq!(replay.checkpoint().unwrap(), run.checkpoint().unwrap());
        }
    }
}

#[test]
fn the_same_bulletin_arrives_at_two_different_instants() {
    use millrace::dynamics::{Delivery, Time};

    let source = SourceSnapshot::new(SourceRevision { file: 1, revision: 0 }, "production.mr", PROGRAM).unwrap();
    let site = source.span(0..6).unwrap();
    let w = Workspace::standard().update(source).unwrap();
    let mut job: Job = serde_json::from_str(JOB).unwrap();
    let tick = 7 * 3600 + 50 * 60;

    job.scenario.events.push(Delivery {
        id: 1,
        route: 10,
        at: Time::new(tick, 0),
        occurred: tick,
        occurrence: 1,
        revision: 1,
        fields: Default::default(),
        precedence: None,
    });

    let sim = w.simulation("production", job, site).unwrap();
    let mut r = Run::new(&sim.plan).unwrap();
    let mut vm = sim.prepare().unwrap();

    r.advance(8 * 3600, &mut vm).unwrap();
    assert_eq!(r.resources().supply, [2]);
    assert!(r.inbox(1, 10).is_err());
    r.advance(tick + 1799, &mut vm).unwrap();
    assert!(r.inbox(1, 11).unwrap().is_empty());
    r.advance(tick + 1800, &mut vm).unwrap();
    assert_eq!(r.inbox(1, 11).unwrap().len(), 1);
    r.advance(86399, &mut vm).unwrap();
    assert_eq!(r.market().registers.as_ref().unwrap().production[0].sold, 2);
    assert_eq!(r.balances(), [100, 200, 100, 2700]);
}

#[test]
fn written_order_commands_have_the_same_fill_and_delivery_contract() {
    let text = include_str!("../../../examples/markets/quotes.mr");
    let source = SourceSnapshot::new(SourceRevision { file: 1, revision: 0 }, "quotes.mr", text).unwrap();
    let site = source.span(0..6).unwrap();
    let w = Workspace::standard().update(source).unwrap();
    let job: Job = serde_json::from_str(include_str!("../../../examples/markets/quotes.json")).unwrap();
    let sim = w.simulation("quotes", job, site).unwrap();
    let mut r = Run::new(&sim.plan).unwrap();
    let mut vm = sim.prepare().unwrap();

    r.advance(60_000_000, &mut vm).unwrap();
    assert_eq!(r.market().registers.as_ref().unwrap().volume, [3]);
    assert_eq!(r.market().trades[0].amount, 30006);

    let mut replay = Run::restore(&sim.plan, &r.checkpoint().unwrap()).unwrap();

    r.advance(60_001_000, &mut vm).unwrap();
    replay.advance(60_001_000, &mut sim.prepare().unwrap()).unwrap();
    assert_eq!(r.checkpoint().unwrap(), replay.checkpoint().unwrap());
    assert_eq!(r.balances(), [1030006, 469994, 0, 0]);
}
