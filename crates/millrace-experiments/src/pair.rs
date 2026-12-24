use crate::{ExperimentWarning, ValidatedExperiment};
use millrace_backend::{Column, Selection};
use millrace_compilation::compile_outputs;
use millrace_core::{ColumnId, InstanceId};
use millrace_expression_evaluator::arithmetic::{normalise, rational, scalar};
use millrace_hypotheses::{DecisionCase, SupportAnalysis};
use millrace_protocol::{
    ComparisonError, DecisionComparison, Observable, RESULT_VERSION, project_results,
};
use millrace_runtime::{ActivationError, PreparedModel, RunError, Simulation};
use millrace_storage::ColumnData;
use millrace_symbols::{BindingSource, ScalarValue};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PairError {
    PlanMismatch,
    AccessDenied,
    Start(RunError),
    Activation(ActivationError),
    Comparison(ComparisonError),
    Background(ColumnId),
    OutsideDomain(DecisionCase),
}

/// Private runs share prepared code, never provisional state.
pub struct PairedRun<'a, 'q, 'm> {
    baseline: Simulation<'a>,
    changed: Simulation<'a>,
    experiment: ValidatedExperiment<'a>,
    analysis: &'a SupportAnalysis<'q, 'm>,
}

pub struct Trial<'a, 'q, 'm, C = DecisionComparison> {
    pub target: Observable,
    pub warning: Option<ExperimentWarning>,
    pub comparison: C,
    pub cases: [DecisionCase; 2],
    pub analysis: &'a SupportAnalysis<'q, 'm>,
}

impl<'a> ValidatedExperiment<'a> {
    /// Confirm the complete selected plan against the proof's source
    /// model once, before sharing it across all rows in this experiment.
    pub fn start<'q, 'm>(
        self,
        prepared: &'a PreparedModel<'_>,
        analysis: &'a SupportAnalysis<'q, 'm>,
        instances: Vec<InstanceId>,
        columns: Vec<(ColumnId, ColumnData)>,
    ) -> Result<PairedRun<'a, 'q, 'm>, PairError> {
        let roots: Vec<_> = self.plan.outputs().iter().map(|o| o.root).collect();
        let proof = analysis.proof();
        if !std::ptr::eq(self.plan, prepared.plan())
            || !roots.contains(&proof.query().root)
            || compile_outputs(proof.selection().dependencies().model_ir(), &roots)
                .as_ref()
                .ok()
                != Some(self.plan)
        {
            return Err(PairError::PlanMismatch);
        }
        let baseline = prepared
            .start(instances.clone(), columns.iter().cloned(), 1)
            .map_err(PairError::Start)?;
        let ty = self
            .plan
            .inputs()
            .iter()
            .find(|i| i.assumption == Some(self.design.change))
            .unwrap()
            .binding
            .ty;
        let replacement = normalise(self.design.replacement, ty).expect("validated replacement");
        let n = instances.len();
        let changed = prepared
            .start(
                instances,
                columns.into_iter().map(|(id, mut values)| {
                    if id != self.column {
                        return (id, values);
                    }
                    match (&mut values, replacement) {
                        (ColumnData::Integer(col), ScalarValue::Integer(v)) => col.fill(v),
                        (ColumnData::Boolean(col), ScalarValue::Boolean(v)) => col.fill(v),
                        (ColumnData::Rational(col), v) => col.fill(rational(v).unwrap()),
                        // Exact rational bindings can use compact integer storage.
                        (ColumnData::Integer(_), v) => {
                            values = ColumnData::Rational(vec![rational(v).unwrap(); n].into())
                        }
                        _ => unreachable!("checked layout"),
                    }
                    (id, values)
                }),
                1,
            )
            .map_err(PairError::Start)?;
        Ok(PairedRun {
            baseline,
            changed,
            experiment: self,
            analysis,
        })
    }
}

