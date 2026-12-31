//! Replay the sources of the written policy study alongside a simulated
//! asset. All decisions use committed state at the same physical time.
use millrace::{
    dynamics::{
        Coupling, Driver, Dynamics, EffectIr, Integral, Kind, Law, Method, Process, ReadIr, RouteIr, Run, ScenarioIr,
        State, Time, Value,
    },
    hybrid::{Feed, Field, compile},
};
use millrace_data::{Fact, Snapshot, Source};
use millrace_frontend::Workspace;
use millrace_host::empirical;
use millrace_model_ir::{data::Role, study::Producer};
use millrace_source::{SourceRevision, SourceSnapshot};
use millrace_symbols::time::Frequency;
use std::path::Path;

const DAY: u64 = 86_400;
const YEAR: f64 = 365. * DAY as f64;

fn public(_: Source, fact: Fact) -> Option<Time> {
    Some(fact.available)
}

struct Bulletin {
    snapshot: Snapshot,
    fields: [Field; 1],
    frequency: Frequency,
}

impl Bulletin {
    fn feed(&self, route: usize) -> Feed<'_> {
        Feed {
            snapshot: &self.snapshot,
            fields: &self.fields,
            frequency: self.frequency,
            access: &public,
            authority: [1; 32],
            route,
            entity: 0,
            events: 0..74 * DAY,
            deliveries: Time::new(0, 0)..Time::new(74 * DAY, 0),
        }
    }
}

fn sources() -> [Bulletin; 2] {
    let source = SourceSnapshot::new(
        SourceRevision { file: 1, revision: 0 },
        "releases.mr",
        include_str!("../../../examples/empirical/releases.mr"),
    )
    .unwrap();

    let workspace = Workspace::standard().update(source).unwrap();

    let study = workspace
        .study("empirical.releases", "March", &|| false)
        .unwrap()
        .unwrap()
        .unwrap();

    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/empirical");

    ["rates", "releases"].map(|name| {
        let binding = study
            .study
            .producers
            .values()
            .find_map(|(p, _)| match p {
                Producer::Observation { query, .. } if &*query.source.name == name => Some(&query.source),
                _ => None,
            })
            .unwrap();

        let field = binding
            .columns
            .iter()
            .find_map(|c| match c.role {
                Role::Value(column) if &*c.name == "bps" => {
                    Some(Field { column, ty: c.ty.clone(), approximate: false })
                }
                _ => None,
            })
            .unwrap();

        Bulletin {
            snapshot: empirical::load(&root, binding, &|| false).unwrap(),
            fields: [field],
            frequency: binding.frequency,
        }
    })
}

fn route(name: &str, slot: usize) -> RouteIr {
    RouteIr {
        name: name.into(),
        event: name.into(),
        source: 0,
        recipient: 0,
        validity: None,
        ordered: false,
        fields: vec![Kind::Int],
        call: None,
        actions: vec![
            EffectIr::Next { slot, value: ReadIr::Field(0) }.into(),
            EffectIr::Next {
                slot: slot + 2,
                value: ReadIr::Literal(Value::Bool(true)),
            }
            .into(),
        ],
    }
}

fn scenario() -> ScenarioIr {
    // A Gaussian log return with zero mean under the historical law.
    // The policy gap is a reportable covariate and does not set the drift.
    let asset = Process {
        key: 1,
        owner: 0,
        initial: 0.,
        dynamics: Dynamics::Levy {
            drift: 0.,
            volatility: 0.20 / YEAR.sqrt(),
            cutoff: 0.,
            small_variance: 0.,
            gaussian_tail: false,
        },
        method: Method::Increments,
        driver: Some(0),
        integral: Integral::Pathwise,
        clock: None,
        tolerance: 1e-8,
        max_step: DAY,
        guard: None,
        jumps: vec![],
        links: vec![],
    };

    let driver = Driver {
        scope: 0,
        owner: 0,
        key: 1,
        name: "asset".into(),
        version: 1,
        law: Law::Levy,
        coupling: Coupling::Independent,
    };

    let state = |name: &str, initial| State { owner: 0, name: name.into(), initial };

    ScenarioIr {
        actors: vec!["Desk".into()],
        ticks_per_second: 1,
        batch_limit: 16,
        work_limit: 10_000,
        routes: vec![route("Policy", 0), route("Inflation", 1)],
        processes: vec![asset],
        drivers: vec![driver],
        state: vec![
            state("policy", Value::Int(0)),
            state("inflation", Value::Int(0)),
            state("has_policy", Value::Bool(false)),
            state("has_inflation", Value::Bool(false)),
        ],
        ..Default::default()
    }
}

fn decide(run: &mut Run<'_>, day: u64) -> (Option<i64>, f64) {
    run.advance(day * DAY, &mut ()).unwrap();

    let gap = match run.state() {
        [
            Value::Int(rate),
            Value::Int(release),
            Value::Bool(true),
            Value::Bool(true),
        ] => Some(rate - release),
        _ => None,
    };

    let spot = 100. * run.process(0).unwrap().exp();

    (gap, spot)
}

fn main() {
    let [rates, releases] = sources();

    let plan = compile(scenario(), &[rates.feed(0), releases.feed(1)], 4, &|| false).unwrap();
    let mut run = Run::new(&plan).unwrap();
    let january = decide(&mut run, 30);
    let february = decide(&mut run, 50);
    let image = run.checkpoint().unwrap();
    let march = decide(&mut run, 73);

    assert_eq!([january.0, february.0, march.0], [None, Some(70), Some(115)]);

    let mut replay = Run::restore(&plan, &image).unwrap();

    assert_eq!(decide(&mut replay, 73), march);
    assert_eq!(run.checkpoint().unwrap(), replay.checkpoint().unwrap());

    for (date, (gap, spot)) in [("Jan 31", january), ("Feb 20", february), ("Mar 15", march)] {
        let spread = gap.map_or_else(|| "unpublished".to_owned(), |v| format!("{v} bp"));

        println!("{date}   asset {spot:>7.2}   policy gap {spread}");
    }
}

#[test]
fn same_decisions_after_restart() {
    main();
}
