//! Controlled, single-premise comparisons over two readable publications.
use crate::projection::at;
use crate::{Decision, ProjectionError, ResultProjection, StepValue};
use millrace_core::{AssumptionId, ExpressionId, InputId, RootId};
use millrace_execution_ir::{ExecutionPlan, PlanInput};
use millrace_symbols::{AssumptionRef, BindingSource, ScalarValue, ValueType};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ComparisonError {
    Projection(ProjectionError),
    DifferentInstance,
    DifferentDefinition,
    UnknownPremise(AssumptionId),
    UnchangedPremise(AssumptionId),
    OtherChange(InputId),
    UnknownRoot(RootId),
    ExpectedQuantity(RootId),
}

/// Effective assignment, even when a guard prevents a realised read.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PremiseValue {
    pub reference: AssumptionRef,
    pub ty: ValueType,
    pub value: ScalarValue,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Observable {
    Value(RootId),
    Positive(RootId),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DecisionComparison {
    pub premise: [PremiseValue; 2],
    /// First changed result or branch choice in shared dependency order.
    /// Both decisions retain the evaluated uses and branch choices.
    pub first_effect: Option<ExpressionId>,
    pub left: Decision,
    pub right: Decision,
}

impl DecisionComparison {
    /// Ask multiple questions without replaying either decision again.
    pub fn observe(&self, query: Observable) -> Result<[ScalarValue; 2], ComparisonError> {
        let read = |decision: &Decision| {
            let (Observable::Value(root) | Observable::Positive(root)) = query;
            let value = decision
                .outputs
                .iter()
                .find(|o| o.root == root)
                .ok_or(ComparisonError::UnknownRoot(root))?
                .value;
            if matches!(query, Observable::Value(_)) {
                return Ok(value);
            }
            let positive = match value {
                ScalarValue::Integer(n) | ScalarValue::Ratio { numerator: n, .. } => n > 0,
                ScalarValue::Boolean(_) => return Err(ComparisonError::ExpectedQuantity(root)),
            };
            Ok(ScalarValue::Boolean(positive))
        };
        Ok([read(&self.left)?, read(&self.right)?])
    }
}

/// Allocate lazily. Only a successful comparison can lend its contents.
#[derive(Default)]
pub struct ComparisonScratch {
    replay: millrace_expression_evaluator::ReplayScratch,
    pair: Option<DecisionComparison>,
}

impl ResultProjection<'_> {
    /// Compare the same selected occurrence under a single named assignment.
    /// Check the full frozen background, including values behind inactive arms.
    /// The two plans must select the same ordered definitions and uses.
    pub fn compare(
        &self,
        other: &Self,
        position: usize,
        premise: AssumptionId,
    ) -> Result<DecisionComparison, ComparisonError> {
        let mut scratch = ComparisonScratch::default();
        self.compare_in(other, position, premise, &mut scratch)?;
        Ok(scratch.pair.expect("successful comparison"))
    }

    pub fn compare_in<'s>(
        &self,
        other: &Self,
        position: usize,
        premise: AssumptionId,
        scratch: &'s mut ComparisonScratch,
    ) -> Result<&'s DecisionComparison, ComparisonError> {
        let instance = |view: &Self| {
            view.instances()
                .get(position)
                .copied()
                .ok_or(ComparisonError::Projection(
                    ProjectionError::UnknownPosition(position),
                ))
        };
        if instance(self)? != instance(other)? {
            return Err(ComparisonError::DifferentInstance);
        }
        let a = self.plan;
        let b = other.plan;
        if !std::ptr::eq(a, b)
            && (a.steps() != b.steps()
                || a.outputs() != b.outputs()
                || a.requirements() != b.requirements()
                || a.inputs().len() != b.inputs().len()
                || !a.same_observations(b))
        {
            return Err(ComparisonError::DifferentDefinition);
        }
        let mut change = None;
        for (x, y) in a.inputs().iter().zip(b.inputs()) {
            if x.id != y.id
                || x.binding.ty != y.binding.ty
                || x.assumption.map(|r| r.id) != y.assumption.map(|r| r.id)
            {
                return Err(ComparisonError::DifferentDefinition);
            }
            let left = self.assignment(x, position);
            let right = other.assignment(y, position);
            if let (Some(old), Some(new)) = (x.assumption, y.assumption)
                && old.id == premise
            {
                let canonical = |input, value| {
                    millrace_expression_evaluator::normalise_input(input, value)
                        .map_err(|e| ComparisonError::Projection(ProjectionError::Replay(e)))
                };
                let pair = [
                    PremiseValue {
                        reference: old,
                        ty: x.binding.ty,
                        value: canonical(x, left)?,
                    },
                    PremiseValue {
                        reference: new,
                        ty: y.binding.ty,
                        value: canonical(y, right)?,
                    },
                ];
                if change.is_some_and(|previous| previous != pair) {
                    return Err(ComparisonError::DifferentDefinition);
                }
                change = Some(pair);
            } else if x != y || left != right {
                return Err(ComparisonError::OtherChange(x.id));
            }
        }
        let change = change.ok_or(ComparisonError::UnknownPremise(premise))?;
        if change[0] == change[1] {
            return Err(ComparisonError::UnchangedPremise(premise));
        }
        let (old_left, old_right) = scratch
            .pair
            .take()
            .map(|p| (Some(p.left), Some(p.right)))
            .unwrap_or_default();
        let left = self
            .explain_with(position, &mut scratch.replay, old_left)
            .map_err(ComparisonError::Projection)?;
        let right = other
            .explain_with(position, &mut scratch.replay, old_right)
            .map_err(ComparisonError::Projection)?;
        Ok(scratch.pair.insert(DecisionComparison {
            premise: change,
            first_effect: first_effect(a, &left.steps, &right.steps),
            left,
            right,
        }))
    }

    fn assignment(&self, input: &PlanInput, position: usize) -> ScalarValue {
        match input.binding.source {
            BindingSource::Fixed(value) => value,
            BindingSource::Column(id) => {
                at(self.batch.input(id).expect("committed column"), position)
            }
        }
    }
}

/// Merge two realised subsequences of the same topological order. When a
/// branch switches, comparing arm positions would pair unrelated definitions.
/// The shared branch itself records the choice even if the values coincide.
fn first_effect(
    plan: &ExecutionPlan,
    left: &[StepValue],
    right: &[StepValue],
) -> Option<ExpressionId> {
    let mut a = left.iter().peekable();
    let mut b = right.iter().peekable();
    for step in plan.steps() {
        let matches = |s: &&StepValue| s.expression == step.source;
        if let (Some(x), Some(y)) = (a.next_if(matches), b.next_if(matches))
            && x != y
        {
            return Some(step.source);
        }
    }
    None
}
