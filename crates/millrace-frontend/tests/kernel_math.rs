use millrace::{Evaluator, Kernel, Problem, specialize};
use millrace_frontend::Workspace;
use millrace_source::{SourceRevision, SourceSnapshot};

fn build(text: &str) -> Result<Kernel, Problem> {
    let s = SourceSnapshot::new(SourceRevision { file: 1, revision: 0 }, "m.mr", format!("module m; {text}")).unwrap();
    let site = s.span(0..6).unwrap();
    let w = Workspace::standard().update(s).unwrap();

    let (plan, entry) = w.selected_function("m", "test", site, &|| false).unwrap();

    specialize(&plan, entry)
}

#[test]
fn derivative_reuse_and_recovery() {
    let plan = build(
        "func phi(pos z: real) -> real = 0.5 * erfc(-z / sqrt(2.0));
        func test(x: real, t: real) -> real requires(t > 0.0) = phi(x * sqrt(t)) + x ^ 2;",
    )
    .unwrap();

    let mut vm = Evaluator::new(&plan);
    let mut g = [0.; 2];
    let x = [0.25, 4.];
    let y = vm.vjp(&x, 1., &mut g).unwrap();
    let cold = vm.work();

    assert!((y - 0.7539624612740131).abs() < 1e-14);

    let (_, d) = vm.jvp(&x, &[2., 3.]).unwrap();

    assert_eq!(vm.work(), 0);
    assert!((d - 2. * g[0] - 3. * g[1]).abs() < 1e-14);
    assert!((g[0] - 1.204130653528599).abs() < 1e-14);
    assert!((g[1] - 0.0220040829227687).abs() < 1e-14);

    vm.value(&[0.5, 4.]).unwrap();
    assert!(vm.work() < cold && vm.work() > 0);
    assert!(matches!(vm.value(&[0., -1.]), Err(Problem::Contract(_))));
    assert_eq!(vm.value(&x), Ok(y));
    assert_eq!(vm.work(), cold);
}

#[test]
fn reverse_replays_partial_blocks() {
    let plan = build("func test(x: real, a: real, z: real) -> real = x * a + z;").unwrap();
    let mut vm = Evaluator::new(&plan);
    let mut scratch = [0.; 7];

    assert_eq!(vm.recurrence(1., 2., &[1.; 10], 3, &mut scratch), Ok((2047., 9217.)));
    assert_eq!(vm.recurrence(1., 2., &[1.; 10], 3, &mut scratch[..6]), Err(Problem::Limit));
}

#[test]
fn refuse_control_flow_and_kinks() {
    assert!(matches!(
        build("func test(x: real) -> real = if x > 0.0 then 2.0 else 0.0;"),
        Err(Problem::Unsupported(_))
    ));

    let indicator = build("func test(x: real) -> real = if x > 0.0 then 1.0 else 0.0;").unwrap();
    let mut discrete = Evaluator::new(&indicator);

    assert_eq!(discrete.value(&[1.]), Ok(1.));
    assert!(matches!(discrete.jvp(&[1.], &[1.]), Err(Problem::Nondifferentiable(_))));

    let plan = build("func test(x: real) -> real = max(x, 0.0);").unwrap();
    let mut vm = Evaluator::new(&plan);

    assert!(matches!(vm.jvp(&[0.], &[1.]), Err(Problem::Nondifferentiable(_))));
}

