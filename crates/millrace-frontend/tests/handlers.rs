use millrace::dynamics::{Fault, Run, Time, Value};
use millrace_frontend::{
    Workspace,
    dynamics::{Job, Simulation},
};
use millrace_source::{SourceRevision, SourceSnapshot, SourceSpan};

const MODEL: &str = include_str!("../../../docs/language/examples/turns.mr");
const JOB: &str = include_str!("../../../examples/dynamics/turns.json");
const PAIR: &str = r#"module circulation;
event Ping { amount: int; }
event Pong { amount: int; }

mechanism Counter {
    state counter: int = 0;
    out event reply: Pong;
    on ping: Ping requires(ping.amount > 0) when (counter == 0) { ensures(counter == ping.amount) }
    {
        when (ping.amount > 0) {
            next counter = delta;
            def delta = ping.amount + counter;
            send reply = Pong { amount = delta };
        }
        when (ping.amount < 0) {
            when (1 / counter > 0) { next counter = -1; }
        }
    }

    on pong: Pong {
        next counter = counter + pong.amount;
    }
}

actor Node { role count: Counter; }
scenario Circulation {
    actor node: Node;
    link answer: node.count.reply -> node.count.pong;
    start node.count.ping = Ping { amount = 3 };
}
"#;

fn workspace(text: &str) -> (Workspace, SourceSpan) {
    let source = SourceSnapshot::new(SourceRevision { file: 1, revision: 0 }, "turns.mr", text).unwrap();
    let site = source.span(0..6).unwrap();

    (Workspace::standard().update(source).unwrap(), site)
}

fn job() -> Job {
    serde_json::from_str(JOB).unwrap()
}

fn pair(text: &str) -> Simulation {
    let (w, site) = workspace(text);

    let diagnostics = w.diagnostics(1, &|| false).unwrap();

    assert!(!diagnostics.has_errors(), "{:?}", diagnostics.iter().collect::<Vec<_>>());

    let mut j = job();

    j.economy.as_mut().unwrap().provider = None;

    w.simulation("circulation", j, site).unwrap()
}

#[test]
fn zero_delay_captures_guards_and_skips_dormant_demands() {
    let sim = pair(PAIR);
    let mut r = Run::new(&sim.plan).unwrap();
    let mut vm = sim.prepare().unwrap();

    r.step(0, &mut vm).unwrap();
    assert_eq!(r.last_batch(), Some(Time::new(0, 0)));
    assert_eq!(r.state(), [Value::Int(3)]);
    assert_eq!(r.pending(), 1);

    let mut resumed = Run::restore(&sim.plan, &r.checkpoint().unwrap()).unwrap();

    r.advance(0, &mut vm).unwrap();
    resumed.advance(0, &mut sim.prepare().unwrap()).unwrap();
    assert_eq!(r.state(), [Value::Int(6)]);
    assert_eq!(r.last_batch(), Some(Time::new(0, 1)));
    assert_eq!(r.checkpoint().unwrap(), resumed.checkpoint().unwrap());
}

#[test]
fn parallel_links_preserve_both_deliveries_and_rollback_the_conflict() {
    let sim = pair(&PAIR.replace("link answer:", "link also: node.count.reply -> node.count.pong; link answer:"));
    let mut r = Run::new(&sim.plan).unwrap();
    let mut vm = sim.prepare().unwrap();

    r.step(0, &mut vm).unwrap();
    assert_eq!(r.pending(), 2);

    let before = r.checkpoint().unwrap();

    assert_eq!(r.advance(0, &mut vm).unwrap_err().fault, Fault::Conflict);
    assert_eq!(r.checkpoint().unwrap(), before);
}

#[test]
fn linked_observation_is_visible_to_a_simultaneous_handler() {
    let source = PAIR
        .replace("state counter:", "obs latest: Pong; state counter:")
        .replace("counter + pong.amount", "counter + latest.amount")
        .replace(
            "link answer:",
            "link report: node.count.reply -> node.count.latest; link answer:",
        );

    let sim = pair(&source);
    let mut r = Run::new(&sim.plan).unwrap();

    r.advance(0, &mut sim.prepare().unwrap()).unwrap();
    assert_eq!(r.state(), [Value::Int(6)]);
    assert_eq!(r.last_batch(), Some(Time::new(0, 1)));
    assert_eq!(r.pending(), 0);
}

