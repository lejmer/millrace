//! Cover every operand, including guarded actions and kernel ports.
//! Current-batch sample reads need no persistent storage.
use millrace_execution_ir::dynamics::HistoryNeed;
use millrace_expression_ir::{
    dynamics::{EffectIr, ReadIr},
    market::MarketOpIr,
};
use millrace_model_ir::dynamics::{Retention, ScenarioIr};

pub(super) fn requirements(s: &ScenarioIr) -> (bool, Vec<HistoryNeed>) {
    let mut needs = vec![HistoryNeed::default(); s.routes.len()];

    let Retention::Required { archive, trace } = &s.retention else {
        for n in &mut needs {
            n.archive = true
        }

        return (true, needs);
    };

    for &i in archive {
        needs[i as usize].archive = true
    }

    let mut visit = |x: ReadIr| match x {
        ReadIr::Visible { route, .. } | ReadIr::Present(route) | ReadIr::Absent(route) => {
            needs[route as usize].latest = true
        }
        ReadIr::Accumulate { route, ticks, .. } => {
            let n = &mut needs[route as usize];

            n.window = Some(n.window.unwrap_or_default().max(ticks));
        }
        ReadIr::Sample { .. }
        | ReadIr::Inventory(_)
        | ReadIr::Available(_)
        | ReadIr::Generation(_)
        | ReadIr::Principal(_)
        | ReadIr::Volume(_)
        | ReadIr::Sold(_)
        | ReadIr::Outstanding(_)
        | ReadIr::Solution { .. }
        | ReadIr::Literal(_)
        | ReadIr::State(_)
        | ReadIr::Field(_)
        | ReadIr::Balance(_)
        | ReadIr::Process(_)
        | ReadIr::Draw(_)
        | ReadIr::Result(_) => {}
    };

    if let Some(network) = &s.network {
        for binding in network.bindings.iter().flatten() {
            visit(binding.argument);
        }
    }

    for route in &s.routes {
        if let Some(call) = &route.call {
            for &(_, x) in &call.inputs {
                if let Some(x) = x {
                    visit(x)
                }
            }
        }

        for a in &route.actions {
            if let Some(x) = a.when {
                visit(x)
            }

            match &a.effect {
                EffectIr::Next { value, .. }
                | EffectIr::Check(value)
                | EffectIr::Require(value)
                | EffectIr::Record(value)
                | EffectIr::Rate { value, .. }
                | EffectIr::Observe { value, .. }
                | EffectIr::Jump { value, .. }
                | EffectIr::Intensity { value, .. } => visit(*value),
                EffectIr::Cancel(_) => {}
                EffectIr::Send { fields, .. } => fields.iter().copied().for_each(&mut visit),
                EffectIr::Transfer { from, to, amount, .. } => {
                    visit(*from);
                    visit(*to);

                    visit(*amount)
                }
                EffectIr::Market(op) => match *op {
                    MarketOpIr::Place { quantity, limit, .. } | MarketOpIr::Amend { quantity, limit, .. } => {
                        visit(quantity);

                        visit(limit)
                    }
                    MarketOpIr::Supply { quantity, .. }
                    | MarketOpIr::Move { quantity, .. }
                    | MarketOpIr::Convert { amount: quantity, .. }
                    | MarketOpIr::Mark { price: quantity, .. } => visit(quantity),
                    MarketOpIr::Service { amount, .. } => {
                        if let Some(x) = amount {
                            visit(x)
                        }
                    }
                    MarketOpIr::Invoke { .. }
                    | MarketOpIr::Withdraw { .. }
                    | MarketOpIr::Solve { .. }
                    | MarketOpIr::Clear { .. } => {}
                },
            }
        }
    }

    for (n, r) in needs.iter_mut().zip(&s.routes) {
        if let (Some(t), Some(ttl)) = (n.window, r.validity) {
            n.window = Some(t.min(ttl - 1))
        }
    }

    (*trace, needs)
}
