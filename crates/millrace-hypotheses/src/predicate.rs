use crate::{DecisionCase, SearchError};
use millrace_assumption_ir::{ConstraintRole, PredicateIr};
use millrace_core::{ColumnId, InlineIndex};
use millrace_expression_evaluator::arithmetic::{binary, compare, normalise, rational, scalar};
use millrace_expression_ir::{Comparison, ExpressionIr, OperandIr};
use millrace_numerics::Rational;
use millrace_symbolic_analysis::{ThresholdDerivation, ThresholdDomain};
use millrace_symbols::{AssumptionRef, BindingSource, ScalarValue};
use millrace_type_checker::analyze_constraints;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PremiseStatus {
    Satisfied,
    Violated,
    Inapplicable,
    Unknown,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Observation {
    pub variable: Option<Rational>,
    pub parameter: Option<i64>,
    pub guard: Option<bool>,
}

impl From<DecisionCase> for Observation {
    fn from(case: DecisionCase) -> Self {
        Self {
            variable: Some(case.variable),
            parameter: Some(case.parameter),
            guard: Some(case.guard),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum PremiseTerm {
    Variable,
    Parameter,
    Guard,
    Fixed(ScalarValue),
    Unsupported,
}

impl PremiseTerm {
    fn value(self, obs: Observation) -> Option<ScalarValue> {
        match self {
            Self::Variable => obs.variable.map(scalar),
            Self::Parameter => obs.parameter.map(ScalarValue::Integer),
            Self::Guard => obs.guard.map(ScalarValue::Boolean),
            Self::Fixed(v) => Some(v),
            Self::Unsupported => None,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct PremiseTest {
    pub reference: AssumptionRef,
    pub role: ConstraintRole,
    guard: PremiseTerm,
    left: PremiseTerm,
    pub op: Comparison,
    right: PremiseTerm,
}

impl PremiseTest {
    /// Applicability, left operand and right operand under this background.
    pub fn terms(&self) -> [PremiseTerm; 3] {
        [self.guard, self.left, self.right]
    }

    pub fn status(&self, obs: Observation) -> PremiseStatus {
        use PremiseStatus::*;
        match self.guard.value(obs) {
            Some(ScalarValue::Boolean(false)) => return Inapplicable,
            Some(ScalarValue::Boolean(true)) => {}
            _ => return Unknown,
        }
        let Some((a, b)) = self.evidence(obs) else {
            return Unknown;
        };
        if compare(self.op, a, b) {
            Satisfied
        } else {
            Violated
        }
    }

    pub fn evidence(&self, obs: Observation) -> Option<(ScalarValue, ScalarValue)> {
        if self.guard.value(obs) != Some(ScalarValue::Boolean(true)) {
            return None;
        }
        Some((self.left.value(obs)?, self.right.value(obs)?))
    }

    pub(super) fn boundary(&self) -> Option<Rational> {
        match (self.left, self.right) {
            (PremiseTerm::Variable, PremiseTerm::Fixed(v))
            | (PremiseTerm::Fixed(v), PremiseTerm::Variable) => rational(v).ok(),
            _ => None,
        }
    }
}

// Candidate expressions can introduce new fixed inputs. Resolve them in
// the same snapshot, without extending the executable input layout.
pub(super) fn tests(
    proof: &ThresholdDerivation<'_, '_>,
    domain: ThresholdDomain<'_>,
) -> Result<Vec<PremiseTest>, SearchError> {
    use PremiseTerm::*;
    let selection = proof.selection();
    let graph = selection.dependencies();
    let typed = analyze_constraints(graph.model_ir(), &[proof.query().root])
        .map_err(SearchError::Invalid)?;
    let column = |id| {
        selection.resolved_inputs()[graph.input_index(id).unwrap()]
            .binding
            .source
    };
    let x = column(domain.variable);
    let p = column(proof.query().parameter.unwrap());
    let g = column(domain.guard);
    let mut constants = InlineIndex::<ColumnId, _>::default();
    for &(col, v) in proof.background() {
        constants.insert(col, v);
    }
    let mut values = Vec::with_capacity(
        typed.resolved_inputs().len() + typed.dependencies().definitions().len(),
    );
    for r in typed.resolved_inputs() {
        let b = r.binding;
        let known = |v| {
            if b.check_value(v).is_ok() {
                Fixed(normalise(v, b.ty).unwrap())
            } else {
                Unsupported
            }
        };
        values.push(match b.source {
            BindingSource::Fixed(v) => known(v),
            s if s == x => Variable,
            s if s == p => Parameter,
            s if s == g => Guard,
            BindingSource::Column(c) => constants.get(c).map_or(Unsupported, known),
        });
    }
    let index = |operand| match operand {
        OperandIr::Input(id) => typed.dependencies().input_index(id).unwrap(),
        OperandIr::Expression(id) => {
            typed.resolved_inputs().len() + typed.dependencies().expression_index(id).unwrap()
        }
    };
    for node in typed.dependencies().definitions() {
        let get = |v| values[index(v)];
        let atom = match *node.expression {
            ExpressionIr::Zero(q) => Fixed(normalise(ScalarValue::Integer(0), q.into()).unwrap()),
            ExpressionIr::One => Fixed(scalar(1.into())),
            ExpressionIr::Floor(v) => match get(v) {
                Fixed(n) => Fixed(ScalarValue::Integer(rational(n).unwrap().floor())),
                _ => Unsupported,
            },
            ExpressionIr::Binary { op, left, right } => match (get(left), get(right)) {
                (Fixed(a), Fixed(b)) => binary(op, a, b).map_or(Unsupported, Fixed),
                _ => Unsupported,
            },
            ExpressionIr::If {
                guard,
                when_true,
                when_false,
            } => match get(guard) {
                Fixed(ScalarValue::Boolean(b)) => get(if b { when_true } else { when_false }),
                _ => Unsupported,
            },
            ExpressionIr::Custom { .. } => Unsupported,
        };
        values.push(atom);
    }
    let get = |v| values[index(v)];
    let truth = Fixed(ScalarValue::Boolean(true));
    typed
        .constraints()
        .iter()
        .map(|r| {
            let guard = r.declaration.guard.map_or(truth, get);
            let (left, op, right) = match r.declaration.predicate {
                PredicateIr::Holds(v) => (get(v), Comparison::Equal, truth),
                PredicateIr::Compare { left, op, right } => (get(left), op, get(right)),
            };
            let reference = r.usage.reference;
            if matches!(guard, Unsupported)
                || (!matches!(guard, Fixed(ScalarValue::Boolean(false)))
                    && (matches!(left, Unsupported) || matches!(right, Unsupported)))
            {
                return Err(SearchError::UnsupportedPredicate(reference));
            }
            Ok(PremiseTest {
                reference,
                role: r.usage.role,
                guard,
                left,
                op,
                right,
            })
        })
        .collect()
}
