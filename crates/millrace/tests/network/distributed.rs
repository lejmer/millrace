use super::economy::{detailed, economy, stochastic};
use millrace::{
    dynamics::{Fault, Run, compile_scenario},
    network::Change,
    parallel::Compute,
    partitions::{Coordinator, Dependency, Limits, Receipt, execute},
};

const LIMITS: Limits = Limits {
    partitions: 8,
    dependencies: 16,
    cut_bytes: 1 << 20,
    message_bytes: 1 << 19,
    attempts: 2,
    steps: 1024,
};

#[test]
fn recover_cut_after_late_edge_loss_and_duplicate_replies() {
    let a = compile_scenario(economy(400, detailed())).unwrap();
    let b = compile_scenario(economy(400, stochastic())).unwrap();
    let plans = [&a, &b];
    let studies = plans.map(|p| (p, p.realisation));
    let mut group = Coordinator::new(&studies, LIMITS).unwrap();
    let work = |i, msg: &[u8]| execute(plans[i], &mut (), LIMITS, msg, || false).unwrap();
    let mut serial = plans.map(|p| Run::new(p).unwrap());

    group.begin(11).unwrap();

    let speculative = work(0, &group.dispatch(0, &[]).unwrap());

    assert_eq!(group.receive(&speculative).unwrap(), Receipt::Accepted);
    assert_eq!(group.publish(7), Err(Fault::Late));

    let edge = Dependency { producer: 0, consumer: 1, tick: 7 };

    let later = Dependency { tick: 12, ..edge };

    group.depend(later).unwrap();
    group.depend(edge).unwrap();
    group.depend(edge).unwrap();
    assert_eq!(group.begin(11), Err(Fault::Late));
    assert_eq!(group.receive(&speculative).unwrap(), Receipt::Stale);
    assert_eq!(group.tick(), 0);

    group.begin(7).unwrap();

    let lost = work(0, &group.dispatch(0, &[]).unwrap());
    let retry = work(0, &group.dispatch(0, &[]).unwrap());

    assert_eq!(group.dispatch(0, &[]), Err(Fault::Exhausted));
    assert_eq!(group.receive(&lost).unwrap(), Receipt::Stale);
    assert_eq!(group.receive(&retry).unwrap(), Receipt::Accepted);
    assert_eq!(group.receive(&retry).unwrap(), Receipt::Duplicate);
    assert_eq!(group.publish(7), Err(Fault::Unresolved));

    let interrupted = group.checkpoint().unwrap();
    let mut group = Coordinator::restore(&studies, LIMITS, &interrupted).unwrap();

    assert_eq!(group.barrier(), Some(edge));
    group.begin(7).unwrap();
    assert_eq!(group.receive(&retry).unwrap(), Receipt::Stale);

    let pool = Compute::new(2.try_into().unwrap()).unwrap();

    let mut messages = [
        group.dispatch(0, &[]).unwrap(),
        group.dispatch(1, &[]).unwrap(),
    ];

    pool.evaluate(&mut messages, |i, msg| *msg = work(i, msg));

    for reply in messages.iter().rev() {
        assert_eq!(group.receive(reply).unwrap(), Receipt::Accepted)
    }

    group.publish(7).unwrap();
    assert_eq!(group.publish(7), Err(Fault::Cancellation));
    assert_eq!(group.receive(&messages[0]).unwrap(), Receipt::Stale);

    for r in &mut serial {
        r.advance(7, &mut ()).unwrap()
    }

    let saved = group.checkpoint().unwrap();
    let mut group = Coordinator::restore(&studies, LIMITS, &saved).unwrap();

    assert_eq!(group.barrier(), Some(later));
    assert_eq!(group.exchanges().collect::<Vec<_>>(), [edge]);
    assert_eq!(group.read(0).unwrap().market().unsettled(0).count(), 1);

    let response = |qty| {
        if qty == 6 {
            vec![
                Change::Disconnect(102),
                Change::Retire(5),
                Change::Retire(6),
            ]
        } else {
            vec![]
        }
    };

    let actions = response(group.read(edge.producer).unwrap().market().trades[0].quantity);
    let expected = response(serial[0].market().trades[0].quantity);

    serial[1].edit(serial[1].sequence(), &expected).unwrap();
    group.begin(11).unwrap();

    for (i, r) in serial.iter_mut().enumerate() {
        let msg = group
            .dispatch(
                i,
                if i == edge.consumer {
                    &actions
                } else {
                    &[]
                },
            )
            .unwrap();

        let reply = work(i, &msg);

        assert_eq!(group.receive(&reply).unwrap(), Receipt::Accepted);
        r.advance(11, &mut ()).unwrap();
    }

    group.publish(11).unwrap();

    for (i, r) in serial.iter().enumerate() {
        let observed = group.read(i).unwrap();

        assert_eq!(observed.trace(), r.trace());
        assert_eq!(observed.market().unsettled(0).count(), 0);
        assert_eq!(observed.balances().iter().sum::<i64>(), 1270);
        assert_eq!(observed.checkpoint().unwrap(), r.checkpoint().unwrap());
    }

    assert_eq!(group.depend(edge), Err(Fault::Late));
}

#[test]
fn cancellations_limits_and_wrong_revisions_leave_no_partial_cut() {
    let plan = compile_scenario(economy(0, detailed())).unwrap();
    let studies = [(&plan, plan.realisation)];

    assert!(Coordinator::new(&studies, Limits { cut_bytes: 10, ..LIMITS }).is_err());

    let mut c = Coordinator::new(&studies, LIMITS).unwrap();

    c.begin(11).unwrap();

    let mut msg = c.dispatch(0, &[]).unwrap();
    let fail = |limits, cancel| execute(&plan, &mut (), limits, &msg, || cancel).unwrap_err().fault;

    assert_eq!(fail(Limits { steps: 1, ..LIMITS }, false), Fault::Exhausted);
    assert_eq!(fail(Limits { message_bytes: 50, ..LIMITS }, false), Fault::Exhausted);
    assert_eq!(fail(LIMITS, true), Fault::Cancellation);

    let mut different_clock = economy(400, detailed());

    different_clock.ticks_per_second = 2;

    let other_clock = compile_scenario(different_clock).unwrap();
    let mixed = [studies[0], (&other_clock, other_clock.realisation)];

    assert_eq!(Coordinator::new(&mixed, LIMITS).err().unwrap().fault, Fault::InvalidTime);

    let other = compile_scenario(economy(400, detailed())).unwrap();

    assert_eq!(
        execute(&other, &mut (), LIMITS, &msg, || false).unwrap_err().fault,
        Fault::Revision
    );

    assert_eq!(c.dispatch(0, &[Change::Disconnect(102)]), Err(Fault::Conflict));

    let reply = execute(&plan, &mut (), LIMITS, &msg, || false).unwrap();

    msg[55] ^= 1;

    assert_eq!(
        execute(&plan, &mut (), LIMITS, &msg, || false).unwrap_err().fault,
        Fault::Checkpoint
    );

    c.cancel();
    assert_eq!(c.receive(&reply).unwrap(), Receipt::Stale);
    assert_eq!(c.tick(), plan.start);

    let mut saved = c.checkpoint().unwrap();

    assert!(Coordinator::restore(&[(&other, other.realisation)], LIMITS, &saved).is_err());
    saved[1] ^= 1;
    assert!(Coordinator::restore(&studies, LIMITS, &saved).is_err());
}
