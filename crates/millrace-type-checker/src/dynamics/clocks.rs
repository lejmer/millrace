//! Admit only predictable piecewise-constant inputs. No output, innovation
//! or provisional message can invalidate a previously located crossing.
use super::*;
use millrace_diagnostics::{Issue, IssueKind};
use millrace_expression_ir::routine::{Action, Builtin, Data, Operation, Routine, Routines};
use millrace_model_ir::economy::{CreationLaw, FamiliesIr, SampleIr, SampleTransform};
use millrace_numerics::Number;
use millrace_source::SourceSpan;
use millrace_symbols::clocks::Source;

/// Check a demanded primitive without executing any user code or drawing a
/// sample. Expressions depending on state still need the activation check.
pub fn check_sample_literals(ir: &Routines, sample: &SampleIr) -> Result<(), Issue> {
    let SampleTransform::Builtin { law, arguments } = &sample.transform else {
        return Ok(());
    };

    let number = |id: &usize| signed_literal(ir.entries.get(*id)?);

    match (law, arguments.as_slice()) {
        (CreationLaw::Bernoulli, [p]) | (CreationLaw::Pick, [_, _, p]) => {
            if let Some((Number::Real(p), site)) = number(p)
                && !(0.0..=1.0).contains(&p)
            {
                return Err(Issue::new(site, IssueKind::Domain));
            }
        }
        (CreationLaw::UniformInt, [low, high]) => {
            if let (Some((Number::Int(a), first)), Some((Number::Int(b), second))) = (number(low), number(high))
                && a > b
            {
                return Err(Issue::new(second, IssueKind::Domain).with_related(first));
            }
        }
        _ => return Err(Issue::new(sample.site, IssueKind::InvalidCall)),
    }

    Ok(())
}

fn signed_literal(routine: &Routine) -> Option<(Number, SourceSpan)> {
    let (end, prefix) = routine.body.split_last()?;

    let Action::Return(result) = end.action else {
        return None;
    };

    let (first, rest) = prefix.split_first()?;

    let Action::Set(slot, Operation::Literal(Data::Num(value))) = first.action else {
        return None;
    };

    match rest {
        [] if slot == result => Some((value, first.site)),
        [sign]
            if matches!(&sign.action, Action::Set(dst, Operation::Apply(Builtin::Neg, args, _))
            if *dst == result && args.as_ref() == [slot]) =>
        {
            Some((value.negated().ok()?, sign.site))
        }
        _ => None,
    }
}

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
            clock.stop_before.is_none_or(|t| t >= s.start && t <= 1 << 62),
            Fault::InvalidTime,
        )?;

        match &clock.source {
            Source::Periodic { first, period } => require(
                *first >= s.start && *first <= 1 << 62 && *period > 0 && *period <= 1 << 62,
                Fault::InvalidTime,
            )?,
            Source::Listed(times) => require(
                times.is_sorted() && times.iter().all(|t| *t >= s.start && *t <= 1 << 62),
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
