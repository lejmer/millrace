use millrace_diagnostics::dynamics::Fault;
use millrace_execution_ir::{
    clocks::{Schedule, Template},
    dynamics::DynamicPlan,
};
use millrace_expression_ir::dynamics::ReadIr;
use millrace_symbols::clocks::{Clock, Source};

pub fn install(plan: DynamicPlan, clocks: Vec<Clock>) -> Result<DynamicPlan, Fault> {
    if clocks.is_empty() {
        return Ok(plan);
    }

    let mut p = plan.into_tables();

    let mut layout = Schedule {
        templates: vec![],
        states: Default::default(),
        accounts: Default::default(),
        positions: Default::default(),
        count: 0,
    };

    for clock in clocks {
        let r = clock.route;
        let routes = p.families.as_ref().map_or_else(|| r..r + 1, |f| f.routes.range(r));

        if routes.is_empty() {
            continue;
        }

        let identity = p.families.as_ref().map_or(&p.route_ids, |f| &f.route_templates)[r as usize].0;

        let groupable = match &clock.source {
            Source::Hazard { shared, inputs, .. } => {
                let call = p.routes[r as usize].call.as_ref().ok_or(Fault::Kernel)?;

                for &i in inputs {
                    let targets = match call.inputs[i].1 {
                        Some(ReadIr::Inventory(i)) => layout.positions.entry(i).or_default(),
                        Some(ReadIr::State(s)) => layout.states.entry(s).or_default(),
                        Some(ReadIr::Available(a) | ReadIr::Balance(a)) => layout.accounts.entry(a).or_default(),
                        _ => continue,
                    };

                    targets.push(layout.templates.len());
                }

                shared.is_some()
            }
            _ => true,
        };

        let count = if groupable && clock.grouped {
            1
        } else {
            routes.len()
        };

        layout.templates.push(Template {
            clock,
            first: layout.count,
            count,
            routes,
            identity,
        });

        layout.count = layout.count.checked_add(count).ok_or(Fault::Exhausted)?;
    }

    if layout.count > 0 {
        p.clocks = Some(Box::new(layout));
    }

    Ok(DynamicPlan::from_lowered(p))
}
