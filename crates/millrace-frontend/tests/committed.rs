use millrace::{
    dynamics::{Commit, Progress, Retention, Run},
    results,
};
use millrace_frontend::{Workspace, dynamics::Job};
use millrace_source::{SourceRevision, SourceSnapshot};

fn exercise(model: &str, job: &str, name: &str, through: u64) {
    for compact in [false, true] {
        let doc = SourceSnapshot::new(SourceRevision { file: 1, revision: 0 }, "scenario.mr", model).unwrap();
        let site = doc.span(0..6).unwrap();
        let workspace = Workspace::standard().update(doc).unwrap();
        let mut job: Job = serde_json::from_str(job).unwrap();

        if compact {
            job.scenario.retention = Retention::Required { archive: vec![], trace: false };
        }

        let sim = workspace.simulation(name, job, site).unwrap();
        let mut vm = sim.prepare().unwrap();
        let mut control = Run::new(&sim.plan).unwrap();

        control.advance(through, &mut vm).unwrap();

        let mut commit = Commit::new(true);
        let mut run = Run::new_with_commit(&sim.plan, &mut commit).unwrap();
        let mut records = vec![];
        let mut delivered = 0;

        loop {
            records.extend_from_slice(commit.records());
            delivered += commit.deliveries().len();

            if run.step_into(through, &mut vm, &mut commit).unwrap() == Progress::Complete {
                break;
            }
        }

        assert!(!records.is_empty() && delivered > 0);
        assert!(commit.records().is_empty());
        assert_eq!(run.checkpoint().unwrap(), control.checkpoint().unwrap());

        if compact {
            assert!(run.trace().is_empty());
        } else {
            assert_eq!(records, run.trace().iter().collect::<Vec<_>>());
        }

        if name == "circulation" {
            assert_eq!(delivered, 7300);
            assert_eq!(records.len(), 29200);
        }
    }
}

#[test]
fn same_facts_without_retained_history() {
    exercise(
        include_str!("../../../docs/language/examples/turns.mr"),
        include_str!("../../../examples/dynamics/turns.json"),
        "circulation",
        315359999,
    );

    exercise(
        include_str!("../../../examples/dynamics/funding.mr"),
        include_str!("../../../examples/dynamics/funding.json"),
        "funding",
        57720,
    );
}

#[test]
fn failed_obligation_publishes_no_rows() {
    let model = include_str!("../../../docs/language/examples/turns.mr")
        .replace("turn.payer == wallet", "turn.payer != wallet");

    let doc = SourceSnapshot::new(SourceRevision { file: 1, revision: 0 }, "scenario.mr", model).unwrap();
    let site = doc.span(0..6).unwrap();
    let workspace = Workspace::standard().update(doc).unwrap();
    let job = serde_json::from_str(include_str!("../../../examples/dynamics/turns.json")).unwrap();
    let sim = workspace.simulation("circulation", job, site).unwrap();
    let mut vm = sim.prepare().unwrap();
    let mut commit = Commit::new(true);
    let mut run = Run::new_with_commit(&sim.plan, &mut commit).unwrap();

    assert!(run.step_into(0, &mut vm, &mut commit).is_err());
    assert!(commit.records().is_empty() && commit.deliveries().is_empty());
    assert_eq!(run.sequence(), 0);
    assert!(!results::schemas().is_empty());
}
