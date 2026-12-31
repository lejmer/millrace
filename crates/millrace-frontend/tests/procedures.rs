#[path = "../../../tools/test-support/conformance.rs"]
mod conformance;

use millrace_diagnostics::IssueKind;
use millrace_expression_ir::routine::Data;
use millrace_frontend::Workspace;
use millrace_numerics::Number;
use millrace_source::{SourceRevision, SourceSnapshot};
use millrace_vm::procedure::{Cause, Limits, Machine};

fn files(programs: &[&str]) -> Workspace {
    let mut w = Workspace::standard();

    for (i, s) in programs.iter().enumerate() {
        let id = i as u64 + 1;

        w = w
            .update(SourceSnapshot::new(SourceRevision { file: id, revision: 0 }, "test.mr", *s).unwrap())
            .unwrap();

        let p = w.parse(id, &|| false).unwrap().unwrap();

        assert!(p.diagnostics.is_empty(), "{:?}", p.diagnostics);
    }

    let index = w.index(&|| false).unwrap();

    assert!(index.diagnostics.is_empty(), "{:?}", index.diagnostics);

    w
}

fn value(s: &str) -> Result<String, IssueKind> {
    files(&[&format!("module m; {s}")])
        .evaluate("m", "answer")
        .map(|v| v.to_string())
        .map_err(|e| e.kind)
}

#[test]
fn predicate_keyword_leaves_pred_available_as_a_name() {
    let source = "predicate pred(pos x: int) = x > 0;
        const answer: bool = pred(1) && !pred(0);";

    assert_eq!(value(source), Ok("true".into()));
}

#[test]
fn algebra() {
    let w = files(&[include_str!("../../../docs/language/examples/algebra.mr")]);

    for (key, expected) in [
        ("variance", "3"),
        ("estimate", "[7/10, 7/10]"),
        ("rss", "1/5"),
    ] {
        assert_eq!(w.evaluate("research.algebra", key).unwrap().to_string(), expected)
    }

    let p = w.procedures("research.algebra", &|| false).unwrap().unwrap();
    let p = &p.as_ref().as_ref().unwrap().plan;
    let entry = p.roots.iter().find(|r| r.0.ends_with(".estimate")).unwrap().1;
    let mut vm = Machine::prepare(p, Limits::default()).unwrap();

    vm.evaluate(entry, &[]).unwrap();
    assert_eq!(vm.evidence[0].1.rank, 1);
    assert!(vm.evidence[0].1.warning);
    assert_eq!(vm.evidence[0].1.residual_squared[0].to_string(), "1/5");
}

#[test]
fn labels_and_invariants() {
    let d = include_str!("../../../docs/language/examples/declarations.mr");
    let p = include_str!("../../../docs/language/examples/portfolio.mr");
    let w = files(&[d, p]);

    assert_eq!(w.evaluate("research.portfolio", "market_value").unwrap().to_string(), "8000");

    assert_eq!(
        w.evaluate("research.declarations", "payment").unwrap().to_string(),
        "(10000, (3/4))"
    );

    let zero = p.replace("[25, 30]", "[25, 0]");

    assert_eq!(
        files(&[d, &zero])
            .evaluate("research.portfolio", "market_value")
            .unwrap_err()
            .kind,
        IssueKind::Contract
    );

    let wrong = p.replace(
        "const held: vector<Shares<Basket>, Basket>",
        "space Reverse = {B,A}; const held: vector<Shares<Reverse>, Reverse>",
    );

    assert!(files(&[d, &wrong]).evaluate("research.portfolio", "market_value").is_err());

    assert_eq!(
        files(&[&d.replace("Probability(0.75)", "Probability(1.25)")])
            .evaluate("research.declarations", "payment")
            .unwrap_err()
            .kind,
        IssueKind::Contract
    );

    assert_eq!(
        value("type Weight requires(value > 0) = rational; const answer: rational = Weight(0.75).value;").unwrap(),
        "3/4"
    )
}

#[test]
fn domains() {
    for (s, x) in [
        ("rational = 1 / 480", "1/480"),
        ("rational = real_part(cartesian(0,1)^2)", "-1"),
        ("bool = true || (1/0 > 0)", "true"),
        ("int = 9 - 2*3 - 1", "2"),
        ("int = 2^3^2", "512"),
        ("rational = 2^(-2)", "1/4"),
        ("real = to_real(1/4) + sqrt(4)", "2.25"),
    ] {
        assert_eq!(value(&format!("const answer: {s};")).unwrap(), x, "{s}")
    }

    for s in [
        "bool = cartesian(1,2) < cartesian(3,4)",
        "int = 9223372036854775807 + 1",
        "real = sqrt(-1)",
        "int = [1,2][2]",
        "bool = false || (1/0 > 0)",
    ] {
        assert!(value(&format!("const answer: {s};")).is_err(), "{s}")
    }
}

#[test]
fn ordered_calls_and_loops() {
    let program = "func adjust(pos x: int, step: int = x+1) -> int { let mut n = x; n += step; return n; } const answer: int = adjust(2);";

    assert_eq!(value(program).unwrap(), "5");

    for bad in [
        "adjust(2, 1)",
        "adjust(2,x=3)",
        "adjust(step=1,2)",
        "adjust()",
    ] {
        assert!(value(&program.replace("adjust(2)", bad)).is_err())
    }

    assert!(value(&program.replace("let mut", "let")).is_err());

    let recurrence = "func variance(pos xs: [rational]) -> rational { let mut v: rational = 0; for x in xs { v = (v + x*x) / 2; } return v; } const answer: rational = variance([1,2,3]);";

    assert_eq!(value(recurrence).unwrap(), "45/8");

    let higher = "func square(pos x: int) -> int = x*x; func sum(f: func(pos x: int) -> int) -> int { let mut s=0; for i in 1..=4 { s += f(i); } return s; } const answer: int = sum(f=square);";

    assert_eq!(value(higher).unwrap(), "30");
}

#[test]
fn resource_failure_does_not_poison_next_call() {
    let source = "module m; func down(pos x: int) -> int { if x == 0 { return 7; } return down(x-1); }";
    let w = files(&[source]);
    let p = w.procedures("m", &|| false).unwrap().unwrap();

    let mut vm =
        Machine::prepare(&p.as_ref().as_ref().unwrap().plan, Limits { depth: 4, ..Default::default() }).unwrap();

    let call = |vm: &mut Machine<'_>, i| vm.evaluate(0, &[Data::Num(Number::Int(i))]);

    assert!(matches!(call(&mut vm, 4).unwrap_err().cause, Cause::Limit));
    assert_eq!(call(&mut vm, 3).unwrap().to_string(), "7");
}

#[test]
fn control_fences_preserve_source_line_endings() {
    for newline in ["\n", "\r\n"] {
        let source = format!("module controls.example;{newline}");
        let document = format!("```mr{newline}{source}```{newline}");

        assert!(conformance::controls(&document).eq([("example", source.as_str())]));
    }
}

#[test]
fn conformance_modules_keep_imported_obligations() {
    let declarations = include_str!("../../../docs/language/examples/declarations.mr");
    let portfolio = include_str!("../../../docs/language/examples/portfolio.mr");
    let mut controls = conformance::controls(conformance::DOCUMENT).peekable();

    assert!(controls.peek().is_some(), "no control modules found in conformance.md");

    for (module, program) in controls {
        let w = files(&[program, declarations, portfolio]);
        let reports = w.diagnostics(1, &|| false).unwrap();
        let invalid = matches!(module, "units" | "cycle" | "calls" | "invariants" | "forgery" | "contracts");

        assert_eq!(reports.has_errors(), invalid, "{module}: {reports:?}");

        if module == "invariants" {
            let issue = reports.iter().next().unwrap();

            assert_eq!(issue.kind, IssueKind::Contract);
            assert_eq!(issue.span.source().file, 1);
            assert_eq!(issue.related[0].source().file, 2);
        }

        if module == "complex_solve" {
            assert_eq!(
                w.evaluate("controls.complex_solve", "x").unwrap().to_string(),
                "[(1/2, 0), (0, -1/2)]"
            )
        }
    }
}

