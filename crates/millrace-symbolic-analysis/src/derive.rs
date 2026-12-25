use std::cmp::Ordering;

use millrace_core::{ColumnId, InputId, RootId};
use millrace_diagnostics::{Diagnostic, DiagnosticCode};
use millrace_expression_ir::{BinaryOperator, ExpressionIr, OperandIr};
use millrace_numerics::{ArithmeticError, Rational};
use millrace_symbols::{InputDomainError, ScalarValue, Unit, ValueType};
use millrace_type_checker::ValidatedModelSelection;

use crate::facts::{Fact, Facts};
use crate::{AffineBound, Relation};

/// Is the selected output at least this amount in the specified unit?
/// One quantitative column may remain symbolic on the right of a bound.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ThresholdQuery {
    pub root: RootId,
    pub minimum: Rational,
    pub unit: Unit,
    pub parameter: Option<InputId>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ThresholdError {
    UnselectedRoot(RootId),
    WrongOutputType(ValueType),
    InvalidParameter(InputId),
    UnknownColumn(ColumnId),
    ConflictingColumn(ColumnId),
    InvalidColumn(ColumnId, InputDomainError),
    EmptyBudget,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OpenReason {
    Arithmetic(ArithmeticError),
    UnknownSign,
    NonAffine,
    SymbolicRounding,
    Unsupported,
    StepLimit,
}

impl From<ArithmeticError> for OpenReason {
    fn from(error: ArithmeticError) -> Self {
        Self::Arithmetic(error)
    }
}

/// All rewrites are equivalences on successful evaluation of the original
/// root. Indices are local to this derivation. Different paths can share
/// child indices, so a child may occur earlier in the table.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DerivationRule {
    Known(bool),
    Input,
    Equivalent(usize),
    Select {
        guard: OperandIr,
        when_true: usize,
        when_false: usize,
    },
    Either(usize, usize),
    Both(usize, usize),
    Open(OpenReason),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DerivationStep {
    pub operand: OperandIr,
    pub relation: Relation,
    pub bound: AffineBound,
    pub rule: DerivationRule,
}

impl DerivationStep {
    fn pending(operand: OperandIr, relation: Relation, bound: AffineBound) -> Self {
        Self {
            operand,
            relation,
            bound,
            rule: DerivationRule::Open(OpenReason::StepLimit),
        }
    }
}

/// A view into an incomplete derivation. The original comparison, including
/// its bound, stays available even if a guard could not be split.
#[derive(Clone, Copy, Debug)]
pub struct OpenThreshold<'a> {
    pub root: RootId,
    pub step: usize,
    pub predicate: &'a DerivationStep,
    pub reason: OpenReason,
    pub max_steps: usize,
}

impl Diagnostic for OpenThreshold<'_> {
    fn sites(&self) -> [Option<millrace_diagnostics::DiagnosticSite>; 2] {
        use millrace_diagnostics::DiagnosticSite::{Expression, Input, Query};
        [
            Some(Query(self.root)),
            Some(match self.predicate.operand {
                OperandIr::Expression(id) => Expression(id),
                OperandIr::Input(id) => Input(id),
            }),
        ]
    }
    fn code(&self) -> DiagnosticCode {
        DiagnosticCode::OpenThreshold
    }
}

/// The borrowed snapshot retains units, source operands and premise revisions.
/// A condition is valid only for this background and successful root evaluation.
pub struct ThresholdDerivation<'a, 'model> {
    selection: &'a ValidatedModelSelection<'model>,
    query: ThresholdQuery,
    background: &'a [(ColumnId, ScalarValue)],
    steps: Vec<DerivationStep>,
    max_steps: usize,
}

impl<'a, 'model> ThresholdDerivation<'a, 'model> {
    pub fn selection(&self) -> &'a ValidatedModelSelection<'model> {
        self.selection
    }

    pub fn query(&self) -> ThresholdQuery {
        self.query
    }

    pub fn background(&self) -> &'a [(ColumnId, ScalarValue)] {
        self.background
    }

    pub fn step_type(&self, index: usize) -> Option<ValueType> {
        match self.steps.get(index)?.operand {
            OperandIr::Expression(id) => self.selection.expression_type(id),
            OperandIr::Input(id) => {
                let slot = self.selection.dependencies().input_index(id)?;
                Some(self.selection.resolved_inputs()[slot].binding.ty)
            }
        }
    }

    /// The first entry is the query. Every child follows its parent.
    pub fn steps(&self) -> &[DerivationStep] {
        &self.steps
    }

    /// Follow unconditional equivalences from step zero or a branch child.
    pub fn conclusion(&self, mut index: usize) -> Option<&DerivationStep> {
        loop {
            let step = self.steps.get(index)?;
            match step.rule {
                DerivationRule::Equivalent(next) => index = next,
                _ => return Some(step),
            }
        }
    }

    pub fn open_obligations(&self) -> impl Iterator<Item = OpenThreshold<'_>> {
        self.steps
            .iter()
            .enumerate()
            .filter_map(|(step, predicate)| {
                let DerivationRule::Open(reason) = predicate.rule else {
                    return None;
                };
                Some(OpenThreshold {
                    root: self.query.root,
                    step,
                    predicate,
                    reason,
                    max_steps: self.max_steps,
                })
            })
    }

    pub fn is_complete(&self) -> bool {
        self.open_obligations().next().is_none()
    }
}

