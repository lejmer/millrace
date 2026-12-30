use millrace::dynamics::{Run, Value};
use millrace_frontend::{
    Workspace,
    dynamics::{Job, Simulation},
};
use millrace_source::{SourceRevision, SourceSnapshot};

const SOURCE: &str = include_str!("../../../docs/language/examples/population.mr");
const JOB: &str = include_str!("../../../examples/dynamics/population.json");

fn compile(source: &str, job: Job) -> Result<Simulation, millrace_diagnostics::Issue> {
    let doc = SourceSnapshot::new(SourceRevision { file: 1, revision: 0 }, "population.mr", source).unwrap();
    let site = doc.span(0..6).unwrap();
    let w = Workspace::standard().update(doc).unwrap();

    w.simulation("workforce", job, site)
}

fn job() -> Job {
    serde_json::from_str(JOB).unwrap()
}

#[test]
fn shared_dispatch() {
    let sim = compile(SOURCE, job()).unwrap();
    let p = &sim.plan;

    assert_eq!(p.actor_ids.len(), 13);

    let mut vm = sim.prepare().unwrap();
    let mut run = Run::new(p).unwrap();

    run.advance(0, &mut vm).unwrap();
    assert_eq!(run.state().len(), 24);

    for i in 0..12 {
        assert_eq!(run.state()[i], run.state()[12 + i]);
        assert!(matches!(run.state()[i], Value::Int(8..=12)));
    }
}

fn roster(keys: &[u64]) -> Job {
    let mut j = job();

    j.economy.as_mut().unwrap().rosters.insert("workers".into(), keys.to_vec());

    j
}

#[test]
fn empty_and_singleton_match_scalar_execution() {
    let empty = compile(&SOURCE.replace("count 12", "count 0"), job()).unwrap();
    let mut run = Run::new(&empty.plan).unwrap();

    run.advance(0, &mut empty.prepare().unwrap()).unwrap();
    assert!(run.state().is_empty());
    assert_eq!(run.trace().len(), 1);

    let one = compile(&SOURCE.replace("count 12", "count 1"), job()).unwrap();
    let scalar = compile(&SOURCE.replace("pop workers", "actor workers").replace(" count 12", ""), job()).unwrap();
    let mut reference = Run::new(&scalar.plan).unwrap();
    let mut actual = Run::new(&one.plan).unwrap();

    reference.advance(0, &mut scalar.prepare().unwrap()).unwrap();
    actual.advance(0, &mut one.prepare().unwrap()).unwrap();
    assert_eq!(reference.state(), actual.state());

    assert_eq!(
        reference.trace().iter().collect::<Vec<_>>(),
        actual.trace().iter().collect::<Vec<_>>()
    );
}

#[test]
fn keyed_replay_survives_repacking_and_new_members() {
    let source = SOURCE.replace("count 12", "count 3").replace("0.75", "1.0");
    let keys = [u64::MAX, 25, 300];
    let a = compile(&source, roster(&keys)).unwrap();
    let b = compile(&source, roster(&[300, 25, u64::MAX])).unwrap();

    let extended = source
        .replace("count 3", "count 4")
        .replace(
            "actor factory: Factory;",
            "actor factory: Factory; actor another: Worker(limit = 4);",
        )
        .replace(
            "link announce:",
            "link other: another.schedule.assign -> another.clock.shift;
            link other_report: another.clock.report -> factory.office.submitted;
            link announce:",
        );

    let c = compile(&extended, roster(&[300, 25, 2, u64::MAX])).unwrap();

    assert_eq!(a.plan.digest, b.plan.digest);
    assert_eq!(a.plan.routes.len(), b.plan.routes.len());

    for i in 0..3 {
        let (owner, _, v) = a.plan.state_info(i + 3);

        let (other, _, w) = c.plan.state_info(c.plan.state_len() as u32 - 3 + i);

        assert_eq!(a.plan.actor_info(owner), c.plan.actor_info(other));
        assert_eq!(a.plan.actor_ids[owner as usize], c.plan.actor_ids[other as usize]);
        assert_eq!(v, w);
    }

    let mut vm = a.prepare().unwrap();
    let mut run = Run::new(&a.plan).unwrap();

    run.step(0, &mut vm).unwrap();

    let bytes = run.checkpoint().unwrap();

    assert!(Run::restore(&c.plan, &bytes).is_err());

    let mut resumed = Run::restore(&b.plan, &bytes).unwrap();

    run.advance(0, &mut vm).unwrap();
    resumed.advance(0, &mut b.prepare().unwrap()).unwrap();
    assert_eq!(run.checkpoint().unwrap(), resumed.checkpoint().unwrap());
}