#[test]
fn trapezoid_uses_the_supplied_integrand() {
    // Integral of 2x on [0, 3]. Composite trapezoids are exact for affine functions.
    let s = "func twice(pos x:rational)->rational = x+x;
    func integrate(f:func(pos x:rational)->rational, n:int)->rational {
        let h:rational=3/n;
        let mut total:rational=0;
        for i in 0..n { total += (f(i*h)+f((i+1)*h))*h/2; }
        return total;
    }
    const answer:rational=integrate(f=twice,n=16);";

    assert_eq!(value(s).unwrap(), "9");
    assert_eq!(value(&s.replace("= x+x;", "{ return x+x; }")).unwrap(), "9");

    for illegal in ["secret", "random()", "read_file()", "publish(x)"] {
        assert!(value(&s.replace("= x+x;", &format!("= {illegal};"))).is_err());
    }
}

#[test]
fn validate_foreign_arguments_even_if_unused() {
    let w = files(&[
        "module m; func a(xs:[int],f:func(pos x:int)->int)->int = 1; func b(pos y:int)->int=y; func c(pos x:int)->int=x;",
    ]);

    let p = w.procedures("m", &|| false).unwrap().unwrap();
    let mut vm = Machine::prepare(&p.as_ref().as_ref().unwrap().plan, Limits::default()).unwrap();
    let args = |v, id| [Data::List(vec![v].into()), Data::Callable(id)];
    let x = Data::Num(Number::Int(3));

    for v in [
        args(Data::Bool(true), 2),
        args(x.clone(), 99),
        args(x.clone(), 1),
    ] {
        assert!(vm.evaluate(0, &v).is_err());
    }

    assert_eq!(vm.evaluate(0, &args(x, 2)).unwrap().to_string(), "1");
}

#[test]
fn guards_are_sampled_once_at_entry() {
    let w = files(&[
        r"module m; func checked(pos a:matrix<rational,1,1>,pos b:vector<rational,1>)->int
        when((a\b)[0]>0){requires(true) ensures(result>0)} {return 1;}
        const answer:int=checked([[1]],[1]);",
    ]);

    assert_eq!(w.evaluate_with_evidence("m", "answer").unwrap().solves.len(), 1);
    assert!(value("func f()->int ensures(hidden>0){let hidden=1;return hidden;} const answer:int=f();").is_err());
}

