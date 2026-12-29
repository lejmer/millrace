//! Run an ordinary Millrace loss over a frozen training sample. The loss
//! has no authority to open files, choose a vintage or see validation rows.
use super::{E, Issue, Training};
use millrace::{
    Data,
    estimation::{Error, ResultSet, Series},
};
use millrace_base::Cancellation;
use millrace_frontend::{Workspace, procedure_failure};
use millrace_numerics::{
    Number,
    statistics::{Failure, Minimum, Settings},
};
use millrace_symbols::{Domain, Type, known};
use millrace_vm::procedure::{Limits, Machine};

pub struct ObjectiveFit {
    pub parameter: Type,
    pub settings: Settings,
    pub estimate: ResultSet<Minimum>,
    pub observations: usize,
    pub work: usize,
}

impl Training<'_> {
    pub fn minimize(
        &self,
        workspace: &Workspace,
        module: &str,
        name: &str,
        column: &str,
        budget: usize,
        stop: &dyn Cancellation,
    ) -> Result<(ObjectiveFit, Series), Issue> {
        let site = self.partition.site;
        let limited = || Issue::new(site, E::ResourceLimit);
        let invalid = || Issue::source(site, E::TypeMismatch, name);

        self.check_libraries(workspace, &[known::providers::OBJECTIVE, known::providers::INSTANT], stop)?;

        let plan = workspace.selected_procedure(module, name, site, stop)?;
        let entry = plan.roots[0].1;

        let Type::Nominal(owner, args) = &plan.routines[entry].result else {
            return Err(invalid());
        };

        let [observed, parameter] = args.as_ref() else {
            return Err(invalid());
        };

        let (id, source) = self.column(column)?;

        if owner.as_ref() != known::names::OBJECTIVE
            || !matches!(parameter, Type::Number(Domain::Real, _))
            || self.snapshot.ty(id).ok() != Some(observed)
        {
            return Err(invalid().with_related(source));
        }

        let mut vm = Machine::prepare(&plan, Limits::default()).ok_or_else(limited)?;
        let mut remaining = budget;

        let objective = vm
            .evaluate_metered(entry, &[], None, &mut remaining)
            .map_err(|f| procedure_failure(f, site))?;

        let Data::Record(fields) = objective else {
            return Err(invalid());
        };

        let [
            Data::Num(Number::Real(lower)),
            Data::Num(Number::Real(upper)),
            Data::Num(Number::Real(tolerance)),
            Data::Num(Number::Int(limit)),
            Data::Callable(loss),
        ] = fields.as_ref()
        else {
            return Err(invalid());
        };

        let settings = Settings {
            lower: *lower,
            upper: *upper,
            tolerance: *tolerance,
            evaluations: usize::try_from(*limit).map_err(|_| limited())?,
        };

        let series = self.series(column, stop)?;
        let integer = matches!(observed, Type::Number(Domain::Int, _));
        let mut failed = None;

        let estimate = series
            .objective(settings, stop, |trial, value, elapsed| {
                let observed = if integer {
                    Number::Int(value.numerator())
                } else {
                    Number::Ratio(value)
                };

                let args = [
                    Data::Num(Number::Real(trial)),
                    Data::Num(observed),
                    Data::Num(Number::Ratio(elapsed)),
                ];

                match vm.evaluate_metered(*loss, &args, None, &mut remaining) {
                    Ok(Data::Num(Number::Real(value))) if !vm.evidence.iter().any(|(_, s)| s.warning) => Ok(value),
                    Ok(_) => Err(Failure::Resolution),
                    Err(f) => {
                        failed = Some(procedure_failure(f, site));

                        Err(Failure::InvalidSettings)
                    }
                }
            })
            .map_err(|error| {
                failed.unwrap_or_else(|| match error {
                    Error::Numerical(Failure::Cancelled | Failure::Budget(_)) => limited(),
                    _ => Issue::source(site, E::Solver, name),
                })
            })?;

        let result = ObjectiveFit {
            parameter: parameter.clone(),
            settings,
            estimate,
            observations: series.points().len(),
            work: budget - remaining,
        };

        Ok((result, series))
    }
}
