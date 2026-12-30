use millrace::dynamics::{Run, Value};
use millrace_diagnostics::Issue;
use millrace_frontend::{
    Workspace,
    dynamics::{Job, Simulation},
};
use millrace_source::{SourceRevision, SourceSnapshot};

const SOURCE: &str = include_str!("../../../docs/language/examples/samplers.mr");
const JOB: &str = include_str!("../../../examples/dynamics/arrivals.json");

fn workspace(text: &str) -> Workspace {
    Workspace::standard()
        .update(SourceSnapshot::new(SourceRevision { file: 1, revision: 0 }, "samplers.mr", text).unwrap())
        .unwrap()
}

fn compile(text: &str) -> Result<Simulation, Issue> {
    compile_workspace(workspace(text))
}

fn compile_workspace(w: Workspace) -> Result<Simulation, Issue> {
    let site = w.source(1).unwrap().span(0..6).unwrap();
    let job: Job = serde_json::from_str(JOB).unwrap();

    w.simulation("samplers", job, site)
}

#[test]
fn standard_library() {
    let w = workspace(SOURCE);

    for (id, s) in w.files() {
        let bag = w.diagnostics(id, &|| false).unwrap();

        assert!(!bag.has_errors(), "{} {bag:?}", s.origin());
    }

    let sim = compile(SOURCE).unwrap();
    let mut run = Run::new(&sim.plan).unwrap();

    run.advance(5000, &mut sim.prepare().unwrap()).unwrap();
    assert!(matches!(run.state()[0], Value::Int(1 | 2 | 5 | 10 | 20 | 40)));
}

fn evaluate(body: &str) -> Result<String, millrace_diagnostics::IssueKind> {
    workspace(&format!(
        "module direct;

using std.probability.bernoulli;
using std.probability.normal;
using std.probability.pareto;
using std.probability.uniform;

{body}"
    ))
    .evaluate("direct", "answer")
    .map(|d| d.to_string())
    .map_err(|e| e.kind)
}

#[test]
fn explicit_calls_do_not_consume_randomness() {
    assert_eq!(evaluate("const answer: bool = bernoulli(p = 0.75, u = 0.42);").unwrap(), "true");

    assert_eq!(
        evaluate("const answer: bool = bernoulli(p = 0.75, u = 0.75);").unwrap(),
        "false"
    );

    assert_eq!(
        evaluate("const answer: real = pareto(scale = 2.0, shape = 2.0, u = 0.25);")
            .unwrap()
            .parse::<f64>()
            .unwrap(),
        4.
    );

    let normal = evaluate("const answer: real = normal(mean = 2.0, deviation = 3.0, u = 0.5, v = 0.5);").unwrap();

    assert!((normal.parse::<f64>().unwrap() - (2. - 3. * (2. * 2f64.ln()).sqrt())).abs() < 1e-13);

    for args in ["p = 0.5", "p = -0.5, u = 0.5", "p = 0.5, u = 1.0"] {
        assert!(evaluate(&format!("const answer: bool = bernoulli({args});")).is_err());
    }
}

#[test]
fn sample_requires_a_visible_function() {
    let source = SOURCE.replace("using std.probability.bernoulli;", "");
    let boolean = "bernoulli(p = if shock > 0.0 then 0.2 else 0.05)";
    let integer = "order_size(large = large)";

    for (program, before, call) in [
        (SOURCE, boolean, "Bernoulli(probability = 0.5)"),
        (SOURCE, boolean, "Pick(low = false, high = true, probability = 0.5)"),
        (&source, boolean, "bernoulli(p = 0.5)"),
        (&source, boolean, "pick(low = false, high = true, p = 0.5)"),
        (SOURCE, integer, "UniformInt(low = 1, high = 2)"),
        (SOURCE, integer, "uniform_int(low = 1, high = 2)"),
    ] {
        let program = program.replace(before, call);
        let issue = compile(&program).err().unwrap();

        assert_eq!(issue.kind, millrace_diagnostics::IssueKind::Unknown, "{call}");
        assert_eq!(&program[issue.span.range()], call.split_once('(').unwrap().0);
    }
}

