use millrace::dynamics::{Fault, Run, Value};
use millrace_frontend::{
    Workspace,
    dynamics::{Job, Simulation, selection::Field},
};
use millrace_model_ir::economy::{Argument, EconomyIr, InstanceIr, ResourceIr, RoleIr};
use millrace_source::{SourceRevision, SourceSnapshot, SourceSpan};
use millrace_symbols::{Basis, Symbol, Type};

const MODEL: &str = include_str!("../../../docs/language/examples/owners.mr");
const JOB: &str = include_str!("../../../examples/dynamics/owners.json");

fn workspace(text: &str) -> (Workspace, SourceSpan) {
    let source = SourceSnapshot::new(SourceRevision { file: 1, revision: 0 }, "owners.mr", text).unwrap();
    let site = source.span(0..6).unwrap();

    (Workspace::standard().update(source).unwrap(), site)
}

fn job() -> Job {
    serde_json::from_str(JOB).unwrap()
}

fn run(sim: Simulation) {
    assert!(sim.endpoints["firm.pay.handoff"].outgoing);
    assert!(!sim.endpoints["family.pay.turn"].outgoing);
    assert_eq!(sim.endpoints["family.pay.turn"].event.qualified(), "owners.Turn");

    let mut vm = sim.prepare().unwrap();
    let mut r = Run::new(&sim.plan).unwrap();

    r.advance(0, &mut vm).unwrap();
    assert_eq!(r.balances(), [300, 700]);

    let mut restored = Run::restore(&sim.plan, &r.checkpoint().unwrap()).unwrap();

    r.advance(43200, &mut vm).unwrap();
    restored.advance(43200, &mut sim.prepare().unwrap()).unwrap();
    assert_eq!(r.checkpoint().unwrap(), restored.checkpoint().unwrap());
    assert_eq!(r.balances(), [200, 800]);
    assert_eq!(r.state(), [Value::Int(1), Value::Int(1)]);
}

#[test]
fn forward_binding_emission_and_replay() {
    let (w, site) = workspace(MODEL);

    let diagnostics = w.diagnostics(1, &|| false).unwrap();

    assert!(!diagnostics.has_errors(), "{:?}", diagnostics.iter().collect::<Vec<_>>());

    let a = w.economy("owners", "Payroll", &|| false).unwrap().unwrap();
    let b = w.economy("owners", "Payroll", &|| false).unwrap().unwrap();

    assert!(std::sync::Arc::ptr_eq(&a, &b));
    run(w.simulation("owners", job(), site).unwrap());

    let generated = w.emit_economy("owners", "Payroll").unwrap();

    assert!(!generated.origins.is_empty());

    let (w, site) = workspace(&generated.text);

    run(w.simulation("owners", job(), site).unwrap());

    let (head, body) = MODEL.split_once("actor Participant").unwrap();

    let (actor, scenario) = body.split_once("scenario Payroll").unwrap();

    let (prefix, mechanism) = head.split_once("mechanism Payer").unwrap();

    let (w, site) = workspace(&format!(
        "{prefix}scenario Payroll{scenario}\nactor Participant{actor}mechanism Payer{mechanism}"
    ));

    run(w.simulation("owners", job(), site).unwrap());
}

#[test]
fn rust_configuration_uses_the_same_validation_and_kernels() {
    let (w, site) = workspace(MODEL.split_once("actor Participant").unwrap().0);

    let money = |minor| Value::Money { unit: 0, minor };

    let owner = |opening, regular| {
        let unit = Basis {
            identity: "owners.SEK".into(),
            dimension: "std.finance.Currency".into(),
            scale: 2,
        };

        let cash = ResourceIr {
            account: Type::Nominal("std.finance.Account".into(), [Type::Unit(unit)].into()),
            opening: money(opening),
            site,
        };

        let role = RoleIr {
            mechanism: Symbol::local("owners", "Payer"),
            site,
            arguments: [
                ("cash".into(), (Argument::Posted("cash".into()), site)),
                ("regular".into(), (Argument::Fixed(money(regular)), site)),
                ("reduced".into(), (Argument::Fixed(money(100)), site)),
            ]
            .into(),
        };

        InstanceIr {
            definition: Symbol::local("owners", "Participant"),
            roles: [("pay".into(), role)].into(),
            resources: [("cash".into(), cash)].into(),
            site,
        }
    };

    let mut economy = EconomyIr {
        counts: Default::default(),
        deferred: Default::default(),
        links: Default::default(),
        starts: Default::default(),
        units: vec!["owners.SEK".into()],
        owners: [
            ("firm".into(), owner(1000, 300)),
            ("family".into(), owner(0, 400)),
        ]
        .into(),
    };

    let build = |e: &EconomyIr| {
        let j = job();

        w.simulate_economy(e, j.scenario, j.economy.unwrap(), site)
    };

    run(build(&economy).unwrap());

    let role = economy.owners.get_mut("firm").unwrap().roles.get_mut("pay").unwrap();

    role.arguments.get_mut("cash").unwrap().0 = Argument::Posted("family.cash".into());
    assert!(build(&economy).is_err());
}