#[test]
fn llvm_batch_preserves_tail_faults_and_primal_bits() {
    use millrace::native::kernel_math::generate_batch;
    use std::{fs, process::Command, time::Instant};

    let plan = build(
        r"
        func test(x: real, a: real) -> real
            requires(x > 0.0 && (x == 1.0 || ln(x - 1.0) >= 0.0))
            = (a * x + x) ^ 2;
    ",
    )
    .unwrap();

    let mut vm = Evaluator::new(&plan);
    let code = generate_batch(&plan).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("batch.rs");
    let exe = dir.path().join(format!("batch{}", std::env::consts::EXE_SUFFIX));

    let scalar = (1..=19)
        .map(|i| vm.value(&[i as f64, 1.3]).unwrap().to_bits())
        .collect::<Vec<_>>();

    let harness = r#"
fn main(){
    let mut x:Vec<_>=(1..=19).map(|i|i as f64).collect();
    let mut out=[0.;19];
    let a=[1.3;19];
    let call=|x:&[f64],out:&mut [f64]|evaluate(&[x,&a],out,|_|unreachable!());
    call(&x,&mut out).unwrap();
    assert_eq!(out.map(f64::to_bits),EXPECTED);
    x[10]=-1.;
    x[13]=f64::MAX;
    assert_eq!(call(&x,&mut out).unwrap_err().0,10);
    x[10]=10.;
    assert_eq!(call(&x,&mut out).unwrap_err().0,13);
    assert!(call(&x[..12],&mut out).is_err());
}
"#
    .replace("EXPECTED", &format!("{scalar:?}"));

    fs::write(&input, code.source + &harness).unwrap();

    let start = Instant::now();

    let built = Command::new("rustc")
        .current_dir(dir.path())
        .args(["--edition=2024", "-O", "--emit=asm,link", "batch.rs"])
        .output()
        .unwrap();

    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));

    let asm = fs::read_to_string(dir.path().join("batch.s")).unwrap();

    let packed = asm
        .lines()
        .filter(|l| l.contains("mulpd") || l.contains("fmul") && l.contains(".2d"))
        .count();

    eprintln!(
        "LLVM build {:?}, {} bytes, {packed} packed multiplies",
        start.elapsed(),
        fs::metadata(&exe).unwrap().len()
    );

    assert!(Command::new(exe).status().unwrap().success());
}

#[test]
fn repeated_schedule_rebinds_and_recovers_after_failures() {
    let plan = build("func test(a: real, x: real) -> real requires(a > 0.0, x > 0.0) = sqrt(a) / x;").unwrap();
    let mut worker = millrace::Repeated::new(&plan, 1).unwrap();

    assert_eq!(worker.value(&[2.]), Err(Problem::Shape));
    worker.bind(&[4.]).unwrap();
    assert_eq!(worker.value(&[1.]), Ok(2.));
    assert!(matches!(worker.value(&[0.]), Err(Problem::Contract(_))));
    assert_eq!(worker.value(&[4.]), Ok(0.5));

    worker.bind(&[-1.]).unwrap();
    assert!(matches!(worker.value(&[1.]), Err(Problem::Contract(_))));
    worker.bind(&[9.]).unwrap();
    assert_eq!(worker.value(&[2.]), Ok(1.5));
    assert_eq!(worker.bind(&[]), Err(Problem::Shape));
    assert_eq!(worker.value(&[2.]), Err(Problem::Shape));
}

#[test]
fn raw_comparisons_cannot_bypass_indicator_checks() {
    use millrace_execution_ir::kernel_math::{Node, Op};

    let plan = build("func test(a: real) -> real = a * a;").unwrap();
    let site = plan.nodes()[0].site;
    let test = Node { op: Op::Gt, a: 0, b: 1, site };
    let leak = Node { op: Op::Mul, a: 2, b: 1, site };

    assert_eq!(Kernel::checked(2, vec![test], 2).unwrap_err(), Problem::Shape);
    assert_eq!(Kernel::checked(2, vec![test, leak], 3).unwrap_err(), Problem::Shape);

    let indicator = Node { op: Op::Indicator, a: 2, b: 2, site };
    let checked = Kernel::checked(2, vec![test, indicator], 3).unwrap();

    use millrace_vm::kernel_math::{Enclosure, Enclosures};

    let mut bounds = Enclosures::new(&checked);
    let zero = Enclosure::point(0.);
    let uncertain = Enclosure { lower: -0.01, upper: 0.03 };

    assert_eq!(bounds.evaluate(&[uncertain, zero]).unwrap(), Enclosure { lower: 0., upper: 1. });
    assert_eq!(bounds.evaluate(&[Enclosure::point(0.01), zero]).unwrap(), Enclosure::point(1.));

    assert!(matches!(checked.check_derivative(1), Err(Problem::Nondifferentiable(_))));
}