#[test]
fn resource_limits_discard_partial_evidence() {
    let w = files(&[r"module m;func solve(pos n:int)->int{
        let a:matrix<rational,1,1> = [[1]];
        let b:vector<rational,1> = [1];
        for i in 0..n {let x=a\b;}
        return n;
    }"]);

    let p = w.procedures("m", &|| false).unwrap().unwrap();
    let plan = &p.as_ref().as_ref().unwrap().plan;

    for limits in [
        Limits { evidence_entries: 3, ..Default::default() },
        Limits { work: 2, ..Default::default() },
    ] {
        let mut vm = Machine::prepare(plan, limits).unwrap();

        assert!(matches!(
            vm.evaluate(0, &[Data::Num(Number::Int(2))]).unwrap_err().cause,
            Cause::Limit
        ));

        assert!(vm.evidence.is_empty());
        vm.evaluate(0, &[Data::Num(Number::Int(1))]).unwrap();
        assert_eq!(vm.evidence.len(), 1);
    }
}

#[test]
fn quantity_boundaries() {
    for s in [
        "const answer:Positive=0;",
        "func f()->int {let mut x:Positive=2; x-=3; return x;} const answer:int=f();",
        "const answer:vector<Positive,2> = [2,0];",
        "const answer:matrix<Positive,1,2> = [[2,0]];",
        "type Row { price:Positive; } const answer:Row=Row { price=0 };",
        "const answer:int=Positive(0);",
        "func f(pos x:Positive)->int=1; const answer:int=f(0);",
        "func f()->Positive=0;const answer:int=f();",
        "alias Other=Positive; const answer:Other=0;",
    ] {
        assert_eq!(
            value(&format!("qty Positive requires(value > 0) = int; {s}")),
            Err(IssueKind::Contract),
            "{s}"
        );
    }
}

#[test]
fn validate_defaults_at_declaration_and_evaluate_only_when_omitted() {
    for s in [
        "func f(x:int=y,y:int=1)->int=x;",
        "func f(x:int=x)->int=x;",
        "func f(x:int=true)->int=x;",
        "func f(x:int=f())->int=x;",
        "func f(x:int=g())->int=x;func g(y:int=f())->int=y;",
    ] {
        let w = files(&[&format!("module m; {s}")]);

        assert!(w.procedures("m", &|| false).unwrap().unwrap().is_err(), "{s}");
    }

    let s = "func f(x:int=1,y:int=x+1,z:rational=1/0)->int=y; const answer:int=f(z=0);";

    assert_eq!(value(s).unwrap(), "2");
    assert!(value(&s.replace("z=0", "")).is_err());
}

#[test]
fn cycles_include_dormant_constant_edges_but_not_ordinary_recursion() {
    assert_eq!(
        value("const answer:int=if true then 7 else other;const other:int=answer;"),
        Err(IssueKind::Cycle)
    );

    assert_eq!(
        value("func count(pos x:int)->int=if x>0 then count(x-1)+1 else 0; const answer:int=count(5);").unwrap(),
        "5"
    );
}

#[test]
fn forward_constant_chain_uses_dependency_order_and_shares_evidence() {
    use std::fmt::Write;

    let mut source = String::from("module chain;");

    for i in 0..1000 {
        write!(source, "const x{i:04}:int=x{:04}+1;", i + 1).unwrap();
    }

    source.push_str("const x1000:int=0;");

    let ws = files(&[&source]);

    assert!(ws.procedures("chain", &|| false).unwrap().unwrap().is_ok());
    assert_eq!(ws.evaluate("chain", "x0000").unwrap().to_string(), "1000");

    let ws = files(&[include_str!("../../../docs/language/examples/algebra.mr")]);
    let result = ws.procedures("research.algebra", &|| false).unwrap().unwrap();

    assert_eq!(result.as_ref().as_ref().unwrap().warnings.iter().count(), 1);
}

#[test]
fn cached_constant_cannot_waive_the_next_roots_work_limit() {
    let w = files(&["module m; const a:int=f(); const b:int=a+f(); func f()->int=1;"]);
    let p = w.procedures("m", &|| false).unwrap().unwrap();
    let plan = &p.as_ref().as_ref().unwrap().plan;
    let mut vm = Machine::prepare(plan, Limits { work: 1, depth: 1, ..Default::default() }).unwrap();

    let (id, err) = vm.check_constants([0, 1], |_, _| {}).unwrap_err();

    assert_eq!(id, 1);
    assert!(matches!(err.cause, Cause::Limit));
    assert_eq!(vm.evaluate(0, &[]).unwrap().to_string(), "1");
}

#[test]
fn infer_from_result_peers_constructors_and_callable_signatures() {
    for s in [
        "func id<T>(pos x:T)->T=x; const answer:int=id(3);",
        "func id<T>(pos x:T)->T=x; func apply(f:func(pos x:int)->int)->int=f(3);const answer:int=apply(f=id);",
        "type Pair<T> {a:T;b:T;}const p:Pair<int> = Pair { a=3,b=5 };const answer:int=p.a;",
        "func pick<T>(pos x:T,pos y:T)->T=x; const answer:rational=pick(3,0.5);",
        "func id<T>(pos x:T)->T=x; func f()->int {let y=id(3);return y;}const answer:int=f();",
        "func first<T>(pos a:[T])->T=a[0]; const items:[int]=[3,4];const answer:int=first(items);",
    ] {
        assert_eq!(value(s), Ok("3".into()), "{s}");
    }

    assert!(
        value("func pick<T>(pos x:T,pos y:T)->T=x;const x:int=1;const y:rational=2;const answer:rational=pick(x,y);")
            .is_err()
    );

    assert!(
        value("func id<D:ordered_scalar>(pos x:D)->D=x; const answer:complex=id<complex>(cartesian(0,1));").is_err()
    );
}

#[test]
fn unit_inference_cancels_only_unique_factors() {
    let src = "dim Currency;dim Asset;unit SEK:Currency(2);unit Stock:Asset;qty Rate<A:Asset> = rational[SEK/A];func positive<A:Asset>(pos x:Rate<A>)->bool=x>0;const rate:Rate<Stock> = 25;const answer:bool=positive(rate);";

    assert_eq!(value(src), Ok("true".into()));

    for unit in ["SEK/A^2", "SEK/A^(1/2)", "SEK*A^(-2/4)"] {
        let inferred = src.replace("SEK/A", unit);

        assert_eq!(value(&inferred), Ok("true".into()));
        assert!(value(&inferred.replace("rate:Rate<Stock>", "rate:rational[SEK/Stock]")).is_err());
    }
}

#[test]
fn diffusion_cancels_half_powers() {
    let source = include_str!("../../../docs/language/examples/diffusion.mr");
    let w = files(&[source]);
    let shock = w.evaluate("research.diffusion", "shock").unwrap();

    assert_eq!(shock.to_string().parse::<f64>().unwrap(), 0.2 * 0.75);

    let wrong = source.replace("sigma * dw", "sigma * dt");

    assert!(files(&[&wrong]).evaluate("research.diffusion", "shock").is_err());
}

#[test]
fn unit_powers_reduce_and_preserve_nominal_bases() {
    let common = "dim Duration; unit Y: Duration; unit M: Duration; const t: real[Y] = 16;";

    for (expression, expected) in [
        ("real[Y ^ (2/8)] = sqrt(sqrt(t))", "2"),
        ("real[(Y ^ (1/3)) ^ (3/2)] = sqrt(t)", "4"),
        ("real[Y ^ (1/3) * Y ^ (2/3)] = t", "16"),
        ("real[Y ^ (0/7)] = sqrt(t) / sqrt(t)", "1"),
        ("real[Y] = sqrt(t) ^ 2", "16"),
        ("real[Y ^ (1_0/2_0)] = sqrt(t)", "4"),
        ("real[Y ^ -9223372036854775808 / Y ^ -9223372036854775808] = t / t", "1"),
    ] {
        assert_eq!(
            value(&format!("{common} const answer: {expression};")),
            Ok(expected.into()),
            "{expression}"
        );
    }

    for expression in [
        "real[M ^ (1/2)] = sqrt(t)",
        "real[Y ^ (1/3)] = sqrt(t)",
        "real[Y ^ (1/2)] = t ^ 0.5",
    ] {
        assert!(value(&format!("{common} const answer: {expression};")).is_err(), "{expression}");
    }

    for expression in [
        "real[Y ^ (1/0)] = 1",
        "real[Y ^ (1/9223372036854775808)] = 1",
        "real[Y ^ (9223372036854775808/2)] = 1",
        "real[Y ^ (1/9223372036854775807) * Y ^ (1/2)] = 1",
        "real[Y ^ 9223372036854775807 * Y] = 1",
        "real[1 / Y ^ -9223372036854775808] = 1",
    ] {
        assert_eq!(
            value(&format!("{common} const answer: {expression};")),
            Err(IssueKind::InvalidUnitPower),
            "{expression}"
        );
    }
}

#[test]
fn contraction_cancels_fractional_component_powers() {
    let source = "dim Duration; unit Y: Duration;
        const loadings: matrix<real[Y ^ (-1 / 2)], 1, 2> = [[0.25, 0.5]];
        const noise: vector<real[Y ^ (1 / 2)], 2> = [2, 4];
        const answer: vector<real, 1> = loadings @ noise;";

    assert_eq!(value(source), Ok("[2.5]".into()));
    assert!(value(&source.replace("(1 / 2)", "(1 / 3)")).is_err());
}

#[test]
fn dividing_values_subtracts_even_the_minimum_unit_power() {
    let source = "dim Time; unit Y: Time;
        const x: real[Y ^ (-9223372036854775808 / 3)] = 2;
        const answer: real = x / x;";

    assert_eq!(value(source), Ok("1".into()));
}

#[test]
fn exact_decimal_scale_is_computed_after_unit_normalisation() {
    let common = "dim Cash; unit A: Cash(1); unit B: Cash(1); unit C: Cash(2);";

    for (expression, expected) in [
        ("rational[C ^ (1/2)] = 1.5", "15"),
        ("rational[(A * B) ^ (1/2)] = 1.5", "15"),
        ("rational[(A / B) ^ (1/2)] = 1.5", "3/2"),
        ("real[A ^ (1/2)] = 0.0", "0"),
    ] {
        assert_eq!(
            value(&format!("{common} const answer: {expression};")),
            Ok(expected.into()),
            "{expression}"
        );
    }

    for domain in ["real", "int", "rational"] {
        assert_eq!(
            value(&format!("{common} const answer: {domain}[A ^ (1/2)] = 1;")),
            Err(IssueKind::LiteralScale)
        );
    }
}

#[test]
fn recursion_preserves_the_generic_instance() {
    let s =
        "func repeat<T>(pos x:T,pos n:int)->int=if n>0 then repeat<T>(x,n-1) else n;const answer:int=repeat<int>(1,2);";

    assert_eq!(value(s), Ok("0".into()));
    assert_eq!(value(&s.replace("repeat<T>(x", "repeat<[T]>([x]")), Err(IssueKind::Cycle));
}

#[test]
fn check_unused_generic_headers() {
    for form in [
        "<T,T>",
        "<T=U,U=int>",
        "<T=int,U>",
        "<const N:real>",
        "<C:Unknown>",
    ] {
        let text = format!("module m;func f{form}()->int=0;");
        let doc = SourceSnapshot::new(SourceRevision { file: 1, revision: 0 }, "m.mr", text.as_str()).unwrap();
        let w = Workspace::standard().update(doc).unwrap();

        assert!(w.parse(1, &|| false).unwrap().unwrap().diagnostics.is_empty(), "{form}");
        assert!(w.index(&|| false).unwrap().diagnostics.has_errors(), "{form}");
    }
}

#[test]
fn failed_scalar_projection_discards_solve_evidence() {
    use millrace::{BytecodeBackend, ModelProgram};

    let w = files(&[r"module m;
        func solve(pos a:matrix<rational,1,1>,pos b:vector<rational,1>)->vector<rational,1> = a\b;
        model M { out x:vector<rational,1> = solve([[1]], [1]); }"]);

    let bound = w.model("m", "M", &|| false).unwrap().unwrap();
    let model = bound.as_ref().as_ref().unwrap();
    let site = w.source(1).unwrap().span(0..0).unwrap();
    let program = ModelProgram::compile(model, &[model.outputs["x"].0], site).unwrap();
    let prepared = program.prepare(&BytecodeBackend { instruction_limit: 1000 }).unwrap();
    let mut worker = prepared.worker();

    worker.evaluate_values(&Default::default()).unwrap();
    assert_eq!(worker.solves().len(), 1);
    assert!(worker.evaluate(&Default::default()).is_err());
    assert!(worker.solves().is_empty());
}

#[test]
fn contracts_follow_demand_and_preserve_both_sets_of_guards() {
    use millrace::{BytecodeBackend, Cell, ModelProgram};
    use std::collections::BTreeMap;

    let w = files(&[r"module m;
        model M {
            obs x: int;
            def a: int
                requires(x != 0)
                when(x > 0) { ensures(result < 5) }
                = x;
            out a: int
                when(x < 0) { ensures(result > -5) };
            def b ensures(result == 1) = x;
            out selected: int = if x == 42 then b else a;
        }"]);

    let bound = w.model("m", "M", &|| false).unwrap().unwrap();
    let model = bound.as_ref().as_ref().unwrap();
    let site = w.source(1).unwrap().span(0..0).unwrap();
    let root = model.outputs["selected"].0;
    let program = ModelProgram::compile(model, &[root], site).unwrap();
    let prepared = program.prepare(&BytecodeBackend { instruction_limit: 1000 }).unwrap();
    let mut worker = prepared.worker();

    for x in [1, 5, 0, -1, -5, 42, 2] {
        let result = worker.evaluate(&BTreeMap::from([(model.ports["x"].0, Cell::Int(x))]));

        assert_eq!(result.is_ok(), matches!(x, 1 | -1 | 2), "{x} {result:?}");
    }
}

#[test]
fn definition_entry_cannot_read_its_result_or_create_a_dependency_cycle() {
    for clause in [
        "requires(result > 0)",
        "when(result > 0) { ensures(true) }",
        "requires(other > 0)",
        "ensures(result + 1)",
    ] {
        let w = files(&[&format!(
            "module m; model M {{ def a {clause} = 1; def other = a; out answer: int = a; }}"
        )]);

        assert!(w.model("m", "M", &|| false).unwrap().unwrap().is_err(), "{clause}");
    }
}

#[test]
fn nominal_spaces_are_preserved_by_aliases_and_generic_inference() {
    let source = r"
        space World = 2;
        space Local = 2;
        alias Same = World;
        func total<S:space>(pos x:vector<int,S>)->int=x[0]+x[1];
        const a:vector<int,World> = [2,3];
        const b:vector<int,Same> = [1,2];
        const answer:int=total(a+b);
    ";

    assert_eq!(value(source).as_deref(), Ok("8"));

    for other in ["Local", "2"] {
        assert!(value(&source.replace("int,Same", &format!("int,{other}"))).is_err());
    }

    let labelled = "dim L; unit A:L; unit B:L; space X={A,B}; space Y={A,B}; const a:vector<int,X> = [1,2]; const answer:vector<int,Y> = a;";

    assert!(value(labelled).is_err());
    assert!(value("space Zero=0; const answer:vector<int,Zero> = [];").is_err());
}

#[test]
fn generic_numeric_families_use_the_representation_and_measure() {
    let code = "func id<T:scalar>(pos x:T)->T=x; const answer:complex=id<complex>(cartesian(1,2));";

    assert!(value(code).is_ok());
    assert!(value(&code.replace(":scalar", ":complex")).is_ok());
    assert!(value(&code.replace(":scalar", ":ordered_scalar")).is_err());

    let quantity = "dim L;unit M:L;func id<T:qty>(pos x:T)->T=x;const n:int[M]=2; const answer:int[M]=id(n);";

    assert!(value(quantity).is_ok());
    assert!(value(&quantity.replace(":qty", ":scalar")).is_err());
}

#[test]
fn infer_normalised_products_and_complex_components() {
    let source = r"
        dim Length;
        dim Time;
        unit M:Length;
        unit S:Time;
        func norm<D,U:unit>(pos z:complex<D>[U])->D[U^2] {
            let x=real_part(z);
            let y=imag_part(z);
            return x*x+y*y;
        }
        const v:complex<rational>[M/S] = cartesian(3,4);
        const answer:rational[M^2/S^2] = norm(v);
    ";

    assert_eq!(value(source).as_deref(), Ok("25"));

    assert_eq!(
        value(&source.replace("norm(v)", "norm<rational,unit[M/S]>(v)")).as_deref(),
        Ok("25")
    );

    assert!(value(&source.replace("norm(v)", "norm<rational,unit[S/M]>(v)")).is_err());
    assert!(value(&source.replace("M^2/S^2", "M/S")).is_err());
    assert!(value(&source.replace("M/S", "1").replace("M^2/S^2", "1")).is_ok());
}

#[test]
fn dimensioned_complex_arithmetic_preserves_units() {
    let source = r"
        dim Voltage; unit V:Voltage;
        dim Current; unit A:Current;
        qty Impedance=complex<rational>[V/A];
        const v:complex<rational>[V]=cartesian(4,6);
        const i:complex<rational>[A]=cartesian(2,0);
        const z:Impedance=v/i;
        const answer:rational[V/A]=imag_part(conj(z));
    ";

    assert_eq!(value(source).as_deref(), Ok("-3"));
    assert!(value(&source.replace("v/i", "v+i")).is_err());
    assert!(value(&source.replace("rational[V/A]=imag_part(conj(z))", "bool=z<z")).is_err());
}

#[test]
fn infer_component_through_a_complex_bound() {
    let source = "func echo<D,Z:complex<D>>(pos z:Z)->Z=z; const z:complex<rational> = cartesian(3,4); const answer:rational=real_part(echo(z));";

    assert_eq!(value(source).as_deref(), Ok("3"));
    assert!(value(&source.replace("echo(z)", "echo<real,complex<rational>>(z)")).is_err());
}

#[test]
fn scalar_points_preserve_origins_and_only_allow_affine_arithmetic() {
    let source = r"
        point Epoch: rational;
        point Other: rational;
        alias Same=Epoch;
        const d:rational=3;
        const p:Epoch=origin;
        const q:Same=p+d;
        const r:Epoch=d+p;
        const answer:bool=q==r && p<q && q-p==d && q-d==p;";

    assert_eq!(value(source).as_deref(), Ok("true"));

    for e in [
        "p + p",
        "p * d",
        "d - p",
        "p - origin<Other>",
        "origin<Epoch>()",
        "origin<int>",
    ] {
        let s = format!("{} const answer:rational={e};", source.split("const answer").next().unwrap());

        assert!(value(&s).is_err(), "{e}");
    }
}

#[test]
fn vector_position_displacement_retains_space_and_units() {
    let source = include_str!("../../../docs/language/examples/position.mr");
    let w = files(&[source]);
    let change = w.evaluate("research.position", "change").unwrap();

    assert_eq!(
        change.to_string(),
        w.evaluate("research.position", "movement").unwrap().to_string()
    );

    let wrong = source
        .replace("space World = 2;", "space World = 2; space Local = 2;")
        .replace("movement: vector<Distance, World>", "movement: vector<Distance, Local>");

    assert!(files(&[&wrong]).evaluate("research.position", "change").is_err());
}

#[test]
fn uniform_time_literals_use_the_standard_identity_and_exact_arithmetic() {
    let source = r"
        using std.time;
        const epoch: Instant = origin;
        const frame: Duration = 1 second / 60;
        const stop: Instant = epoch + frame + 1 nanosecond;
        const answer: Duration = stop - epoch;
    ";

    assert_eq!(value(source).unwrap(), "50000003/3000000000");

    assert_eq!(
        value("using std.time; const answer: Duration = 1 hour + 2 minutes + 30 seconds;").unwrap(),
        "3750"
    );

    assert_eq!(
        value("using std.time; const answer: Duration = 2 microseconds + 1 millisecond;").unwrap(),
        "501/500000"
    );

    assert!(value("dim Time; unit Second: Time; const answer: rational[Second] = 1 second;").is_err());
    assert!(value("const answer: rational = 1 second;").is_err());
}

#[test]
fn record_initializers_are_distinct_from_calls_and_statement_blocks() {
    let source = r#"
        type Pair<T> { a: T; b: T; }
        alias Numbers = Pair<int>;
        func total(pos flag: bool) -> int
        {
            let mut n = 0;
            if flag
            {
                n = Pair<int> { b = 2, a = 1, }.a;
            }
            return n + Numbers { a = 3, b = 4 }.b;
        }

        const answer: int = total(true);
    "#;

    assert_eq!(value(source), Ok("5".into()));

    for bad in [
        "Pair<int>(a = 1, b = 2)",
        "Numbers(a = 1, b = 2)",
        "Numbers { a = 1, a = 2 }",
        "Numbers { a = 1 }",
        "Numbers { a = 1, z = 2 }",
    ] {
        assert!(value(&source.replace("Numbers { a = 3, b = 4 }", bad)).is_err(), "{bad}");
    }

    assert!(value("type Weight = int; const answer: Weight = Weight { value = 5 };").is_err());
    assert!(value("func f(x: int) -> int = x; const answer: int = f { x = 5 };").is_err());
}

#[test]
fn yields_exit_only_the_enclosing_expression_and_preserve_loop_state() {
    let source = r#"
        func choose(pos n:int) -> int
            ensures(result > 0)
        {
            let mut total=0;

            for i in 0..n
            {
                let term =
                {
                    for j in 0..n
                    {
                        if j == i
                        {
                            yield { yield j + 1; };
                        }
                    }

                    yield 100;
                };
                total += term;
            }

            return total;
        }

        const answer:int=choose(5);
    "#;

    assert_eq!(value(source), Ok("15".into()));
    assert_eq!(value(&source.replace("yield { yield j + 1; };", "return 47;")), Ok("47".into()));

    assert_eq!(
        value(&source.replace("yield { yield j + 1; };", "return -1;")),
        Err(IssueKind::Contract)
    );
}

#[test]
fn check_block_scope_completeness_and_evaluation_order() {
    let formula = "func f()->int { let mut n=2; return n + { n = 3; yield n; }; } const answer:int=f();";

    assert_eq!(value(formula), Ok("5".into()));
    assert_eq!(value("const answer:int = 1 + { yield 2; } * 3;"), Ok("7".into()));

    assert_eq!(
        value("const answer:rational = { if true { yield 42; } yield 1 / 0; };"),
        Ok("42".into())
    );

    for bad in [
        "const answer:int={ let x=1; };",
        "const answer:int={ if true {yield 1;} };",
        "const answer:int={yield 1; yield 2;};",
        "const answer:int={return 1;};",
        "const answer:int={let a=1;yield a;}+a;",
        "func f()->int { yield 1; } const answer:int=f();",
        "func f()->int ensures({return 1;})=3; const answer:int=f();",
    ] {
        assert!(value(bad).is_err(), "{bad}");
    }
}

#[test]
fn nominal_cases_are_exhaustive_and_guards_are_lazy() {
    let w = files(&[include_str!("../../../docs/language/examples/sides.mr")]);

    assert_eq!(w.evaluate("examples.sides", "direction").unwrap().to_string(), "-5");
    assert_eq!(w.evaluate("examples.sides", "active").unwrap().to_string(), "false");

    let source = r#"
        enum Side { Buy; Sell; }
        alias Direction=Side;
        const answer:int=match Direction.Buy {
            case Side.Sell when 1 / 0 > 0 {yield 2;}
            case Direction.Buy when false == true {yield 3;}
            case Side.Buy {yield 5;}
            case _ {yield 6;}
        };
    "#;

    assert_eq!(value(source), Ok("5".into()));

    assert_eq!(
        value("const answer:int=match true { case false {yield 1;} case true {yield 2;} };"),
        Ok("2".into())
    );

    for bad in [
        source.replace("case _ {yield 6;}", ""),
        source.replace("case _", "case Side.Buy"),
        source.replace("case Side.Buy", "case _"),
        source.replace("Side.Sell", "Side.Elsewhere"),
        source.replace("alias Direction=Side;", "enum Direction {Buy;Sell;}"),
        source.replace("yield 6;", "yield true;"),
    ] {
        assert!(value(&bad).is_err(), "{bad}");
    }
}

#[test]
fn unused_enum_members_must_be_unique() {
    let source = SourceSnapshot::new(
        SourceRevision { file: 1, revision: 0 },
        "enum.mr",
        "module m; enum Side {Buy; Sell; Buy;}",
    )
    .unwrap();

    let w = Workspace::standard().update(source).unwrap();

    assert!(
        w.index(&|| false)
            .unwrap()
            .diagnostics
            .iter()
            .any(|e| e.kind == IssueKind::Duplicate)
    );
}

#[test]
fn nullable_values_short_circuit_at_the_nearest_result() {
    let w = files(&[include_str!("../../../docs/language/examples/sides.mr")]);

    assert_eq!(w.evaluate("examples.sides", "missing").unwrap().to_string(), "0");
    assert_eq!(w.evaluate("examples.sides", "spread").unwrap().to_string(), "1/50");

    let src = r#"
        func f(pos x:int?) -> int?
            ensures(result.is_present())
        {
            let y:int? =
            {
                let z:int = { yield x?; };
                yield z+1;
            };

            return match y
            {
                case ?v when v>0 {yield v;}
                case ?_ {yield 0;}
                case none {yield 42;}
            };
        }
        const answer:int?=f(none);
    "#;

    assert_eq!(value(src), Ok("42".into()));
    assert_eq!(value(&src.replace("f(none)", "f(7)")), Ok("8".into()));
    assert_eq!(value(&src.replace("f(none)", "f(-7)")), Ok("0".into()));

    let propagate = "func f(pos v:rational?)->rational? = v? + 1 / 0; const answer:rational?=f(none);";

    assert_eq!(value(propagate), Ok("none".into()));

    assert_eq!(
        value(&propagate.replace(" = v?", " ensures(result.is_present()) = v?")),
        Err(IssueKind::Contract)
    );
}

#[test]
fn nullable_states_require_explicit_handling() {
    for src in [
        "const answer:int=none;",
        "const x:int?=1; const answer:int=x?;",
        "const x:int?=1; const answer:int=x+1;",
        "const answer:int?=1?;",
        "const x:int?=none; const answer:int=match x {case ?v {yield v;}};",
        "const x:bool?=none; const answer:int=match x {case none {yield 1;} case ?true {yield 0;}};",
        "const x:int?=1; const answer:bool=x.is_present(1);",
    ] {
        assert!(value(src).is_err(), "{src}");
    }

    assert_eq!(value("const x:int?=none; const answer:bool=x.is_absent();"), Ok("true".into()));

    assert_eq!(
        value("const x:vector<real, ?>?=none; const answer:bool=x.is_absent();"),
        Ok("true".into())
    );

    assert_eq!(
        value(
            "func get<T>(pos x:T?,pos fallback:T)->T=match x {case ?v {yield v;} case none {yield fallback;}}; const x:int?=3; const answer:int=get(x,5);"
        ),
        Ok("3".into())
    );
}

#[test]
fn nominal_methods_share_instance_arguments_defaults_and_contracts() {
    let w = files(&[include_str!(
        "../../../docs/language/examples/declarations.mr"
    )]);

    assert_eq!(w.evaluate("research.declarations", "overlap").unwrap().to_string(), "true");

    let src = r#"
        type Box<T>
        {
            item:T;
            static func make(pos v:T)->Self = Self { item=v };
            func choose(pos alt:T=self.item)->T = alt;
            func keep<U>(pos other:U)->U = other;
            func same(pos x:Self)->bool = self.item == x.item;
        }

        const box:Box<int> = Box<int>.make(2);
        const answer:int=box.choose()+box.keep(3);
    "#;

    assert_eq!(value(src), Ok("5".into()));

    for bad in [
        src.replace("Box<int>.make(2)", "Box<int>.choose(2)"),
        src.replace("box.choose()", "box.make(2).item"),
        src.replace("Self { item=v }", "Self {item=self.item}"),
        src.replace("box.choose()", "box.choose(self=box)"),
        src.replace("box.keep(3)", "box.keep<bool>(3)"),
        src.replace("box.choose()", "if box.same(Box<bool>.make(true)) then 1 else 0"),
    ] {
        assert!(value(&bad).is_err(), "{bad}");
    }
}

#[test]
fn instance_methods_bind_receiver_once_and_enforce_exit_checks() {
    let source = r#"
        type Counter
        {
            n:int;
            func add(pos by:int)->Self
                requires(by>=0)
                ensures(result.n==self.n+by)
            {
                return Self { n=self.n+by };
            }
        }
        func run()->int
        {
            let mut i=0;
            let y={i+=1;yield Counter {n=i};}.add(3);
            return y.n+i;
        }
        const answer:int=run();
    "#;

    assert_eq!(value(source), Ok("5".into()));
    assert_eq!(value(&source.replace(".add(3)", ".add(-1)")), Err(IssueKind::Contract));
    assert_eq!(value(&source.replace("n=self.n+by", "n=self.n")), Err(IssueKind::Contract));
}

#[test]
fn lambdas_share_types_and_declarations_but_never_capture_values() {
    let source = r#"
        const offset:int=2;
        func unchanged<T>(pos value:T)->T
        {
            let identity=lambda(pos x:T)->T { return x; };
            return identity(value);
        }

        func call<T>(pos f:func(pos x:int)->T)->T = f(3);

        func run(pos limit:int)->int
        {
            let local=2;
            let bounded=lambda(pos x:int, pos bound:int)->int
                requires(x<=bound)
                ensures(result>x)
            {
                return x+offset;
            };

            let never_called=lambda()->int requires(false) { return 0; };
            let n=call(lambda(pos x:int)->int {return x;});

            return bounded(unchanged(n), limit);
        }

        const answer:int=if unchanged(true) then run(4) else 0;
    "#;

    assert_eq!(value(source), Ok("5".into()));
    assert_eq!(value(&source.replace("run(4)", "run(1)")), Err(IssueKind::Contract));
    assert_eq!(value(&source.replace("result>x", "result<x")), Err(IssueKind::Contract));

    for name in ["limit", "local", "now"] {
        let invalid = source.replace("x+offset", &format!("if true then x else {name}"));

        assert!(value(&invalid).is_err(), "{name}");
    }
}

#[test]
fn lambda_has_an_independent_receiver_and_model_scope() {
    let method = r#"
        type X {
            n:int;
            func read()->int {
                let read_value=lambda()->int { return self.n; };
                return read_value();
            }
        }
        const answer:int=X { n=3 }.read();
    "#;

    assert!(value(method).is_err());

    let w = files(&[r#"module m;
        model M {
            obs spot:int;
            out x:int=lambda()->int {return spot;}();
        }"#]);

    assert!(w.model("m", "M", &|| false).unwrap().unwrap().is_err());
}

#[test]
fn unfold_restarts_and_does_not_read_past_a_return_or_yield() {
    let source = r#"
        using std.iteration;

        func countdown(pos state: int) -> Step<int, int>?
        {
            if state == 0
            {
                return none;
            }

            return Step { state = state - 1, item = state };
        }

        func sum() -> int
        {
            let seq = unfold(initial = 3, next = countdown);
            let mut total = 0;

            for x in seq
            {
                for y in seq
                {
                    total += x * y;
                }
            }

            return total;
        }

        func short() -> int
        {
            let seq = unfold(
                initial = 1,
                next = lambda(pos state: int) -> Step<int, int>?
                    requires(state > 0)
                {
                    return Step { state = state - 1, item = state };
                },
            );

            let first =
            {
                for i in 0..2
                {
                    for x in seq
                    {
                        yield x;
                    }
                }

                yield 0;
            };

            for x in seq
            {
                return x + first;
            }

            return 0;
        }

        const answer: int = sum() + short();
    "#;

    assert_eq!(value(source), Ok("38".into()));

    assert_eq!(
        value(&source.replace("unfold(initial = 3,", "unfold(initial = 0,")),
        Ok("2".into())
    );

    assert_eq!(
        value(&source.replace("return x + first;", "let unused = x;")),
        Err(IssueKind::Contract)
    );
}

#[test]
fn unfold_preserves_absent_items_and_budgets_every_demand() {
    let w = files(&[r#"
        module m;

        using std.iteration;

        func traverse(pos n: int) -> int
        {
            let seq = unfold(
                initial = n,
                next = lambda(pos state: int) -> Step<int, int?>?
                {
                    if state == 0
                    {
                        return none;
                    }

                    return Step<int, int?> { state = state - 1, item = none };
                },
            );

            let mut items = 0;

            for x in seq
            {
                if x.is_absent()
                {
                    items += 1;
                }
            }

            return items;
        }
    "#]);

    let p = w.procedures("m", &|| false).unwrap().unwrap();
    let plan = &p.as_ref().as_ref().unwrap().plan;
    let entry = plan.routines.iter().position(|f| f.name.as_ref() == "m.traverse").unwrap();

    // traverse + unfold + two calls and iterations + final exhausted call.
    let mut vm = Machine::prepare(plan, Limits { work: 7, ..Default::default() }).unwrap();

    for n in [-1, 3] {
        assert!(matches!(
            vm.evaluate(entry, &[Data::Num(Number::Int(n))]).unwrap_err().cause,
            Cause::Limit
        ));
    }

    for n in [2, 0, 1] {
        assert_eq!(
            vm.evaluate(entry, &[Data::Num(Number::Int(n))]).unwrap().to_string(),
            n.to_string()
        );
    }
}

#[test]
fn iteration_requires_the_canonical_declaration() {
    let src = r#"
        type Iterator
        {
            initial: int;
            next: int;
        }

        func sum() -> int
        {
            let seq = Iterator { initial = 0, next = 1 };

            for x in seq
            {
                return x;
            }

            return 0;
        }

        const answer: int = sum();
    "#;

    assert_eq!(value(src), Err(IssueKind::TypeMismatch));
}

#[test]
fn scan_carries_silent_updates_and_drains_each_emission_before_reading_again() {
    let source = r#"
        using std.iteration;

        func combine(previous: int, item: int) -> Transition<int, int>
            requires(item >= 0)
        {
            if item == 0
            {
                return Transition
                {
                    state = previous + 1,
                    emitted = [],
                };
            }

            return Transition
            {
                state = previous + item,
                emitted = [previous, item],
            };
        }

        func observe() -> int
        {
            let raw: [int] = [0, 2, 0, 4];
            let events = items(raw);
            let observations = scan(events, initial = 0, apply = combine);
            let mut answer = 0;

            for x in observations
            {
                answer = 10 * answer + x;
            }

            return answer;
        }

        const answer: int = observe();
    "#;

    assert_eq!(value(source), Ok("1244".into()));
    assert_eq!(value(&source.replace("[0, 2, 0, 4]", "[]")), Ok("0".into()));

    let long = source.replace("[0, 2, 0, 4]", &format!("[{}1]", "0, ".repeat(350)));

    assert_eq!(value(&long), Ok("3501".into()));

    let invalid = source.replace("[0, 2, 0, 4]", "[0, 2, -1]");

    assert_eq!(value(&invalid), Err(IssueKind::Contract));

    let early = invalid.replace(
        "answer = 10 * answer + x;",
        "if x == 2
                {
                    return x;
                }",
    );

    assert_eq!(value(&early), Ok("2".into()));
}

#[test]
fn one_box_reversals_keep_source_event_time_and_the_prefix_availability() {
    let source = include_str!("../../../examples/empirical/renko.mr");
    let w = files(&[source]);
    let read = |name| w.evaluate("empirical.renko", name).unwrap();

    for (name, expected) in [
        ("first", ["2", "0", "2", "5", "10200"]),
        ("third", ["2", "2", "2", "5", "10600"]),
        ("fifth", ["4", "1", "4", "7", "10200"]),
    ] {
        let Data::Record(fields) = read(name) else {
            panic!("missing {name}");
        };

        assert_eq!(fields.iter().map(ToString::to_string).collect::<Vec<_>>(), expected);
    }

    let empty = files(&[&source.replace("replay(tape, wanted = 4)", "replay(tape, wanted = 5)")]);

    assert!(matches!(empty.evaluate("empirical.renko", "fifth").unwrap(), Data::Absent));
}

#[test]
fn explicit_grids_keep_affine_identity_and_round_from_the_anchor() {
    let source = r#"
        using std.time;
        const open: Instant = origin<Instant> - 4 seconds;
        const t: Instant = open + 5 seconds;
        const answer: Duration = round(t, 2 seconds, open) - open;
    "#;

    assert_eq!(value(source), Ok("4".into()));

    assert_eq!(
        value(&source.replace("round(t, 2 seconds, open)", "ceil(anchor=open, step=2 seconds, x=t)")),
        Ok("6".into())
    );

    assert_eq!(
        value(&source.replace("round(t, 2 seconds, open)", "floor(open, 3 seconds)")),
        Ok("-2".into())
    );

    assert_eq!(value("const answer:int=round(-5, 2);"), Ok("-4".into()));
    assert_eq!(value("const answer:int=round(-7, 2);"), Ok("-8".into()));
    assert_eq!(value("const answer:int=ceil(-3.21, 1);"), Ok("-3".into()));

    for bad in [
        "round(t, to_real(2), open)",
        "ceil(t, 0 seconds)",
        "floor(t, -1 second)",
        "round(t, 2 seconds, 1 second)",
        "ceil(t)",
        "round(t, open)",
    ] {
        assert!(value(&source.replace("round(t, 2 seconds, open)", bad)).is_err(), "{bad}");
    }
}

#[test]
fn explicit_quantisation_crosses_numeric_domains_only_through_the_declared_step() {
    let source = r#"
        using std.time;
        const wait_time: real[Second] = 0.00000000025;
        const answer: Duration = ceil(wait_time, 1 nanosecond);
    "#;

    assert_eq!(value(source), Ok("1/1000000000".into()));
    assert_eq!(value(&source.replace("ceil(", "round(")), Ok("0".into()));
    assert!(value(&source.replace("1 nanosecond", "to_real(1)")).is_err());
}

#[test]
fn collections_preserve_versions_and_logical_insertion_order() {
    let source = r#"
        using std.collections;
        func probe()->int {
            let empty=Map<int,int>.empty();
            let first=empty.insert(1,5).insert(2,6);
            let replaced=first.insert(1,7);
            let last=replaced.remove(1).insert(1,8);
            let mut total=first.get(1).required();
            for entry in entries(last) {
                total=10*total+entry.value;
            }
            return total + empty.count() + replaced.key_at(0) - 1;
        }
        const answer:int=probe();
    "#;

    assert_eq!(value(source), Ok("568".into()));

    let source = r#"
        using std.collections;
        func probe()->int {
            let first=Set<int>.empty().insert(1).insert(2).insert(1);
            let last=first.remove(1).insert(1);
            let mut total=0;
            for x in members(first) { total=10*total+x; }
            for x in members(last) { total=10*total+x; }
            return total;
        }
        const answer:int=probe();
    "#;

    assert_eq!(value(source), Ok("1221".into()));
}

#[test]
fn collection_keys_check_types_and_hash_by_language_equality() {
    for expr in [
        "Map<int, bool>.empty().get(1).is_absent()",
        "Set<int?>.empty().insert(none).insert(0).count()==2",
        "Set<real>.empty().insert(0.0).contains(-0.0)",
        "Set<int>.empty().insert(1).remove(2).contains(1)",
        "Set<vector<int,2>>.empty().insert([1,2]).contains([1,2])",
        "Set<matrix<int,2,2>>.empty().insert(original').contains([[1,3],[2,4]])",
        "Set<Pair>.empty().insert(Pair { a=1,b=true }).contains(Pair { a=1,b=true })",
    ] {
        let s = format!(
            "using std.collections; type Pair {{a:int;b:bool;}} const original:matrix<int,2,2> =[[1,2],[3,4]]; const answer:bool={expr};"
        );

        assert_eq!(value(&s), Ok("true".into()), "{expr}");
    }

    for expr in [
        "Map<int,int>.empty().insert(true,1).count()",
        "Set<Bad>.empty().count()",
        "Set<func(pos n:int)->int>.empty().count()",
        "Set<int>.empty().key_at(0)",
    ] {
        let s = format!("using std.collections; type Bad {{f:func(pos n:int)->int;}} const answer:int={expr};");

        assert!(value(&s).is_err(), "{expr}");
    }
}

#[test]
fn approximate_grouping_warns_without_altering_equality() {
    let source = r#"
        module m;
        using std.collections;
        func group(pos x:real)->Set<real> = Set<real>.empty().insert(x * x);
    "#;

    for (term, count) in [("x * x", 1), ("round(x * x, 0.1)", 0)] {
        let w = files(&[&source.replace("x * x", term)]);
        let result = w.diagnostics(1, &|| false).unwrap();

        assert!(!result.has_errors(), "{result:?}");
        assert_eq!(result.iter().filter(|w| w.kind == IssueKind::ApproximateKey).count(), count);
    }
}

#[test]
fn routine_information_counts_control_and_transitive_sources() {
    let source = r"func choose(pos hidden:bool,pos public:int)->int
        ensures(!depends_on(result,hidden))
        = if hidden then public else 1;
        const answer:int=choose(false,2);";

    assert_eq!(value(source), Err(IssueKind::Contract));

    let good = source.replace("!depends_on(result,hidden)", "depends_only_on(result,public,hidden)");

    assert_eq!(value(&good), Ok("1".into()));

    let indirect = r"func first(pos a:int,pos b:int)->int = a;
        func select_value(pos price:int,pos outcome:int)->int
            ensures(depends_only_on(result,price))
            ensures(depends_on(result,price))
            = first(price,outcome);
        const answer:int=select_value(10,20);";

    assert_eq!(value(indirect), Ok("10".into()));

    assert_eq!(
        value(&indirect.replace("first(price,outcome)", "first(outcome,price)")),
        Err(IssueKind::Contract)
    );

    let early = r"func select_value(pos hidden:bool)->int
            ensures(!depends_on(result,hidden))
            { if hidden {return 7;} return 3; }
        const answer:int=select_value(false);";

    assert_eq!(value(early), Err(IssueKind::Contract));
}

#[test]
fn conditional_information_uses_existing_guard_and_honours_proved_paths() {
    let source = r"func pick(pos flag:bool,pos hidden:int)->int
        ensures(!depends_on(result,hidden))
        = if flag then hidden else 2;
        const answer:int=pick(false,9);";

    assert_eq!(value(source), Ok("2".into()));
    assert_eq!(value(&source.replace("pick(false", "pick(true")), Err(IssueKind::Contract));

    let fixed = source.replace(
        "ensures(!depends_on(result,hidden))",
        "static requires(!depends_on(if flag then hidden else 2,hidden))",
    );

    assert_eq!(value(&fixed), Err(IssueKind::Contract));

    let restricted = fixed.replace("static requires", "requires(!flag) static requires");

    assert_eq!(value(&restricted), Ok("2".into()));
    assert_eq!(value(&source.replace("ensures", "requires(!flag) ensures")), Ok("2".into()));

    assert_eq!(
        value(&source.replace(
            "ensures(!depends_on(result,hidden))",
            "when(!flag){ ensures(!depends_on(result,hidden)) }"
        )),
        Ok("2".into())
    );

    let guarded = source.replace("if flag then hidden else 2", "hidden").replace(
        "ensures(!depends_on(result,hidden))",
        "when(flag){ ensures(!depends_on(result,hidden)) }",
    );

    assert_eq!(value(&guarded), Ok("9".into()));
    assert_eq!(value(&guarded.replace("pick(false", "pick(true")), Err(IssueKind::Contract));
}

#[test]
fn model_information_follows_definitions_without_forcing_unused_sources() {
    let source = r"module m;
        model M {
            obs x:int;
            obs hidden:int;
            def copied = x;
            def filtered ensures(depends_only_on(result,x)) = copied;
            out selected:int ensures(!depends_on(result,hidden)) = filtered;
        }";

    for (input, valid) in [("x", true), ("hidden", false)] {
        let w = files(&[&source.replace("copied = x", &format!("copied = {input}"))]);
        let bound = w.model("m", "M", &|| false).unwrap().unwrap();

        let check = bound.as_ref().as_ref().map_err(|e| e.kind).and_then(|model| {
            let site = w.source(1).unwrap().span(0..0).unwrap();
            let root = model.outputs["selected"].0;

            millrace::ModelProgram::compile(model, &[root], site).map_err(|e| e.kind)
        });

        assert_eq!(check.is_ok(), valid, "{input} {:?}", check.err());
    }
}

#[test]
fn routine_information_preserves_nested_choices_and_record_fields() {
    let code = r"func decide(pos disclose:bool,pos secret:int)->int
                = if disclose then secret else 5;
            func public_value(pos flag:bool,pos hidden:int)->int
                ensures(!depends_on(result,hidden))
                = decide(flag,hidden);
            const answer:int=public_value(false,7);";

    assert_eq!(value(code), Ok("5".into()));

    assert_eq!(
        value(&code.replace("public_value(false", "public_value(true")),
        Err(IssueKind::Contract)
    );

    let record = r"type Pair { visible:int; private_value:int; }
        func read_price(pos a:int,pos b:int)->int
            ensures(depends_only_on(result,a))
        {
            let pair=Pair { visible=a, private_value=b, };
            return pair.visible;
        }
        const answer:int=read_price(3,4);";

    assert_eq!(value(record), Ok("3".into()));

    assert_eq!(
        value(&record.replace("pair.visible", "pair.private_value")),
        Err(IssueKind::Contract)
    );
}

#[test]
fn iterator_callbacks_distinguish_same_typed_arguments() {
    let source = r#"
        using std.iteration;
        using std.queries;

        func above(context: int, item: int) -> bool = item > context;

        func run() -> int
        {
            let rows = items<int>([1, 2, 3]);

            let selected = filter_with(rows, keep = above, context = 1);

            return sum(selected);
        }

        const answer: int = run();
    "#;

    assert_eq!(value(source), Ok("5".into()));

    let positional = source.replace("keep = above, context = 1", "1, above");

    assert!(value(&positional).is_err());

    let wrong_signature = source.replace("context: int, item: int", "pos context: int, pos item: int");

    assert!(value(&wrong_signature).is_err());
}

#[test]
fn iterator_queries_are_lazy_and_preserve_order_and_explicit_context() {
    let source = r#"
        using std.iteration;
        using std.queries;

        func above(context: int, item: int) -> bool = item > context;

        func positive(pos item: int) -> bool = item > 0;

        func square(pos item: int) -> int
            requires(item < 10)
            = item * item;

        func reduce(previous: int, item: int) -> int = previous * 10 + item;

        func run() -> int
        {
            let data: [int] = [-2, 1, -1, 2, 3];
            let input = items(data);

            let valid = filter(input, keep = positive);
            let eligible = filter_with(input, context = 1, keep = above);
            let squares = map(valid, apply = square);
            let total = fold(squares, initial = 0, update = reduce);

            return sum(squares) + total + count(valid) + first(valid).required() + last(eligible).required();
        }

        const answer: int = run();
    "#;

    assert_eq!(value(source), Ok("170".into()));

    let late = source.replace("2, 3]", "2, 10]");

    assert_eq!(value(&late), Err(IssueKind::Contract));

    let early = late
        .replace(
            "let total = fold(squares, initial = 0, update = reduce);",
            "return first(squares).required();",
        )
        .replace(
            "return sum(squares) + total + count(valid) + first(valid).required() + last(eligible).required();",
            "",
        );

    assert_eq!(value(&early), Ok("1".into()));
}

#[test]
fn ordered_means_preserve_units_absence_and_small_addends() {
    let exact = r#"
        using std.iteration;
        using std.queries;

        dim Length;
        unit M: Length;

        func run() -> rational[M]?
        {
            let data: [rational[M]] = [1, 2, 3, 4];
            let input = items(data);

            return mean(input);
        }

        const answer: rational[M]? = run();
    "#;

    assert_eq!(value(exact), Ok("5/2".into()));
    assert_eq!(value(&exact.replace("[1, 2, 3, 4]", "[]")), Ok("none".into()));

    let rounded = exact
        .replace("rational", "real")
        .replace("mean(input)", "mean_real(input)")
        .replace("[1, 2, 3, 4]", "[10000000000000000, 3, -10000000000000000]");

    assert_eq!(value(&rounded), Ok("1".into()));
}

#[test]
fn keyed_reductions_and_joins_preserve_first_occurrence_and_left_order() {
    let source = r#"
        using std.iteration;
        using std.collections;
        using std.grouping;

        func key_of(pos item: int) -> int = item;

        func add(previous: int, item: int) -> int = previous + item;

        func summarize() -> int
        {
            let data: [int] = [3, 1, 2, 3, 2];
            let keys: [int] = [1, 3];
            let rows = items(data);
            let allowed = items(keys);

            let index = index_by(allowed, key_of = key_of);
            let selected = join(rows, index = index, key_of = key_of);
            let totals = group_by(rows, key_of = key_of, initial = 0, update = add);

            let mut acc = 0;

            for pair in selected
            {
                acc = acc * 10 + pair.right;
            }

            return acc + totals.value_at(0).value + lag(rows, offset = 2).required();
        }

        const answer: int = summarize();
    "#;

    assert_eq!(value(source), Ok("321".into()));
    assert_eq!(value(&source.replace("[1, 3]", "[3, 1]")), Ok("321".into()));
    assert_eq!(value(&source.replace("[1, 3]", "[1, 3, 1]")), Err(IssueKind::Contract));

    assert_eq!(
        value(&source.replace("lag(rows, offset = 2)", "lag(rows, offset = -1)")),
        Err(IssueKind::Contract)
    );

    assert_eq!(
        value(&source.replace("lag(rows, offset = 2)", "lag(rows, offset = 0)")),
        Ok("321".into())
    );

    assert_eq!(
        value(&source.replace("lag(rows, offset = 2)", "lag(rows, offset = 1)")),
        Ok("322".into())
    );
}

#[test]
fn a_present_group_can_hold_an_absent_accumulator() {
    let source = r#"
        using std.iteration;
        using std.collections;
        using std.grouping;

        func identity(pos item: int) -> int = item;

        func alternate(previous: int?, item: int) -> int?
        {
            if previous.is_present()
            {
                return none;
            }

            return item;
        }

        func grouped() -> int?
        {
            let input: [int] = [6, 6];
            let rows = items(input);
            let initial: int? = 1;

            let totals = group_by(
                rows,
                key_of = identity,
                initial = initial,
                update = alternate,
            );

            return totals.value_at(0).value;
        }

        const answer: int? = grouped();
    "#;

    assert_eq!(value(source), Ok("6".into()));
}

#[test]
fn nested_materialization_is_explicit_and_never_mutates_the_input() {
    let source = r#"
        using std.iteration;
        using std.queries;

        func ordered(pos item: [int]) -> [int]
        {
            let input = items(item);

            return sort(input);
        }

        func run() -> int
        {
            let data: [[int]] = [[3, 1, 1], [], [9, -2]];
            let rows = items(data);
            let projected = map(rows, apply = ordered);
            let sorted = collect(projected);

            return sorted[0][0] * 100 + sorted[0][1] * 10 + sorted[2][0] + data[0][0] + length(sorted[1]);
        }

        const answer: int = run();
    "#;

    assert_eq!(value(source), Ok("111".into()));
    assert_eq!(value(&source.replace("sort(input)", "collect(input)")), Ok("322".into()));
    assert_eq!(value(&source.replace("sort(input)", "input.sorted()")), Err(IssueKind::Unknown));
}

#[test]
fn materialization_distinguishes_end_of_input_from_an_absent_item() {
    let source = r#"
        using std.iteration;
        using std.queries;

        func run() -> bool
        {
            let data: [int?] = [none, 1, none];
            let seq = items(data);
            let copy = collect(seq);

            return length(copy) == 3 && copy[0].is_absent() && copy[1].required() == 1 && copy[2].is_absent();
        }

        const answer: bool = run();
    "#;

    assert_eq!(value(source), Ok("true".into()));
}

#[test]
fn sorting_budget_failure_drops_the_partial_buffer_before_reuse() {
    let w = files(&[r#"
        module m;

        using std.iteration;
        using std.queries;

        func ordered(pos data: [int]) -> int
        {
            let input = items(data);
            let output = sort(input);

            return length(output);
        }
    "#]);

    let p = w.procedures("m", &|| false).unwrap().unwrap();
    let plan = &p.as_ref().as_ref().unwrap().plan;
    let entry = plan.routines.iter().position(|f| f.name.as_ref() == "m.ordered").unwrap();
    let mut vm = Machine::prepare(plan, Limits { work: 40, ..Default::default() }).unwrap();

    let data = |n: i64| Data::List((0..n).map(|i| Data::Num(Number::Int(i))).collect());

    for _ in 0..2 {
        assert!(matches!(vm.evaluate(entry, &[data(10)]).unwrap_err().cause, Cause::Limit));
        assert_eq!(vm.evaluate(entry, &[data(2)]).unwrap().to_string(), "2");
    }
}

#[test]
fn bulk_membership_preserves_query_order_across_sets_maps_and_removal() {
    let source = r#"
        using std.collections;

        func test(pos keys: [int]) -> int
        {
            let group = Set<int>.empty().insert(3).insert(9).remove(9);
            let weights = Map<int, bool>.empty().insert(3, false);

            let a = group.contains_many(keys);
            let b = weights.contains_many(keys);
            let mut n = 0;

            for i in 0..length(keys)
            {
                if a[i] != b[i] || a[i] != (keys[i] == 3)
                {
                    return -1;
                }

                if a[i]
                {
                    n += 1;
                }
            }

            return n;
        }

        const answer: int = test([3, 5, 9]);
    "#;

    assert_eq!(value(source), Ok("1".into()));

    let probes = format!("[{}9, 3]", "5, 9, 3, ".repeat(128));

    assert_eq!(value(&source.replace("[3, 5, 9]", &probes)), Ok("129".into()));
}

#[test]
fn default_evaluation_handles_deep_calls_and_long_finite_loops() {
    let source = r#"
func count(pos x: int) -> int = if x > 0 then count(x - 1) + 1 else 0;

func sum_to(n: int) -> int
{
    let mut total: int = 0;

    for i in 0..n
    {
        total += i;
    }

    return total;
}

const answer: int = sum_to(n = 1000000) + count(512);
"#;

    assert_eq!(value(source).unwrap(), "499999500512");
}
