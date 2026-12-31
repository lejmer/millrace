use super::discovery::{Discovery, Threshold};
use super::empirical::*;

fn data() -> Dataset {
    let observations = |offset: u64| {
        (1u64..=34)
            .map(|i| Observation {
                event: i * 3 + offset,
                available: i * 3 + offset,
                revision: 0,
                value: Some((i % 2) as i64),
            })
            .collect()
    };

    Dataset {
        adapter: 1,
        independent_holdout: true,
        vintage: "rev1".into(),
        population: "funds".into(),
        predictor: "credit".into(),
        outcome: "bid".into(),
        unit: "int".into(),
        horizon: 1,
        split: 9,
        as_of: 104,
        missing: Missing::Reject,
        decisions: (1u64..=34).map(|i| 3 * i).collect(),
        features: observations(0),
        labels: observations(1),
    }
}

const RULE: Threshold = Threshold { cut: 1, high: true };

#[test]
fn imported_disclosure_can_only_weaken_an_existing_local_classification() {
    use exposure::{Disclosure, Registration, Reservation};

    let dir = tempfile::tempdir().unwrap();
    let d = data();

    let reg = Registration {
        series: "one".into(),
        protocol: "fixed".into(),
        authority: "fixture".into(),
    };

    let attempt = |reused| {
        Reservation {
            observer: 0,
            request: [1; 32],
            reused,
            stop: &|| false,
        }
        .commit(dir.path(), &reg, &d, &Default::default())
        .unwrap()
    };

    assert_eq!(attempt(false), Disclosure::Registered);
    assert_eq!(attempt(true), Disclosure::Reused);
    assert_eq!(attempt(false), Disclosure::Reused);
    assert_eq!(attempt(true), Disclosure::Reused);

    let path = dir.path().read_dir().unwrap().next().unwrap().unwrap().path();

    assert_eq!(path.metadata().unwrap().len(), 2 * (81 + 8 * d.decisions.len() as u64));
}

#[test]
fn history_cancellation_and_changed_outcomes_cannot_commit_a_retry() {
    use exposure::{Disclosure, Registration, Reservation, reserve};
    use std::io::ErrorKind;
    use std::sync::atomic::{AtomicUsize, Ordering};

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut d = data();

    d.decisions = (0..4096).collect();

    let reg = Registration {
        series: "one".into(),
        protocol: "fixed".into(),
        authority: "fixture".into(),
    };

    assert_eq!(reserve(root, &reg, &d, 0, [1; 32]).unwrap(), Disclosure::Registered);

    let path = root.read_dir().unwrap().next().unwrap().unwrap().path();
    let bytes = std::fs::read(&path).unwrap();
    let calls = AtomicUsize::new(0);
    let cancel = || calls.fetch_add(1, Ordering::Relaxed) >= 5;

    let attempted = Reservation {
        request: [2; 32],
        observer: 0,
        reused: false,
        stop: &cancel,
    };

    let attempt = || attempted.commit(root, &reg, &d, &Default::default());

    assert_eq!(attempt().unwrap_err().kind(), ErrorKind::Interrupted);

    calls.store(0, Ordering::Relaxed);

    let lock = std::fs::File::open(&path).unwrap();

    lock.lock().unwrap();
    assert_eq!(attempt().unwrap_err().kind(), ErrorKind::Interrupted);
    drop(lock);

    d.horizon += 1;
    assert_eq!(reserve(root, &reg, &d, 0, [1; 32]).unwrap_err().kind(), ErrorKind::InvalidData);
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    assert_eq!(reserve(root, &reg, &d, 0, [2; 32]).unwrap(), Disclosure::Reused);
}

#[test]
fn joins_detect_future_predictors_revisions_and_training_label_leakage() {
    let evaluate = |d: &Dataset| d.evaluate(RULE, &[0, 1], 2, 0.05);
    let mut d = data();

    d.features.push(Observation {
        event: 9,
        available: 11,
        revision: 1,
        value: Some(0),
    });

    let r = evaluate(&d).unwrap();

    assert_eq!(r.holdout[0].feature.revision, 0);
    assert_eq!(r.misses, 0);
    d.features[2].available = 10;
    assert_eq!(evaluate(&d).unwrap_err(), Failure::Future(9));
    d = data();
    d.labels[1].available = 9;
    assert_eq!(evaluate(&d).unwrap_err(), Failure::Future(7));
    d = data();
    d.features[2].value = None;
    assert_eq!(evaluate(&d).unwrap_err(), Failure::Missing(9));
    d.missing = Missing::Exclude;
    assert_eq!(evaluate(&d).unwrap().excluded, [9]);
    d.labels[3].value = Some(1);

    let r = evaluate(&d).unwrap();

    assert!(r.refuted);
    assert_eq!(r.misses, 1);
}

#[test]
fn family_size_changes_evidence_without_changing_the_sample() {
    let d = data();
    let score = |n| d.evaluate(RULE, &[0, 1], n, 0.05).unwrap();

    assert!(score(1).beats_null);
    assert!(!score(200).beats_null);
    assert_eq!(score(1).gain, score(200).gain);

    assert_eq!(
        d.evaluate(Threshold { high: false, ..RULE }, &[0, 1], 1, 0.05).unwrap().misses,
        32
    );
}

