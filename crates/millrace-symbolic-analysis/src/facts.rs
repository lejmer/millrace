use std::num::NonZeroUsize;

use millrace_core::{ColumnId, InlineIndex, InputId};
use millrace_expression_ir::{BinaryOperator, ExpressionIr, OperandIr};
use millrace_numerics::{ArithmeticError, Rational};
use millrace_symbols::{BindingSource, ScalarValue, ValueType};
use millrace_type_checker::ValidatedModelSelection;
use millrace_value_analysis::ValueFact;

use crate::{AffineBound, Relation, ThresholdError};

#[derive(Clone, Copy)]
pub(super) enum Fact {
    Number(AffineBound),
    Boolean(bool),
    Unknown,
    Failed(ArithmeticError),
}

impl Fact {
    fn number(value: Result<AffineBound, ArithmeticError>) -> Self {
        match value {
            Ok(x) => Self::Number(x),
            Err(error) => Self::Failed(error),
        }
    }

    fn exact(value: ScalarValue) -> Self {
        match value {
            ScalarValue::Integer(n) => Self::Number(AffineBound::constant(n)),
            ScalarValue::Ratio {
                numerator,
                denominator,
            } => Self::number(Rational::new(numerator, denominator).map(AffineBound::constant)),
            ScalarValue::Boolean(v) => Self::Boolean(v),
        }
    }

    fn binary(self, op: BinaryOperator, rhs: Self, positive: bool) -> Self {
        let (a, b) = match (self, rhs) {
            (Self::Failed(e), _) | (_, Self::Failed(e)) => return Self::Failed(e),
            (_, Self::Number(n))
                if op == BinaryOperator::Divide && n.scalar() == Some(0.into()) =>
            {
                return Self::Failed(ArithmeticError::DivisionByZero);
            }
            (Self::Number(a), Self::Number(b)) => (a, b),
            _ => return Self::Unknown,
        };
        match op {
            BinaryOperator::Add => Self::number(a.add(b)),
            BinaryOperator::Subtract => Self::number(a.sub(b)),
            BinaryOperator::Multiply => a.product(b).map_or(Self::Unknown, Self::number),
            BinaryOperator::Divide => b
                .scalar()
                .map_or(Self::Unknown, |n| Self::number(a.divide(n))),
            BinaryOperator::Max | BinaryOperator::Greater => {
                let Some(greater) = a.compare(Relation::Greater, b, positive) else {
                    return Self::Unknown;
                };
                if op == BinaryOperator::Greater {
                    Self::Boolean(greater)
                } else if greater {
                    self
                } else {
                    rhs
                }
            }
        }
    }
}

struct Entry {
    fact: Fact,
    // One previously requested predicate, retained only during this query.
    previous: Option<NonZeroUsize>,
}

/// One topological pass over the shared definitions. Failures are local
/// facts until a backwards step actually needs the corresponding arm.
pub(super) struct Facts<'a, 'model> {
    pub selection: &'a ValidatedModelSelection<'model>,
    pub positive: bool,
    values: Vec<Entry>,
}

