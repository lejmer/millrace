//! One set of economic decisions through two backends sharing one contract.
#[path = "rebalance/fund.rs"]
mod fund;
#[allow(dead_code)]
#[path = "rebalance/kernels.rs"]
mod kernels;
#[path = "rebalance/population.rs"]
mod population;

use millrace::{
    Backend, BytecodeBackend, Column, PreparedModel, Selection, Target, compile_outputs,
    optimization::passes::{Through, optimize},
    parallel::{Compute, Order},
};

fn main() {
    let model = fund::build_model().unwrap();
    let plan = compile_outputs(model.as_ir(), &fund::OUTPUTS).unwrap();
    let revision = optimize(&plan, Through::Share, 4096).unwrap();
    let pool = Compute::new(4.try_into().unwrap()).unwrap();
    let vm = BytecodeBackend { instruction_limit: 4096 };

    let decide = |plan: &millrace::ExecutionPlan, backend: &dyn Backend, parallel: bool| {
        let p = population::read(include_str!("../../../docs/fixtures/rebalance.csv")).unwrap();
        let count = p.instances.len();
        let model = PreparedModel::prepare(plan, backend, Target { max_lanes: 2.try_into().unwrap() }).unwrap();
        let mut run = model.start(p.instances, p.columns, count).unwrap();
        let selection = Selection::Dense { start: 0, count };

        let mut team = run.parallel(
            &pool,
            if parallel {
                1 << 20
            } else {
                0
            },
        );

        let batch = team.activate(selection, Order::Reverse).unwrap();

        let [
            Some(Column::Rational(a)),
            Some(Column::Integer(l)),
            Some(Column::Integer(s)),
        ] = fund::OUTPUTS.map(|r| batch.column(r))
        else {
            panic!()
        };

        (0..count)
            .map(|i| (p.labels[i], batch.instances()[i], a[i], l[i], s[i]))
            .collect::<Vec<_>>()
    };

    let expected = decide(&plan, &vm, false);

    for parallel in [false, true] {
        assert_eq!(expected, decide(&plan, &kernels::fund::BACKEND, parallel));
        assert_eq!(expected, decide(revision.plan(), &vm, parallel));
        assert_eq!(expected, decide(revision.plan(), &kernels::optimized::BACKEND, parallel));
    }

    for (case, _, _, lots, shares) in &expected {
        println!("{case:<30} {lots:>3} lots  {shares:>4} shares")
    }

    println!("{} cases matched across plans, backends and worker counts.", expected.len());
}