#[test]
fn failed_payment_cannot_mutate_another_owners_account() {
    let (w, site) = workspace(MODEL);

    let mut j = job();
    let input = &mut j.economy.as_mut().unwrap().deliveries[1];

    input.fields.insert("payer".into(), Field::Resource("firm.cash".into()));
    input.fields.insert("payee".into(), Field::Resource("family.cash".into()));

    let sim = w.simulation("owners", j, site).unwrap();
    let mut vm = sim.prepare().unwrap();
    let mut r = Run::new(&sim.plan).unwrap();

    r.advance(0, &mut vm).unwrap();

    // Clock advancement commits separately from the due batch.
    r.step(43200, &mut vm).unwrap();
    assert_eq!(r.tick(), 43200);

    let before = r.checkpoint().unwrap();

    assert_eq!(r.advance(43200, &mut vm).unwrap_err().fault, Fault::Access);
    assert_eq!(r.checkpoint().unwrap(), before);
}

#[test]
fn pins_payload_and_destination_are_checked_before_execution() {
    let (w, site) = workspace(MODEL);

    for change in 0..10 {
        let mut j = job();
        let selection = j.economy.as_mut().unwrap();
        let p = selection.provider.as_mut().unwrap();
        let d = &mut selection.deliveries[0];

        match change {
            0 => p.version += 1,
            1 => p.issues[0].from = 1,
            2 => p.issues[0].unit = "owners.EUR".into(),
            3 => *p.issues[0].opening.as_mut().unwrap() += 1,
            4 => p.issues[0].serial = p.issues[1].serial,
            5 => d.endpoint = "firm.pay.handoff".into(),
            6 => d.event = "owners.OtherTurn".into(),
            7 => {
                d.fields.insert("payer".into(), Field::Scalar(Value::Account(1)));
            }
            8 => j.scenario.actors.push("unrelated".into()),
            _ => selection.provider = None,
        }

        assert!(w.simulation("owners", j, site).is_err(), "change {change}");
    }
}

#[test]
fn distinct_role_histories_share_a_live_resource() {
    let orig = "role pay: Payer(cash = posted(cash), regular = regular, reduced = reduced);";

    let (w, site) = workspace(&MODEL.replace(orig, &format!("{orig}\n{}", orig.replace("role pay", "role other"))));

    let mut j = job();

    j.economy.as_mut().unwrap().deliveries[1].endpoint = "family.other.turn".into();

    let sim = w.simulation("owners", j, site).unwrap();
    let mut r = Run::new(&sim.plan).unwrap();

    r.advance(43200, &mut sim.prepare().unwrap()).unwrap();
    assert_eq!(r.balances(), [200, 800]);
    assert_eq!(r.state(), [Value::Int(1), Value::Int(0), Value::Int(0), Value::Int(1)]);
}

#[test]
fn contextual_names_and_handles() {
    for kind in ["in", "param"] {
        let input = MODEL
            .replace("in cash:", &format!("{kind} wallet: Account<SEK>; in cash:"))
            .replace("from = turn.payer", "from = wallet")
            .replace("cash = posted(cash)", "wallet = cash, cash = available(cash)")
            .replace(
                "param opening:",
                "param actor: int = 0; def res = actor; def role = res; param opening:",
            );

        let (w, site) = workspace(&input);

        let diagnostics = w.diagnostics(1, &|| false).unwrap();

        assert!(!diagnostics.has_errors(), "{:?}", diagnostics.iter().collect::<Vec<_>>());
        run(w.simulation("owners", job(), site).unwrap());
    }
}

#[test]
fn invalid_declarations_fail_during_check() {
    for (before, after) in [
        ("regular = 3", "regular = 3, regular = 1"),
        ("opening = 10", "opening = -1"),
        ("opening = 10", "opening = 0.001"),
        ("opening = 10, ", ""),
        ("account(opening = opening)", "account(amount = opening)"),
        ("out event handoff: Turn", "out event handoff: SEK"),
        ("cash = posted(cash)", "cash = cash"),
        ("regular = regular", "regular = false"),
        ("regular = regular", "regular = posted(cash)"),
        ("actor Participant", "actor Participant requires(opening > 0)"),
        (
            "actor Participant",
            "func account(opening: int) -> int = opening; actor Participant",
        ),
        ("param opening:", "param regular:"),
    ] {
        let (w, _) = workspace(&MODEL.replace(before, after));

        assert!(w.diagnostics(1, &|| false).unwrap().has_errors(), "accepted {after}");
    }
}