#[test]
fn instantaneous_loop_stops_at_the_batch_limit() {
    let (w, site) = workspace(&MODEL.replace(" delay 12 hours", ""));

    let sim = w.simulation("circulation", job(), site).unwrap();
    let mut r = Run::new(&sim.plan).unwrap();

    assert_eq!(r.advance(0, &mut sim.prepare().unwrap()).unwrap_err().fault, Fault::Feedback);
    assert_eq!(r.last_batch(), Some(Time::new(0, 15)));
    assert_eq!(r.state(), [Value::Int(8); 2]);
    assert_eq!(r.pending(), 1);
}

#[test]
fn failed_obligations_and_simultaneous_writes_rollback_the_whole_batch() {
    for (from, to, fault) in [
        ("counter == ping.amount", "counter != ping.amount", Fault::Invariant),
        ("requires(ping.amount > 0)", "requires(ping.amount < 0)", Fault::Invariant),
        ("when (ping.amount < 0)", "when (true)", Fault::Numerical),
        (
            "when (ping.amount < 0)",
            "when (true) {next counter = 0;} when (false)",
            Fault::Conflict,
        ),
    ] {
        let sim = pair(&PAIR.replace(from, to));
        let mut r = Run::new(&sim.plan).unwrap();
        let before = r.checkpoint().unwrap();

        assert_eq!(r.advance(0, &mut sim.prepare().unwrap()).unwrap_err().fault, fault);
        assert_eq!(r.checkpoint().unwrap(), before);
    }
}

#[test]
fn check_nominal_fields_direction_local_scope_and_unguarded_duplicates() {
    for (from, to) in [
        ("link answer: node.count.reply -> node.count.pong;", ""),
        ("reply -> node.count.pong", "reply -> node.count.ping"),
        ("reply -> node.count.pong", "pong -> node.count.reply"),
        ("node.count.ping = Ping", "node.count.ping = Pong"),
        (
            "node.count.ping = Ping",
            "node.count.ping = Ping { amount = 1 }; start node.count.ping = Ping",
        ),
        ("send reply = Pong", "send reply = Ping"),
        ("send reply = Pong", "send pong = Pong"),
        ("counter + pong.amount", "counter + ping.amount"),
        ("counter + pong.amount", "counter + delta"),
        ("counter + pong.amount", "0; next counter = 1"),
        ("counter + pong.amount", "true"),
        ("counter = -1", "counter = false"),
        ("counter + pong.amount", "counter + pong.amount; def bad = bad"),
        ("on pong: Pong", "on old: Ping; on pong: Pong"),
    ] {
        let (w, _) = workspace(&PAIR.replace(from, to));

        assert!(w.diagnostics(1, &|| false).unwrap().has_errors(), "accepted {to}");
    }
}

#[test]
fn dormant_observations_can_be_missing_and_active_ones_see_committed_envelopes() {
    let source = PAIR
        .replace("state counter:", "obs latest: Ping; state counter:")
        .replace("counter + pong.amount", "counter + latest.amount");

    let sim = pair(&source);
    let mut r = Run::new(&sim.plan).unwrap();
    let mut vm = sim.prepare().unwrap();

    r.step(0, &mut vm).unwrap();
    assert_eq!(r.advance(0, &mut vm).unwrap_err().fault, Fault::Missing);

    let sim = pair(&source.replace(
        "actor node: Node;",
        "actor node: Node; start node.count.latest = Ping { amount = 7 };",
    ));

    let mut r = Run::new(&sim.plan).unwrap();

    r.advance(0, &mut sim.prepare().unwrap()).unwrap();
    assert_eq!(r.state(), [Value::Int(10)]);
}

