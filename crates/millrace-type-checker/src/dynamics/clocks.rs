//! Admit only predictable piecewise-constant inputs. No output, innovation
//! or provisional message can invalidate a previously located crossing.
use super::*;
use millrace_model_ir::economy::FamiliesIr;
use millrace_symbols::clocks::Source;

pub fn validate(s: &ScenarioIr, f: &FamiliesIr) -> Result<(), Fault> {
    let mut routes = BTreeSet::new();

    for clock in &f.clocks {
        require(routes.insert(clock.route), Fault::Duplicate)?;

        let route = get(&s.routes, clock.route)?;

        require(
            route.source == route.recipient && route.fields.is_empty() && !route.ordered && clock.budget > 0,
            Fault::InvalidTime,
        )?;

        require(
            clock.stop_before.is_none_or(|t| t >= s.start && t <= i64::MAX as u64),
            Fault::InvalidTime,
        )?;

        match &clock.source {
            Source::Periodic { first, period } => require(
                *first >= s.start && *first <= i64::MAX as u64 && *period > 0 && *period <= i64::MAX as u64,
                Fault::InvalidTime,
            )?,
            Source::Listed(times) => require(
                times.is_sorted() && times.iter().all(|t| *t >= s.start && *t <= i64::MAX as u64),
                Fault::Calendar,
            )?,
            Source::Hazard { inputs, adapter, shared, .. } => {
                let call = route.call.as_ref().ok_or(Fault::Kernel)?;

                if let Some(a) = adapter {
                    require(!a.name.is_empty() && a.version != 0, Fault::Unresolved)?
                }

                for &port in inputs {
                    let (_, arg) = call.inputs.get(port).ok_or(Fault::Missing)?;

                    require(
                        matches!(
                            arg,
                            Some(
                                ReadIr::Inventory(_)
                                    | ReadIr::State(_)
                                    | ReadIr::Balance(_)
                                    | ReadIr::Available(_)
                                    | ReadIr::Literal(_)
                            )
                        ),
                        Fault::Access,
                    )?;

                    if shared.is_some() && f.domains.contains_key(&route.recipient) {
                        require(
                            matches!(arg, Some(ReadIr::Literal(_))) && !f.parameters.contains_key(&(call.kernel, port)),
                            Fault::Incompatible,
                        )?;
                    }
                }
            }
        }
    }

    Ok(())
}

/// Admit only distributions whose extreme draws stay inside the open interval.
pub fn open_interval(low: f64, high: f64) -> Option<millrace_symbols::clocks::Primitive> {
    use millrace_symbols::clocks::Primitive;
    millrace_stochastic::validate_uniform(low, high).ok()?;

    Some(if low == 0. && high == 1. {
        Primitive::Open
    } else {
        Primitive::Interval(low, high)
    })
}
