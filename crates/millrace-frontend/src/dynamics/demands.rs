//! Map one logical demand to a contiguous slice of the kernel result.
//! A send evaluates the complete event once, including constructor checks.
use super::{ActivationIr, Fault, RoutineKernelPlan, boundary_kind};
use millrace_execution_ir::dynamics::{Demand, OutputShape};
use millrace_model_ir::dynamics::{DemandKind, HandlerIr};
use std::ops::Range;

pub(super) struct Results {
    pub slots: Vec<Range<usize>>,
    pub plan: RoutineKernelPlan,
}

pub(super) fn lower(
    program: usize,
    a: &ActivationIr,
    h: &HandlerIr,
    units: &[String],
    published: &[String],
) -> Result<Results, Fault> {
    let (before, after) = h.contracts.unwrap_or((a.computation.before, a.computation.after));

    let mut slots: Vec<Range<usize>> = Vec::with_capacity(h.entries.len());
    let mut demands = Vec::with_capacity(h.entries.len());
    let mut outputs = Vec::with_capacity(h.entries.len());
    let scalar = |id: usize| boundary_kind(&a.computation.routines.entries[id].result, units);

    for d in &h.entries {
        let start = outputs.len();
        let guard = d.guard.map(|g| slots[g].start);

        let shape = match &d.kind {
            DemandKind::Sampler { name, shared, inputs } => {
                use sha2::{Digest, Sha256};

                let id = shared.as_ref().unwrap_or(name);

                let ports = inputs
                    .iter()
                    .map(|input| {
                        let hash = Sha256::new()
                            .chain_update(id.as_bytes())
                            .chain_update([0])
                            .chain_update(input.name.as_bytes())
                            .finalize();

                        millrace_execution_ir::dynamics::DrawPort {
                            port: input.port,
                            site: u64::from_le_bytes(hash[..8].try_into().unwrap()),
                            shared: shared.is_some(),
                            primitive: input.primitive,
                        }
                    })
                    .collect();

                OutputShape::Sampler(ports)
            }
            DemandKind::Mark { port, name, shared, law, arguments: args } => {
                use sha2::{Digest, Sha256};

                let id = shared.as_ref().unwrap_or(name);
                let hash = Sha256::digest(id.as_bytes());
                let mut arguments = [0; 3];

                arguments[..args.len()].copy_from_slice(args);
                outputs.push(scalar(d.entry)?);

                OutputShape::Mark(millrace_execution_ir::dynamics::Mark {
                    port: *port,
                    site: u64::from_le_bytes(hash[..8].try_into().unwrap()),
                    shared: shared.is_some(),
                    law: *law,
                    arguments,
                })
            }
            DemandKind::Event(endpoint) => {
                for (_, ty) in &endpoint.fields {
                    outputs.push(boundary_kind(ty, units)?);
                }

                OutputShape::Event(endpoint.fields.len())
            }
            DemandKind::Predicate => {
                outputs.push(scalar(d.entry)?);

                OutputShape::Predicate
            }
            DemandKind::Scalar => {
                outputs.push(scalar(d.entry)?);

                OutputShape::Scalar
            }
        };

        slots.push(start..outputs.len());
        demands.push(Demand { entry: d.entry, guard, shape });
    }

    for name in published {
        let entry = *a.outputs.get(name).ok_or(Fault::Missing)?;

        slots.push(outputs.len()..outputs.len() + 1);
        demands.push(Demand { entry, guard: None, shape: OutputShape::Scalar });
        outputs.push(scalar(entry)?);
    }

    for entry in a.guards.clone().chain(h.captures.clone()) {
        demands.push(Demand { entry, guard: None, shape: OutputShape::Scalar });
        outputs.push(scalar(entry)?);
    }

    Ok(Results {
        slots,
        plan: RoutineKernelPlan {
            demands,
            program,
            before: Some(before),
            after,
            outputs,
        },
    })
}
