use millrace_diagnostics::IssueKind;
use millrace_expression_ir::routine::Data;
use millrace_frontend::Workspace;
use millrace_numerics::Number;
use millrace_source::{SourceRevision, SourceSnapshot};
use millrace_vm::procedure::{Cause, Limits, Machine};

fn files(programs: &[&str]) -> Workspace {
    let mut w = Workspace::standard();
    for (i, s) in programs.iter().enumerate() {
        let id = i as u32 + 1;
        w = w
            .update(
                SourceSnapshot::new(
                    SourceRevision {
                        file: id,
                        revision: 0,
                    },
                    "test.mr",
                    *s,
                )
                .unwrap(),
            )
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
fn algebra() {
    let w = files(&[include_str!("../../../docs/language/examples/algebra.mr")]);
    for (key, expected) in [
        ("variance", "3"),
        ("estimate", "[7/10, 7/10]"),
        ("rss", "1/5"),
    ] {
        assert_eq!(
            w.evaluate("research.algebra", key).unwrap().to_string(),
            expected
        )
    }
    let p = w
        .procedures("research.algebra", &|| false)
        .unwrap()
        .unwrap();
    let p = &p.as_ref().as_ref().unwrap().plan;
    let entry = p
        .roots
        .iter()
        .find(|r| r.0.ends_with(".estimate"))
        .unwrap()
        .1;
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
    assert_eq!(
        w.evaluate("research.portfolio", "market_value")
            .unwrap()
            .to_string(),
        "8000"
    );
    assert_eq!(
        w.evaluate("research.declarations", "payment")
            .unwrap()
            .to_string(),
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
        "axis Reverse = {B,A}; const held: vector<Shares<Reverse>, Reverse>",
    );
    assert!(
        files(&[d, &wrong])
            .evaluate("research.portfolio", "market_value")
            .is_err()
    );
    assert_eq!(
        files(&[&d.replace("Probability(0.75)", "Probability(1.25)")])
            .evaluate("research.declarations", "payment")
            .unwrap_err()
            .kind,
        IssueKind::Contract
    );
    assert_eq!(value("type Weight = rational requires(value > 0); const answer: rational = Weight(0.75).value;").unwrap(),"3/4")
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
    let source =
        "module m; func down(pos x: int) -> int { if x == 0 { return 7; } return down(x-1); }";
    let w = files(&[source]);
    let p = w.procedures("m", &|| false).unwrap().unwrap();
    let mut vm = Machine::prepare(
        &p.as_ref().as_ref().unwrap().plan,
        Limits {
            depth: 4,
            ..Default::default()
        },
    )
    .unwrap();
    let call = |vm: &mut Machine<'_>, i| vm.evaluate(0, &[Data::Num(Number::Int(i))]);
    assert!(matches!(call(&mut vm, 4).unwrap_err().cause, Cause::Limit));
    assert_eq!(call(&mut vm, 3).unwrap().to_string(), "7");
}
#[test]
fn conformance_modules_keep_imported_obligations() {
    let cases = include_str!("../../../docs/language/conformance.md");
    let declarations = include_str!("../../../docs/language/examples/declarations.mr");
    let portfolio = include_str!("../../../docs/language/examples/portfolio.mr");
    for block in cases.split("```mr\n").skip(1) {
        let program = block.split_once("```").unwrap().0;
        let first = program.lines().next().unwrap();
        let Some(module) = first
            .strip_prefix("module controls.")
            .and_then(|s| s.strip_suffix(';'))
        else {
            continue;
        };
        let w = files(&[program, declarations, portfolio]);
        let reports = w.diagnostics(1, &|| false).unwrap();
        let invalid = matches!(
            module,
            "units" | "cycle" | "calls" | "invariants" | "forgery" | "contracts"
        );
        assert_eq!(reports.has_errors(), invalid, "{module}: {reports:?}");
        if module == "invariants" {
            let issue = reports.iter().next().unwrap();
            assert_eq!(issue.kind, IssueKind::Contract);
            assert_eq!(issue.span.source().file, 1);
            assert_eq!(issue.related[0].source().file, 2);
        }
        if module == "complex_solve" {
            assert_eq!(
                w.evaluate("controls.complex_solve", "x")
                    .unwrap()
                    .to_string(),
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
    assert_eq!(
        w.evaluate_with_evidence("m", "answer")
            .unwrap()
            .solves
            .len(),
        1
    );
    assert!(
        value("func f()->int ensures(hidden>0){let hidden=1;return hidden;} const answer:int=f();")
            .is_err()
    );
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
        Limits {
            evidence_entries: 3,
            ..Default::default()
        },
        Limits {
            work: 2,
            ..Default::default()
        },
    ] {
        let mut vm = Machine::prepare(plan, limits).unwrap();
        assert!(matches!(
            vm.evaluate(0, &[Data::Num(Number::Int(2))])
                .unwrap_err()
                .cause,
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
        "type Row { price:Positive; } const answer:Row=Row(price=0);",
        "const answer:int=Positive(0);",
        "func f(pos x:Positive)->int=1; const answer:int=f(0);",
        "func f()->Positive=0;const answer:int=f();",
        "alias Other=Positive; const answer:Other=0;",
    ] {
        assert_eq!(
            value(&format!("qty Positive=int requires(value>0); {s}")),
            Err(IssueKind::Contract),
            "{s}"
        );
    }
}