/// Derive a guarded predicate without mutating the model or preparing a VM.
/// A limit on retained steps also bounds expansion of shared subexpressions.
pub fn derive_threshold<'a, 'model>(
    selection: &'a ValidatedModelSelection<'model>,
    query: ThresholdQuery,
    background: &'a [(ColumnId, ScalarValue)],
    max_steps: usize,
) -> Result<ThresholdDerivation<'a, 'model>, ThresholdError> {
    derive(selection, query, background, max_steps, false)
}

/// Consume an unconditional positive port invariant only on the same model
/// snapshot. A named premise by itself provides no proof.
pub fn derive_constrained_threshold<'a, 'model>(
    selection: &'a ValidatedModelSelection<'model>,
    query: ThresholdQuery,
    background: &'a [(ColumnId, ScalarValue)],
    max_steps: usize,
    model: &millrace_model_ir::BoundModel,
) -> Result<ThresholdDerivation<'a, 'model>, ThresholdError> {
    use millrace_model_ir::InputIr;
    use millrace_symbols::BindingSource;
    let zero = |id: &InputId| {
        let Some(InputIr::Direct(binding)) = model.ir.inputs.get(id) else {
            return false;
        };
        matches!(
            binding.source,
            BindingSource::Fixed(ScalarValue::Integer(0) | ScalarValue::Ratio { numerator: 0, .. })
        )
    };
    let invariant = |id| {
        model.contracts.iter().any(|c| {
            if c.post || c.port != Some(id) || c.output.is_some() {
                return false;
            }
            let Some(expr) = model
                .ir
                .roots
                .get(&c.test)
                .and_then(|i| model.ir.expressions.get(i))
            else {
                return false;
            };
            match expr {
                ExpressionIr::Binary {
                    op: BinaryOperator::Greater,
                    left: OperandIr::Input(port),
                    right: OperandIr::Input(rhs),
                } => *port == id && zero(rhs),
                _ => false,
            }
        })
    };
    let positive = std::ptr::eq(&model.ir, selection.dependencies().model_ir())
        && query.parameter.is_some_and(invariant);
    derive(selection, query, background, max_steps, positive)
}
fn derive<'a, 'model>(
    selection: &'a ValidatedModelSelection<'model>,
    query: ThresholdQuery,
    background: &'a [(ColumnId, ScalarValue)],
    max_steps: usize,
    positive: bool,
) -> Result<ThresholdDerivation<'a, 'model>, ThresholdError> {
    if max_steps == 0 {
        return Err(ThresholdError::EmptyBudget);
    }
    let &(_, id) = selection
        .dependencies()
        .roots()
        .iter()
        .find(|(root, _)| *root == query.root)
        .ok_or(ThresholdError::UnselectedRoot(query.root))?;
    let ty = selection.expression_type(id).expect("selected root");
    if !matches!(ty, ValueType::Quantity(q) if q.unit == query.unit) {
        return Err(ThresholdError::WrongOutputType(ty));
    }
    let mut facts = Facts::build(selection, query.parameter, positive, background)?;
    let mut steps = Vec::with_capacity(
        max_steps
            .min(selection.expression_types().len() + 1)
            .min(16),
    );
    steps.push(DerivationStep::pending(
        OperandIr::Expression(id),
        Relation::AtLeast,
        AffineBound::constant(query.minimum),
    ));
    let mut i = 0;
    while i < steps.len() {
        let step = steps[i];
        let (fact, previous) = facts.visit(step.operand, i);
        // Share only identical requests. A different direction or boundary
        // on the same definition requires its own derivation.
        if let Some(j) = previous
            && steps[j].relation == step.relation
            && steps[j].bound == step.bound
        {
            steps[i].rule = steps[j].rule;
        } else {
            steps[i].rule = rewrite(&facts, fact, step, &mut steps, max_steps)
                .unwrap_or_else(DerivationRule::Open);
        }
        i += 1;
    }
    Ok(ThresholdDerivation {
        selection,
        query,
        background,
        steps,
        max_steps,
    })
}

type Rule = Result<DerivationRule, OpenReason>;