#[test]
fn rejects_bad_domains_joins_commands_and_draws() {
    let s = SOURCE.replace("count 12", "count 2");

    assert!(compile(&s, roster(&[1, 1])).is_err());
    assert!(compile(&s, roster(&[1])).is_err());

    for (from, to) in [
        ("count 2", "count -1"),
        ("out event ring", "out command ring"),
        ("send assign =", "send assign = Shift { duration = 1 }; send assign ="),
        (
            "link announce:",
            "link twice: workers.schedule.assign -> workers.clock.shift; link announce:",
        ),
        (
            "count 2;",
            "count 2; pop more: Worker(limit = 0) count 2;
            link invalid: workers.clock.report -> more.schedule.begin;
            link paired: more.schedule.assign -> more.clock.shift;
            link feedback: more.clock.report -> factory.office.submitted;",
        ),
        ("high = limit", "high = overtime"),
        ("low = 0", "low = 5"),
        ("0.75", "1.5"),
        ("independent", "shared demand"),
        (
            "count 2;",
            "count 0; link wrong: workers.schedule.assign -> factory.office.submitted;",
        ),
    ] {
        assert!(compile(&s.replace(from, to), job()).is_err(), "accepted {to}");
    }
}

#[test]
fn dependent_creation_and_distinct_targeted_ingress() {
    let source = SOURCE
        .replace("count 12", "count 2")
        .replace("start factory.bell.open = Shift { duration = 8 };", "")
        .replace("extra = if busy then overtime else 0", "extra = premium")
        .replace(
            "sample overtime:",
            "sample premium: int = pick(low = 0, high = overtime, p = 1.0) independent;\n    sample overtime:",
        )
        .replace("low = 0, high = limit", "low = 4, high = limit");

    let mut j = roster(&[95, 4]);

    for (i, key) in [95, 4].into_iter().enumerate() {
        j.economy.as_mut().unwrap().deliveries.push(
            serde_json::from_value(serde_json::json!({
                "id":i+1,"at":{"tick":1,"batch":0},"endpoint":"workers.schedule.begin","member":key,
                "event":"workforce.Shift","fields":{"duration":{"Int":i+8}}
            }))
            .unwrap(),
        );
    }

    let sim = compile(&source, j).unwrap();
    let mut run = Run::new(&sim.plan).unwrap();

    run.advance(1, &mut sim.prepare().unwrap()).unwrap();

    assert_eq!(
        run.state(),
        [
            Value::Int(13),
            Value::Int(12),
            Value::Int(13),
            Value::Int(12)
        ]
    );
}

const PAY: &str = r#"module workforce;
using std.finance;
using std.probability.bernoulli;
unit SEK: Currency(2);
event Pay { payer: Account<SEK>; payee: Account<SEK>; }
mechanism Charge {
    in wallet: Account<SEK>;
    param charge: Money<SEK>;
    out balance: Money<SEK> = posted(wallet);
    on fee: Pay requires(fee.payer == wallet, balance >= charge) {
        transfer(from = fee.payer, to = fee.payee, amount = charge);
    }
}
actor Client {
    sample wealthy: bool = bernoulli(p = 0.5) independent;
    res cash: Account<SEK> = account(opening = if wealthy then 5 else 2);
    role pay: Charge(wallet = cash, charge = 1);
}
actor Bank { res cash: Account<SEK> = account(opening = 0); }
scenario Shifts {
    actor bank: Bank;
    pop clients: Client count 20;
    start clients.pay.fee = Pay { payer = clients.cash, payee = bank.cash };
}"#;

