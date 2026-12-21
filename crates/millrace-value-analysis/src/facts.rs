use millrace_core::ExpressionId;
use millrace_expression_ir::{BinaryOp, Expression, Operand};
use millrace_symbols::{Scalar, Source, Unit, ValueType};
use millrace_type_checker::Validated;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Knowledge {
    Unknown,
    Exact(Scalar),
    Positive,
}

impl Knowledge {
    pub fn is_positive(self) -> bool {
        match self {
            Self::Positive => true,
            Self::Exact(Scalar::Integer(n) | Scalar::Ratio { numerator: n, .. }) => n > 0,
            _ => false,
        }
    }
}

/// Facts describe values on successful evaluation. They confer no authority
/// to skip errors, evaluate an inactive branch or remove its guard.
pub struct ValueFacts<'a, 'model> {
    checked: &'a Validated<'model>,
    values: Vec<Knowledge>,
}

impl<'a, 'model> ValueFacts<'a, 'model> {
    /// Follow the source operands through this same snapshot to the input
    /// bindings and assumption revisions. No transitive proof sets are copied.
    pub fn checked(&self) -> &'a Validated<'model> {
        self.checked
    }

    pub fn get(&self, operand: Operand) -> Option<Knowledge> {
        let graph = self.checked.graph();
        match operand {
            Operand::Expression(id) => self.values.get(graph.position(id)?).copied(),
            Operand::Input(id) => {
                let binding = self.checked.bindings()[graph.input_index(id)?].binding;
                Some(match (binding.source, binding.ty) {
                    (Source::Fixed(value), _) => Knowledge::Exact(value),
                    (Source::Column(_), ValueType::Quantity(q))
                        if matches!(q.unit, Unit::Price(_, _) | Unit::SharesPerLot(_)) =>
                    {
                        Knowledge::Positive
                    }
                    _ => Knowledge::Unknown,
                })
            }
        }
    }

    pub fn premises(&self, id: ExpressionId) -> Option<impl Iterator<Item = Operand>> {
        let graph = self.checked.graph();
        Some(
            graph.definitions()[graph.position(id)?]
                .expression
                .operands(),
        )
    }
}

pub fn analyze_values<'a, 'model>(checked: &'a Validated<'model>) -> ValueFacts<'a, 'model> {
    let mut facts = ValueFacts {
        checked,
        values: Vec::with_capacity(checked.types().len()),
    };
    for node in checked.graph().definitions() {
        let known = |op| facts.get(op).expect("topological operand");
        let fact = match *node.expression {
            Expression::Zero(_) => Knowledge::Exact(Scalar::Integer(0)),
            Expression::One => Knowledge::Exact(Scalar::Integer(1)),
            Expression::Binary {
                op: BinaryOp::Multiply | BinaryOp::Add,
                left,
                right,
            } if known(left).is_positive() && known(right).is_positive() => Knowledge::Positive,
            Expression::If {
                when_true,
                when_false,
                ..
            } => {
                let a = known(when_true);
                let b = known(when_false);
                if a == b {
                    a
                } else if a.is_positive() && b.is_positive() {
                    Knowledge::Positive
                } else {
                    Knowledge::Unknown
                }
            }
            _ => Knowledge::Unknown,
        };
        facts.values.push(fact);
    }
    facts
}