#[test]
fn a_local_function_controls_the_sampler_and_its_contract() {
    let source = SOURCE
        .replace("using std.probability.bernoulli;", "")
        .replace(
            "func order_size",
            r#"func bernoulli(p: real, u: real) -> bool
    uses(u = UniformOpen(0.0, 1.0))
    requires(p > 1.0)
    = u < p;

func order_size"#,
        )
        .replace("p = if shock > 0.0 then 0.2 else 0.05", "p = 2.0");

    let sim = compile(&source).unwrap();
    let mut run = Run::new(&sim.plan).unwrap();

    run.advance(0, &mut sim.prepare().unwrap()).unwrap();
    assert!(run.state()[..4].iter().all(|v| matches!(v, Value::Int(20 | 40))));

    let invalid = source.replace("p = 2.0", "p = 0.5");

    assert_eq!(compile(&invalid).err().unwrap().kind, millrace_diagnostics::IssueKind::Domain);
}

#[test]
fn explicit_innovations_obey_the_same_contracts() {
    assert_eq!(
        evaluate("const answer: bool = pick(low = false, high = true, p = 0.5, u = 0.25);").unwrap(),
        "true"
    );

    assert_eq!(
        evaluate("const answer: int = pick(low = 1, high = 3, p = 0.5, u = 0.5);").unwrap(),
        "1"
    );

    assert_eq!(
        evaluate("const answer: int = uniform_int(low = -2, high = -2, roll = -2);").unwrap(),
        "-2"
    );

    assert!(evaluate("const answer: int = uniform_int(low = 0, high = 1, roll = 2);").is_err());
}

#[test]
fn user_sampler_can_size_an_integer_draw_from_an_ordinary_parameter() {
    let source = SOURCE
        .replace("large: bool, roll: int", "large: bool, cap: int, roll: int")
        .replace("UniformInt(low = 1, high = 100)", "UniformInt(low = 1, high = cap)")
        .replace(
            "order_size(large = large)",
            "order_size(large = large, cap = if large then 1 else 50)",
        );

    let sim = compile(&source).unwrap();
    let mut run = Run::new(&sim.plan).unwrap();

    run.advance(5000, &mut sim.prepare().unwrap()).unwrap();
    assert!(run.state()[..4].iter().all(|v| matches!(v, Value::Int(1 | 2 | 20 | 40))));

    for bound in ["roll", "unknown", "large"] {
        let invalid = source.replace("high = cap", &format!("high = {bound}"));

        assert!(compile(&invalid).is_err(), "{bound}");
    }
}

#[test]
fn defaults_can_supply_bounds_and_use_the_result() {
    let source = SOURCE
        .replace(
            "large: bool, roll: int",
            "large: bool, cap: int = 1, roll: int, copy: int = roll",
        )
        .replace("UniformInt(low = 1, high = 100)", "UniformInt(low = 1, high = cap)")
        .replace("return 20;", "return copy;")
        .replace("return if roll <= 70 then 1 else 5;", "return copy;");

    let sim = compile(&source).unwrap();
    let mut run = Run::new(&sim.plan).unwrap();

    run.advance(0, &mut sim.prepare().unwrap()).unwrap();
    assert!(run.state()[..4].iter().all(|v| matches!(v, Value::Int(1 | 2))));
}

