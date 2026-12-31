//! Public selection boundary for arithmetic kernels and general pure computations.
mod computation;
mod law;

pub use law::Atom;

pub(crate) use computation::failure;

use crate::activation::{ScalarActivation, ScalarProgram, ScalarWorker};
use crate::{Backend, BoundModel, Cell, Data, ExecutionPlan, InputId, ProcedurePlan, RootId, SourceSpan};
use computation::{Computation, Prepared, Worker};
use millrace_diagnostics::{Issue, IssueKind};
use std::collections::BTreeMap;

pub struct ModelProgram<'a>(Plan<'a>);

enum Plan<'a> {
    Scalar(ScalarProgram<'a>),
    Computed(Computation<'a>),
}

pub struct PreparedActivation<'a>(Activation<'a>);

enum Activation<'a> {
    Scalar(ScalarActivation<'a>),
    Computed(Box<Prepared<'a>>),
}

pub struct ActivationWorker<'a>(Kernel<'a>);

enum Kernel<'a> {
    Scalar(ScalarWorker<'a>),
    Computed(Box<Worker<'a>>),
}

impl<'a> ModelProgram<'a> {
    pub fn compile(model: &'a BoundModel, roots: &[RootId], site: SourceSpan) -> Result<Self, Issue> {
        if roots.is_empty() {
            return Err(Issue::new(site, IssueKind::Missing));
        }

        Ok(Self(if let Some(graph) = model.computation.as_deref() {
            Plan::Computed(Computation::compile(graph, roots, site)?)
        } else {
            Plan::Scalar(ScalarProgram::compile(model, roots, site)?)
        }))
    }

    pub fn scalar_plan(&self) -> Option<&ExecutionPlan> {
        match &self.0 {
            Plan::Scalar(p) => Some(p.plan()),
            _ => None,
        }
    }

    pub fn procedure_plan(&self) -> Option<&ProcedurePlan> {
        match &self.0 {
            Plan::Computed(p) => Some(&p.plan),
            _ => None,
        }
    }

    pub fn prepare(&self, backend: &dyn Backend) -> Result<PreparedActivation<'_>, Issue> {
        self.prepare_with_fixed(backend, &BTreeMap::new())
    }

    pub fn prepare_with_fixed(
        &self,
        backend: &dyn Backend,
        fixed: &BTreeMap<InputId, Cell>,
    ) -> Result<PreparedActivation<'_>, Issue> {
        Ok(PreparedActivation(match &self.0 {
            Plan::Scalar(p) => Activation::Scalar(p.prepare_with_fixed(backend, fixed)?),
            Plan::Computed(p) => Activation::Computed(Box::new(p.prepare(fixed)?)),
        }))
    }
}

impl PreparedActivation<'_> {
    pub fn worker(&self) -> ActivationWorker<'_> {
        ActivationWorker(match &self.0 {
            Activation::Scalar(a) => Kernel::Scalar(a.worker()),
            Activation::Computed(a) => Kernel::Computed(Box::new(a.worker())),
        })
    }

    pub fn evaluate(&self, inputs: &BTreeMap<InputId, Cell>) -> Result<BTreeMap<RootId, Cell>, Issue> {
        self.worker().evaluate(inputs)
    }
}

impl ActivationWorker<'_> {
    /// A replay point stays fixed across demands until the caller changes it.
    pub fn set_realisation(&mut self, root: millrace_symbols::dynamics::Realisation, occurrence: u64) {
        if let Kernel::Computed(worker) = &mut self.0 {
            worker.realization = root;
            worker.occurrence = occurrence;
        }
    }

    /// Replay a bounded range of occurrences of the configured realization.
    /// The callback sees all selected roots together. Its borrowed row is
    /// valid for this call only. The worker's current occurrence is unchanged.
    pub fn fold_samples<A>(
        &mut self,
        inputs: &BTreeMap<InputId, Data>,
        occurrences: std::ops::Range<u64>,
        mut initial: A,
        mut add: impl FnMut(&mut A, u64, &[Data]) -> Result<(), Issue>,
    ) -> Result<A, Issue> {
        if occurrences.is_empty() {
            return Ok(initial);
        }

        match &mut self.0 {
            Kernel::Computed(worker) => worker.fold_samples(inputs, occurrences, initial, add),
            Kernel::Scalar(worker) => {
                let values = worker.values(inputs)?;
                let row = worker.roots.iter().map(|root| values[root].clone()).collect::<Vec<_>>();

                for occurrence in occurrences {
                    add(&mut initial, occurrence, &row)?;
                }

                Ok(initial)
            }
        }
    }

    /// Fold the exact joint measure in selected-root order. A failure drops
    /// the accumulator. The budget counts activations, including branch probes.
    pub fn fold_finite<A>(
        &mut self,
        inputs: &BTreeMap<InputId, Data>,
        budget: usize,
        initial: A,
        mut add: impl FnMut(&mut A, &[Data], millrace_numerics::Rational) -> Result<(), Issue>,
    ) -> Result<A, Issue> {
        match &mut self.0 {
            Kernel::Computed(worker) => worker.fold_finite(inputs, budget, initial, add),
            Kernel::Scalar(worker) => {
                if budget == 0 {
                    return Err(Issue::new(worker.site, IssueKind::ResourceLimit));
                }

                let values = worker.values(inputs)?;
                let mut acc = initial;

                add(
                    &mut acc,
                    &worker.roots.iter().map(|root| values[root].clone()).collect::<Vec<_>>(),
                    millrace_numerics::Rational::ONE,
                )?;

                Ok(acc)
            }
        }
    }

    /// Solve evidence for the last successful call. A failed call clears the buffer.
    pub fn solves(&self) -> &[(SourceSpan, millrace_numerics::Solution)] {
        match &self.0 {
            Kernel::Scalar(_) => &[],
            Kernel::Computed(w) => &w.machine.evidence,
        }
    }

    pub fn evaluate(&mut self, inputs: &BTreeMap<InputId, Cell>) -> Result<BTreeMap<RootId, Cell>, Issue> {
        match &mut self.0 {
            Kernel::Scalar(w) => w.evaluate(inputs),
            Kernel::Computed(w) => w.evaluate(inputs),
        }
    }

    /// Pass already decoded typed input values, including arrays and complex values.
    pub fn evaluate_values(&mut self, inputs: &BTreeMap<InputId, Data>) -> Result<BTreeMap<RootId, Data>, Issue> {
        match &mut self.0 {
            Kernel::Computed(w) => w.values(inputs),
            Kernel::Scalar(w) => w.values(inputs),
        }
    }
}

pub fn data(v: Cell) -> Data {
    use millrace_numerics::Number;

    match v {
        Cell::Bool(v) => Data::Bool(v),
        Cell::Int(v) => Data::Num(Number::Int(v)),
        Cell::Ratio(v) => Data::Num(Number::Ratio(v)),
    }
}

pub(super) fn cell(value: &Data, site: SourceSpan) -> Result<Cell, Issue> {
    use millrace_numerics::Number;

    Ok(match value {
        Data::Bool(v) => Cell::Bool(*v),
        Data::Num(Number::Int(v)) => Cell::Int(*v),
        Data::Num(Number::Ratio(v)) => Cell::Ratio(*v),
        _ => return Err(Issue::new(site, IssueKind::TypeMismatch)),
    })
}
