use super::{BTreeMap, BTreeSet, Coupling, EffectIr, Fault, ReadIr, ScenarioIr, get, require};
use millrace_symbols::dynamics::{Dynamics, Method, Value};

/// A clock is advanced in the same speculative component as its users.
/// Its predictor is its final proposal. No implicit fixed point between
/// clock and consumer and no reuse of innovations on incompatible grids.
pub(super) fn check(s: &ScenarioIr) -> Result<(), Fault> {
    if !s.processes.iter().any(|p| p.clock.is_some()) {
        return Ok(());
    }

    let mut sources = BTreeSet::new();
    let mut paths = BTreeMap::new();

    for p in &s.processes {
        if let Some(clock) = p.clock {
            let source = get(&s.processes, clock.process)?;

            require(source.owner == p.owner, Fault::Access)?;

            require(
                source.clock.is_none() && clock.coordinate(source.initial).is_some(),
                Fault::InvalidTime,
            )?;

            let valid = match source.dynamics {
                Dynamics::Affine { intercept, .. } => source.method == Method::Linear && intercept >= 0.0,
                Dynamics::CompoundPoisson { jump, drift, .. } => jump >= 0.0 && drift >= 0.0,
                Dynamics::Gamma { .. } | Dynamics::Custom { .. } => true,
                _ => false,
            };

            require(valid, Fault::Incompatible)?;

            require(
                matches!(
                    p.dynamics,
                    Dynamics::Levy { .. }
                        | Dynamics::Gamma { .. }
                        | Dynamics::CompoundPoisson { .. }
                        | Dynamics::Diffusion { .. }
                ),
                Fault::Incompatible,
            )?;

            sources.insert(clock.process);
        }

        if let Some(id) = p.driver {
            let driver = get(&s.drivers, id)?;

            let key = match driver.coupling {
                Coupling::Independent => (0, u64::from(id)),
                Coupling::Shared(key) => (1, key),
                Coupling::Gaussian { factor, .. } => (2, factor),
            };

            if let Some(previous) = paths.insert(key, p.clock) {
                require(previous == p.clock, Fault::Incompatible)?;
            }
        }
    }

    for action in s.routes.iter().flat_map(|r| &r.actions) {
        match action.effect {
            // An exogenous change at a batch must not bypass the solver.
            // Positive clock jumps belong to the clock's increment law.
            EffectIr::Observe { process, .. } | EffectIr::Jump { process, .. } if sources.contains(&process) => {
                return Err(Fault::Incompatible);
            }
            EffectIr::Rate { process, value: ReadIr::Literal(Value::Real(rate)) } if sources.contains(&process) => {
                require(rate >= 0., Fault::InvalidTime)?
            }
            _ => {}
        }
    }

    Ok(())
}
