use millrace::{DerivationRule as Rule, DerivationStep, OpenReason, OperandIr, Rational, Relation};
use serde_json::{Value, json};

fn operand(o: OperandIr) -> Value {
    match o {
        OperandIr::Input(id) => json!({"input":id.0}),
        OperandIr::Expression(id) => json!({"expression":id.0}),
    }
}

fn ratio(q: Rational) -> Value {
    json!([q.numerator(), q.denominator()])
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
