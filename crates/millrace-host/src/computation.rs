//! Resolve one explicit standard-library problem and run only its
//! selected functions. Numerical loops see no syntax, files or names.
use millrace::estimators::{Address, Design, Observation, Rule, calibration::Budget};
use millrace::{Data, Evaluator, Kernel, Problem, specialize};
use millrace_base::Cancellation;
use millrace_diagnostics::{Issue, IssueKind as E};
use millrace_frontend::{Workspace, procedure_failure};
use millrace_numerics::{
    Number,
    statistics::{
        Failure, Settings,
        fourier::Grid,
        parabolic::{Generator, Mesh},
    },
};
use millrace_source::SourceSpan;
use millrace_symbols::{Domain, Type, dynamics::Realisation, known::names};
use millrace_vm::procedure::Machine;
use std::cell::Cell;

pub struct Field {
    pub name: &'static str,
    pub ty: Type,
    pub value: Data,
}

fn real(name: &'static str, x: f64) -> Field {
    Field {
        name,
        ty: Type::number(Domain::Real),
        value: Data::Num(Number::Real(x)),
    }
}

fn count(name: &'static str, n: u64) -> Field {
    Field {
        name,
        ty: Type::number(Domain::Int),
        value: Data::Num(Number::Int(n as i64)),
    }
}

fn vector(values: Vec<f64>) -> Field {
    let data = values.into_iter().map(|x| Data::Num(Number::Real(x))).collect::<Vec<_>>();

    Field {
        name: "values",
        ty: Type::Sequence(Type::number(Domain::Real).into()),
        value: Data::List(data.into()),
    }
}

pub(crate) fn kernel_issue(site: SourceSpan, error: Problem) -> Issue {
    match error {
        Problem::Unsupported(Some(at)) => Issue::new(at, E::KernelUnsupported),
        Problem::Contract(at) => Issue::new(at, E::Contract),
        Problem::Domain(at) => Issue::new(at, E::Domain),
        Problem::Nondifferentiable(at) => Issue::new(at, E::UnsafeDerivative),
        Problem::Limit => Issue::new(site, E::ResourceLimit),
        _ => Issue::new(site, E::TypeMismatch),
    }
}

struct Arguments<'a> {
    fields: &'a [Data],
    plan: &'a millrace_compilation::procedure::ProcedurePlan,
    site: SourceSpan,
    stop: &'a dyn Cancellation,
    fault: Cell<Option<Problem>>,
}

