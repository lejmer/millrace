use millrace_core::ExpressionId;
use millrace_expression_ir::{BinaryOperator, ExpressionIr, OperandIr};
use millrace_symbols::{BindingSource, InputBinding, ScalarValue, Unit, ValueType};
use millrace_type_checker::ValidatedModelSelection;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ValueFact {
    Unknown,
    Exact(ScalarValue),
    Positive,
}

impl ValueFact {
    /// Facts for successful reads, including column domain restrictions.
    pub fn from_binding(binding: InputBinding) -> Self {
        match (binding.source, binding.ty) {
            (BindingSource::Fixed(value), _) => Self::Exact(value),
            (BindingSource::Column(_), ValueType::Quantity(q))
                if matches!(q.unit, Unit::Price(_, _) | Unit::SharesPerLot(_)) =>
            {
                Self::Positive
            }
            _ => Self::Unknown,
        }
    }

    pub fn is_positive(self) -> bool {
        match self {
            Self::Positive => true,
            Self::Exact(ScalarValue::Integer(n) | ScalarValue::Ratio { numerator: n, .. }) => n > 0,
            _ => false,
        }
    }
}

/// Facts describe values on successful evaluation. They confer no authority
/// to skip errors, evaluate an inactive branch or remove its guard.
pub struct ValueFactTable<'a, 'model> {
    selection: &'a ValidatedModelSelection<'model>,
    values: Vec<ValueFact>,
}

impl<'a, 'model> ValueFactTable<'a, 'model> {
    /// Follow the source operands through this same snapshot to the input
    /// bindings and assumption revisions. No transitive proof sets are copied.
    pub fn selection(&self) -> &'a ValidatedModelSelection<'model> {
        self.selection
    }

    pub fn get(&self, operand: OperandIr) -> Option<ValueFact> {
        let graph = self.selection.dependencies();
        match operand {
            OperandIr::Expression(id) => self.values.get(graph.expression_index(id)?).copied(),
            OperandIr::Input(id) => {
                let binding = self.selection.resolved_inputs()[graph.input_index(id)?].binding;
                Some(ValueFact::from_binding(binding))
            }
        }
    }

    /// Return the ordered IR operands, including guards and repeated uses.
    pub fn direct_operands(&self, id: ExpressionId) -> Option<impl Iterator<Item = OperandIr>> {
        let graph = self.selection.dependencies();
        Some(
            graph.definitions()[graph.expression_index(id)?]
                .expression
                .operands(),
        )
    }
}

/// Derive value facts for this selection without modifying the semantic IR.
pub fn analyze_values<'a, 'model>(
    selection: &'a ValidatedModelSelection<'model>,
) -> ValueFactTable<'a, 'model> {
    let mut facts = ValueFactTable {
        selection,
        values: Vec::with_capacity(selection.expression_types().len()),
    };
    for node in selection.dependencies().definitions() {
        let known = |op| facts.get(op).expect("topological operand");
        let fact = match *node.expression {
            ExpressionIr::Zero(_) => ValueFact::Exact(ScalarValue::Integer(0)),
            ExpressionIr::One => ValueFact::Exact(ScalarValue::Integer(1)),
            ExpressionIr::Binary {
                op: BinaryOperator::Multiply | BinaryOperator::Add,
                left,
                right,
            } if known(left).is_positive() && known(right).is_positive() => ValueFact::Positive,
            ExpressionIr::If {
                when_true,
                when_false,
                ..
            } => {
                let a = known(when_true);
                let b = known(when_false);
                if a == b {
                    a
                } else if a.is_positive() && b.is_positive() {
                    ValueFact::Positive
                } else {
                    ValueFact::Unknown
                }
            }
            _ => ValueFact::Unknown,
        };
        facts.values.push(fact);
    }
    facts
}