impl<'a, 'q, 'm> PairedRun<'a, 'q, 'm> {
    pub fn run(&mut self, row: usize) -> Result<Trial<'a, 'q, 'm>, PairError> {
        self.evaluate_pair(row, |a, b, change| a.compare(&b, 0, change))
    }

    /// The caller can reuse one scratch area across a sweep. A failed
    /// arm never lends the previous comparison.
    pub fn run_in<'s>(
        &mut self,
        row: usize,
        scratch: &'s mut millrace_protocol::ComparisonScratch,
    ) -> Result<Trial<'a, 'q, 'm, &'s DecisionComparison>, PairError> {
        self.evaluate_pair(row, |a, b, change| a.compare_in(&b, 0, change, scratch))
    }

    fn evaluate_pair<C>(
        &mut self,
        row: usize,
        compare: impl FnOnce(
            millrace_protocol::ResultProjection<'_>,
            millrace_protocol::ResultProjection<'_>,
            millrace_core::AssumptionId,
        ) -> Result<C, ComparisonError>,
    ) -> Result<Trial<'a, 'q, 'm, C>, PairError> {
        let rows = [row];
        let selection = Selection::Sparse(&rows);
        self.baseline
            .activate(selection)
            .map_err(PairError::Activation)?;
        self.changed
            .activate(selection)
            .map_err(PairError::Activation)?;
        let a = project_results(&self.baseline, RESULT_VERSION)
            .map_err(|e| PairError::Comparison(ComparisonError::Projection(e)))?;
        let b = project_results(&self.changed, RESULT_VERSION)
            .map_err(|e| PairError::Comparison(ComparisonError::Projection(e)))?;
        let comparison =
            compare(a, b, self.experiment.design.change.id).map_err(PairError::Comparison)?;
        let cases = [self.case(&self.baseline)?, self.case(&self.changed)?];
        Ok(Trial {
            target: self.experiment.design.target,
            warning: self.experiment.warning,
            comparison,
            cases,
            analysis: self.analysis,
        })
    }

    fn case(&self, run: &Simulation<'_>) -> Result<DecisionCase, PairError> {
        let proof = self.analysis.proof();
        let read = |id| match run.latest().unwrap().input(id).expect("checked column") {
            Column::Integer(v) => ScalarValue::Integer(v[0]),
            Column::Rational(v) => scalar(v[0]),
            Column::Boolean(v) => ScalarValue::Boolean(v[0]),
        };
        for &(col, expected) in proof.background() {
            let actual = read(col);
            let equal = match expected {
                ScalarValue::Boolean(_) => actual == expected,
                _ => rational(actual) == rational(expected),
            };
            if !equal {
                return Err(PairError::Background(col));
            }
        }
        let axis = |id| {
            let selected = proof.selection();
            let input =
                selected.resolved_inputs()[selected.dependencies().input_index(id).unwrap()];
            let BindingSource::Column(col) = input.binding.source else {
                unreachable!("certified axis")
            };
            read(col)
        };
        let domain = self.analysis.domain();
        let ScalarValue::Integer(parameter) = axis(proof.query().parameter.unwrap()) else {
            unreachable!("integer parameter")
        };
        let ScalarValue::Boolean(guard) = axis(domain.guard) else {
            unreachable!("Boolean guard")
        };
        let case = DecisionCase {
            guard,
            parameter,
            variable: rational(axis(domain.variable)).unwrap(),
        };
        if !self.analysis.region(case).is_some_and(|r| r.admitted) {
            return Err(PairError::OutsideDomain(case));
        }
        Ok(case)
    }
}

impl<'a, 'q, 'm> Trial<'a, 'q, 'm, &DecisionComparison> {
    pub fn capture(&self) -> Trial<'a, 'q, 'm> {
        Trial {
            target: self.target,
            warning: self.warning,
            comparison: self.comparison.clone(),
            cases: self.cases,
            analysis: self.analysis,
        }
    }
}

impl<'a, 'q, 'm> PairedRun<'a, 'q, 'm> {
    /// Bind identity and authority before either arm executes. A caller
    /// cannot re-label an old Trial or swap its public fields into a record.
    pub fn run_recorded<'s, 'b>(
        &mut self,
        session: &'s millrace_protocol::ResearchSession,
        row: usize,
        scratch: &'b mut millrace_protocol::ComparisonScratch,
    ) -> Result<millrace_protocol::ResearchEnvelope<'s, 'b, 'q, 'm>, PairError>
    where
        'a: 'b,
    {
        let capture = session.begin().map_err(|_| PairError::AccessDenied)?;
        let trial = self.run_in(row, scratch)?;
        capture
            .capture(millrace_protocol::ResearchRecord::Pair(
                millrace_protocol::ResearchPair {
                    analysis: trial.analysis,
                    comparison: trial.comparison,
                    target: trial.target,
                    cases: trial.cases,
                    no_path: trial.warning.is_some_and(|w| !w.cancelled),
                    cancelled: trial.warning.is_some_and(|w| w.cancelled),
                },
            ))
            .map_err(|_| PairError::AccessDenied)
    }
}