#[test]
fn rust_topology_replays_the_same_payments_and_checks_destinations() {
    use millrace_model_ir::economy::{Argument, LinkIr, StartIr};
    use millrace_symbols::Symbol;

    let (w, site) = workspace(MODEL);

    let query = w.economy("circulation", "Circulation", &|| false).unwrap().unwrap();
    let mut economy = query.as_ref().as_ref().unwrap().clone();

    let link = |sender: &str, recipient: &str| LinkIr {
        source: format!("{sender}.pay.handoff"),
        destination: format!("{recipient}.pay.turn"),
        delay: millrace_model_ir::dynamics::Duration::seconds(43200),
        site,
    };

    economy.links = [
        ("wage".into(), link("family", "firm")),
        ("spending".into(), link("firm", "family")),
    ]
    .into();

    let start = StartIr {
        event: Symbol::local("circulation", "Turn"),
        fields: [
            ("payee".into(), Argument::Handle("family.cash".into())),
            ("payer".into(), Argument::Handle("firm.cash".into())),
        ]
        .into(),
        site,
    };

    economy.starts = [("firm.pay.turn".into(), start)].into();

    let build = |e: &millrace_model_ir::economy::EconomyIr| {
        let j = job();

        w.simulate_economy(e, j.scenario, j.economy.unwrap(), site)
    };

    let execute = |sim: Simulation| {
        let mut r = Run::new(&sim.plan).unwrap();

        r.advance(315359999, &mut sim.prepare().unwrap()).unwrap();
        assert_eq!(r.balances(), [100, 900]);

        r.checkpoint().unwrap()
    };

    assert_eq!(
        execute(build(&economy).unwrap()),
        execute(w.simulation("circulation", job(), site).unwrap())
    );

    economy.links.get_mut("wage").unwrap().destination = "firm.pay.handoff".into();
    assert!(build(&economy).is_err());
}

#[test]
fn skipped_event_does_not_evaluate_fields_or_shift_later_results() {
    let source = MODEL.replace("next attempts", "when (false) { send handoff = turn; } next attempts");

    let (w, site) = workspace(&source);

    let sim = w.simulation("circulation", job(), site).unwrap();
    let mut r = Run::new(&sim.plan).unwrap();

    r.advance(43200, &mut sim.prepare().unwrap()).unwrap();
    assert_eq!(r.balances(), [200, 800]);
    assert_eq!(r.pending(), 1);
}

#[test]
fn payroll_runs_both_arms_and_refusal_from_a_single_start() {
    for (args, days, balances) in [
        ("regular = 4", 3650, [100, 900]),
        ("regular = 10", 3650, [800, 200]),
        ("regular = 4, reduced = 4", 1, [300, 700]),
    ] {
        let (w, site) = workspace(&MODEL.replace("regular = 4", args));

        let emitted = w.emit_economy("circulation", "Circulation").unwrap();

        let (w, _) = workspace(&emitted.text);

        let sim = w.simulation("circulation", job(), site).unwrap();
        let mut vm = sim.prepare().unwrap();
        let mut r = Run::new(&sim.plan).unwrap();

        r.advance(days * 86400 - 1, &mut vm).unwrap();
        assert_eq!(r.balances(), balances);
        assert_eq!(r.state(), [Value::Int(days as i64); 2]);
        assert_eq!(r.pending(), 1);
    }
}