#[test]
fn reject_invalid_declarations_even_without_sampling() {
    for clause in [
        "v = UniformOpen(0, 1)",
        "u = UniformOpen(0,1), u = UniformOpen(0,1)",
        "u = UniformInt(1,2)",
        "u = UniformOpen(1.0,1.0)",
        "u = UniformOpen(0, p)",
        "u = f(p = 0.5)",
        "u = Unknown()",
        "",
    ] {
        let w = workspace(&format!(
            "module test; func f(p: real, u: real) -> real uses({clause}) = u * p;"
        ));

        assert!(w.diagnostics(1, &|| false).unwrap().has_errors(), "{clause}");
    }

    let w = workspace("module test; func f(u: real = 0.5) -> real uses(u = UniformOpen(0,1)) = u;");

    assert!(w.diagnostics(1, &|| false).unwrap().has_errors());
}

#[test]
fn reject_invalid_sample_sites() {
    for src in [
        SOURCE.replace("order_size(large = large)", "order_size(large = large, roll = 2)"),
        SOURCE.replace("order_size(large = large)", "order_size()"),
        SOURCE.replace("order_size(large = large)", "order_size(large = 1)"),
        SOURCE.replace("sample size: int", "sample size: real"),
        SOURCE.replace("uses(roll = UniformInt(low = 1, high = 100))", ""),
        SOURCE.replace("pareto(scale = 1.0, shape = 2.0)", "pareto(scale = 1.0, shape = 2.0, u = 0.5)"),
        SOURCE.replace(
            "order_size(large = large) independent",
            "order_size(large = large) shared market",
        ),
        SOURCE.replace("large = large)", "large = size > 1)"),
    ] {
        assert!(compile(&src).is_err(), "{src}");
    }
}

#[test]
fn named_components_coupling_and_replay() {
    let original = include_str!("../../../stdlib/std/probability/normal.mr");

    let swapped = original.replace(
        "u = UniformOpen(0.0, 1.0), v = UniformOpen(0.0, 1.0)",
        "v = UniformOpen(0.0, 1.0), u = UniformOpen(0.0, 1.0)",
    );

    let with = |lib: &str| {
        let w = workspace(SOURCE);
        let index = w.index(&|| false).unwrap();
        let file = index.tree("std.probability.normal").unwrap().source().revision().file;
        let library = SourceSnapshot::new(SourceRevision { file, revision: 1 }, "normal.mr", lib).unwrap();

        compile_workspace(w.update(library).unwrap()).unwrap()
    };

    let a = with(original);
    let b = with(&swapped);
    let mut left = Run::new(&a.plan).unwrap();
    let mut right = Run::new(&b.plan).unwrap();
    let mut vm = a.prepare().unwrap();
    let mut other = b.prepare().unwrap();

    left.advance(1000, &mut vm).unwrap();

    let mut restored = Run::restore(&a.plan, &left.checkpoint().unwrap()).unwrap();
    let mut seen_different = false;

    for tick in (2000..=20000).step_by(1000) {
        left.advance(tick, &mut vm).unwrap();
        right.advance(tick, &mut other).unwrap();
        restored.advance(tick, &mut vm).unwrap();
        assert_eq!(left.state(), right.state());
        assert_eq!(left.state(), restored.state());
        assert!(left.state()[4..].iter().all(|v| *v == left.state()[4]));
        seen_different |= left.state()[..4].iter().any(|v| *v != left.state()[0]);
    }

    assert!(seen_different);
    assert_eq!(left.checkpoint().unwrap(), restored.checkpoint().unwrap());
}

#[test]
fn contracts_abort_atomically_and_guards_suppress_the_call() {
    assert!(compile(&SOURCE.replace("deviation = 1.0", "deviation = -1.0")).is_err());

    let bad = SOURCE.replace("deviation = 1.0", "deviation = news - 1.0");
    let sim = compile(&bad).unwrap();
    let mut run = Run::new(&sim.plan).unwrap();
    let before = run.checkpoint().unwrap();

    assert!(run.advance(0, &mut sim.prepare().unwrap()).is_err());
    assert_eq!(before, run.checkpoint().unwrap());

    let guarded = bad
        .replace("sample shock:", "when (false) { sample shock:")
        .replace("next news = shock;", "next news = shock; }");

    let sim = compile(&guarded).unwrap();
    let mut run = Run::new(&sim.plan).unwrap();

    run.advance(0, &mut sim.prepare().unwrap()).unwrap();
    assert!(run.state().iter().all(|v| matches!(v, Value::Int(0) | Value::Real(0.))));
    assert!(compile(&SOURCE.replace("shape = 2.0", "shape = -1.0")).is_err());
}

