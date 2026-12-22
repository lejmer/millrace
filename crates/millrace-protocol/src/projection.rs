use millrace_backend::Column;
use millrace_core::{ExpressionId, InstanceId, RootId};
use millrace_execution_ir::ExecutionPlan;
use millrace_expression_evaluator::ReplayError;
use millrace_runtime::{CommittedBatch, Simulation};
use millrace_symbols::{InputAccess, ScalarValue, ValueType};

pub const RESULT_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProjectionError {
    UnsupportedVersion(u32),
    NoCommit,
    RestrictedInput,
    UnknownPosition(usize),
    Replay(ReplayError),
    DivergentOutput(RootId),
}

/// A borrowed, run-local snapshot. Its plan always belongs to the same run.
pub struct ResultProjection<'a> {
    pub(super) plan: &'a ExecutionPlan,
    pub(super) batch: &'a CommittedBatch,
}

pub struct OutputColumn<'a> {
    pub root: RootId,
    pub expression: ExpressionId,
    pub ty: ValueType,
    pub values: Column<'a>,
}

pub fn project_results<'a>(
    run: &'a Simulation<'_>,
    version: u32,
) -> Result<ResultProjection<'a>, ProjectionError> {
    if version != RESULT_VERSION {
        return Err(ProjectionError::UnsupportedVersion(version));
    }
    let batch = run.latest().ok_or(ProjectionError::NoCommit)?;
    if run
        .plan()
        .inputs()
        .iter()
        .any(|i| i.binding.access != InputAccess::Readable)
    {
        return Err(ProjectionError::RestrictedInput);
    }
    Ok(ResultProjection {
        plan: run.plan(),
        batch,
    })
}

impl ResultProjection<'_> {
    pub fn version(&self) -> u32 {
        RESULT_VERSION
    }

    pub fn sequence(&self) -> u64 {
        self.batch.sequence()
    }

    pub fn instances(&self) -> &[InstanceId] {
        self.batch.instances()
    }

    pub fn outputs(&self) -> impl ExactSizeIterator<Item = OutputColumn<'_>> {
        self.plan
            .outputs()
            .iter()
            .zip(self.batch.columns())
            .map(|(output, (root, values))| {
                debug_assert_eq!(root, output.root);
                let step = self.plan.steps()[output.step.index()];
                OutputColumn {
                    root: output.root,
                    expression: step.source,
                    ty: step.ty,
                    values,
                }
            })
    }
}

pub(super) fn at(column: Column<'_>, position: usize) -> ScalarValue {
    match column {
        Column::Boolean(v) => ScalarValue::Boolean(v[position]),
        Column::Integer(v) => ScalarValue::Integer(v[position]),
        Column::Rational(v) => ScalarValue::Ratio {
            numerator: v[position].numerator(),
            denominator: v[position].denominator(),
        },
    }
}