#[test]
fn specialised_plan_hints_are_refuted_by_original_semantics() {
    let mut stream = Discovery::new(vec![(0, false), (1, true), (2, true)], 6).unwrap();

    stream.hint(Threshold { cut: 2, high: true }).unwrap();
    assert_eq!(stream.attempts()[0].witness, Some((1, true)));
    stream.advance(4, &|| true).unwrap();
    assert_eq!(stream.attempts().len(), 1);
    stream.advance(1, &|| false).unwrap();
    assert!(!stream.complete());
    stream.advance(10, &|| false).unwrap();
    assert!(stream.complete());
    assert_eq!(stream.duplicates(), 1);
    assert_eq!(stream.ranked()[0].mechanism, RULE);
}

#[test]
fn dependence_requires_a_declared_sampling_assumption() {
    let mut d = data();

    d.independent_holdout = false;

    let score = d.evaluate(RULE, &[0, 1], 1, 0.05).unwrap();

    assert!(score.radius.is_none());
    assert!(!score.beats_null);
    assert_eq!(score.gain, 0.5);
}

#[test]
fn overlapping_holdout_windows_and_cross_split_training_are_rejected() {
    let mut d = data();

    d.horizon = 4;
    d.as_of = 110;
    d.missing = Missing::Exclude;

    let evaluate = |d: &Dataset| d.evaluate(RULE, &[0, 1], 2, 0.05);

    assert_eq!(evaluate(&d).unwrap_err(), Failure::Future(10));

    d.decisions.remove(1);
    assert_eq!(evaluate(&d).unwrap_err(), Failure::Dependence);
}

#[test]
fn independent_blocks_preserve_loss_and_charge_within_block_dependence() {
    let mut d = data();
    let independent = d.evaluate(RULE, &[0, 1], 1, 0.05).unwrap();
    let score = |d: &Dataset, starts: &[u64]| d.evaluate_with_blocks(RULE, &[0, 1], 1, 0.05, Some(starts));

    assert_eq!(score(&d, &[9, 57]).unwrap_err(), Failure::Dependence);
    d.independent_holdout = false;

    let paired = score(&d, &[9, 57]).unwrap();

    assert_eq!(paired.gain, independent.gain);
    assert_eq!(paired.effective_sample_size, Some(2.));
    assert_eq!(paired.radius.unwrap(), 4. * independent.radius.unwrap());
    assert!(independent.beats_null && !paired.beats_null);

    let skewed = score(&d, &[9, 12]).unwrap();

    assert_eq!(skewed.effective_sample_size, Some(1024. / 962.));
    assert_eq!(score(&d, &d.decisions[2..]).unwrap().radius, independent.radius);

    for starts in [vec![], vec![12], vec![9, 9], vec![9, 11], vec![9, 105]] {
        assert_eq!(score(&d, &starts).unwrap_err(), Failure::Dependence);
    }
}

#[test]
fn discovery_cursor_restores_interleaved_hints_and_attempt_order() {
    let points = vec![(0, false), (1, true), (2, true)];
    let mut d = Discovery::new(points.clone(), 8).unwrap();

    d.hint(RULE).unwrap();
    d.advance(3, &|| false).unwrap();
    d.hint(Threshold { high: false, cut: 5 }).unwrap();
    d.hint(RULE).unwrap();

    let mut bytes = d.checkpoint([9; 32]);
    let mut restored = Discovery::restore(points.clone(), 8, [9; 32], &bytes).unwrap();

    assert_eq!(restored.attempts(), d.attempts());
    assert_eq!(restored.duplicates(), d.duplicates());
    d.advance(10, &|| false).unwrap();
    restored.advance(10, &|| false).unwrap();
    assert_eq!(restored.ranked(), d.ranked());
    assert!(Discovery::restore(points.clone(), 8, [7; 32], &bytes).is_none());
    bytes[0] ^= 1;
    assert!(Discovery::restore(points, 8, [9; 32], &bytes).is_none());
}

#[test]
fn overlapping_labels_require_membership_in_the_same_block() {
    let mut d = data();

    d.independent_holdout = false;
    d.horizon = 4;
    d.decisions = vec![3, 9, 12, 21, 24];

    let evaluate = |starts: &[u64]| d.evaluate_with_blocks(RULE, &[0, 1], 1, 0.05, Some(starts));

    assert_eq!(evaluate(&[9, 21]).unwrap().effective_sample_size, Some(2.));
    assert_eq!(evaluate(&[9, 12]).unwrap_err(), Failure::Dependence);
}

#[test]
fn planned_looks_charge_the_entire_family_and_stop_without_using_later_losses() {
    let mut d = data();

    // All holdout labels are positive and the training majority is negative.
    for feature in &mut d.features {
        feature.value = Some(1);
    }

    for label in &mut d.labels {
        label.value = Some(i64::from(label.event >= d.split));
    }

    d.labels.last_mut().unwrap().value = None;

    let score = d.evaluate_plan(RULE, &[0, 1], 2, 0.05, None, &[5, 16, 32]).unwrap();

    assert_eq!(score.family, 6);
    assert_eq!(score.holdout.len(), 16);
    assert_eq!(score.looks.len(), 2);
    assert!(score.looks[0].radius > 1.);
    assert!((score.radius.unwrap() - (120_f64.ln() / 8.).sqrt()).abs() < 1e-14);

    d.independent_holdout = false;

    assert_eq!(
        d.evaluate_plan(RULE, &[0, 1], 2, 0.05, Some(&[9, 57]), &[5, 32]).unwrap_err(),
        Failure::Dependence,
    );
}