impl<'a, 'model> Facts<'a, 'model> {
    pub fn build(
        selection: &'a ValidatedModelSelection<'model>,
        parameter: Option<InputId>,
        positivity: bool,
        background: &[(ColumnId, ScalarValue)],
    ) -> Result<Self, ThresholdError> {
        let graph = selection.dependencies();
        let inputs = selection.resolved_inputs();
        let (parameter_column, positive) = if let Some(id) = parameter {
            let slot = graph
                .input_index(id)
                .ok_or(ThresholdError::InvalidParameter(id))?;
            let binding = inputs[slot].binding;
            let (BindingSource::Column(column), ValueType::Quantity(_)) =
                (binding.source, binding.ty)
            else {
                return Err(ThresholdError::InvalidParameter(id));
            };
            (
                Some(column),
                positivity || ValueFact::from_binding(binding).is_positive(),
            )
        } else {
            (None, false)
        };
        let mut assignments = InlineIndex::default();
        for &(id, value) in background {
            if Some(id) == parameter_column || assignments.get(id).is_some() {
                return Err(ThresholdError::ConflictingColumn(id));
            }
            assignments.insert(id, (value, false));
        }
        let mut facts = Self {
            selection,
            positive,
            values: Vec::with_capacity(inputs.len() + graph.definitions().len()),
        };
        // All uses of one physical column must receive the same assignment.
        for input in inputs {
            let fact = match input.binding.source {
                BindingSource::Fixed(value) => Fact::exact(value),
                BindingSource::Column(id) if Some(id) == parameter_column => {
                    Fact::Number(AffineBound {
                        offset: 0.into(),
                        coefficient: 1.into(),
                    })
                }
                BindingSource::Column(id) => {
                    if let Some((value, _)) = assignments.get(id) {
                        input
                            .binding
                            .check_value(value)
                            .map_err(|e| ThresholdError::InvalidColumn(id, e))?;
                        assignments.insert(id, (value, true));
                        Fact::exact(value)
                    } else {
                        Fact::Unknown
                    }
                }
            };
            facts.values.push(Entry {
                fact,
                previous: None,
            });
        }
        for &(id, _) in background {
            if let Some((_, false)) = assignments.get(id) {
                return Err(ThresholdError::UnknownColumn(id));
            }
        }
        for node in graph.definitions() {
            let fact = facts.fold(*node.expression);
            facts.values.push(Entry {
                fact,
                previous: None,
            });
        }
        Ok(facts)
    }

    pub fn get(&self, operand: OperandIr) -> Fact {
        self.values[self.index(operand)].fact
    }

    pub fn visit(&mut self, operand: OperandIr, index: usize) -> (Fact, Option<usize>) {
        let slot = self.index(operand);
        let entry = &mut self.values[slot];
        let previous = entry
            .previous
            .replace(NonZeroUsize::new(index + 1).expect("step in vector"));
        (entry.fact, previous.map(|n| n.get() - 1))
    }

    fn index(&self, operand: OperandIr) -> usize {
        let graph = self.selection.dependencies();
        match operand {
            OperandIr::Expression(id) => {
                self.selection.resolved_inputs().len()
                    + graph.expression_index(id).expect("selected expression")
            }
            OperandIr::Input(id) => graph.input_index(id).expect("selected input"),
        }
    }

    fn fold(&self, expr: ExpressionIr) -> Fact {
        match expr {
            ExpressionIr::Zero(_) => Fact::Number(AffineBound::constant(0)),
            ExpressionIr::One => Fact::Number(AffineBound::constant(1)),
            ExpressionIr::Binary { op, left, right } => {
                self.get(left).binary(op, self.get(right), self.positive)
            }
            ExpressionIr::Floor(value) => match self.get(value) {
                Fact::Number(x) if let Some(n) = x.scalar() => {
                    Fact::Number(AffineBound::constant(n.floor()))
                }
                Fact::Failed(e) => Fact::Failed(e),
                _ => Fact::Unknown,
            },
            ExpressionIr::If {
                guard,
                when_true,
                when_false,
            } => match self.get(guard) {
                Fact::Boolean(true) => self.get(when_true),
                Fact::Boolean(false) => self.get(when_false),
                Fact::Failed(e) => Fact::Failed(e),
                _ => Fact::Unknown,
            },
            ExpressionIr::Custom { .. } => Fact::Unknown,
        }
    }
}

/// Recompute the exact relationship on the original semantic graph.
/// Unknown, nonlinear and failed intermediates do not establish an identity.
pub fn derive_affine(
    selection: &ValidatedModelSelection<'_>,
    root: millrace_core::RootId,
    variable: InputId,
    background: &[(ColumnId, ScalarValue)],
) -> Result<Option<AffineBound>, ThresholdError> {
    let (_, expression) = selection
        .dependencies()
        .roots()
        .iter()
        .find(|(r, _)| *r == root)
        .ok_or(ThresholdError::UnselectedRoot(root))?;
    let facts = Facts::build(selection, Some(variable), false, background)?;
    Ok(match facts.get(OperandIr::Expression(*expression)) {
        Fact::Number(value) => Some(value),
        _ => None,
    })
}
