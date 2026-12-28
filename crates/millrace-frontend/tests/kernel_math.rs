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
        build("func test(x: real) -> real = if x > 0.0 then 1.0 else 0.0;"),
        Err(Problem::Unsupported(_))
    ));

    let plan = build("func test(x: real) -> real = max(x, 0.0);").unwrap();
    let mut vm = Evaluator::new(&plan);

    assert!(matches!(vm.jvp(&[0.], &[1.]), Err(Problem::Nondifferentiable(_))));
}