#[test]
fn positional_arguments_and_defaults_ignore_supplied_innovations() {
    let src = SOURCE
        .replace("large: bool, roll: int", "pos roll: int, pos large: bool, extra: int = 0")
        .replace("order_size(large = large)", "order_size(large)")
        .replace("return 20;", "return 20 + extra;");

    let sim = compile(&src).unwrap();

    Run::new(&sim.plan).unwrap().advance(0, &mut sim.prepare().unwrap()).unwrap();
}

#[test]
fn shared_creation_drives_generic_and_mixed_component_functions() {
    let source = r#"
        module samplers;

        func choose<T>(pos u: real, pos a: T, pos b: T, i: int) -> T
            uses(i = UniformInt(-5, 5), u = UniformOpen(lower = -1.0, upper = 1.0))
            requires(u > -1.0 && u < 1.0, i >= -5 && i <= 5)
            = if u < 0.0 && i < 0 then a else b;

        mechanism Trading {
            param value: int;
            state lots: int = 0;
            every 1 seconds after 0 seconds {
                next lots = value;
            }
        }

        actor Trader {
            sample a: int = choose(1, 2) shared market;
            sample b: int = choose(2, 1) shared market;
            role trading: Trading(value = a + b);
        }

        scenario Session { pop traders: Trader count 32; }
    "#;

    let sim = compile(source).unwrap();
    let mut run = Run::new(&sim.plan).unwrap();

    run.advance(0, &mut sim.prepare().unwrap()).unwrap();
    assert_eq!(run.state(), &[Value::Int(3); 32]);
}

#[test]
fn normal_components_give_the_expected_scale_and_location() {
    let sim = compile(&SOURCE.replace("shared market", "independent").replace("count 4", "count 10000")).unwrap();
    let mut run = Run::new(&sim.plan).unwrap();

    run.advance(0, &mut sim.prepare().unwrap()).unwrap();

    let mut sum = 0.;
    let mut squares = 0.;

    for value in &run.state()[10000..] {
        let Value::Real(x) = value else {
            panic!()
        };

        sum += x;
        squares += x * x;
    }

    assert!(sum.abs() < 500.);
    assert!((squares - 10000.).abs() < 750.);
}

#[test]
fn nested_model_draws_follow_the_scheduler_and_replay() {
    let source = SOURCE
        .replace(
            "mechanism Trading",
            r#"model News
{
    sample shock: real = normal(mean = 0.0, deviation = 1.0) shared market;

    out value: real = shock;
}

mechanism Trading"#,
        )
        .replace("    param appetite:", "    model announcement: News;\n\n    param appetite:")
        .replace(
            "        sample shock: real = normal(mean = 0.0, deviation = 1.0) shared market;",
            "        def shock = announcement.value;",
        );

    let sim = compile(&source).unwrap();
    let mut run = Run::new(&sim.plan).unwrap();
    let mut other = Run::new(&sim.plan).unwrap();
    let mut machine = sim.prepare().unwrap();

    run.advance(1000, &mut machine).unwrap();

    let first = run.state()[4];

    assert!(matches!(first, Value::Real(_)));
    run.advance(5000, &mut machine).unwrap();
    other.advance(5000, &mut sim.prepare().unwrap()).unwrap();

    assert_ne!(first, run.state()[4]);
    assert!(run.state()[4..].iter().all(|v| *v == run.state()[4]));
    assert_eq!(run.state(), other.state());
}