impl Arguments<'_> {
    fn invalid(&self) -> Issue {
        Issue::new(self.site, E::TypeMismatch)
    }

    fn number(&self, i: usize) -> Result<f64, Issue> {
        match self.fields.get(i) {
            Some(Data::Num(Number::Real(x))) => Ok(*x),
            _ => Err(self.invalid()),
        }
    }

    fn size(&self, i: usize, limit: usize) -> Result<usize, Issue> {
        let Some(Data::Num(Number::Int(x))) = self.fields.get(i) else {
            return Err(self.invalid());
        };

        usize::try_from(*x)
            .ok()
            .filter(|n| *n <= limit)
            .ok_or_else(|| Issue::new(self.site, E::ResourceLimit))
    }

    fn kernel(&self, i: usize) -> Result<Kernel, Issue> {
        let Some(Data::Callable(id)) = self.fields.get(i) else {
            return Err(self.invalid());
        };

        specialize(self.plan, *id).map_err(|e| kernel_issue(self.site, e))
    }

    fn invoke(&self, f: &mut Evaluator<'_>, args: &[f64]) -> Result<f64, Failure> {
        if self.stop.cancelled() {
            return Err(Failure::Cancelled);
        }

        f.value(args).map_err(|e| {
            self.fault.set(Some(e));

            Failure::Resolution
        })
    }

    fn failure(&self, error: Failure) -> Issue {
        if let Some(e) = self.fault.get() {
            return kernel_issue(self.site, e);
        }

        Issue::new(
            self.site,
            match error {
                Failure::Budget(_) => E::NumericalBudget,
                Failure::Cancelled => E::ResourceLimit,
                Failure::InvalidSettings => E::NumericalSettings,
                Failure::Resolution => E::NumericalResolution,
                Failure::NonFinite => E::Domain,
                _ => E::Solver,
            },
        )
    }

    fn scalar(&self, kind: &str) -> Result<Vec<Field>, Issue> {
        let settings = Settings {
            lower: self.number(0)?,
            upper: self.number(1)?,
            tolerance: self.number(2)?,
            evaluations: self.size(3, 1 << 26)?,
        };

        let plan = self.kernel(4)?;
        let mut f = Evaluator::new(&plan);
        let call = |x| self.invoke(&mut f, &[x]);

        if kind == names::NUM_MINIMUM {
            let fit = settings.try_minimize(call).map_err(|e| self.failure(e))?;

            return Ok(vec![
                real("parameter", fit.parameter),
                real("loss", fit.loss),
                real("width", fit.width),
                count("evaluations", fit.evaluations as u64),
            ]);
        }

        let estimate = if kind == names::NUM_ROOT {
            settings.root(call).map_err(|error| match error {
                Failure::InvalidSettings => Issue::new(self.site, E::RootBracket),
                _ => self.failure(error),
            })?
        } else {
            settings.try_integrate(call).map_err(|e| self.failure(e))?
        };

        Ok(vec![
            real("value", estimate.value),
            real("error_estimate", estimate.error_estimate),
            count("evaluations", estimate.evaluations as u64),
        ])
    }

    fn invert(&self) -> Result<Vec<Field>, Issue> {
        let grid = Grid {
            start: self.number(0)?,
            frequency_step: self.number(1)?,
        };

        let n = self.size(2, 1 << 18)?;

        let (a, b) = (self.kernel(3)?, self.kernel(4)?);

        let (mut cosine, mut sine) = (Evaluator::new(&a), Evaluator::new(&b));

        let mut out = vec![0.; n];

        let step = grid
            .invert(&mut vec![(0., 0.); n], &mut out, |u| {
                Ok((self.invoke(&mut cosine, &[u])?, self.invoke(&mut sine, &[u])?))
            })
            .map_err(|e| self.failure(e))?;

        Ok(vec![real("start", grid.start), real("step", step), vector(out)])
    }

    fn evolve(&self) -> Result<Vec<Field>, Issue> {
        let mesh = Mesh {
            start: self.number(0)?,
            spacing: self.number(1)?,
            horizon: self.number(2)?,
            steps: self.size(3, 1 << 24)?,
        };

        let n = self.size(4, 1 << 18)?;

        if mesh.steps.saturating_mul(n) > 1 << 27 {
            return Err(Issue::new(self.site, E::ResourceLimit));
        }

        let plans = (5..12).map(|i| self.kernel(i)).collect::<Result<Vec<_>, _>>()?;
        let mut functions = plans.iter().map(Evaluator::new).collect::<Vec<_>>();

        let [terminal, left, right, drift, variance, killing, source] = functions.as_mut_slice() else {
            return Err(self.invalid());
        };

        let mut values = (0..n)
            .map(|i| self.invoke(terminal, &[mesh.start + mesh.spacing * i as f64]))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| self.failure(e))?;

        mesh.evolve(
            &mut values,
            &mut vec![0.; n],
            |t| Ok((self.invoke(left, &[t])?, self.invoke(right, &[t])?)),
            |t, x| {
                Ok(Generator {
                    drift: self.invoke(drift, &[t, x])?,
                    variance: self.invoke(variance, &[t, x])?,
                    killing: self.invoke(killing, &[t, x])?,
                    source: self.invoke(source, &[t, x])?,
                })
            },
        )
        .map_err(|e| self.failure(e))?;

        Ok(vec![
            real("start", mesh.start),
            real("step", mesh.spacing),
            vector(values),
        ])
    }

    fn design(&self) -> Result<Design, Issue> {
        let Some(Data::Num(Number::Int(seed))) = self.fields.first() else {
            return Err(self.invalid());
        };

        Ok(Design {
            root: Realisation {
                seed: u64::try_from(*seed).map_err(|_| self.invalid())?,
                replicate: 0,
                group: 0,
            },
            key: 0,
        })
    }

    fn expectation(&self) -> Result<Vec<Field>, Issue> {
        let design = self.design()?;
        let units = self.size(1, 1 << 26)?;
        let points = self.size(2, 1 << 24)?;

        if units.saturating_mul(points) > 1 << 27 {
            return Err(Issue::new(self.site, E::ResourceLimit));
        }

        let generator = [1, ((points as f64 * 0.6180339887498949) as u64) | 1];

        let rule = match points {
            1 => Rule::Independent,
            2 => Rule::Antithetic,
            _ => Rule::Lattice { points, generators: &generator },
        };

        let kernel = self.kernel(3)?;
        let mut f = Evaluator::new(&kernel);

        let result = design
            .estimate(units as u64, rule, 0., &mut [0.; 2], |x| {
                self.invoke(&mut f, x).map(Observation::plain)
            })
            .map_err(|e| self.failure(e))?;

        Ok(vec![
            real("mean", result.estimate.mean),
            real("standard_error", result.estimate.standard_error),
            count("seed", design.root.seed),
            count("points", points as u64),
            count("replications", result.independent_units),
            count("evaluations", result.evaluations),
        ])
    }

    fn calibrate(&self) -> Result<Vec<Field>, Issue> {
        let design = self.design()?;

        let Some(Data::List(values)) = self.fields.get(1) else {
            return Err(self.invalid());
        };

        let budget = Budget {
            first: self.size(2, 1 << 24)? as u64,
            maximum: self.size(3, 1 << 24)? as u64,
            verification: self.size(4, 1 << 24)? as u64,
            width: self.number(5)?,
            errors: self.number(6)?,
        };

        if values.len() > 512 || (budget.maximum + budget.verification) * (values.len() as u64).pow(2) > 1 << 28 {
            return Err(Issue::new(self.site, E::ResourceLimit));
        }

        let candidates = values
            .iter()
            .map(|v| match v {
                Data::Num(Number::Real(x)) => Ok(*x),
                _ => Err(self.invalid()),
            })
            .collect::<Result<Vec<_>, _>>()?;

        let kernel = self.kernel(7)?;
        let mut f = Evaluator::new(&kernel);

        // Keep both halves of a matched unit across all candidates.
        let mut draws = [None; 2];

        let result = budget
            .fit(design, candidates.len(), 1, |k, stream, i, out| {
                let pair = &mut draws[(i % 2) as usize];

                let (u, z) = match *pair {
                    Some((source, index, values)) if source == stream && index == i => values,
                    _ => {
                        let address = Address { occurrence: i, purpose: 0 };
                        let values = (stream.open(address), stream.normal(address));

                        *pair = Some((stream, i, values));

                        values
                    }
                };

                out[0] = self.invoke(&mut f, &[candidates[k], u, z])?;

                Ok(())
            })
            .map_err(|e| self.failure(e))?;

        Ok(vec![
            Field {
                name: "resolved",
                ty: Type::Bool,
                value: Data::Bool(result.resolved),
            },
            real("candidate", candidates[result.winner]),
            real("training_loss", result.training.mean),
            real("training_error", result.training.standard_error),
            real("verification_loss", result.verification.mean),
            real("verification_error", result.verification.standard_error),
            count("seed", design.root.seed),
            count("training_units", result.units),
            count("verification_units", result.verification_units),
            count("evaluations", result.evaluations),
        ])
    }
}

