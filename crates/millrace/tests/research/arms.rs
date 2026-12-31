#[path = "../../examples/economy/scenario.rs"]
mod economy;

use super::interventions::*;
use millrace::dynamics::{Fault, Time, Value};
use millrace::network::{Measure, Response};

#[test]
fn deadline_policy_holds_and_adaptation_are_separate_arms() {
    let s = economy::economy(400, economy::detailed());

    let deadline = s
        .events
        .iter()
        .find(|e| s.routes[e.route as usize].name == "Demand")
        .unwrap()
        .id;

    let frozen = Arm {
        name: "early".into(),
        edits: vec![Edit::Deadline { event: deadline, occurred: 5, at: Time::new(5, 0) }],
        holds: vec![Target::Policy(2)],
        coupled: vec![],
        independent_group: None,
    };

    let mut adaptive = frozen.clone();

    adaptive.name = "adaptive".into();

    adaptive.edits.push(Edit::Respond {
        after: 4,
        policy: 2,
        response: Response::Threshold {
            minimum: 500,
            below: Value::Shares { asset: 1, units: 1 },
            otherwise: Value::Shares { asset: 1, units: 3 },
        },
    });

    adaptive.coupled.push(vec![Target::Deadline(deadline), Target::Policy(2)]);

    let prepare =
        |arms| Prepared::compile(s.clone(), arms, vec![4, 6, 7, 9, 11], vec![Measure::Stock(0), Measure::Cash(0)]);

    assert_eq!(prepare(vec![adaptive.clone()]).err().unwrap().fault, Fault::Conflict);
    adaptive.holds.clear();

    let mut undeclared = adaptive.clone();

    undeclared.coupled.clear();
    assert_eq!(prepare(vec![undeclared]).err().unwrap().fault, Fault::Conflict);

    let mut ambiguous = adaptive.clone();

    ambiguous.coupled.push(ambiguous.coupled[0].clone());
    assert_eq!(prepare(vec![ambiguous]).err().unwrap().fault, Fault::Conflict);

    let mut broken = frozen.clone();

    broken.coupled = adaptive.coupled.clone();
    assert_eq!(prepare(vec![broken]).err().unwrap().fault, Fault::Conflict);

    let study = prepare(vec![frozen, adaptive]).unwrap();
    let mut count = 0;

    study
        .evaluate(
            &[],
            |_| (),
            |c| {
                assert_eq!(c.baseline, &[0, 610, 0, 610, 6, 610, 6, 4, 0, 4]);

                let q = if count == 0 {
                    6
                } else {
                    3
                };

                assert_eq!(c.treatment[2], q);
                assert_eq!(c.treatment[9], 610 - 101 * q);
                assert_eq!(c.declaration.edits.len(), count + 1);
                assert!(c.first.is_some());
                assert_eq!(c.baseline_run.realisation(), c.treatment_run.realisation());
                assert_eq!(c.treatment_run.migrations().len(), count);
                count += 1;
            },
        )
        .unwrap();

    assert_eq!(count, 2);
}