#[test]
fn interval_arithmetic_contains_all_point_evaluations_and_refuses_a_pole() {
    use millrace_vm::kernel_math::{Enclosure, Enclosures};

    let plan = build("func test(x: real, y: real) -> real = (x - y) * (x + y) / y;").unwrap();
    let mut bounds = Enclosures::new(&plan);
    let mut vm = Evaluator::new(&plan);
    let x = Enclosure { lower: -2., upper: 3. };

    assert!(bounds.evaluate(&[x, x]).is_err());

    for sign in [-1., 1.] {
        let y = if sign < 0. {
            Enclosure { lower: -4., upper: -0.5 }
        } else {
            Enclosure { lower: 0.5, upper: 4. }
        };

        let interval = bounds.evaluate(&[x, y]).unwrap();

        for i in -20..=30 {
            for j in 5..=40 {
                let point = vm.value(&[i as f64 / 10., sign * j as f64 / 10.]).unwrap();

                assert!(interval.lower <= point && point <= interval.upper);
            }
        }
    }
}

#[test]
fn lazy_guards_survive_specialization_and_reuse() {
    let plan = build(
        r"
        func test(x: real) -> real
            requires(x == 0.0 || (x > 0.0 && ln(x) >= 0.0))
            = x * x;
    ",
    )
    .unwrap();

    use millrace_vm::kernel_math::{Enclosure, Enclosures};

    let mut bounds = Enclosures::new(&plan);
    let range = bounds.evaluate(&[Enclosure::point(0.)]).unwrap();

    assert!(range.lower <= 0. && range.upper >= 0.);
    assert!(bounds.evaluate(&[Enclosure { lower: -1., upper: 1. }]).is_err());

    let mut vm = Evaluator::new(&plan);
    let mut repeated = millrace::Repeated::new(&plan, 1).unwrap();

    repeated.bind(&[]).unwrap();

    for x in [0., 1., -1., 2., 0., 0.5, 4.] {
        let result = vm.value(&[x]);

        assert_eq!(result, repeated.value(&[x]));

        if x == 0. || x >= 1. {
            assert_eq!(result, Ok(x * x));
            assert_eq!(vm.jvp(&[x], &[1.]), Ok((x * x, 2. * x)));
        } else {
            assert!(matches!(result, Err(Problem::Contract(_))));
        }
    }
}

#[test]
fn wide_inputs_rebind_and_differentiate_across_word_boundaries() {
    let args = (0..130).map(|i| format!("p{i}: real")).collect::<Vec<_>>().join(",\n    ");
    let plan = build(&format!("func test(\n    {args},\n) -> real = p129 * p64 + p0;")).unwrap();

    let mut vm = Evaluator::new(&plan);
    let mut inputs = [2.; 130];

    assert_eq!(vm.value(&inputs), Ok(6.));
    inputs[129] = 4.;
    assert_eq!(vm.value(&inputs), Ok(10.));
    inputs[128] = 12.;
    assert_eq!(vm.value(&inputs), Ok(10.));
    assert_eq!(vm.work(), 0);

    let mut gradient = [0.; 130];

    assert_eq!(vm.vjp(&inputs, 1., &mut gradient), Ok(10.));
    assert_eq!((gradient[0], gradient[64], gradient[129]), (1., 4., 2.));
    assert_eq!(vm.jvp(&inputs, &gradient), Ok((10., 21.)));

    let mut repeat = millrace::Repeated::new(&plan, 1).unwrap();

    repeat.bind(&inputs[..129]).unwrap();
    assert_eq!(repeat.value(&[4.]), Ok(10.));
    assert_eq!(repeat.value(&[5.]), Ok(12.));
}

#[test]
fn long_kernel_repeated_schedule_preserves_the_final_node() {
    use millrace_execution_ir::kernel_math::{Node, Op};

    let source = SourceSnapshot::new(SourceRevision { file: 1, revision: 0 }, "kernel.mr", "x").unwrap();
    let site = source.span(0..1).unwrap();
    let mut nodes = vec![Node { op: Op::Constant(1.), a: 0, b: 0, site }; 65536];

    nodes.push(Node { op: Op::Add, a: 0, b: 1, site });

    let plan = Kernel::checked(1, nodes, 65537).unwrap();

    let mut repeat = millrace::Repeated::new(&plan, 1).unwrap();

    repeat.bind(&[]).unwrap();
    assert_eq!(repeat.value(&[2.]), Ok(3.));
    assert_eq!(repeat.value(&[4.]), Ok(5.));
}