fn rewrite(
    facts: &Facts<'_, '_>,
    fact: Fact,
    step: DerivationStep,
    steps: &mut Vec<DerivationStep>,
    limit: usize,
) -> Rule {
    let DerivationStep {
        operand,
        relation,
        bound,
        ..
    } = step;
    let known = |value: AffineBound| value.compare(relation, bound, facts.positive);
    match fact {
        Fact::Failed(e) => return Err(e.into()),
        Fact::Number(value) if let Some(result) = known(value) => {
            return Ok(DerivationRule::Known(result));
        }
        _ => {}
    }
    let OperandIr::Expression(id) = operand else {
        return Ok(DerivationRule::Input);
    };
    let graph = facts.selection.dependencies();
    let expr = *graph.definitions()[graph.expression_index(id).expect("selected node")].expression;
    let next = steps.len();
    let mut descend = |value, op, h| {
        append(steps, limit, [DerivationStep::pending(value, op, h)])?;
        Ok(DerivationRule::Equivalent(next))
    };
    match expr {
        ExpressionIr::Floor(value) => {
            let h = bound.scalar().ok_or(OpenReason::SymbolicRounding)?;
            let (op, h) = relation.through_floor(h)?;
            descend(value, op, AffineBound::constant(h))
        }
        ExpressionIr::If {
            guard,
            when_true,
            when_false,
        } => {
            if let Fact::Boolean(active) = facts.get(guard) {
                return descend(if active { when_true } else { when_false }, relation, bound);
            }
            if when_true == when_false {
                return descend(when_true, relation, bound);
            }
            split(steps, limit, step, when_true, when_false)?;
            Ok(DerivationRule::Select {
                guard,
                when_true: next,
                when_false: next + 1,
            })
        }
        ExpressionIr::Binary {
            op: BinaryOperator::Max,
            left,
            right,
        } => {
            if left == right {
                return descend(left, relation, bound);
            }
            let either = matches!(relation, Relation::AtLeast | Relation::Greater);
            for (side, other) in [(left, right), (right, left)] {
                if let Fact::Number(n) = facts.get(side)
                    && let Some(result) = known(n)
                {
                    if result == either {
                        return Ok(DerivationRule::Known(result));
                    }
                    return descend(other, relation, bound);
                }
            }
            split(steps, limit, step, left, right)?;
            if either {
                Ok(DerivationRule::Either(next, next + 1))
            } else {
                Ok(DerivationRule::Both(next, next + 1))
            }
        }
        ExpressionIr::Binary { op, left, right } => {
            let a = facts.get(left);
            let b = facts.get(right);
            match (op, a, b) {
                (BinaryOperator::Add, _, Fact::Number(n)) => descend(left, relation, bound.sub(n)?),
                (BinaryOperator::Add, Fact::Number(n), _) => {
                    descend(right, relation, bound.sub(n)?)
                }
                (BinaryOperator::Subtract, _, Fact::Number(n)) => {
                    descend(left, relation, bound.add(n)?)
                }
                (BinaryOperator::Subtract, Fact::Number(n), _) => {
                    descend(right, relation.reverse(), n.sub(bound)?)
                }
                (BinaryOperator::Multiply, _, Fact::Number(n))
                | (BinaryOperator::Multiply, Fact::Number(n), _) => {
                    let factor = n.scalar().ok_or(OpenReason::NonAffine)?;
                    let other = if matches!(b, Fact::Number(_)) {
                        left
                    } else {
                        right
                    };
                    match factor.numerator().cmp(&0) {
                        Ordering::Less => descend(other, relation.reverse(), bound.divide(factor)?),
                        Ordering::Greater => descend(other, relation, bound.divide(factor)?),
                        Ordering::Equal => known(AffineBound::constant(0))
                            .map(DerivationRule::Known)
                            .ok_or(OpenReason::UnknownSign),
                    }
                }
                (BinaryOperator::Divide, _, Fact::Number(n)) => {
                    let op = match n.sign(facts.positive) {
                        Some(Ordering::Greater) => relation,
                        Some(Ordering::Less) => relation.reverse(),
                        Some(Ordering::Equal) => return Err(ArithmeticError::DivisionByZero.into()),
                        None => return Err(OpenReason::UnknownSign),
                    };
                    descend(left, op, bound.product(n).ok_or(OpenReason::NonAffine)??)
                }
                (BinaryOperator::Divide, _, _) => Err(OpenReason::UnknownSign),
                _ => Err(OpenReason::NonAffine),
            }
        }
        _ => Err(OpenReason::Unsupported),
    }
}

// Reserve both guarded obligations or retain the unsplit parent as open.
fn split(
    steps: &mut Vec<DerivationStep>,
    limit: usize,
    parent: DerivationStep,
    a: OperandIr,
    b: OperandIr,
) -> Result<(), OpenReason> {
    append(
        steps,
        limit,
        [a, b].map(|operand| DerivationStep::pending(operand, parent.relation, parent.bound)),
    )
}

fn append<const N: usize>(
    steps: &mut Vec<DerivationStep>,
    limit: usize,
    children: [DerivationStep; N],
) -> Result<(), OpenReason> {
    let remaining = limit - steps.len();
    if remaining < N {
        return Err(OpenReason::StepLimit);
    }
    // Keep geometric growth, but avoid doubling past the query budget.
    if steps.capacity() - steps.len() < N && steps.capacity() > limit / 2 {
        steps.reserve_exact(remaining);
    }
    steps.extend(children);
    Ok(())
}