#[test]
fn coupled_input_and_policy_changes_preserve_the_design() {
    let s = economy::economy(400, economy::coarse());

    let a = Arm {
        name: "credit".into(),
        edits: vec![
            Edit::Input {
                event: 1,
                value: Value::Money { unit: 0, minor: 0 },
            },
            Edit::Respond {
                after: 4,
                policy: 2,
                response: economy::stochastic(),
            },
            Edit::Respond { after: 7, policy: 2, response: economy::coarse() },
        ],
        holds: vec![Target::Fee(0)],
        coupled: vec![vec![Target::Input(1), Target::Policy(2)]],
        independent_group: Some(32),
    };

    let p = Prepared::compile(s, vec![a], vec![4, 7, 11], vec![Measure::Debt(0)]).unwrap();
    let mut activated = vec![];

    p.evaluate(
        &[],
        |plan| activated.push(plan.digest),
        |c| {
            assert_eq!(c.baseline, [400; 3]);
            assert_eq!(c.treatment, [0; 3]);
            assert_eq!(c.first.unwrap().baseline.unwrap().at.tick, 0);
            assert_eq!(c.treatment_run.realisation().group, 32);
            assert_eq!(c.treatment_run.migrations().len(), 2);
        },
    )
    .unwrap();

    assert_eq!(activated.len(), 4);
    assert_ne!(activated[1], activated[2]);
    assert_eq!(activated[1], activated[3]);

    // Same compiled revision, different private provider configuration.
    use millrace::dynamics::{Kernels, Ports};

    struct Adapter(u8);

    impl Kernels for Adapter {
        fn configuration(&self) -> [u8; 32] {
            [self.0; 32]
        }

        fn revision(&self) -> [u8; 32] {
            [0; 32]
        }

        fn evaluate(&mut self, _: u32, _: Ports<'_>, _: &mut Vec<Option<Value>>) -> Result<(), Fault> {
            Err(Fault::Kernel)
        }

        fn validate_post(&mut self, _: u32, _: Ports<'_>) -> Result<(), Fault> {
            Err(Fault::Kernel)
        }
    }

    let mut revision = 0;

    let result = p.evaluate(
        &[],
        |_| {
            revision += 1;

            Adapter(revision)
        },
        |_| panic!("incompatible arm was published"),
    );

    assert_eq!(result.unwrap_err().fault, Fault::Revision);
}

#[test]
fn shared_prefix_replays_once_and_late_switch_cannot_rewrite_an_order() {
    let s = economy::economy(400, economy::detailed());

    let arms = [4, 7].map(|after| Arm {
        name: after.to_string(),
        edits: vec![Edit::Respond { after, policy: 2, response: economy::stochastic() }],
        holds: vec![Target::Fee(0)],
        coupled: vec![],
        independent_group: None,
    });

    let p = Prepared::compile(s, arms.into(), vec![1, 4, 7, 9, 11], vec![Measure::SettledVolume(0)]).unwrap();
    let mut observed = vec![];

    p.evaluate(
        &[],
        |_| (),
        |c| {
            assert_eq!(c.reused_through, Some(4));
            assert_eq!(c.baseline, [0, 0, 0, 6, 6]);
            observed.push(c.treatment[4]);
        },
    )
    .unwrap();

    assert!(matches!(observed.as_slice(), [1..=2, 6]));
}

#[test]
fn identical_policies_share_plans_and_sampled_comparisons_need_no_trace() {
    let mut s = economy::economy(400, economy::detailed());

    s.retention = millrace::dynamics::Retention::Required { archive: vec![], trace: false };

    let arms = [4, 7].map(|after| Arm {
        name: after.to_string(),
        edits: vec![Edit::Respond { after, policy: 2, response: economy::stochastic() }],
        holds: vec![],
        coupled: vec![],
        independent_group: None,
    });

    let compile = |limit| {
        Prepared::compile_bounded(
            s.clone(),
            arms.clone().into(),
            vec![4, 7, 9, 11],
            vec![Measure::SettledVolume(0)],
            limit,
        )
    };

    assert_eq!(compile(1).err().unwrap().fault, Fault::Exhausted);

    let p = compile(2).unwrap();

    assert_eq!(p.distinct_plans(), 2);

    let mut count = 0;

    p.evaluate(
        &[],
        |_| (),
        |c| {
            assert!(!c.traced && c.first.is_none());

            if count == 0 {
                let d = c.first_measure.unwrap();

                assert_eq!((d.index, d.tick, d.baseline), (0, 9, 6));
                assert_eq!(d.treatment, c.treatment[2]);
            } else {
                assert!(c.first_measure.is_none());
            }

            count += 1;
        },
    )
    .unwrap();

    assert_eq!(count, 2);
}
