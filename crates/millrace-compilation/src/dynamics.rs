use millrace_diagnostics::dynamics::{Failure, Fault};
use millrace_execution_ir::dynamics::DynamicPlan;
use millrace_model_ir::dynamics::ScenarioIr;
use sha2::{Digest, Sha256};

pub fn compile_scenario(mut scenario: ScenarioIr) -> Result<DynamicPlan, Failure> {
    for p in &mut scenario.processes {
        p.jumps.sort_unstable_by_key(|bin| bin.key);
    }

    scenario.events.sort_unstable_by_key(|event| (event.at, event.id));

    // Hash the economic and solver specifications separately. A refinement
    // comparison must not silently change any other part of the workload.
    let mut solver = Sha256::new().chain_update(b"millrace.dynamics.v4");
    let mut controls = Vec::with_capacity(scenario.processes.len());

    for p in &mut scenario.processes {
        controls.push((p.max_step, p.tolerance));
        solver.update(p.max_step.to_le_bytes());
        solver.update(p.tolerance.to_le_bytes());
        p.max_step = 0;
        p.tolerance = 0.0;
    }

    // Hash the shared layout once. Policy bodies are the sole replaceable
    // part. Solver controls affect migration but are free under refinement.
    let mut economic = Sha256::new().chain_update(b"millrace.refinement.v2");
    let responses = scenario.network.as_mut().map(|n| std::mem::take(&mut n.responses));

    bincode::serialize_into(&mut economic, &scenario).map_err(|_| Fault::Revision)?;

    let mut interface = [0; 32];

    if let Some(responses) = responses {
        interface = solver
            .clone()
            .chain_update(b"millrace.interface.v1")
            .chain_update(economic.clone().finalize())
            .chain_update((responses.len() as u64).to_le_bytes())
            .finalize()
            .into();

        bincode::serialize_into(&mut economic, &responses).map_err(|_| Fault::Revision)?;
        scenario.network.as_mut().unwrap().responses = responses;
    }

    let class: [u8; 32] = economic.finalize().into();

    for (p, (max_step, tolerance)) in scenario.processes.iter_mut().zip(controls) {
        p.max_step = max_step;
        p.tolerance = tolerance;
    }

    let checked = millrace_type_checker::dynamics::validate_scenario(scenario)?;

    Ok(millrace_lowering::dynamics::lower_to_dynamic_plan(
        checked,
        solver.chain_update(class).finalize().into(),
        class,
        interface,
    ))
}