fn fees(max: i64) -> Job {
    let mut j = job();

    j.economy.as_mut().unwrap().provider = Some(
        serde_json::from_value(serde_json::json!({
            "name":"std.finance.Account","version":1,"scope":1,"issues":[
              {"resource":"bank.cash","serial":1,"unit":"workforce.SEK","from":0,"until":500,"opening":0},
              {"resource":"clients.cash","serial":2,"unit":"workforce.SEK","from":0,"until":500,"max_opening":max}
            ]
        }))
        .unwrap(),
    );

    j
}

#[test]
fn keyed_grants_and_handles_authorize_only_the_members_own_payment() {
    let sim = compile(PAY, fees(500)).unwrap();
    let mut run = Run::new(&sim.plan).unwrap();
    let before = run.balances().to_vec();

    assert!(before.contains(&200) && before.contains(&500));
    run.advance(0, &mut sim.prepare().unwrap()).unwrap();
    assert_eq!(run.balances()[0], 2000);

    for (i, &opening) in before.iter().enumerate().skip(1) {
        assert_eq!(run.balances()[i], opening - 100);
        assert!(run.inbox(i as u32, (i - 1) as u32).is_ok());
        assert!(run.inbox(0, (i - 1) as u32).is_err());
    }

    assert!(compile(PAY, fees(499)).is_err());

    let forged = PAY
        .replace("payer = clients.cash", "payer = bank.cash")
        .replace("fee.payer == wallet, ", "");

    let sim = compile(&forged, fees(500)).unwrap();
    let mut run = Run::new(&sim.plan).unwrap();

    assert!(run.advance(0, &mut sim.prepare().unwrap()).is_err());
    assert_eq!(run.balances(), before);
    assert!(run.trace().is_empty());
}

#[test]
fn shared_innovations_and_replication_are_pinned_to_creation() {
    let source = SOURCE.replace("independent;", "shared shift_length;").replace("0.75", "1.0");
    let sim = compile(&source, job()).unwrap();
    let mut run = Run::new(&sim.plan).unwrap();

    run.advance(0, &mut sim.prepare().unwrap()).unwrap();
    assert!(run.state().iter().all(|&v| v == run.state()[0]));

    let mut other = sim.plan.realisation;

    other.replicate += 1;
    assert!(Run::replicate(&sim.plan, &[], other).is_err());

    let mut j = job();

    j.scenario.realisation = other;
    assert_ne!(sim.plan.digest, compile(&source, j).unwrap().plan.digest);
}

#[test]
fn empty_population_still_checks_law_domains_and_topology() {
    for source in [
        SOURCE.replace("0.75", "1.25"),
        SOURCE.replace("high = limit", "high = -1"),
        SOURCE.replace("workers.clock.shift", "workers.clock.unknown"),
    ] {
        let text = source.replace("count 12", "count 0");
        let doc = SourceSnapshot::new(SourceRevision { file: 1, revision: 0 }, "population.mr", text).unwrap();
        let w = Workspace::standard().update(doc).unwrap();

        assert!(w.diagnostics(1, &|| false).unwrap().has_errors());
    }
}

#[test]
fn compact_history_retains_only_selected_family_routes() {
    use millrace::dynamics::Retention;

    let mut j = job();

    j.scenario.retention = Retention::Required { archive: vec![5], trace: false };

    let sim = compile(SOURCE, j).unwrap();
    let p = &sim.plan;

    assert_eq!(p.history_len(), 12);

    let mut run = Run::new(p).unwrap();

    run.advance(0, &mut sim.prepare().unwrap()).unwrap();

    let image = run.checkpoint().unwrap();
    let restored = Run::restore(p, &image).unwrap();

    for i in 0..p.route_ids.len() as u32 {
        let route = p.route(i);
        let retained = usize::from(route.template == 5);

        assert_eq!(restored.retained_deliveries(i), Some(retained));

        if retained == 1 {
            assert_eq!(restored.inbox(route.recipient, i).unwrap().len(), 1);
        }
    }
}