#[test]
fn period_closes_after_all_same_tick_batches() {
    use millrace::{
        dynamics::{Commit, Progress},
        series::Plan,
    };

    let sim = pair(PAIR);

    let grid = Plan::bind(
        &sim.plan,
        serde_json::from_str(r#"{"period":1,"arm":"base","requests":[{"name":"counter","source":{"State":0}}]}"#)
            .unwrap(),
    )
    .unwrap();

    let mut r = Run::new(&sim.plan).unwrap();
    let mut vm = sim.prepare().unwrap();
    let mut reader = grid.stream(&r, false).unwrap();
    let mut c = Commit::new(false);
    let mut values = vec![];

    for i in 0..=2 {
        let status = r.step_into(0, &mut vm, &mut c).unwrap();

        reader
            .observe(&r, status, &c, &mut |s| {
                values.push(s.value);

                Ok::<_, ()>(())
            })
            .unwrap();

        if i == 0 {
            reader.finish(&mut r, &mut |_| Err(())).unwrap();
        }

        assert_eq!(values.is_empty(), status != Progress::Complete);
    }

    assert_eq!(values, [Some(Value::Int(6))]);
}

#[test]
fn handler_definition_contract_aborts_before_any_effect() {
    let source = PAIR.replace("def delta =", "def delta requires(ping.amount > 0) ensures(result < 3) =");
    let sim = pair(&source);
    let mut run = Run::new(&sim.plan).unwrap();
    let before = run.checkpoint().unwrap();

    assert!(run.step(0, &mut sim.prepare().unwrap()).is_err());
    assert_eq!(run.checkpoint().unwrap(), before);
}

#[test]
fn distant_constant_sampler_bounds_still_fail_at_compile_time() {
    use std::fmt::Write;

    let mut source =
        String::from("module probe;\n\nusing std.probability.uniform;\n\nfunc step0(x: int) -> int = x;\n");

    for i in 1..=64 {
        writeln!(source, "\nfunc step{i}(x: int) -> int = step{}(x = x);", i - 1).unwrap();
    }

    source.push_str(
        r#"
event Reading
{
    value: int;
}

mechanism Clock
{
    out event tick: Reading;

    at 18:00
    {
        sample y: int =
            uniform_int(
                low = step64(x = 5),
                high = 1,
            ) independent;

        send tick = Reading { value = y };
    }
}
"#,
    );

    let diagnostics = workspace(&source).0.diagnostics(1, &|| false).unwrap();

    assert!(
        diagnostics
            .iter()
            .any(|issue| issue.kind == millrace_diagnostics::IssueKind::Domain),
        "{diagnostics:?}"
    );

    let valid = source.replace("high = 1", "high = 5");

    assert!(!workspace(&valid).0.diagnostics(1, &|| false).unwrap().has_errors());
}

#[test]
fn same_instant_forwarding_can_cross_many_actors_and_replay() {
    use std::fmt::Write;

    let mut source = String::from(
        r#"module pipeline;

using std.finance;

unit SEK: Currency(2);

event Load
{
    value: int;
}

mechanism Forward
{
    out event next: Load;

    on arrival: Load
    {
        send next = Load { value = arrival.value };
    }
}

actor Node
{
    role relay: Forward;
}

mechanism Receiver
{
    on arrival: Load
    {
        def valid = arrival.value == 7;
        check valid;
    }
}

actor Sink
{
    role relay: Receiver;
}

scenario Chain
{
    actor node64: Sink;
"#,
    );

    for i in 0..64 {
        writeln!(source, "    actor node{i}: Node;").unwrap();
    }

    source.push_str("\n    start node0.relay.arrival = Load { value = 7 };\n");

    for i in 0..64 {
        writeln!(source, "    link hop{i}: node{i}.relay.next -> node{}.relay.arrival;", i + 1).unwrap();
    }

    source.push_str(
        r#"}

expt Delivery
{
    using Chain;

    bind calendar =
        Calendar(
            year = 2025,
            currency = SEK,
            granularity = 1 second,
            period = 24 hours,
            seed = 41,
            closed = [],
        );

    record arrivals = Traffic(hop63);
}
"#,
    );

    let (w, site) = workspace(&source);

    let deployment = w.deployment("pipeline", None, site).unwrap().unwrap();
    let sim = w.simulation("pipeline", deployment.job, site).unwrap();
    let mut run = Run::new(&sim.plan).unwrap();

    run.advance(0, &mut sim.prepare().unwrap()).unwrap();
    assert_eq!(run.last_batch(), Some(Time::new(0, 64)));

    let image = run.checkpoint().unwrap();
    let replay = Run::restore(&sim.plan, &image).unwrap();

    assert_eq!(replay.checkpoint().unwrap(), image);
}
