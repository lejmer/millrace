use millrace_execution_ir::dynamics::{DispatchPlan, DynamicPlan, DynamicPlanTables};
use millrace_type_checker::dynamics::ValidatedScenario;

pub fn lower_to_dynamic_plan(
    checked: ValidatedScenario,
    digest: [u8; 32],
    refinement_class: [u8; 32],
    interface: [u8; 32],
) -> DynamicPlan {
    let (s, actor_ids, route_ids, through) = checked.into_parts();

    let (trace, needs) = crate::retention::requirements(&s);

    let routes = s
        .routes
        .into_iter()
        .map(|r| DispatchPlan {
            name: r.name,
            source: r.source,
            recipient: r.recipient,
            event: r.event,
            fields: r.fields.into(),
            validity: r.validity,
            ordered: r.ordered,
            call: r.call,
            actions: r.actions.into(),
        })
        .collect();

    DynamicPlan::from_lowered(DynamicPlanTables {
        families: None,
        clocks: None,
        network: s.network.map(|n| crate::network::lower_network(*n, interface)),
        trace,
        actor_ids: actor_ids.into(),
        market: crate::market::lower_market(s.market),
        digest,
        refinement_class,
        kernel_revision: s.kernel_revision,
        revision: s.revision,
        hz: s.ticks_per_second,
        start: s.start,
        batch_limit: s.batch_limit,
        work_limit: s.work_limit,
        actors: s.actors.into(),
        state: s.state.into(),
        accounts: s.accounts.into(),
        claims: s.claims.into(),
        routes,
        route_ids: route_ids.into(),
        history_needs: needs.into(),
        events: s.events.into(),
        drivers: s.drivers.into(),
        through: through.into(),
        integration: crate::groups::partition_processes(&s.processes),
        processes: s.processes.into(),
        realisation: s.realisation,
        cancellation: s.cancellation,
    })
}
