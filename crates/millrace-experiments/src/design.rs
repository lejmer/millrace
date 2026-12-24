use millrace_core::{ColumnId, InlineIndex, InputId, RootId};
use millrace_diagnostics::{Diagnostic, DiagnosticCode};
use millrace_execution_ir::{ExecutionPlan, PlanInput, PlanOperand, PlanOperation};
use millrace_protocol::Observable;
use millrace_symbols::{AssumptionRef, BindingSource, InputDomainError, ScalarValue, ValueType};

/// All other assignments stay frozen. Explicit holds additionally pin
/// the revisions that the caller expects in the background.
#[derive(Clone, Copy, Debug)]
pub struct ExperimentDesign<'a> {
    pub target: Observable,
    pub change: AssumptionRef,
    pub replacement: ScalarValue,
    pub held_fixed: &'a [AssumptionRef],
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExperimentError {
    UnknownTarget(RootId),
    BooleanTarget(RootId),
    ConflictingInstructions(AssumptionRef),
    DuplicateHold(AssumptionRef),
    UnknownRevision(AssumptionRef),
    FixedBinding(AssumptionRef),
    SharedColumn(ColumnId, InputId),
    InvalidReplacement(InputDomainError),
    ScheduledDecision,
}

impl Diagnostic for ExperimentError {
    fn sites(&self) -> [Option<millrace_diagnostics::DiagnosticSite>; 2] {
        use millrace_diagnostics::DiagnosticSite::{Input, Output, Premise};
        let site = match *self {
            Self::UnknownTarget(root) | Self::BooleanTarget(root) => Output(root),
            Self::ConflictingInstructions(r)
            | Self::DuplicateHold(r)
            | Self::UnknownRevision(r)
            | Self::FixedBinding(r) => Premise(r),
            Self::SharedColumn(_, id) => Input(id),
            Self::InvalidReplacement(_) | Self::ScheduledDecision => return [None, None],
        };
        [Some(site), None]
    }
    fn code(&self) -> DiagnosticCode {
        DiagnosticCode::InvalidExperiment
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ExperimentWarning {
    /// A structural path exists but cannot affect a successful output.
    pub cancelled: bool,
    pub change: AssumptionRef,
    pub target: Observable,
}
impl Diagnostic for ExperimentWarning {
    fn sites(&self) -> [Option<millrace_diagnostics::DiagnosticSite>; 2] {
        use millrace_diagnostics::DiagnosticSite::{Intervention, Output};
        let (Observable::Value(root) | Observable::Positive(root)) = self.target;
        [Some(Intervention(root, self.change)), Some(Output(root))]
    }
    fn code(&self) -> DiagnosticCode {
        if self.cancelled {
            DiagnosticCode::CancelledDependency
        } else {
            DiagnosticCode::NoDependencyPath
        }
    }
}

pub struct ValidatedExperiment<'a> {
    pub(super) plan: &'a ExecutionPlan,
    pub(super) design: ExperimentDesign<'a>,
    pub(super) column: ColumnId,
    pub(super) warning: Option<ExperimentWarning>,
}

impl<'a> ValidatedExperiment<'a> {
    pub fn warning(&self) -> Option<ExperimentWarning> {
        self.warning
    }
    pub fn design(&self) -> ExperimentDesign<'a> {
        self.design
    }
    pub fn background(&self) -> impl Iterator<Item = &PlanInput> {
        self.plan
            .inputs()
            .iter()
            .filter(|input| input.assumption != Some(self.design.change))
    }
}

pub fn validate_experiment<'a>(
    plan: &'a ExecutionPlan,
    design: ExperimentDesign<'a>,
) -> Result<ValidatedExperiment<'a>, ExperimentError> {
    use ExperimentError::*;
    if plan.check().is_some() {
        return Err(ScheduledDecision);
    }
    let (Observable::Value(root) | Observable::Positive(root)) = design.target;
    let output = plan
        .outputs()
        .iter()
        .find(|o| o.root == root)
        .ok_or(UnknownTarget(root))?;
    if matches!(design.target, Observable::Positive(_))
        && plan.steps()[output.step.index()].ty == ValueType::Boolean
    {
        return Err(BooleanTarget(root));
    }
    let mut held = InlineIndex::default();
    for &r in design.held_fixed {
        if r.id == design.change.id {
            return Err(ConflictingInstructions(r));
        }
        if held.get(r.id).is_some() {
            return Err(DuplicateHold(r));
        }
        held.insert(r.id, (r.revision, false));
    }
    let mut column = None;
    for input in plan.inputs() {
        let Some(r) = input.assumption else { continue };
        if let Some((revision, _)) = held.get(r.id)
            && revision == r.revision
        {
            held.insert(r.id, (revision, true))
        }
        if r == design.change {
            let BindingSource::Column(c) = input.binding.source else {
                return Err(FixedBinding(r));
            };
            input
                .binding
                .check_value(design.replacement)
                .map_err(InvalidReplacement)?;
            column = Some(c);
        }
    }
    for &r in design.held_fixed {
        if held.get(r.id) != Some((r.revision, true)) {
            return Err(UnknownRevision(r));
        }
    }
    let column = column.ok_or(UnknownRevision(design.change))?;
    for input in plan.inputs() {
        if input.binding.source == BindingSource::Column(column)
            && input.assumption != Some(design.change)
        {
            return Err(SharedColumn(column, input.id));
        }
    }

    // Follow every possible value path, including guard and both arms.
    // A requirement can reject a row but does not compute this observable.
    use millrace_expression_ir::BinaryOperator::{Greater, Subtract};
    // Keep structural reachability even across exact cancellation. This
    // describes values on successful runs and never elides a VM operation.
    #[derive(Clone, Copy, Eq, PartialEq, Ord, PartialOrd)]
    enum Path {
        Absent,
        Cancelled,
        Possible,
    }
    let mut affected = Vec::with_capacity(output.step.index() + 1);
    for step in &plan.steps()[..=output.step.index()] {
        let path = |op| match op {
            PlanOperand::Input(slot) => {
                if plan.inputs()[slot.index()].assumption == Some(design.change) {
                    Path::Possible
                } else {
                    Path::Absent
                }
            }
            PlanOperand::Result(id) => affected[id.index()],
        };
        let depends = match step.operation {
            PlanOperation::Zero(_) | PlanOperation::One => Path::Absent,
            PlanOperation::Floor(v) => path(v),
            PlanOperation::Binary {
                op: Subtract | Greater,
                left,
                right,
            } if left == right => path(left).min(Path::Cancelled),
            PlanOperation::Binary { left, right, .. } => path(left).max(path(right)),
            PlanOperation::Branch {
                guard,
                when_true,
                when_false,
            } => {
                let condition = if when_true == when_false {
                    path(guard).min(Path::Cancelled)
                } else {
                    path(guard)
                };
                condition.max(path(when_true)).max(path(when_false))
            }
        };
        affected.push(depends);
    }
    let dependency = affected[output.step.index()];
    let warning = (dependency != Path::Possible).then_some(ExperimentWarning {
        cancelled: dependency == Path::Cancelled,
        change: design.change,
        target: design.target,
    });
    Ok(ValidatedExperiment {
        plan,
        design,
        column,
        warning,
    })
}