pub struct Solution {
    pub problem: String,
    pub fields: Vec<Field>,
}

pub fn solve(
    workspace: &Workspace,
    module: &str,
    name: &str,
    site: SourceSpan,
    stop: &dyn Cancellation,
) -> Result<Solution, Issue> {
    let invalid = || Issue::new(site, E::TypeMismatch);
    let limited = || Issue::new(site, E::ResourceLimit);
    let index = workspace.index(stop).map_err(|_| limited())?;

    if !index
        .tree("std.numerics")
        .is_some_and(|tree| workspace.is_embedded(tree.source().revision().file))
    {
        return Err(invalid());
    }

    let plan = workspace.selected_procedure(module, name, site, stop)?;
    let entry = plan.roots[0].1;

    let Type::Nominal(kind, _) = &plan.routines[entry].result else {
        return Err(invalid());
    };

    let mut machine = Machine::prepare(&plan, Default::default()).ok_or_else(limited)?;

    let Data::Record(fields) = machine.evaluate(entry, &[]).map_err(|e| procedure_failure(e, site))? else {
        return Err(invalid());
    };

    if machine.evidence.iter().any(|(_, s)| s.warning) {
        return Err(Issue::new(site, E::Solver));
    }

    let args = Arguments {
        fields: &fields,
        plan: &plan,
        site,
        stop,
        fault: Cell::new(None),
    };

    let fields = match kind.as_ref() {
        names::NUM_INTEGRAL | names::NUM_MINIMUM | names::NUM_ROOT => args.scalar(kind),
        names::NUM_DERIVATIVE => {
            let kernel = args.kernel(1)?;
            let mut f = Evaluator::new(&kernel);

            let (value, d) = f.jvp(&[args.number(0)?], &[1.]).map_err(|e| kernel_issue(site, e))?;

            Ok(vec![real("value", value), real("derivative", d)])
        }
        names::NUM_SPECTRUM => args.invert(),
        names::NUM_PARABOLIC => args.evolve(),
        names::NUM_EXPECTATION => args.expectation(),
        names::NUM_NOISYFIT => args.calibrate(),
        _ => Err(invalid()),
    }?;

    Ok(Solution { problem: kind.to_string(), fields })
}
