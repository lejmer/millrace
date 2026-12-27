//! Lossless study evidence shared by the private host and command-line clients.
use millrace_expression_ir::OperandIr;
use millrace_numerics::Rational;
use millrace_runtime::Cell;
use millrace_symbolic_analysis::{DerivationRule as Rule, DerivationStep, OpenReason, Relation};
use millrace_symbols::ScalarValue;
use serde_json::{Value, json};

#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Empty,
    Open,
    Records,
    Entailed,
    Refuted,
    Derived,
    Partial,
    Supports,
}

impl Outcome {
    pub fn inconclusive(self) -> bool {
        matches!(self, Self::Empty | Self::Open | Self::Partial)
    }
}

fn operand(o: OperandIr) -> Value {
    match o {
        OperandIr::Input(id) => json!({"input":id.0}),
        OperandIr::Expression(id) => json!({"expression":id.0}),
    }
}

fn ratio(q: Rational) -> Value {
    json!([q.numerator(), q.denominator()])
}

pub fn scalar(v: &ScalarValue) -> Scalar {
    match *v {
        ScalarValue::Integer(i) => Scalar::Int(i),
        ScalarValue::Boolean(b) => Scalar::Bool(b),
        ScalarValue::Ratio { numerator, denominator } => Scalar::Ratio([numerator, denominator]),
    }
}

/// Source annotations aid navigation but are excluded from proof equality.
pub fn annotated_step<'a>(
    s: &DerivationStep,
    literal: impl FnOnce(millrace_core::InputId) -> Option<ScalarValue>,
    expression: impl FnOnce(millrace_core::ExpressionId) -> Option<&'a str>,
) -> Value {
    let mut result = step(s);

    match s.operand {
        OperandIr::Input(id) => {
            if let Some(value) = literal(id) {
                result["literal"] = json!(scalar(&value));
            }
        }
        OperandIr::Expression(id) => {
            if let Some(text) = expression(id) {
                result["source"] = json!(text);
            }
        }
    }

    result
}

pub fn step(s: &DerivationStep) -> Value {
    let rule = match s.rule {
        Rule::Known(value) => json!({"known":value}),
        Rule::Input => json!("input"),
        Rule::Equivalent(i) => json!({"equivalent":i}),
        Rule::Either(i, j) => json!({"either":[i,j]}),
        Rule::Both(i, j) => json!({"both":[i,j]}),
        Rule::Select { guard, when_true, when_false } => {
            json!({"guard":operand(guard),"then":when_true,"else":when_false})
        }
        Rule::Open(why) => json!({"open":match why{
        OpenReason::Arithmetic(_)=>"arithmetic",OpenReason::UnknownSign=>"sign",OpenReason::NonAffine=>"non_affine",
        OpenReason::SymbolicRounding=>"rounding",OpenReason::Unsupported=>"unsupported",OpenReason::StepLimit=>"limit",
        }}),
    };

    let relation = match s.relation {
        Relation::AtLeast => ">=",
        Relation::AtMost => "<=",
        Relation::Less => "<",
        Relation::Greater => ">",
    };

    json!({"operand":operand(s.operand),"relation":relation,"offset":ratio(s.bound.offset),"coefficient":ratio(s.bound.coefficient),"rule":rule})
}

#[derive(serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Scalar {
    Int(i64),
    Bool(bool),
    Ratio([i64; 2]),
}

impl From<Cell> for Scalar {
    fn from(c: Cell) -> Self {
        match c {
            Cell::Int(n) => Self::Int(n),
            Cell::Bool(v) => Self::Bool(v),
            Cell::Ratio(r) => Self::Ratio([r.numerator(), r.denominator()]),
        }
    }
}

pub fn value(c: Cell) -> Value {
    json!(Scalar::from(c))
}
